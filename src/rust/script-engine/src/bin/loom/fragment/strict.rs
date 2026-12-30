//! Reject input that would silently change during a JSON edit.
use super::*;
use serde_core::de::{Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
struct Members;
impl<'de> Visitor<'de> for Members {
    type Value = Vec<(String, &'de RawValue)>;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a JSON object")
    }
    fn visit_map<A: MapAccess<'de>>(
        self,
        mut map: A,
    ) -> std::result::Result<Self::Value, A::Error> {
        let mut values = Vec::new();
        while let Some(pair) = map.next_entry()? {
            values.push(pair)
        }
        Ok(values)
    }
}
fn check(raw: &str, v: &V, path: &str) -> Result<()> {
    match v {
        V::Object(values) => {
            let mut keys = BTreeSet::new();
            for (key, value) in serde_json::Deserializer::from_str(raw).deserialize_map(Members)? {
                let pointer = format!("{path}/{}", key.replace('~', "~0").replace('/', "~1"));
                if !keys.insert(key.clone()) {
                    return Err(format!("Duplicate JSON property at {pointer}").into());
                }
                check(value.get(), &values[&key], &pointer)?;
            }
        }
        V::Array(values) => {
            for (i, item) in serde_json::from_str::<Vec<&RawValue>>(raw)?
                .iter()
                .enumerate()
            {
                check(item.get(), &values[i], &format!("{path}/{i}"))?;
            }
        }
        V::Number(number) if number.to_string() != raw.trim() => {
            return Err(format!("JSON numeric spelling would change at {path}").into());
        }
        _ => (),
    }
    Ok(())
}
pub(crate) fn parse(text: &str) -> Result<V> {
    let value: V = serde_json::from_str(text)?;
    check(text, &value, "")?;
    Ok(value)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ambiguous_edits_and_numeric_round_trip_changes_fail_before_publication() {
        for (input, pointer) in [
            (
                r#"{"expectedGeneration":5,"expectedGeneration":0}"#,
                "/expectedGeneration",
            ),
            (r#"{"edit":{"id":1,"id":2}}"#, "/edit/id"),
            (r#"{"scope":[{"a/b":1,"a/b":1}]}"#, "/scope/0/a~1b"),
            (r#"{"scope":[1e0]}"#, "/scope/0"),
            (r#"{"x~y":0.10}"#, "/x~0y"),
            (r#"{"x":[0.500]}"#, "/x/0"),
            (r#"{"x":1234567890123456789012345}"#, "/x"),
        ] {
            assert!(parse(input).unwrap_err().to_string().contains(pointer));
        }
        assert_eq!(
            parse(r#"{"number":0.5,"text":"1e0"}"#).unwrap()["number"],
            0.5
        );
    }
}
