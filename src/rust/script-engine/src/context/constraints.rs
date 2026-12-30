//! The same type and value rules apply to suggested, allowed and submitted values.
use super::*;

#[derive(Debug, Clone, Default)]
pub(super) struct Constraints {
    pub(super) allowed: Vec<Value>,
    minimum: Option<i64>,
    maximum: Option<i64>,
}
fn invalid(path: &str, reason: &str) -> ContextError {
    ContextError::InvalidCatalog(format!("Context field catalog '{path}': {reason}"))
}
impl Constraints {
    pub(super) fn parse(field: &FieldSpec, row: &Value) -> Result<Option<Self>, ContextError> {
        let path = &field.path;
        let values = |key: &str, alt: &str| -> Result<&[Value], ContextError> {
            match row.get(key).or_else(|| row.get(alt)) {
                Some(v) => v
                    .as_array()
                    .map(Vec::as_slice)
                    .ok_or_else(|| invalid(path, &format!("{key} must be an array"))),
                None => Ok(&[]),
            }
        };
        let bound = |key: &str| -> Result<Option<i64>, ContextError> {
            if field.kind != FieldKind::Integer {
                return Ok(None);
            }
            row.get(key)
                .filter(|v| !v.is_null())
                .map(|v| {
                    v.as_i64()
                        .ok_or_else(|| invalid(path, &format!("{key} must be an integer")))
                })
                .transpose()
        };
        let allowed = values("allowed_values", "allowedValues")?;
        let limits = Self {
            minimum: bound("minimum")?,
            maximum: bound("maximum")?,
            allowed: allowed.to_vec(),
        };
        if matches!((limits.minimum,limits.maximum),(Some(min),Some(max)) if min>max) {
            return Err(invalid(path, "minimum exceeds maximum"));
        }
        let check = |v: &Value| -> Result<(), ContextError> {
            if FieldKind::of(v) != field.kind && !(v.is_null() && field.nullable) {
                return Err(invalid(
                    path,
                    &format!(
                        "value does not match JSON type '{}'",
                        row["type"].as_str().unwrap_or("unknown")
                    ),
                ));
            }
            if let (Some(items), Some(ty)) = (v.as_array(), field.item_kind)
                && items.iter().any(|v| FieldKind::of(v) != ty)
            {
                return Err(invalid(path, "array value does not match itemType"));
            }
            Ok(())
        };
        for v in allowed {
            check(v)?;
            limits.validate(path, v)?;
        }
        for suggestion in values("suggested_values", "suggestedValues")? {
            let v = suggestion
                .get("value")
                .ok_or_else(|| invalid(path, "suggestion requires value"))?;
            check(v)?;
            if !allowed.is_empty() && !allowed.contains(v) {
                return Err(invalid(
                    path,
                    "suggested_values must be members of allowed_values",
                ));
            }
            limits.validate(path, v)?;
        }
        Ok(
            (!allowed.is_empty() || limits.minimum.is_some() || limits.maximum.is_some())
                .then_some(limits),
        )
    }
    pub(super) fn validate(&self, path: &str, value: &Value) -> Result<(), ContextError> {
        if let Some(v) = value.as_i64() {
            if let Some(min) = self.minimum
                && v < min
            {
                return Err(invalid(path, &format!("value below minimum {min}")));
            }
            if let Some(max) = self.maximum
                && v > max
            {
                return Err(invalid(path, &format!("value above maximum {max}")));
            }
        }
        if !self.allowed.is_empty() && !self.allowed.contains(value) {
            return Err(invalid(path, "value is not in allowed_values"));
        }
        Ok(())
    }
}
