//! Reading the JSON another program prints, as Go's `json.Unmarshal` reads it into a struct.
//!
//! The reader is for machine output only. Unlike Go it matches keys by their exact names, and it
//! words syntax and type errors as `serde_json` does, except for truncated input.

use serde::Deserialize;
use serde::de::{DeserializeOwned, Deserializer};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::store::record::go_json_text;

/// Reads `data`, a JSON object, into `T`. `null` gives the default, a later key wins, and bytes
/// that are not UTF-8 read as U+FFFD.
pub(crate) fn decode<T: DeserializeOwned + Default>(data: &[u8]) -> Result<T> {
    let value: Value =
        serde_json::from_str(&go_json_text(data)).map_err(|e| match e.classify() {
            serde_json::error::Category::Eof => Error::other("unexpected end of JSON input"),
            _ => Error::other(e.to_string()),
        })?;
    let kind = match value {
        Value::Null => return Ok(T::default()),
        Value::Object(_) => {
            return serde_json::from_value(value).map_err(|e| Error::other(e.to_string()));
        }
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
    };
    Err(Error::other(format!(
        "json: cannot unmarshal {kind} into Go value of type struct"
    )))
}

/// Reads a field that may be `null`, which gives the default, as Go leaves a new field.
pub(crate) fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}
