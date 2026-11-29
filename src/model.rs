use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Song {
    pub mv: u64,
    pub artists: Vec<Collection>,
    pub record: Option<Collection>,
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover: String,
    pub seconds: f32,
}
impl Song {
    pub fn parse(v: &Value) -> Option<Self> {
        let album = v.get("al").or_else(|| v.get("album"));
        let artists = v.get("ar").or_else(|| v.get("artists"));
        Some(Self {
            id: v["id"].as_u64()?,
            title: v["name"].as_str()?.into(),
            mv: v
                .get("mv")
                .or_else(|| v.get("mvid"))
                .and_then(Value::as_u64)
                .unwrap_or(0),
            artists: artists
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Collection::parse)
                .collect(),
            record: album.and_then(Collection::parse),
            artist: artists
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|a| a["name"].as_str())
                .collect::<Vec<_>>()
                .join(" / "),
            album: album
                .and_then(|a| a["name"].as_str())
                .unwrap_or_default()
                .into(),
            cover: album
                .and_then(|a| a["picUrl"].as_str())
                .unwrap_or_default()
                .into(),
            seconds: v
                .get("dt")
                .or_else(|| v.get("duration"))
                .and_then(Value::as_u64)
                .unwrap_or(0) as f32
                / 1000.,
        })
    }
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
pub struct Collection {
    #[serde(default)]
    pub owner: u64,
    #[serde(default)]
    pub liked: bool,
    #[serde(default)]
    pub update_time: u64,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub play_count: u64,
    #[serde(default)]
    pub track_count: u64,
    #[serde(default)]
    pub publish_time: u64,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub privacy: u64,
    #[serde(default)]
    pub subscribed: bool,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub artists: Vec<ArtistRef>,
    pub id: u64,
    pub title: String,
    pub cover: String,
}
impl Collection {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            owner: v["creator"]["userId"].as_u64().unwrap_or(0),
            liked: v["specialType"] == 5,
            update_time: v["updateTime"].as_u64().unwrap_or(0),
            subtitle: v["creator"]["nickname"]
                .as_str()
                .or_else(|| v["artist"]["name"].as_str())
                .or_else(|| v["artists"].as_array().and_then(|a| a.first()).and_then(|a| a["name"].as_str()))
                .unwrap_or_default()
                .to_owned(),
            play_count: v["playCount"].as_u64().or_else(|| v["play_count"].as_u64()).unwrap_or(0),
            track_count: v["trackCount"].as_u64().or_else(|| v["size"].as_u64()).unwrap_or(0),
            publish_time: v["publishTime"].as_u64().unwrap_or(0),
            description: v["description"]
                .as_str()
                .or_else(|| v["briefDesc"].as_str())
                .or_else(|| v["brief"].as_str())
                .unwrap_or_default()
                .to_owned(),
            privacy: v["privacy"].as_u64().unwrap_or(0),
            subscribed: v["subscribed"]
                .as_bool()
                .or_else(|| v["followed"].as_bool())
                .unwrap_or(false),
            tags: v["tags"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
            artists: v["artists"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(v.get("artist").into_iter())
                .filter_map(|artist| {
                    Some(ArtistRef {
                        id: artist["id"].as_u64()?,
                        name: artist["name"].as_str()?.to_owned(),
                    })
                })
                .collect(),
            id: v["id"].as_u64()?,
            title: v["name"].as_str()?.into(),
            cover: v
                .get("coverImgUrl")
                .or_else(|| v.get("picUrl"))
                .or_else(|| v.get("imgurl"))
                .or_else(|| v.get("cover"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
        })
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ArtistRef {
    pub id: u64,
    pub name: String,
}
pub fn lrc(input: &str) -> Vec<(f32, String)> {
    let mut rows = Vec::new();
    for line in input.lines() {
        let mut rest = line.trim();
        let mut timestamps = Vec::new();
        while let Some(after) = rest.strip_prefix('[') {
            let Some((tag, tail)) = after.split_once(']') else {
                break;
            };
            rest = tail;
            if let Some((minutes, seconds)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (minutes.parse::<u32>(), seconds.parse::<f32>()) {
                    if (0.0..60.0).contains(&s) {
                        timestamps.push(m as f32 * 60. + s);
                    }
                }
            }
        }
        if !rest.is_empty() {
            rows.extend(timestamps.into_iter().map(|t| (t, rest.to_owned())));
        }
    }
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LyricText {
    pub original: String,
    pub translation: String,
    pub romanization: String,
}
impl LyricText {
    pub fn lines(&self, mode: u8) -> Vec<(f32, String)> {
        let extra = match mode {
            1 => &self.translation,
            2 => &self.romanization,
            _ => return lrc(&self.original),
        };
        let lookup: std::collections::BTreeMap<i64, String> = lrc(extra)
            .into_iter()
            .map(|(t, text)| ((t * 1000.).round() as i64, text))
            .collect();
        lrc(&self.original)
            .into_iter()
            .map(|(t, mut line)| {
                if let Some(second) = lookup.get(&((t * 1000.).round() as i64)) {
                    if second != &line {
                        line.push('\n');
                        line.push_str(second);
                    }
                }
                (t, line)
            })
            .collect()
    }
}
pub fn time(seconds: f32) -> String {
    let t = seconds as u32;
    format!("{}:{:02}", t / 60, t % 60)
}
pub fn date(milliseconds: u64) -> Option<String> {
    if milliseconds == 0 {
        return None;
    }
    let z = (milliseconds / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524
        - day_of_era / 146_096)
        / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = month_part + if month_part < 10 { 3 } else { -9 };
    let year = year + if month <= 2 { 1 } else { 0 };
    Some(format!("{year:04}-{month:02}-{day:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats_playlist_dates_from_service_timestamps() {
        assert_eq!(date(1_609_459_200_000).as_deref(), Some("2021-01-01"));
        assert_eq!(date(0), None);
    }
    #[test]
    fn translated_lines_align_by_timestamp() {
        let text = LyricText {
            original: "[00:01]first\n[00:02.5]second".into(),
            translation: "[00:02.50]二".into(),
            romanization: String::new(),
        };
        assert_eq!(
            text.lines(1),
            vec![(1., "first".into()), (2.5, "second\n二".into())]
        );
        assert_eq!(text.lines(0), text.lines(2));
    }
    #[test]
    fn multiple_lyric_tags() {
        assert_eq!(
            lrc("[ar:test]\n[01:02.50][00:03]词\n[bad]skip"),
            vec![(3., "词".into()), (62.5, "词".into())]
        );
    }
    #[test]
    fn old_and_new_song_metadata() {
        for (album, artists, duration) in [("album", "artists", "duration"), ("al", "ar", "dt")] {
            let v = serde_json::json!({"id":1,"name":"a", (album):{"name":"b"}, (artists):[{"name":"c"}],(duration):2000});
            let s = Song::parse(&v).unwrap();
            assert_eq!((s.album, s.artist, s.seconds), ("b".into(), "c".into(), 2.));
        }
    }
    #[test]
    fn collection_metadata_keeps_cover_caption_and_play_count() {
        let playlist = Collection::parse(&serde_json::json!({
            "id": 1,
            "name": "歌单",
            "coverImgUrl": "https://example.test/cover.jpg",
            "creator": {"userId": 9, "nickname": "创建者"},
            "playCount": 12500,
            "trackCount": 42,
            "description": "歌单介绍",
            "tags": ["流行", "清新"],
            "privacy": 10,
            "subscribed": true
        })).unwrap();
        assert_eq!(playlist.subtitle, "创建者");
        assert_eq!(playlist.play_count, 12500);
        assert_eq!(playlist.track_count, 42);
        assert_eq!(playlist.description, "歌单介绍");
        assert_eq!(playlist.tags, ["流行", "清新"]);
        assert_eq!(playlist.privacy, 10);
        assert!(playlist.subscribed);
        assert_eq!(playlist.cover, "https://example.test/cover.jpg");
        let album = Collection::parse(&serde_json::json!({
            "id": 4,
            "name": "专辑",
            "artists": [{"id": 8, "name": "歌手"}]
        })).unwrap();
        assert_eq!(album.artists, [ArtistRef { id: 8, name: "歌手".into() }]);
        let cached: Collection = serde_json::from_value(serde_json::json!({
            "id": 2, "title": "旧缓存", "cover": ""
        })).unwrap();
        assert_eq!(cached.play_count, 0);
        let artist = Collection::parse(&serde_json::json!({
            "id": 3,
            "name": "歌手",
            "picUrl": "https://example.test/artist.jpg",
            "briefDesc": "歌手简介",
            "followed": true
        })).unwrap();
        assert_eq!(artist.description, "歌手简介");
        assert!(artist.subscribed);
        assert_eq!(artist.cover, "https://example.test/artist.jpg");
    }
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub alias: String,
    pub id: u64,
    pub name: String,
    pub avatar: String,
    pub bio: String,
}
impl Person {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            alias: String::new(),
            id: v["userId"].as_u64()?,
            name: v["nickname"].as_str()?.to_owned(),
            avatar: v["avatarUrl"].as_str().unwrap_or_default().into(),
            bio: v["signature"].as_str().unwrap_or_default().into(),
        })
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Activity {
    pub id: u64,
    pub time: i64,
    pub text: String,
    pub images: Vec<String>,
    pub missing: bool,
}
impl Activity {
    pub fn parse(v: &Value) -> Option<Self> {
        let body: Value = serde_json::from_str(v["json"].as_str()?).ok()?;
        Some(Self {
            id: v["id"].as_u64()?,
            time: v["eventTime"].as_i64()?,
            text: [
                body["msg"].as_str(),
                body["song"]["name"].as_str(),
                body["resource"]["title"].as_str(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join("\n"),
            images: v["pics"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    p["originUrl"]
                        .as_str()
                        .or(p["squareUrl"].as_str())
                        .map(str::to_owned)
                })
                .collect(),
            missing: false,
        })
    }
}
