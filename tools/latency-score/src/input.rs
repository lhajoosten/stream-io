use std::borrow::Cow;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Value};

pub type Result<T> = std::result::Result<T, String>;
pub const SECOND: u64 = 1_000_000_000;
pub const LEDGER_BYTES: usize = 32 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Matched,
    Dropped,
    Censored,
    Unknown,
}

impl Outcome {
    pub const ALL: [Self; 4] = [Self::Matched, Self::Dropped, Self::Censored, Self::Unknown];

    pub fn from_value(value: &Value) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|outcome| value.as_str() == Some(outcome.name()))
            .ok_or_else(|| "outcome must be one of matched, dropped, censored, unknown".into())
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Dropped => "dropped",
            Self::Censored => "censored",
            Self::Unknown => "unknown",
        }
    }
}

pub fn fields<'a>(
    value: &'a Value,
    expected: &[&str],
    label: &str,
) -> Result<&'a Map<String, Value>> {
    let map = value
        .as_object()
        .ok_or_else(|| format!("{label} must be an object"))?;
    let mut missing: Vec<_> = expected
        .iter()
        .filter(|key| !map.contains_key(**key))
        .collect();
    let mut extra: Vec<_> = map
        .keys()
        .filter(|key| !expected.contains(&key.as_str()))
        .collect();
    if !missing.is_empty() || !extra.is_empty() {
        missing.sort_unstable();
        extra.sort_unstable();
        return Err(format!(
            "{label} has missing fields {missing:?} and extra fields {extra:?}"
        ));
    }
    Ok(map)
}

pub fn uint(value: &Value, label: &str) -> Result<u64> {
    value
        .as_u64()
        .ok_or_else(|| format!("{label} must be a nonnegative 64-bit integer"))
}

pub fn optional_uint(value: &Value, label: &str) -> Result<Option<u64>> {
    if value.is_null() {
        Ok(None)
    } else {
        uint(value, label).map(Some)
    }
}

pub fn array(value: &Value) -> Result<&[Value]> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected frame array".into())
}

pub fn fixed<const N: usize>(value: &Value) -> Result<&[Value; N]> {
    array(value)?
        .try_into()
        .map_err(|_| "invalid row length".into())
}

pub fn uint_row<const N: usize>(value: &Value) -> Result<[u64; N]> {
    let mut result = [0; N];
    for (out, field) in result.iter_mut().zip(fixed::<N>(value)?) {
        *out = uint(field, "row value")?;
    }
    Ok(result)
}

fn skip_string(raw: &[u8], mut position: usize) -> usize {
    position += 1;
    while let Some(&byte) = raw.get(position) {
        position += 1;
        if byte == b'"' {
            break;
        }
        if byte == b'\\' {
            position += 1;
        }
    }
    position
}

fn integer_token(raw: &[u8], start: usize, normalized: &mut Cow<'_, [u8]>) -> Result<usize> {
    let negative = raw[start] == b'-';
    let digits = start + usize::from(negative);
    let mut position = digits;
    while raw.get(position).is_some_and(u8::is_ascii_digit) {
        position += 1;
    }
    if position - digits > 20 {
        return Err("integer literals may contain at most 20 digits".into());
    }
    if matches!(raw.get(position), Some(b'.' | b'e' | b'E')) {
        return Err("numbers must use JSON integer syntax".into());
    }
    if negative && raw.get(digits..position) == Some(b"0") {
        normalized.to_mut()[start] = b' ';
    }
    Ok(position)
}

/// Check number syntax before serde_json can convert it, and normalize JSON's
/// negative zero because it was an exact integer zero in the original parser.
fn integer_tokens(raw: &[u8]) -> Result<Cow<'_, [u8]>> {
    let mut normalized = Cow::Borrowed(raw);
    let mut position = 0;
    while let Some(&byte) = raw.get(position) {
        position = match byte {
            b'"' => skip_string(raw, position),
            b'-' | b'0'..=b'9' => integer_token(raw, position, &mut normalized)?,
            _ => position + 1,
        };
    }
    Ok(normalized)
}

/// Every nested object uses this visitor so decoding never overwrites a key.
/// serde_json represents wide integers as virtual objects. Keep them as objects
/// so they cannot masquerade as u64s, and defer type checks until validation.
struct UniqueValue(Value);

impl<'de> Deserialize<'de> for UniqueValue {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(UniqueVisitor).map(Self)
    }
}

struct UniqueVisitor;

impl<'de> Visitor<'de> for UniqueVisitor {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("JSON with unique fields and exact integers")
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> std::result::Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> std::result::Result<Value, E> {
        Ok(Value::from(value))
    }

    fn visit_unit<E: de::Error>(self) -> std::result::Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> std::result::Result<Value, A::Error> {
        let mut values = Vec::new();
        while let Some(UniqueValue(value)) = seq.next_element()? {
            values.push(value);
        }
        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> std::result::Result<Value, A::Error> {
        let mut map = Map::new();
        while let Some((key, UniqueValue(value))) = access.next_entry::<String, UniqueValue>()? {
            if map.contains_key(&key) {
                return Err(de::Error::custom(format!("duplicate JSON key {key:?}")));
            }
            map.insert(key, value);
        }
        Ok(Value::Object(map))
    }
}

pub fn parse(raw: &[u8]) -> Result<Value> {
    std::str::from_utf8(raw).map_err(|error| error.to_string())?;
    serde_json::from_slice::<UniqueValue>(&integer_tokens(raw)?)
        .map(|UniqueValue(value)| value)
        .map_err(|error| error.to_string())
}

pub fn read_bounded(path: &Path, limit: usize, regular: bool) -> io::Result<Vec<u8>> {
    if regular && !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "expected regular file",
        ));
    }
    let mut raw = Vec::new();
    File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut raw)?;
    Ok(raw)
}

pub fn check_size(raw: &[u8], bytes: usize, commas: usize, containers: usize) -> Result<()> {
    let mut separators = 0;
    let mut opens = 0;
    for byte in raw {
        match byte {
            b',' => separators += 1,
            b'[' | b'{' => opens += 1,
            _ => (),
        }
    }
    if raw.len() > bytes || separators > commas || opens > containers {
        return Err("oversized input".into());
    }
    Ok(())
}

#[cfg(test)]
mod validation_tests {
    use super::integer_tokens;

    #[test]
    fn ignores_strings_and_checks_digit_limit_before_number_syntax() {
        let raw = br#"["\"123456789012345678901.0", -0]"#;
        assert_eq!(
            &*integer_tokens(raw).unwrap(),
            br#"["\"123456789012345678901.0",  0]"#
        );
        assert_eq!(
            integer_tokens(b"123456789012345678901.0").unwrap_err(),
            "integer literals may contain at most 20 digits"
        );
    }
}
