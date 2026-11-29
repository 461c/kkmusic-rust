use super::{Api, Result};
use crate::backup::{self, Snapshot};
use md5::{Digest, Md5};
use reqwest::{
    blocking::{multipart, Client},
    Url,
};
use serde_json::Value;
use std::{collections::HashSet, io::Read, time::Duration};

fn transport() -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(45))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())
}
pub(super) fn allowed_url(raw: &str, domains: &[&str]) -> Result<Url> {
    let mut u = Url::parse(raw).map_err(|_| "云盘地址无效")?;
    let host = u.host_str().unwrap_or_default();
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
        || !domains
            .iter()
            .any(|s| host == *s || host.ends_with(&format!(".{s}")))
    {
        return Err("云盘地址无效".into());
    }
    u.set_scheme("https").map_err(|_| "云盘地址无效")?;
    Ok(u)
}
impl Api {
    fn backups(&self) -> Result<Vec<Value>> {
        let mut rows = vec![];
        for offset in (0..100000).step_by(1000) {
            let v = self.get(
                "/user/cloud",
                "",
                &[
                    ("offset", offset.to_string()),
                    ("limit", "1000".into()),
                    ("timestamp", super::stamp()),
                ],
            )?;
            let page = v["data"].as_array().ok_or("云盘列表不完整")?;
            rows.extend(page.iter().filter(|p| backup::recognized(p)).cloned());
            if v["more"] != true && v["hasMore"] != true {
                return Ok(rows);
            }
            if page.is_empty() {
                return Err("云盘分页异常".into());
            }
        }
        Err("云盘列表超出范围".into())
    }
    fn read_backup(&self, id: &str) -> Result<Snapshot> {
        let http = transport()?;
        for route in ["/song/download/url", "/song/url"] {
            let attempt = (|| {
                let v = self.get(
                    route,
                    "",
                    &[
                        ("id", id.into()),
                        ("br", "999000".into()),
                        ("timestamp", super::stamp()),
                    ],
                )?;
                let r = &v["data"];
                let url = r.as_array().and_then(|a| a.first()).unwrap_or(r)["url"]
                    .as_str()
                    .ok_or("缺少云盘地址")?;
                let url = allowed_url(url, &["music.126.net", "nosdn.127.net", "nos.netease.com"])?;
                let mut buf = Vec::new();
                http.get(url)
                    .send()
                    .and_then(|r| r.error_for_status())
                    .map_err(|_| "下载失败")?
                    .take((backup::LIMIT + 1) as u64)
                    .read_to_end(&mut buf)
                    .map_err(|_| "下载不完整")?;
                backup::decode(&buf)
            })();
            if attempt.is_ok() {
                return attempt;
            }
        }
        Err("无法校验云盘设置备份".into())
    }
    pub fn import_settings(&self) -> Result<Snapshot> {
        let mut rows = self.backups()?;
        rows.sort_by_key(|r| std::cmp::Reverse(r["addTime"].as_u64().unwrap_or(0)));
        if rows.is_empty() {
            return Err("云盘中没有设置备份".into());
        }
        for id in rows.iter().filter_map(backup::cloud_id) {
            if let Ok(s) = self.read_backup(&id) {
                return Ok(s);
            }
        }
        Err("云盘备份未通过校验，已保留当前设置".into())
    }
    fn upload_backup(&self, title: &str, bytes: Vec<u8>) -> Result<Option<String>> {
        let filename = format!("{title}.mp3");
        if self.configured() {
            let part = multipart::Part::bytes(bytes)
                .file_name(filename)
                .mime_str("audio/mpeg")
                .map_err(|e| e.to_string())?;
            let v: Value = self
                .http
                .post(format!("{}/cloud", self.base))
                .header("Cookie", self.session.as_str())
                .multipart(multipart::Form::new().part("songFile", part))
                .timeout(Duration::from_secs(90))
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .map_err(|e| e.without_url().to_string())?;
            if v["code"] != 200 {
                return Err("上传备份失败".into());
            }
            return Ok(backup::cloud_id(&v["privateCloud"])
                .or_else(|| backup::cloud_id(&v["data"]["privateCloud"])));
        }
        let md5 = format!("{:x}", Md5::digest(&bytes));
        let check = self.native_request(
            "backup/check",
            &[("md5", md5.clone()), ("length", bytes.len().to_string())],
        )?;
        let song = backup::value_id(&check["songId"]).ok_or("上传检查缺少编号")?;
        let token = self.native_request(
            "backup/token",
            &[("md5", md5.clone()), ("filename", filename.clone())],
        )?;
        let info = &token["result"];
        let resource = backup::value_id(&info["resourceId"]).ok_or("云盘资源编号无效")?;
        if check["needUpload"].as_bool().unwrap_or(true) {
            let http = transport()?;
            let bucket = "jd-musicrep-privatecloud-audio-public";
            let lbs: Value = http
                .get("https://wanproxy.127.net/lbs")
                .query(&[("version", "1.0"), ("bucketname", bucket)])
                .send()
                .and_then(|r| r.error_for_status())
                .and_then(|r| r.json())
                .map_err(|_| "无法获取上传位置")?;
            let host = lbs["upload"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .find_map(|s| allowed_url(s, &["127.net", "126.net", "netease.com"]).ok())
                .ok_or("没有可用的网易上传地址")?;
            let mut url = host;
            url.path_segments_mut()
                .map_err(|_| "上传地址无效")?
                .pop_if_empty()
                .push(bucket)
                .push(info["objectKey"].as_str().ok_or("上传对象无效")?);
            let resp = http
                .post(url)
                .query(&[("offset", "0"), ("complete", "true"), ("version", "1.0")])
                .header("x-nos-token", info["token"].as_str().ok_or("缺少上传许可")?)
                .header("Content-MD5", &md5)
                .header("Content-Type", "audio/mpeg")
                .body(bytes)
                .send()
                .map_err(|_| "上传备份失败")?;
            if !resp.status().is_success() {
                return Err("上传数据未被接受".into());
            }
        }
        let v = self.native_request(
            "backup/info",
            &[
                ("md5", md5),
                ("songId", song),
                ("filename", filename),
                ("song", title.into()),
                ("album", "YesPlayMusic Settings Backup".into()),
                ("artist", "YesPlayMusic".into()),
                ("resourceId", resource),
            ],
        )?;
        let id = backup::value_id(&v["songId"]).ok_or("云盘提交缺少编号")?;
        let published = self.native_request("backup/publish", &[("songId", id)])?;
        Ok(backup::cloud_id(&published["privateCloud"]))
    }
    fn delete_backup(&self, id: &str) -> Result<()> {
        self.get(
            "/user/cloud/del",
            "",
            &[("id", id.into()), ("timestamp", super::stamp())],
        )?;
        Ok(())
    }
    pub fn export_settings(&self, snapshot: Snapshot) -> Result<String> {
        let old = self.backups()?;
        let old_ids: HashSet<_> = old.iter().filter_map(backup::cloud_id).collect();
        let title = backup::title();
        let filename = format!("{title}.mp3");
        let published = self.upload_backup(&title, backup::encode(&snapshot, &title)?)?;
        let after = self.backups()?;
        let id = after
            .iter()
            .find(|v| v["fileName"] == filename || v["songName"] == title)
            .and_then(backup::cloud_id)
            .or(published)
            .ok_or("未找到已发布的备份，已保留旧备份")?;
        if self.read_backup(&id).as_ref() != Ok(&snapshot) {
            return Err("新备份回读校验失败，已保留旧备份".into());
        }
        let mut kept = 0;
        for prior in old_ids.into_iter().filter(|p| p != &id) {
            // A matching title alone does not prove an object is our backup.
            let safe = self.read_backup(&prior).is_ok_and(|s| {
                s.settings
                    .as_object()
                    .is_some_and(|m| m.keys().all(|k| snapshot.settings.get(k).is_some()))
            });
            if !safe || self.delete_backup(&prior).is_err() {
                kept += 1;
            }
        }
        Ok(if kept == 0 {
            "设置已上传并回读校验".into()
        } else {
            format!("设置已上传并校验，保留了 {kept} 个旧文件")
        })
    }
}
