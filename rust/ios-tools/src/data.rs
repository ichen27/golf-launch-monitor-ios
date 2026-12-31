//! Shared file handling rejects duplicate keys before validating identity.
use super::*;
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use std::{fmt, io::Write};

struct Unique(Value);
impl<'de> Deserialize<'de> for Unique {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        struct Strict;
        impl<'de> Visitor<'de> for Strict {
            type Value = Unique;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("JSON with unique fields")
            }
            fn visit_bool<E: Error>(self, v: bool) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_unit<E: Error>(self) -> std::result::Result<Unique, E> {
                Ok(Unique(Value::Null))
            }
            fn visit_str<E: Error>(self, v: &str) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_u64<E: Error>(self, v: u64) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_i64<E: Error>(self, v: i64) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_f64<E: Error>(self, v: f64) -> std::result::Result<Unique, E> {
                Ok(Unique(v.into()))
            }
            fn visit_map<M: MapAccess<'de>>(
                self,
                mut m: M,
            ) -> std::result::Result<Unique, M::Error> {
                let mut map = serde_json::Map::new();
                while let Some((k, Unique(v))) = m.next_entry::<String, Unique>()? {
                    if map.insert(k, v).is_some() {
                        return Err(Error::custom("duplicate JSON field"));
                    }
                }
                Ok(Unique(Value::Object(map)))
            }
            fn visit_seq<S: SeqAccess<'de>>(
                self,
                mut s: S,
            ) -> std::result::Result<Unique, S::Error> {
                let mut array = Vec::new();
                while let Some(Unique(v)) = s.next_element()? {
                    array.push(v);
                }
                Ok(Unique(Value::Array(array)))
            }
        }
        d.deserialize_any(Strict)
    }
}

pub fn load(path: &Path) -> Result<Value> {
    decode(&fs::read(path)?)
}
pub fn decode(bytes: &[u8]) -> Result<Value> {
    Ok(serde_json::from_slice::<Unique>(bytes)?.0)
}

pub fn write_new(path: &Path, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    let mut options = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(&bytes)?;
    Ok(())
}

pub fn keys(v: &Value, fields: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == fields.len() && fields.iter().all(|k| m.contains_key(*k)))
}

pub fn uuid(text: &str, strict: bool) -> Result<String> {
    if text.is_empty() {
        return Ok(String::new());
    }
    let bytes = text
        .strip_prefix("urn:uuid:")
        .unwrap_or(text)
        .trim_matches(['{', '}'])
        .replace('-', "")
        .to_ascii_uppercase();
    if bytes.len() != 32 || !bytes.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid shot UUID".into());
    }
    let id = format!(
        "{}-{}-{}-{}-{}",
        &bytes[..8],
        &bytes[8..12],
        &bytes[12..16],
        &bytes[16..20],
        &bytes[20..]
    );
    if strict && !id.eq_ignore_ascii_case(text) {
        return Err("invalid shot UUID".into());
    }
    Ok(id)
}
