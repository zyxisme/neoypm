//! Request parameters wrapper mirroring the JS `query` object.

use serde_json::Value;

#[derive(Debug, Clone, Default)]
pub struct Params {
    map: serde_json::Map<String, Value>,
}

impl Params {
    pub fn new(map: serde_json::Map<String, Value>) -> Self {
        Self { map }
    }

    pub fn from_pairs<I: IntoIterator<Item = (String, String)>>(iter: I) -> Self {
        let mut map = serde_json::Map::new();
        for (k, v) in iter {
            map.insert(k, Value::String(v));
        }
        Self { map }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.map.get(key)
    }

    /// String form of a parameter, normalizing numbers/bools.
    pub fn opt(&self, key: &str) -> Option<String> {
        match self.map.get(key) {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Bool(b)) => Some(b.to_string()),
            Some(Value::Number(n)) => Some(n.to_string()),
            Some(other) => Some(other.to_string()),
        }
    }

    /// Required parameter; empty string is treated as missing.
    pub fn req(&self, key: &str) -> Result<String, String> {
        match self.opt(key) {
            Some(v) if !v.is_empty() => Ok(v),
            _ => Err(format!("缺少参数: {key}")),
        }
    }

    /// `query.x || default` semantics for strings.
    pub fn str_or(&self, key: &str, default: &str) -> String {
        match self.opt(key) {
            Some(v) if !v.is_empty() => v,
            _ => default.to_string(),
        }
    }

    /// `query.x || default` semantics for integers.
    pub fn int_or(&self, key: &str, default: i64) -> i64 {
        match self.opt(key) {
            Some(v) if !v.is_empty() => v.parse::<i64>().unwrap_or(default),
            _ => default,
        }
    }

    /// `query.x == 'true' || query.x == 1` style boolean flag.
    pub fn flag(&self, key: &str) -> bool {
        matches!(self.opt(key).as_deref(), Some("true") | Some("1"))
    }

    pub fn raw(&self) -> &serde_json::Map<String, Value> {
        &self.map
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }
}
