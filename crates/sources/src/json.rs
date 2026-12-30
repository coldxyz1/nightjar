//! Reading JSON from services that may leave out or change any field.

use serde_json::Value;

pub trait Json {
    /// The text at a JSON pointer, or "".
    fn text(&self, pointer: &str) -> &str;
    /// The number at a JSON pointer, also when it was sent as text.
    fn number(&self, pointer: &str) -> Option<f64>;
    fn flag(&self, pointer: &str) -> Option<bool>;
    fn list(&self, pointer: &str) -> &[Value];
}

impl Json for Value {
    fn text(&self, pointer: &str) -> &str {
        self.pointer(pointer)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
    }

    fn number(&self, pointer: &str) -> Option<f64> {
        let value = self.pointer(pointer)?;
        value
            .as_f64()
            .or_else(|| value.as_str()?.trim().parse().ok())
            .filter(|n: &f64| n.is_finite())
    }

    fn flag(&self, pointer: &str) -> Option<bool> {
        let value = self.pointer(pointer)?;
        value.as_bool().or_else(|| value.as_i64().map(|n| n != 0))
    }

    fn list(&self, pointer: &str) -> &[Value] {
        self.pointer(pointer)
            .and_then(Value::as_array)
            .map_or(&[], Vec::as_slice)
    }
}
