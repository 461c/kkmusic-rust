// Compatible with YesPlayMusic's settingsBackup.js (MIT), including v1 imports.
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};
use serde_json::{value::RawValue, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const OWNER: &str = "YesPlayMusic.Settings";
pub const PREFIX: &str = "YPM设置备份-";
pub const LIMIT: usize = 2 * 1024 * 1024;
const TAG_LIMIT: usize = 131072;
type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Identity {
    pub id: String,
    pub alias: String,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub settings: Value,
    pub people: Option<Vec<Identity>>,
}
#[derive(Deserialize)]
struct Envelope<'a> {
    format: String,
    version: u32,
    checksum: String,
    #[serde(borrow)]
    settings: &'a RawValue,
    #[serde(borrow)]
    people: Option<&'a RawValue>,
}

pub fn title() -> String {
    let chars: Vec<_> =
        "春夏秋冬山川星月清风云海松竹兰荷晴雨晨暮溪石花叶雪霜青白飞流湖林远近明静光影"
            .chars()
            .collect();
    let mut rng = rand::thread_rng();
    format!(
        "{PREFIX}{}",
        (0..6)
            .map(|_| *chars.choose(&mut rng).unwrap())
            .collect::<String>()
    )
}
pub fn named(value: &str) -> bool {
    value
        .strip_suffix(".mp3")
        .unwrap_or(value)
        .strip_prefix(PREFIX)
        .is_some_and(|s| {
            s.chars().count() == 6 && s.chars().all(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
        })
}
fn checksum(data: &str) -> String {
    format!("{:x}", Sha256::digest(data.as_bytes()))
}
fn signed(settings: &str, people: &str) -> String {
    format!("{{\"settings\":{settings},\"people\":{people}}}")
}
fn frame(out: &mut Vec<u8>, id: &[u8; 4], data: &[u8]) {
    out.extend(id);
    out.extend((data.len() as u32).to_be_bytes());
    out.extend([0, 0]);
    out.extend(data);
}
pub fn encode(s: &Snapshot, title: &str) -> Result<Vec<u8>> {
    let settings = s.settings.to_string();
    if !s.settings.is_object() || settings.len() > 65536 {
        return Err("设置格式错误或超过 64 KiB".into());
    }
    let people =
        serde_json::to_string(s.people.as_deref().unwrap_or(&[])).map_err(|e| e.to_string())?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    // Keep signed JSON fragments byte-for-byte in the envelope (field order matters).
    let envelope=format!("{{\"format\":\"{OWNER}\",\"version\":2,\"savedAt\":{now},\"checksum\":\"{}\",\"settings\":{settings},\"people\":{people}}}",checksum(&signed(&settings,&people)));
    let mut tag = vec![];
    let mut name = vec![1, 255, 254];
    for c in title.encode_utf16() {
        name.extend(c.to_le_bytes());
    }
    frame(&mut tag, b"TIT2", &name);
    frame(&mut tag, b"TPE1", b"\0YesPlayMusic");
    frame(&mut tag, b"TALB", b"\0YesPlayMusic Settings Backup");
    frame(&mut tag, b"PRIV", format!("{OWNER}\0{envelope}").as_bytes());
    if tag.len() > TAG_LIMIT {
        return Err("设置备份过大".into());
    }
    let mut out = b"ID3\x03\0\0".to_vec();
    for n in [21, 14, 7, 0] {
        out.push(((tag.len() >> n) & 127) as u8);
    }
    out.extend(tag);
    out.extend(include_bytes!("../assets/settings-silence.mp3"));
    Ok(out)
}
pub fn decode(data: &[u8]) -> Result<Snapshot> {
    let invalid = || "设置备份不完整或格式错误".to_owned();
    if data.len() < 10
        || data.len() > LIMIT
        || &data[..4] != b"ID3\x03"
        || data[6..10].iter().any(|b| b & 128 != 0)
    {
        return Err(invalid());
    }
    let len = data[6..10]
        .iter()
        .fold(0usize, |n, b| (n << 7) + *b as usize);
    if len > TAG_LIMIT {
        return Err(invalid());
    }
    let mut tag = data.get(10..10 + len).ok_or_else(invalid)?;
    while tag.len() >= 10 {
        let size = u32::from_be_bytes(tag[4..8].try_into().unwrap()) as usize;
        let value = tag.get(10..10 + size).ok_or_else(invalid)?;
        let private = &tag[..4] == b"PRIV";
        tag = &tag[10 + size..];
        if !private {
            continue;
        }
        let Some(json) = value.strip_prefix(b"YesPlayMusic.Settings\0") else {
            continue;
        };
        let env: Envelope = serde_json::from_slice(json).map_err(|_| invalid())?;
        if env.format != OWNER {
            return Err(invalid());
        }
        let settings: Value = serde_json::from_str(env.settings.get()).map_err(|_| invalid())?;
        if !settings.is_object() {
            return Err(invalid());
        }
        let (digest, people) = match env.version {
            1 => (checksum(env.settings.get()), None),
            2 => {
                let p = env.people.ok_or_else(invalid)?.get();
                let rows: Vec<Identity> = serde_json::from_str(p).map_err(|_| invalid())?;
                let mut seen = HashSet::new();
                let rows = rows
                    .into_iter()
                    .filter(|r| {
                        r.id.len() <= 18
                            && r.id.parse::<u64>().is_ok_and(|n| n > 0)
                            && seen.insert(r.id.clone())
                    })
                    .take(500)
                    .map(|mut r| {
                        r.alias = r.alias.chars().take(100).collect();
                        r.name = r.name.chars().take(100).collect();
                        r
                    })
                    .collect();
                (checksum(&signed(env.settings.get(), p)), Some(rows))
            }
            _ => return Err("设置备份版本不支持".into()),
        };
        if digest != env.checksum {
            return Err("设置备份校验失败".into());
        }
        return Ok(Snapshot { settings, people });
    }
    Err(invalid())
}
pub fn snapshot(settings: Value, people: Vec<Identity>) -> Snapshot {
    Snapshot {
        settings,
        people: Some(people),
    }
}
pub fn value_id(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if s.parse::<u64>().is_ok_and(|n| n > 0) => Some(s.clone()),
        Value::Number(n) => n.as_u64().filter(|n| *n > 0).map(|n| n.to_string()),
        _ => None,
    }
}
pub fn cloud_id(v: &Value) -> Option<String> {
    [&v["songId"], &v["simpleSong"]["id"], &v["id"]]
        .into_iter()
        .find_map(value_id)
}
pub fn recognized(v: &Value) -> bool {
    let name = v["fileName"].as_str().unwrap_or_default();
    let title = v["songName"]
        .as_str()
        .or(v["simpleSong"]["name"].as_str())
        .unwrap_or_default();
    (v["album"] == "YesPlayMusic Settings Backup" || v["artist"] == "YesPlayMusic")
        && (name == "YesPlayMusic-Settings.mp3"
            || title == "YesPlayMusic Settings"
            || named(name)
            || named(title))
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_original_windows_client_tag() {
        let s = decode(include_bytes!("../tests/fixtures/yesplaymusic-v2.id3")).unwrap();
        assert_eq!(
            s.settings,
            json!({"appearance":"dark","showLyricsTranslation":true})
        );
        assert_eq!(s.people.unwrap()[0].alias, "朋友");
    }

    #[test]
    fn verified_roundtrip_and_tamper() {
        let s = snapshot(
            json!({"appearance":"dark"}),
            vec![Identity {
                id: "42".into(),
                alias: "山".into(),
                name: "川".into(),
            }],
        );
        let mut b = encode(&s, "测试").unwrap();
        assert_eq!(decode(&b).unwrap(), s);
        let n = b.windows(4).position(|p| p == b"dark").unwrap();
        b[n] = b'x';
        assert!(decode(&b).is_err());
    }
    #[test]
    fn bounds_and_identity() {
        assert!(decode(b"ID3").is_err());
        assert!(decode(&vec![0; LIMIT + 1]).is_err());
        assert!(named(&title()));
        assert!(!recognized(
            &json!({"fileName":"YPM设置备份-春夏秋冬山川.mp3"})
        ));
    }
}
