use crate::model::{Activity, Collection, Person, Song};
use md5::{Digest, Md5};
use reqwest::blocking::Client;
use serde_json::Value;
use std::{io::Read, sync::Arc, time::Duration};

type Result<T> = std::result::Result<T, String>;
const LASTFM_API_KEY: &str = "09c55292403d961aa517ff7f5e8a3d9c";
const LASTFM_API_SECRET: &str = "307c9fda32b3904e53654baff215cb67";
const LASTFM_URL: &str = "https://ws.audioscrobbler.com/2.0/";
#[derive(Clone)]
pub struct Api {
    native: ncm_api_rs::ApiClient,
    runtime: Arc<tokio::runtime::Runtime>,
    http: Client,
    media: Client,
    upload: Client,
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
            native: ncm_api_rs::ApiClient::new((!session.is_empty()).then(|| session.clone())),
            runtime: Arc::new(
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())?,
            ),
            http: client()?,
            media: client()?,
            upload: Client::builder()
                .timeout(Duration::from_secs(240))
                .user_agent("Mozilla/5.0")
                .build()
                .map_err(|e| e.to_string())?,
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
            return self.native_request(route, params);
        }
        let url = if custom {
            format!("{}{route}", self.base)
        } else {
            format!("https://music.163.com/api{public}")
        };
        let mut req = self.http.get(url).query(params);
        if !self.session.is_empty() {
            req = req.header("Cookie", self.session.as_str());
        }
        if !custom {
            req = req.header("Referer", "https://music.163.com/");
        }
        let response = req
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("连接失败：{}", e.without_url()))?;
        let cookies = response
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .filter_map(|v| v.split(';').next())
            .collect::<Vec<_>>()
            .join("; ");
        let mut v: Value = response
            .json()
            .map_err(|_| "服务返回的数据格式错误".to_owned())?;
        if v["cookie"].as_str().is_none() && !cookies.is_empty() {
            v["cookie"] = cookies.into();
        }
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
    fn native_request(&self, route: &str, params: &[(&str, String)]) -> Result<Value> {
        let q = params
            .iter()
            .fold(ncm_api_rs::Query::new(), |q, (k, v)| q.param(k, v));
        let c = &self.native;
        self.runtime.block_on(async {
            let request = async {
                match route {
                    "/login/qr/key" => c.login_qr_key(&q).await,
                    "/login/qr/create" => c.login_qr_create(&q).await,
                    "/login/qr/check" => c.login_qr_check(&q).await,
                    "/login/cellphone" => c.login_cellphone(&q).await,
                    "/login" => c.login(&q).await,
                    "/login/status" => c.login_status(&q).await,
                    "/user/cloud" => c.user_cloud(&q).await,
                    "/user/cloud/del" => c.user_cloud_del(&q).await,
                    "/user/cloud/detail" => c.user_cloud_detail(&q).await,
                    "/cloud/check" => c.cloud_upload_token_check(&q).await,
                    "/cloud/token" => c.cloud_upload_token_alloc(&q).await,
                    "/cloud/info" => c.cloud_upload_info(&q).await,
                    "/cloud/publish" => c.cloud_publish(&q).await,
                    "/playlist/subscribe" => c.playlist_subscribe(&q).await,
                    "/playlist/delete" => c.playlist_delete(&q).await,
                    "/playlist/update" => c.playlist_update(&q).await,
                    "/album/sub" => c.album_sub(&q).await,
                    "/artist/sub" => c.artist_sub(&q).await,
                    "/artist/sublist" => c.artist_sublist(&q).await,
                    "/song/download/url" => c.song_download_url(&q).await,
                    "/song/url" => c.song_url(&q).await,
                    "backup/check" => c.cloud_upload_check(&q).await,
                    "backup/token" => c.cloud_upload_token_alloc(&q).await,
                    "backup/info" => c.cloud_upload_info(&q).await,
                    "backup/publish" => c.cloud_publish(&q).await,
                    "/user/playlist" => c.user_playlist(&q).await,
                    "/user/detail" => c.user_detail(&q).await,
                    "/user/event" => c.user_event(&q).await,
                    "/user/record" => c.user_record(&q).await,
                    "/user/follows" => c.user_follows(&q).await,
                    "/user/followeds" => c.user_followeds(&q).await,
                    "/album/sublist" => c.album_sublist(&q).await,
                    "/like" => c.like(&q).await,
                    "/playlist/create" => c.playlist_create(&q).await,
                    "/playlist/tracks" => c.playlist_tracks(&q).await,
                    "/likelist" => c.likelist(&q).await,
                    "/recommend/songs" => c.recommend_songs(&q).await,
                    "/personal_fm" => c.personal_fm(&q).await,
                    "/fm_trash" => c.fm_trash(&q).await,
                    "/scrobble" => c.scrobble(&q).await,
                    "/mv/url" => c.mv_url(&q).await,
                    "/song/url/v1" => c.song_url_v1(&q).await,
                    _ => return Err("未知接口".to_owned()),
                }
                .map_err(|e| e.to_string())
            };
            let r = tokio::time::timeout(Duration::from_secs(30), request)
                .await
                .map_err(|_| "连接超时")??;
            let mut v = r.body;
            if let Some(code) = v["code"].as_i64() {
                if code != 200 && !(800..=803).contains(&code) {
                    return Err(format!(
                        "{}（{code}）",
                        v["msg"].as_str().unwrap_or("请求失败")
                    ));
                }
            }
            match route {
                "/login/qr/key" | "/login/status" => Ok(serde_json::json!({"data":v})),
                "/login/qr/check" | "/login/cellphone" | "/login" => {
                    v["cookie"] = r
                        .cookie
                        .iter()
                        .filter_map(|c| c.split(';').next())
                        .collect::<Vec<_>>()
                        .join("; ")
                        .into();
                    Ok(v)
                }
                _ => Ok(v),
            }
        })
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
    pub fn new_albums(&self, offset: usize) -> Result<Vec<Collection>> {
        let v = self.get(
            "/album/new",
            "/album/new",
            &[
                ("area", "EA".into()),
                ("limit", "100".into()),
                ("offset", offset.to_string()),
            ],
        )?;
        collections(&v["albums"])
    }
    pub fn playlist(&self, id: u64) -> Result<(Vec<Song>, Vec<u64>, Option<Collection>)> {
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
        let collection = Collection::parse(p);
        let ids = p["trackIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v["id"].as_u64())
            .collect();
        Ok((songs, ids, collection))
    }
    pub fn details(&self, ids: &[u64]) -> Result<Vec<Song>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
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
            1004 => ("mvs", "mvCount"),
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
    pub fn mv_url(&self, id: u64) -> Result<String> {
        let v = self.get(
            "/mv/url",
            "",
            &[("id", id.to_string()), ("r", "1080".into())],
        )?;
        let u = v["data"]["url"]
            .as_str()
            .ok_or("当前 MV 没有可用播放地址")?;
        let parsed = reqwest::Url::parse(u).map_err(|_| "视频地址无效")?;
        if !matches!(parsed.scheme(), "https" | "http") {
            return Err("视频地址无效".into());
        }
        Ok(u.into())
    }
    pub fn album(&self, id: u64) -> Result<Vec<Song>> {
        self.album_with_details(id).map(|(songs, _)| songs)
    }
    pub fn album_with_details(&self, id: u64) -> Result<(Vec<Song>, Option<Collection>)> {
        let v = self.get("/album", &format!("/album/{id}"), &[("id", id.to_string())])?;
        let details = Collection::parse(v.get("album").unwrap_or(&v));
        Ok((songs(v.get("songs").unwrap_or(&v["album"]["songs"]))?, details))
    }
    pub fn artist(&self, id: u64) -> Result<(Vec<Song>, Collection)> {
        let v = self.get(
            "/artists",
            &format!("/artist/{id}"),
            &[("id", id.to_string())],
        )?;
        let artist = Collection::parse(&v["artist"]).ok_or("歌手资料不可用")?;
        Ok((songs(&v["hotSongs"])?, artist))
    }
    pub fn artist_albums(&self, id: u64, offset: usize) -> Result<Vec<Collection>> {
        let v = self.get(
            "/artist/album",
            "/artist/album",
            &[
                ("id", id.to_string()),
                ("limit", "50".into()),
                ("offset", offset.to_string()),
            ],
        )?;
        collections(&v["hotAlbums"])
    }
    pub fn artist_videos(&self, id: u64, offset: usize) -> Result<Vec<Collection>> {
        let v = self.get(
            "/artist/mv",
            "/artist/mv",
            &[
                ("id", id.to_string()),
                ("limit", "50".into()),
                ("offset", offset.to_string()),
            ],
        )?;
        collections(&v["mvs"])
    }
    pub fn followed_artists(&self) -> Result<Vec<Collection>> {
        let v = self.get(
            "/artist/sublist",
            "",
            &[("limit", "1000".into()), ("offset", "0".into())],
        )?;
        collections(v.get("data").unwrap_or(&v["artists"]))
    }
    pub fn daily(&self) -> Result<Vec<Song>> {
        songs(&self.get("/recommend/songs", "", &[])?["data"]["dailySongs"])
    }
    pub fn fm(&self) -> Result<Vec<Song>> {
        songs(&self.get("/personal_fm", "", &[])?["data"])
    }
    pub fn cloud(&self, offset: usize) -> Result<(Vec<Song>, bool)> {
        let response = self.get(
            "/user/cloud",
            "",
            &[("limit", "50".into()), ("offset", offset.to_string())],
        )?;
        let data = &response["data"];
        let rows = response["data"]
            .as_array()
            .or_else(|| data["data"].as_array())
            .or_else(|| data["cloudSongList"].as_array())
            .or_else(|| data["list"].as_array())
            .ok_or("云盘歌曲数据不可用")?;
        let mut tracks = Vec::new();
        let mut ids = Vec::new();
        for row in rows {
            let song = row
                .get("simpleSong")
                .or_else(|| row.get("song"))
                .unwrap_or(row);
            if let Some(parsed) = Song::parse(song) {
                ids.push(parsed.id);
                tracks.push(parsed);
            } else if let Some(id) = row["songId"].as_u64().or_else(|| row["id"].as_u64()) {
                ids.push(id);
            }
        }
        if tracks.is_empty() && !ids.is_empty() {
            let detail = self.get(
                "/user/cloud/detail",
                "",
                &[("id", ids.iter().map(u64::to_string).collect::<Vec<_>>().join(","))],
            )?;
            let list = detail["data"]
                .as_array()
                .or_else(|| detail["data"]["data"].as_array())
                .ok_or("云盘曲目详情不可用")?;
            tracks = list
                .iter()
                .filter_map(|row| {
                    row.get("simpleSong")
                        .or_else(|| row.get("song"))
                        .and_then(Song::parse)
                        .or_else(|| Song::parse(row))
                })
                .collect();
        }
        let more = response["more"]
            .as_bool()
            .or(data["more"].as_bool())
            .or(data["hasMore"].as_bool())
            .unwrap_or(rows.len() == 50);
        Ok((tracks, more))
    }
    pub fn cloud_delete(&self, id: u64) -> Result<()> {
        self.get("/user/cloud/del", "", &[("id", id.to_string())])?;
        Ok(())
    }
    pub fn cloud_upload(&self, path: &std::path::Path) -> Result<()> {
        const MAX_BYTES: u64 = 512 * 1024 * 1024;
        let metadata = std::fs::metadata(path).map_err(|e| e.to_string())?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err("请选择非空音频文件".into());
        }
        if metadata.len() > MAX_BYTES {
            return Err("文件超过 512 MiB，无法上传到云盘".into());
        }
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        let filename = path
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or("audio.mp3")
            .to_owned();
        let extension = path
            .extension()
            .and_then(|v| v.to_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("mp3")
            .to_ascii_lowercase();
        let filename_title = path
            .file_stem()
            .and_then(|v| v.to_str())
            .filter(|v| !v.is_empty())
            .unwrap_or("audio")
            .to_owned();
        let (artist, title) = filename_title
            .split_once(" - ")
            .map(|(artist, title)| (artist.to_owned(), title.to_owned()))
            .unwrap_or_else(|| ("未知艺术家".into(), filename_title));
        let digest = format!("{:x}", Md5::digest(&bytes));
        let content_type = match extension.as_str() {
            "flac" => "audio/flac",
            "m4a" | "mp4" => "audio/mp4",
            "wav" => "audio/wav",
            "aac" => "audio/aac",
            "ogg" | "opus" => "audio/ogg",
            _ => "audio/mpeg",
        };

        if self.configured() {
            let part = reqwest::blocking::multipart::Part::bytes(bytes)
                .file_name(filename)
                .mime_str(content_type)
                .map_err(|e| e.to_string())?;
            let form = reqwest::blocking::multipart::Form::new().part("songFile", part);
            let mut request = self
                .upload
                .post(format!("{}/cloud", self.base))
                .query(&[("timestamp", stamp())])
                .multipart(form);
            if !self.session.is_empty() {
                request = request.header("Cookie", self.session.as_str());
            }
            let response = request
                .send()
                .and_then(|r| r.error_for_status())
                .map_err(|e| format!("云盘上传失败：{}", e.without_url()))?;
            let value: Value = response
                .json()
                .map_err(|_| "云盘服务返回的数据格式错误".to_owned())?;
            if value["code"].as_i64().is_some_and(|code| code != 200) {
                return Err(value["msg"]
                    .as_str()
                    .or(value["message"].as_str())
                    .unwrap_or("云盘上传失败")
                    .to_owned());
            }
            return Ok(());
        }

        let size = bytes.len() as u64;
        let check = self.get(
            "/cloud/check",
            "",
            &[
                ("bitrate", "999000".into()),
                ("fileSize", size.to_string()),
                ("md5", digest.clone()),
                ("filename", filename.clone()),
            ],
        )?;
        let song_id = check["songId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| check["songId"].as_u64().map(|id| id.to_string()))
            .ok_or("云盘接口没有返回曲目编号")?;
        let token = self.get(
            "/cloud/token",
            "",
            &[("filename", filename.clone()), ("md5", digest.clone())],
        )?;
        let upload_token = token["result"]["token"]
            .as_str()
            .ok_or("云盘接口没有返回上传凭据")?;
        let object_key = token["result"]["objectKey"]
            .as_str()
            .ok_or("云盘接口没有返回文件地址")?;
        let resource_id = token["result"]["resourceId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| token["result"]["resourceId"].as_u64().map(|id| id.to_string()))
            .ok_or("云盘接口没有返回文件编号")?;

        const BUCKET: &str = "jd-musicrep-privatecloud-audio-public";
        let lbs: Value = self
            .upload
            .get(format!(
                "https://wanproxy.127.net/lbs?version=1.0&bucketname={BUCKET}"
            ))
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("无法连接云盘上传节点：{}", e.without_url()))?
            .json()
            .map_err(|_| "云盘上传节点返回的数据格式错误".to_owned())?;
        let endpoint = lbs["upload"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .find_map(|raw| cloud_backup::allowed_url(raw, &["127.net", "126.net", "netease.com"]).ok())
            .ok_or("云盘上传节点暂不可用")?;
        if check["needUpload"].as_bool().unwrap_or(true) {
            let mut upload_url = endpoint;
            upload_url
                .path_segments_mut()
                .map_err(|_| "云盘上传地址无效")?
                .pop_if_empty()
                .push(BUCKET)
                .push(object_key);
            upload_url
                .query_pairs_mut()
                .append_pair("offset", "0")
                .append_pair("complete", "true")
                .append_pair("version", "1.0");
            let response = self
                .upload
                .post(upload_url)
                .header("x-nos-token", upload_token)
                .header("Content-MD5", &digest)
                .header(reqwest::header::CONTENT_TYPE, content_type)
                .body(bytes)
                .send()
                .map_err(|e| format!("上传音频数据失败：{}", e.without_url()))?;
            if !response.status().is_success() {
                return Err(format!("上传音频数据失败：HTTP {}", response.status()));
            }
        }

        let info = self.get(
            "/cloud/info",
            "",
            &[
                ("md5", digest),
                ("songId", song_id),
                ("filename", filename),
                ("song", title),
                ("album", "未知专辑".into()),
                ("artist", artist),
                ("bitrate", "999000".into()),
                ("resourceId", resource_id),
            ],
        )?;
        let published_id = info["songId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| info["songId"].as_u64().map(|id| id.to_string()))
            .ok_or("云盘接口没有返回已发布曲目编号")?;
        self.get(
            "/cloud/publish",
            "",
            &[("songId", published_id)],
        )?;
        Ok(())
    }
    pub fn fm_trash(&self, id: u64) -> Result<()> {
        self.get(
            "/fm_trash",
            "",
            &[("id", id.to_string()), ("timestamp", stamp())],
        )?;
        Ok(())
    }
    pub fn scrobble(&self, id: u64, source_id: u64, seconds: u64) -> Result<()> {
        if self.session.is_empty() || seconds == 0 {
            return Ok(());
        }
        self.get(
            "/scrobble",
            "",
            &[
                ("id", id.to_string()),
                (
                    "sourceid",
                    if source_id == 0 { id } else { source_id }.to_string(),
                ),
                ("time", seconds.to_string()),
            ],
        )?;
        Ok(())
    }
    pub fn lastfm_auth_url() -> String {
        format!(
            "https://www.last.fm/api/auth/?api_key={LASTFM_API_KEY}&cb=https://music.qier222.com/lastfm/callback"
        )
    }
    pub fn lastfm_session(&self, token: &str) -> Result<(String, String)> {
        let token = reqwest::Url::parse(token)
            .ok()
            .and_then(|url| {
                url.query_pairs()
                    .find(|(key, _)| key == "token")
                    .map(|(_, value)| value.into_owned())
            })
            .unwrap_or_else(|| token.to_owned());
        let mut params = vec![
            ("api_key", LASTFM_API_KEY.to_owned()),
            ("method", "auth.getSession".to_owned()),
            ("token", token),
        ];
        params.push(("api_sig", lastfm_signature(&params)));
        params.push(("format", "json".into()));
        let response = self
            .http
            .get(LASTFM_URL)
            .query(&params)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("Last.fm 连接失败：{}", e.without_url()))?;
        let value: Value = response
            .json()
            .map_err(|_| "Last.fm 返回的数据格式错误".to_owned())?;
        if let Some(error) = lastfm_error(&value) {
            return Err(error);
        }
        let name = value["session"]["name"]
            .as_str()
            .ok_or("Last.fm 没有返回账号名称")?
            .to_owned();
        let key = value["session"]["key"]
            .as_str()
            .ok_or("Last.fm 没有返回会话密钥")?
            .to_owned();
        Ok((name, key))
    }
    pub fn lastfm_now_playing(&self, key: &str, song: &Song) -> Result<()> {
        let mut params = vec![
            ("artist", song.artist.clone()),
            ("track", song.title.clone()),
            ("duration", (song.seconds.max(0.) as u64).to_string()),
        ];
        if !song.album.is_empty() {
            params.push(("album", song.album.clone()));
        }
        self.lastfm_post("track.updateNowPlaying", key, params)
            .map(|_| ())
    }
    pub fn lastfm_scrobble(&self, key: &str, song: &Song, seconds: u64) -> Result<()> {
        if seconds == 0 {
            return Ok(());
        }
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .saturating_sub(seconds);
        let mut params = vec![
            ("artist", song.artist.clone()),
            ("track", song.title.clone()),
            ("timestamp", timestamp.to_string()),
            ("duration", (song.seconds.max(0.) as u64).to_string()),
        ];
        if !song.album.is_empty() {
            params.push(("album", song.album.clone()));
        }
        self.lastfm_post("track.scrobble", key, params).map(|_| ())
    }
    fn lastfm_post(
        &self,
        method: &str,
        key: &str,
        values: Vec<(&'static str, String)>,
    ) -> Result<Value> {
        let mut params = vec![
            ("api_key", LASTFM_API_KEY.to_owned()),
            ("method", method.to_owned()),
            ("sk", key.to_owned()),
        ];
        params.extend(values);
        params.push(("api_sig", lastfm_signature(&params)));
        params.push(("format", "json".into()));
        let response = self
            .http
            .post(LASTFM_URL)
            .form(&params)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(|e| format!("Last.fm 连接失败：{}", e.without_url()))?;
        let value: Value = response
            .json()
            .map_err(|_| "Last.fm 返回的数据格式错误".to_owned())?;
        if let Some(error) = lastfm_error(&value) {
            return Err(error);
        }
        Ok(value)
    }
    pub fn lyrics(&self, id: u64) -> Result<crate::model::LyricText> {
        let v = self.get(
            "/lyric",
            "/song/lyric",
            &[
                ("id", id.to_string()),
                ("lv", "-1".into()),
                ("tv", "-1".into()),
                ("rv", "-1".into()),
            ],
        )?;
        let field = |k: &str| v[k]["lyric"].as_str().unwrap_or_default().to_owned();
        Ok(crate::model::LyricText {
            original: field("lrc"),
            translation: field("tlyric"),
            romanization: field("romalrc"),
        })
    }
    pub fn audio(&self, id: u64, quality: &str) -> Result<Vec<u8>> {
        let levels: &[&str] = match quality {
            "hires" => &["hires", "lossless", "exhigh", "higher", "standard"],
            "lossless" => &["lossless", "exhigh", "higher", "standard"],
            "exhigh" => &["exhigh", "higher", "standard"],
            "higher" => &["higher", "standard"],
            _ => &["standard"],
        };
        let mut failures = Vec::new();
        for level in levels {
            let params = [("id", id.to_string()), ("level", (*level).into())];
            let bitrate = match *level {
                "hires" => "999000",
                "lossless" => "999000",
                "exhigh" => "320000",
                "higher" => "192000",
                _ => "128000",
            };
            let legacy = [("id", id.to_string()), ("br", bitrate.into())];
            let read_url = |v: Value| {
                v["data"]
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|v| v["url"].as_str())
                    .map(str::to_owned)
            };
            let url = self
                .get("/song/url/v1", "", &params)
                .ok()
                .and_then(read_url)
                .or_else(|| {
                    if self.configured() {
                        None
                    } else {
                        self.get("/song/url/v1", "/song/url/v1", &params)
                            .ok()
                            .and_then(read_url)
                    }
                })
                .or_else(|| {
                    self.get("/song/url", "", &legacy)
                        .ok()
                        .and_then(read_url)
                })
                .or_else(|| {
                    if self.configured() {
                        None
                    } else {
                        self.get("/song/url", "/song/url", &legacy)
                            .ok()
                            .and_then(read_url)
                    }
                });
            let Some(url) = url else {
                failures.push(*level);
                continue;
            };
            let mut media_url = reqwest::Url::parse(&url).map_err(|_| "音源地址无效")?;
            if !matches!(media_url.scheme(), "http" | "https") {
                return Err("音源地址无效".into());
            }
            if media_url.scheme() == "http"
                && !matches!(media_url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
            {
                media_url.set_scheme("https").map_err(|_| "音源地址无效")?;
            }
            let response = match self
                .media
                .get(media_url)
                .header("Referer", "https://music.163.com/")
                .header("Accept", "audio/*,*/*;q=0.8")
                .send()
                .and_then(|r| r.error_for_status())
            {
                Ok(response) => response,
                Err(_) => {
                    failures.push(*level);
                    continue;
                }
            };
            let mut data = Vec::new();
            const MAX: u64 = 256 * 1024 * 1024;
            response
                .take(MAX + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            if data.len() as u64 > MAX {
                return Err("音频超过单曲大小限制".into());
            }
            let decodable = rodio::Decoder::new(std::io::Cursor::new(data.clone())).is_ok();
            if decodable {
                return Ok(data);
            }
            failures.push(*level);
        }
        Err(format!("没有可播放的音源（已尝试 {} 音质）", failures.join("、")))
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
    pub fn password_login(
        &self,
        identifier: &str,
        password: &str,
        phone: bool,
        country_code: &str,
    ) -> Result<(i64, String)> {
        let route = if phone { "/login/cellphone" } else { "/login" };
        let params = if phone {
            vec![
                ("phone", identifier.to_owned()),
                ("countrycode", country_code.to_owned()),
                ("password", password.to_owned()),
            ]
        } else {
            vec![
                ("email", identifier.to_owned()),
                ("password", password.to_owned()),
            ]
        };
        let response = self.get(route, "", &params)?;
        Ok((
            response["code"].as_i64().unwrap_or(0),
            response["cookie"].as_str().unwrap_or_default().to_owned(),
        ))
    }
    pub fn favorite_ids(&self, uid: u64) -> Result<Vec<u64>> {
        let v = self.get("/likelist", "", &[("uid", uid.to_string())])?;
        Ok(v["ids"]
            .as_array()
            .ok_or("喜欢列表不可用")?
            .iter()
            .filter_map(Value::as_u64)
            .collect())
    }
    pub fn favorite(&self, id: u64, like: bool) -> Result<()> {
        self.get(
            "/like",
            "",
            &[("id", id.to_string()), ("like", like.to_string())],
        )?;
        Ok(())
    }
    pub fn create_playlist(&self, name: &str) -> Result<()> {
        self.get("/playlist/create", "", &[("name", name.into())])?;
        Ok(())
    }
    pub fn subscribe_playlist(&self, id: u64, subscribe: bool) -> Result<()> {
        self.get(
            "/playlist/subscribe",
            "/playlist/subscribe",
            &[
                ("id", id.to_string()),
                ("t", if subscribe { "1" } else { "2" }.into()),
            ],
        )?;
        Ok(())
    }
    pub fn delete_playlist(&self, id: u64) -> Result<()> {
        self.get("/playlist/delete", "", &[("id", id.to_string())])?;
        Ok(())
    }
    pub fn update_playlist(&self, id: u64, name: &str, description: &str, tags: &str) -> Result<()> {
        self.get(
            "/playlist/update",
            "",
            &[
                ("id", id.to_string()),
                ("name", name.into()),
                ("desc", description.into()),
                ("tags", tags.into()),
            ],
        )?;
        Ok(())
    }
    pub fn subscribe_album(&self, id: u64, subscribe: bool) -> Result<()> {
        self.get(
            "/album/sub",
            "/album/sub",
            &[
                ("id", id.to_string()),
                ("t", if subscribe { "1" } else { "0" }.into()),
            ],
        )?;
        Ok(())
    }
    pub fn subscribe_artist(&self, id: u64, subscribe: bool) -> Result<()> {
        self.get(
            "/artist/sub",
            "",
            &[
                ("id", id.to_string()),
                ("t", if subscribe { "1" } else { "0" }.into()),
            ],
        )?;
        Ok(())
    }
    pub fn add_track(&self, playlist: u64, song: u64) -> Result<()> {
        self.get(
            "/playlist/tracks",
            "",
            &[
                ("op", "add".into()),
                ("pid", playlist.to_string()),
                ("tracks", song.to_string()),
            ],
        )?;
        Ok(())
    }
    pub fn remove_track(&self, playlist: u64, song: u64) -> Result<()> {
        self.get(
            "/playlist/tracks",
            "",
            &[
                ("op", "del".into()),
                ("pid", playlist.to_string()),
                ("tracks", song.to_string()),
            ],
        )?;
        Ok(())
    }
    pub fn me(&self) -> Result<Person> {
        let v = self.get("/login/status", "", &[("timestamp", stamp())])?;
        Person::parse(&v["data"]["profile"]).ok_or("请先扫码登录".into())
    }
    pub fn person(&self, id: u64) -> Result<Person> {
        let v = self.get("/user/detail", "", &[("uid", id.to_string())])?;
        Person::parse(&v["profile"]).ok_or("用户资料不可用".into())
    }
    pub fn user_playlists(&self, id: u64) -> Result<Vec<Collection>> {
        collections(
            &self.get(
                "/user/playlist",
                "",
                &[("uid", id.to_string()), ("limit", "1000".into())],
            )?["playlist"],
        )
    }
    pub fn albums(&self) -> Result<Vec<Collection>> {
        collections(&self.get("/album/sublist", "", &[("limit", "1000".into())])?["data"])
    }
    pub fn activity(&self, id: u64, last: i64) -> Result<(Vec<Activity>, bool, i64)> {
        let v = self.get(
            "/user/event",
            "",
            &[
                ("uid", id.to_string()),
                ("limit", "30".into()),
                ("lasttime", last.to_string()),
            ],
        )?;
        let rows = v["events"]
            .as_array()
            .ok_or("动态暂不可用")?
            .iter()
            .filter_map(Activity::parse)
            .collect();
        Ok((
            rows,
            v["more"].as_bool().unwrap_or(false),
            v["lasttime"].as_i64().unwrap_or(-1),
        ))
    }
    pub fn follows(&self, id: u64, fans: bool, offset: usize) -> Result<Vec<Person>> {
        let (route, key) = if fans {
            ("/user/followeds", "followeds")
        } else {
            ("/user/follows", "follow")
        };
        let v = self.get(
            route,
            "",
            &[
                ("uid", id.to_string()),
                ("limit", "30".into()),
                ("offset", offset.to_string()),
            ],
        )?;
        Ok(v[key]
            .as_array()
            .ok_or("用户列表暂不可用")?
            .iter()
            .filter_map(Person::parse)
            .collect())
    }
    pub fn rankings(&self, id: u64, all: bool) -> Result<Vec<Song>> {
        let v = self.get(
            "/user/record",
            "",
            &[
                ("uid", id.to_string()),
                ("type", (if all { 0 } else { 1 }).to_string()),
            ],
        )?;
        Ok(v[if all { "allData" } else { "weekData" }]
            .as_array()
            .ok_or("排行不可用或未公开")?
            .iter()
            .filter_map(|r| Song::parse(&r["song"]))
            .collect())
    }
}
fn stamp() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}
fn lastfm_signature(params: &[(&str, String)]) -> String {
    let mut sorted = params.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    let mut source = sorted
        .iter()
        .map(|(key, value)| format!("{key}{value}"))
        .collect::<String>();
    source.push_str(LASTFM_API_SECRET);
    format!("{:x}", Md5::digest(source.as_bytes()))
}
fn lastfm_error(value: &Value) -> Option<String> {
    value["error"]
        .as_i64()
        .map(|code| {
            format!(
                "Last.fm 请求失败（{code}）：{}",
                value["message"].as_str().unwrap_or("未知错误")
            )
        })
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Write, net::TcpListener};
    #[test]
    fn custom_service_receives_cookie_and_bounded_playlist_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for request_number in 0..6 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 8192];
                let n = socket.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                assert!(request
                    .to_ascii_lowercase()
                    .contains("cookie: example=value"));
                let body = if request_number == 0 {
                    assert!(request.starts_with("GET /playlist/detail?") && request.contains("n=50"));
                    r#"{"code":200,"playlist":{"id":7,"name":"歌单","trackCount":2,"subscribed":true,"creator":{"userId":9,"nickname":"创建者"},"tracks":[{"id":42,"name":"曲目","ar":[],"dt":5000}],"trackIds":[{"id":42},{"id":43}]}}"#
                } else if request_number == 1 {
                    assert!(request.starts_with("GET /playlist/subscribe?"));
                    assert!(request.contains("id=7") && request.contains("t=1"));
                    r#"{"code":200}"#
                } else if request_number == 2 {
                    assert!(request.starts_with("GET /album/sub?"));
                    assert!(request.contains("id=2") && request.contains("t=1"));
                    r#"{"code":200}"#
                } else if request_number == 3 {
                    assert!(request.starts_with("GET /playlist/tracks?"));
                    assert!(request.contains("op=del") && request.contains("pid=7") && request.contains("tracks=42"));
                    r#"{"code":200}"#
                } else if request_number == 4 {
                    assert!(request.starts_with("GET /playlist/delete?") && request.contains("id=7"));
                    r#"{"code":200}"#
                } else {
                    assert!(request.starts_with("GET /playlist/update?"));
                    let url = reqwest::Url::parse(&format!("http://localhost{}", request.split_whitespace().nth(1).unwrap())).unwrap();
                    let params = url.query_pairs().collect::<std::collections::HashMap<_, _>>();
                    assert_eq!(params.get("id").map(|v| v.as_ref()), Some("7"));
                    assert_eq!(params.get("name").map(|v| v.as_ref()), Some("新名"));
                    assert_eq!(params.get("desc").map(|v| v.as_ref()), Some("新介绍"));
                    assert_eq!(params.get("tags").map(|v| v.as_ref()), Some("流行;清新"));
                    r#"{"code":200}"#
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&format!("http://{addr}"), "example=value".into()).unwrap();
        let (tracks, ids, collection) = api.playlist(7).unwrap();
        assert_eq!(ids, [42, 43]);
        assert_eq!(tracks[0].seconds, 5.);
        let collection = collection.unwrap();
        assert_eq!(collection.title, "歌单");
        assert_eq!(collection.track_count, 2);
        assert_eq!(collection.subtitle, "创建者");
        assert!(collection.subscribed);
        api.subscribe_playlist(7, true).unwrap();
        api.subscribe_album(2, true).unwrap();
        api.remove_track(7, 42).unwrap();
        api.delete_playlist(7).unwrap();
        api.update_playlist(7, "新名", "新介绍", "流行;清新").unwrap();
        server.join().unwrap();
    }
    #[test]
    fn artist_details_and_follow_use_custom_service() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for request_number in 0..3 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 8192];
                let n = socket.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                let body = if request_number == 0 {
                    assert!(request.starts_with("GET /artists?") && request.contains("id=23"));
                    r#"{"code":200,"artist":{"id":23,"name":"歌手","picUrl":"https://example.test/a.jpg","briefDesc":"简介","followed":false},"hotSongs":[{"id":1,"name":"曲目","ar":[],"dt":1000}]}"#
                } else if request_number == 1 {
                    assert!(request.starts_with("GET /artist/sub?"));
                    assert!(request.contains("id=23") && request.contains("t=1"));
                    r#"{"code":200}"#
                } else {
                    assert!(request.starts_with("GET /artist/sublist?"));
                    assert!(request.contains("limit=1000") && request.contains("offset=0"));
                    r#"{"code":200,"data":[{"id":23,"name":"歌手","picUrl":"https://example.test/a.jpg","followed":true}]}"#
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                )
                .unwrap();
            }
        });
        let api = Api::new(&format!("http://{addr}"), String::new()).unwrap();
        let (songs, artist) = api.artist(23).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(artist.title, "歌手");
        assert_eq!(artist.description, "简介");
        assert!(!artist.subscribed);
        api.subscribe_artist(23, true).unwrap();
        let followed = api.followed_artists().unwrap();
        assert_eq!(followed.len(), 1);
        assert_eq!(followed[0].title, "歌手");
        assert!(followed[0].subscribed);
        server.join().unwrap();
    }
    #[test]
    fn album_response_includes_clickable_artist_metadata() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 8192];
            let n = socket.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.starts_with("GET /album?") && request.contains("id=4"));
            let body = r#"{"code":200,"album":{"id":4,"name":"专辑","picUrl":"https://example.test/cover.jpg","description":"介绍","artists":[{"id":8,"name":"歌手"}],"publishTime":1609459200000,"songs":[{"id":9,"name":"曲目","ar":[],"dt":1000}]}}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let api = Api::new(&format!("http://{addr}"), String::new()).unwrap();
        let (songs, album) = api.album_with_details(4).unwrap();
        assert_eq!(songs.len(), 1);
        let album = album.unwrap();
        assert_eq!(album.title, "专辑");
        assert_eq!(album.artists, [crate::model::ArtistRef { id: 8, name: "歌手".into() }]);
        assert_eq!(album.description, "介绍");
        server.join().unwrap();
    }
    #[test]
    fn playback_retries_sources_until_media_decodes() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for request_number in 0..5 {
                let (mut socket, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let n = socket.read(&mut request).unwrap();
                let request = String::from_utf8_lossy(&request[..n]);
                let body = match request_number {
                    0 => {
                        assert!(request.starts_with("GET /song/url/v1?"));
                        br#"{"code":200,"data":[{"url":null}]}"#.to_vec()
                    }
                    1 => {
                        assert!(request.starts_with("GET /song/url?"));
                        assert!(request.contains("br=320000"));
                        format!(r#"{{"code":200,"data":[{{"url":"http://{addr}/bad"}}]}}"#).into_bytes()
                    }
                    2 => {
                        assert!(request.starts_with("GET /bad "));
                        b"this is an invalid response body and cannot be decoded as audio".to_vec()
                    }
                    3 => {
                        assert!(request.starts_with("GET /song/url/v1?"));
                        assert!(request.contains("level=higher"));
                        format!(r#"{{"code":200,"data":[{{"url":"http://{addr}/audio"}}]}}"#).into_bytes()
                    }
                    _ => {
                        assert!(request.starts_with("GET /audio "));
                        include_bytes!("../assets/settings-silence.mp3").to_vec()
                    }
                };
                write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                socket.write_all(&body).unwrap();
            }
        });
        let api = Api::new(&format!("http://{addr}"), String::new()).unwrap();
        let bytes = api.audio(42, "exhigh").unwrap();
        assert_eq!(bytes.as_slice(), include_bytes!("../assets/settings-silence.mp3"));
        assert!(rodio::Decoder::new(std::io::Cursor::new(bytes)).is_ok());
        server.join().unwrap();
    }
    #[test]
    fn qr_url_is_generated_locally() {
        let api = Api::new("", String::new()).unwrap();
        let v = api
            .get("/login/qr/create", "", &[("key", "fixture".into())])
            .unwrap();
        assert_eq!(
            v["data"]["qrurl"],
            "https://music.163.com/login?codekey=fixture"
        );
    }
    #[test]
    fn empty_song_details_need_no_network_request() {
        let api = Api::new("", String::new()).unwrap();
        assert!(api.details(&[]).unwrap().is_empty());
    }
    #[test]
    fn scrobble_sends_track_source_and_listened_time() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = socket.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.starts_with("GET /scrobble?"));
            assert!(request.contains("id=42"));
            assert!(request.contains("sourceid=7"));
            assert!(request.contains("time=31"));
            let body = r#"{"code":200}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let api = Api::new(&format!("http://{addr}"), "MUSIC_U=fixture".into()).unwrap();
        api.scrobble(42, 7, 31).unwrap();
        server.join().unwrap();
    }
    #[test]
    fn cloud_list_reads_song_metadata_and_pagination() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = socket.read(&mut request).unwrap();
            assert!(
                String::from_utf8_lossy(&request[..n]).starts_with("GET /user/cloud?")
            );
            let body = r#"{"code":200,"data":{"data":[{"simpleSong":{"id":42,"name":"Cloud track","ar":[{"name":"Artist"}],"al":{"id":3,"name":"Album","picUrl":"https://img.example/cover.jpg"},"dt":91000}}],"hasMore":false}}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let api = Api::new(&format!("http://{addr}"), "MUSIC_U=fixture".into()).unwrap();
        let (tracks, more) = api.cloud(0).unwrap();
        assert_eq!(tracks[0].title, "Cloud track");
        assert_eq!(tracks[0].cover, "https://img.example/cover.jpg");
        assert!(!more);
        server.join().unwrap();
    }
    #[test]
    fn email_login_returns_cookie_for_secure_persistence() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let n = socket.read(&mut request).unwrap();
            let request = String::from_utf8_lossy(&request[..n]);
            assert!(request.starts_with("GET /login?"));
            assert!(request.contains("email=user%40example.com"));
            let body = r#"{"code":200}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nSet-Cookie: MUSIC_U=fixture; Path=/; HttpOnly\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            )
            .unwrap();
        });
        let api = Api::new(&format!("http://{addr}"), String::new()).unwrap();
        let (code, cookie) = api
            .password_login("user@example.com", "fixture", false, "86")
            .unwrap();
        assert_eq!(code, 200);
        assert_eq!(cookie, "MUSIC_U=fixture");
        server.join().unwrap();
    }
    #[test]
    fn lastfm_signature_sorts_parameters_before_hashing() {
        assert_eq!(
            lastfm_signature(&[
                ("token", "token".into()),
                ("method", "auth.getSession".into()),
                ("api_key", "key".into()),
            ]),
            "0f06ca04c73bdcd435e71b119c7d3d47"
        );
    }
    #[test]
    fn custom_cloud_upload_sends_multipart_file_and_cookie() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            loop {
                let mut buffer = [0; 8192];
                let n = socket.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..n]);
                if let Some(header_end) = request.windows(4).position(|v| v == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&request[..header_end]);
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap();
                    if request.len() >= header_end + 4 + length {
                        break;
                    }
                }
            }
            let header_end = request.windows(4).position(|v| v == b"\r\n\r\n").unwrap();
            let headers = String::from_utf8_lossy(&request[..header_end]);
            let body = &request[header_end + 4..];
            assert!(headers.starts_with("POST /cloud?timestamp="));
            assert!(headers.to_ascii_lowercase().contains("content-type: multipart/form-data"));
            assert!(headers.to_ascii_lowercase().contains("cookie: music_u=fixture"));
            assert!(body
                .windows(b"name=\"songFile\"".len())
                .any(|v| v == b"name=\"songFile\""));
            assert!(body
                .windows(b"filename=\"".len())
                .any(|v| v == b"filename=\""));
            assert!(body.windows(b".mp3\"".len()).any(|v| v == b".mp3\""));
            assert!(body
                .windows(b"audio-fixture".len())
                .any(|v| v == b"audio-fixture"));
            let response = r#"{"code":200}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response.len(),
                response
            )
            .unwrap();
        });
        let mut file = tempfile::NamedTempFile::with_suffix(".mp3").unwrap();
        file.write_all(b"audio-fixture").unwrap();
        let api = Api::new(&format!("http://{addr}"), "MUSIC_U=fixture".into()).unwrap();
        api.cloud_upload(file.path()).unwrap();
        server.join().unwrap();
    }
}

#[path = "cloud_backup.rs"]
mod cloud_backup;
