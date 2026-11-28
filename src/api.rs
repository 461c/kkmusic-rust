use crate::model::{Collection, Song};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{io::Read, sync::Arc, time::Duration};

type Result<T> = std::result::Result<T, String>;
#[derive(Clone)]
pub struct Api {
    http: Client,
    media: Client,
    base: String,
    session: Arc<String>,
}

impl Api {
    pub fn new(base: &str, session: String) -> Result<Self> {
        let base = base.trim().trim_end_matches('/');
        if !base.is_empty() {
            let url = reqwest::Url::parse(base).map_err(|e| e.to_string())?;
            if url.scheme() != "https"
                && !(url.scheme() == "http"
                    && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
            {
                return Err("请使用 HTTPS 或本机 HTTP 服务".into());
            }
            if !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err("服务地址格式错误".into());
            }
        }
        let client = || {
            Client::builder()
                .timeout(Duration::from_secs(30))
                .user_agent("Mozilla/5.0")
                .build()
                .map_err(|e| e.to_string())
        };
        Ok(Self {
            http: client()?,
            media: client()?,
            base: base.into(),
            session: Arc::new(session),
        })
    }
    pub fn configured(&self) -> bool {
        !self.base.is_empty()
    }
    fn get(&self, route: &str, public: &str, params: &[(&str, String)]) -> Result<Value> {
        let custom = self.configured();
        if !custom && public.is_empty() {
            return Err("请在「设置 → 其它」配置网易云音乐 API 服务".into());
        }
        let url = if custom {
            format!("{}{route}", self.base)
        } else {
            format!("https://music.163.com/api{public}")
        };
        let mut req = self.http.get(url).query(params);
        if custom && !self.session.is_empty() {
            req = req.header("Cookie", self.session.as_str());
        }
        if !custom {
            req = req.header("Referer", "https://music.163.com/");
        }
        let response = req
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("连接失败：{}", e.without_url()))?;
        let v: Value = response
            .json()
            .map_err(|_| "服务返回的数据格式错误".to_owned())?;
        if let Some(code) = v["code"].as_i64() {
            if code != 200 && !(800..=803).contains(&code) {
                return Err(format!(
                    "{}（{code}）",
                    v["message"]
                        .as_str()
                        .or(v["msg"].as_str())
                        .unwrap_or("请求失败")
                ));
            }
        }
        Ok(v)
    }
    pub fn explore(&self, cat: &str, offset: usize, before: u64) -> Result<Vec<Collection>> {
        let (route, public, key) = match cat {
            "精品歌单" => (
                "/top/playlist/highquality",
                "/playlist/highquality/list",
                "playlists",
            ),
            "排行榜" => ("/toplist", "/toplist", "list"),
            "推荐歌单" => ("/personalized", "/personalized/playlist", "result"),
            _ => ("/top/playlist", "/playlist/list", "playlists"),
        };
        let v = self.get(
            route,
            public,
            &[
                (
                    "cat",
                    if cat == "精品歌单" {
                        "全部".into()
                    } else {
                        cat.into()
                    },
                ),
                ("before", before.to_string()),
                ("order", "hot".into()),
                ("limit", "30".into()),
                ("offset", offset.to_string()),
            ],
        )?;
        collections(&v[key])
    }
    pub fn playlist(&self, id: u64) -> Result<(Vec<Song>, Vec<u64>)> {
        let v = self.get(
            "/playlist/detail",
            "/v6/playlist/detail",
            &[
                ("id", id.to_string()),
                ("n", "50".into()),
                ("s", "0".into()),
            ],
        )?;
        let p = &v["playlist"];
        let songs = songs(&p["tracks"])?;
        let ids = p["trackIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["id"].as_u64())
            .collect();
        Ok((songs, ids))
    }
    pub fn details(&self, ids: &[u64]) -> Result<Vec<Song>> {
        let csv = ids.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
        let v = self.get(
            "/song/detail",
            "/song/detail",
            &[(
                "ids",
                if self.configured() {
                    csv
                } else {
                    format!("[{csv}]")
                },
            )],
        )?;
        songs(&v["songs"])
    }
    pub fn search(&self, s: &str) -> Result<Vec<Song>> {
        let key = if self.configured() { "keywords" } else { "s" };
        let v = self.get(
            "/cloudsearch",
            "/search/get/web",
            &[
                (key, s.into()),
                ("type", "1".into()),
                ("limit", "50".into()),
            ],
        )?;
        songs(&v["result"]["songs"]).or_else(|e| {
            if v["result"]["songCount"] == 0 {
                Ok(vec![])
            } else {
                Err(e)
            }
        })
    }
    pub fn search_cards(&self, query: &str, kind: u32) -> Result<Vec<Collection>> {
        let key = if self.configured() { "keywords" } else { "s" };
        let (field, count) = match kind {
            10 => ("albums", "albumCount"),
            100 => ("artists", "artistCount"),
            1000 => ("playlists", "playlistCount"),
            _ => return Err("搜索类型错误".into()),
        };
        let v = self.get(
            "/cloudsearch",
            "/search/get/web",
            &[
                (key, query.into()),
                ("type", kind.to_string()),
                ("limit", "50".into()),
            ],
        )?;
        if v["result"][count] == 0 {
            return Ok(vec![]);
        }
        collections(&v["result"][field])
    }
    pub fn album(&self, id: u64) -> Result<Vec<Song>> {
        let v = self.get("/album", &format!("/album/{id}"), &[("id", id.to_string())])?;
        songs(v.get("songs").unwrap_or(&v["album"]["songs"]))
    }
    pub fn artist(&self, id: u64) -> Result<Vec<Song>> {
        songs(
            &self.get(
                "/artists",
                &format!("/artist/{id}"),
                &[("id", id.to_string())],
            )?["hotSongs"],
        )
    }
    pub fn daily(&self) -> Result<Vec<Song>> {
        songs(&self.get("/recommend/songs", "", &[])?["data"]["dailySongs"])
    }
    pub fn fm(&self) -> Result<Vec<Song>> {
        songs(&self.get("/personal_fm", "", &[])?["data"])
    }
    pub fn lyrics(&self, id: u64) -> Result<String> {
        let v = self.get(
            "/lyric",
            "/song/lyric",
            &[("id", id.to_string()), ("lv", "1".into())],
        )?;
        Ok(v["lrc"]["lyric"].as_str().unwrap_or_default().into())
    }
    pub fn audio(&self, id: u64, quality: &str) -> Result<Vec<u8>> {
        let url = if self.configured() {
            let v = self.get(
                "/song/url/v1",
                "",
                &[("id", id.to_string()), ("level", quality.into())],
            )?;
            v["data"][0]["url"]
                .as_str()
                .ok_or_else(|| "当前歌曲没有可用音源".to_owned())?
                .to_owned()
        } else {
            format!("https://music.163.com/song/media/outer/url?id={id}.mp3")
        };
        let response = self
            .media
            .get(url.replacen("http://", "https://", 1))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| e.without_url().to_string())?;
        let mut data = Vec::new();
        const MAX: u64 = 256 * 1024 * 1024;
        response
            .take(MAX + 1)
            .read_to_end(&mut data)
            .map_err(|e| e.to_string())?;
        if data.len() as u64 > MAX {
            return Err("音频超过单曲大小限制".into());
        }
        Ok(data)
    }
    pub fn qr(&self) -> Result<(String, String)> {
        let key = self.get("/login/qr/key", "", &[("timestamp", stamp())])?["data"]["unikey"]
            .as_str()
            .ok_or("无法获取登录码")?
            .to_owned();
        let url = self.get("/login/qr/create", "", &[("key", key.clone())])?["data"]["qrurl"]
            .as_str()
            .ok_or("无法创建二维码")?
            .to_owned();
        Ok((key, url))
    }
    pub fn check(&self, key: &str) -> Result<(i64, String)> {
        let v = self.get(
            "/login/qr/check",
            "",
            &[("key", key.into()), ("timestamp", stamp())],
        )?;
        Ok((
            v["code"].as_i64().unwrap_or(0),
            v["cookie"].as_str().unwrap_or_default().into(),
        ))
    }
    pub fn library(&self) -> Result<Vec<Collection>> {
        let status = self.get("/login/status", "", &[("timestamp", stamp())])?;
        let id = status["data"]["profile"]["userId"]
            .as_u64()
            .ok_or("请先扫码登录")?;
        collections(
            &self.get(
                "/user/playlist",
                "",
                &[("uid", id.to_string()), ("limit", "1000".into())],
            )?["playlist"],
        )
    }
}
fn stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}
fn collections(v: &Value) -> Result<Vec<Collection>> {
    Ok(v.as_array()
        .ok_or("缺少歌单数据")?
        .iter()
        .filter_map(Collection::parse)
        .collect())
}
fn songs(v: &Value) -> Result<Vec<Song>> {
    Ok(v.as_array()
        .ok_or("缺少曲目数据")?
        .iter()
        .filter_map(Song::parse)
        .collect())
}
