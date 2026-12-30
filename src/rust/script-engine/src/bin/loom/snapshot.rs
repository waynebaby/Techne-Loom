//! Compatibility with the SO memory snapshot serialized by System.Text.Json.
//! The digest is taken before adding contract, manifest or node-map evidence.
use super::{V, ask};
use std::fmt::Write as _;

pub(super) fn bounded(text: String, max: usize) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if max == 0 || text.encode_utf16().count() <= max {
        return text.to_owned();
    }
    let units: Vec<_> = text.encode_utf16().take(max).collect();
    String::from_utf16_lossy(&units) + "\n...[bounded context truncated]"
}

fn quote(out: &mut String, text: &str) {
    out.push('"');
    for unit in text.encode_utf16() {
        match unit {
            8 => out.push_str("\\b"),
            9 => out.push_str("\\t"),
            10 => out.push_str("\\n"),
            12 => out.push_str("\\f"),
            13 => out.push_str("\\r"),
            92 => out.push_str("\\\\"),
            32..=126 if !matches!(unit, 34 | 38 | 39 | 43 | 60 | 62 | 96) => {
                out.push(unit as u8 as char)
            }
            _ => write!(out, "\\u{unit:04X}").unwrap(),
        }
    }
    out.push('"');
}

fn value(out: &mut String, v: &V, fields: &[&str]) {
    match v {
        V::String(s) => quote(out, s),
        V::Array(rows) => {
            out.push('[');
            for (i, row) in rows.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                value(out, row, fields);
            }
            out.push(']');
        }
        V::Object(map) => {
            let keys;
            let order = if fields.is_empty() {
                keys = map.keys().map(String::as_str).collect::<Vec<_>>();
                keys.as_slice()
            } else {
                fields
            };
            out.push('{');
            for (i, k) in order.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                quote(out, k);
                out.push(':');
                value(out, &map[*k], &[]);
            }
            out.push('}');
        }
        _ => out.push_str(&v.to_string()),
    }
}

pub(super) fn hash(selected: &serde_json::Map<String, V>, keys: &V) -> String {
    let mut out = String::from("{");
    let mut emitted = std::collections::HashSet::new();
    let input = keys.as_array().into_iter().flatten().filter_map(V::as_str);
    for key in input
        .chain([
            "checkedInAssetRoot",
            "checkedInAssets",
            "context_kind",
            "bounded",
            "source_manifest",
        ])
        .chain(selected.keys().map(String::as_str))
    {
        if !selected.contains_key(key) || !emitted.insert(key) {
            continue;
        }
        if emitted.len() > 1 {
            out.push(',');
        }
        quote(&mut out, key);
        out.push(':');
        let order: &[&str] = match key {
            "checkedInAssets" => &["path", "resolvedPath", "content"],
            "source_manifest" => &["path", "resolvedPath"],
            _ => &[],
        };
        value(&mut out, &selected[key], order);
    }
    out.push('}');
    ask::sha256(out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_utf16_units_and_omits_utf8_bom() {
        assert_eq!(
            bounded("\u{feff}甲🍃abc".into(), 3),
            "甲🍃\n...[bounded context truncated]"
        );
        assert_eq!(bounded("🍃".into(), 1), "�\n...[bounded context truncated]");
    }
    #[test]
    fn default_json_escaping_includes_html_unicode_and_control_characters() {
        let mut json = String::new();
        quote(&mut json, "字🍃<&+\"\\\n");
        assert_eq!(json, r#""\u5B57\uD83C\uDF43\u003C\u0026\u002B\u0022\\\n""#);
    }
}
