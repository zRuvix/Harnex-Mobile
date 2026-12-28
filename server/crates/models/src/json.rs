//! Reads the arguments of a call. Smaller models do not always write clean JSON.

use serde_json::{Map, Value};

/// The arguments, and the raw text when nothing could be made of it.
pub fn arguments(text: &str) -> (Value, Option<String>) {
    let text = text.trim();
    if text.is_empty() {
        return (Value::Object(Map::new()), None);
    }
    if let Some(value) = object(text) {
        return (value, None);
    }
    // Wrapped in a code block, or with words around it.
    if let (Some(start), Some(end)) = (text.find('{'), text.rfind('}'))
        && start < end
        && let Some(value) = object(&text[start..=end])
    {
        return (value, None);
    }
    // Real line breaks inside strings.
    if let Some(value) = object(&escape_breaks(text)) {
        return (value, None);
    }
    (Value::Object(Map::new()), Some(text.chars().take(2000).collect()))
}

fn object(text: &str) -> Option<Value> {
    match serde_json::from_str::<Value>(text).ok()? {
        value @ Value::Object(_) => Some(value),
        // Written twice: JSON in a string.
        Value::String(inner) => serde_json::from_str::<Value>(&inner).ok().filter(Value::is_object),
        _ => None,
    }
}

fn escape_breaks(text: &str) -> String {
    let (mut out, mut inside, mut escaped) = (String::with_capacity(text.len() + 16), false, false);
    for c in text.chars() {
        match c {
            '"' if !escaped => inside = !inside,
            '\n' if inside => { out.push_str("\\n"); continue }
            '\t' if inside => { out.push_str("\\t"); continue }
            '\r' if inside => continue,
            _ => {}
        }
        escaped = c == '\\' && !escaped;
        out.push(c);
    }
    out
}
