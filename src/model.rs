use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct Song {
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
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Collection {
    #[serde(default)]
    pub update_time: u64,
    pub id: u64,
    pub title: String,
    pub cover: String,
}
impl Collection {
    pub fn parse(v: &Value) -> Option<Self> {
        Some(Self {
            update_time: v["updateTime"].as_u64().unwrap_or(0),
            id: v["id"].as_u64()?,
            title: v["name"].as_str()?.into(),
            cover: v
                .get("coverImgUrl")
                .or_else(|| v.get("picUrl"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into(),
        })
    }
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
pub fn time(seconds: f32) -> String {
    let t = seconds as u32;
    format!("{}:{:02}", t / 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
