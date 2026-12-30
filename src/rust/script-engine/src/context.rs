use mlua::{Lua, Table, UserData, UserDataMethods, Value as LuaValue};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const MAX_CONTEXT_DEPTH: usize = 32;
mod constraints;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Null,
    Boolean,
    Integer,
    Decimal,
    String,
    Array,
    Object,
}

impl FieldKind {
    fn of(value: &Value) -> Self {
        match value {
            Value::Null => Self::Null,
            Value::Bool(_) => Self::Boolean,
            Value::Number(number) if number.is_i64() || number.is_u64() => Self::Integer,
            Value::Number(_) => Self::Decimal,
            Value::String(_) => Self::String,
            Value::Array(_) => Self::Array,
            Value::Object(_) => Self::Object,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSpec {
    pub path: String,
    pub kind: FieldKind,
    pub nullable: bool,
    pub item_kind: Option<FieldKind>,
}

/// Marker for an object stored in a declared object-array field. Its contents
/// stay in the private context snapshot; no undeclared member is exposed to Lua.
#[derive(Debug)]
struct OpaqueArrayObject;

impl UserData for OpaqueArrayObject {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContextError {
    InvalidCatalog(String),
    InvalidPath(String),
    DuplicatePath(String),
    UnknownPath(String),
    MissingValue(String),
    TypeMismatch {
        path: String,
        expected: FieldKind,
        actual: FieldKind,
    },
    NullNotAllowed(String),
    IntegerOutOfRange(String),
    DecimalUnsupported(String),
    TooDeep(String),
}

impl std::error::Error for ContextError {}

impl std::fmt::Display for ContextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidCatalog(message) => {
                write!(f, "LOOM.LUA.CONTEXT.INVALID_CATALOG: {message}")
            }
            Self::InvalidPath(path) => write!(f, "LOOM.LUA.CONTEXT.INVALID_PATH: {path}"),
            Self::DuplicatePath(path) => write!(f, "LOOM.LUA.CONTEXT.DUPLICATE_PATH: {path}"),
            Self::UnknownPath(path) => write!(f, "LOOM.LUA.CONTEXT.UNKNOWN_PATH: {path}"),
            Self::MissingValue(path) => write!(f, "LOOM.LUA.CONTEXT.MISSING: {path}"),
            Self::TypeMismatch {
                path,
                expected,
                actual,
            } => write!(
                f,
                "LOOM.LUA.CONTEXT.TYPE_MISMATCH: {path}: expected {expected:?}, got {actual:?}"
            ),
            Self::NullNotAllowed(path) => write!(f, "LOOM.LUA.CONTEXT.NULL_NOT_ALLOWED: {path}"),
            Self::IntegerOutOfRange(path) => {
                write!(f, "LOOM.LUA.CONTEXT.INTEGER_OUT_OF_RANGE: {path}")
            }
            Self::DecimalUnsupported(path) => {
                write!(f, "LOOM.LUA.CONTEXT.DECIMAL_UNSUPPORTED: {path}")
            }
            Self::TooDeep(path) => write!(f, "LOOM.LUA.CONTEXT.TOO_DEEP: {path}"),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct ContextCatalog {
    unversioned: bool,
    fields: BTreeMap<String, FieldSpec>,
    caller_inputs: BTreeSet<String>,
    runtime_outputs: BTreeSet<String>,
    runtime_maps: BTreeSet<String>,
    map_values: BTreeMap<String, FieldSpec>,
    constraints: BTreeMap<String, constraints::Constraints>,
    owners: BTreeMap<String, String>,
}

impl ContextCatalog {
    /// Catalogs predating schemaVersion allow opaque caller metadata that is
    /// not otherwise available through typed Lua field reads.
    pub fn from_unversioned_fields(fields: &str) -> Result<Self, ContextError> {
        let mut catalog = Self::from_json(fields)?;
        catalog.unversioned = true;
        Ok(catalog)
    }
    pub fn is_unversioned(&self) -> bool {
        self.unversioned
    }

    pub fn new(fields: impl IntoIterator<Item = FieldSpec>) -> Result<Self, ContextError> {
        let mut catalog = BTreeMap::new();
        for field in fields {
            if !is_valid_path(&field.path) {
                return Err(ContextError::InvalidPath(field.path));
            }
            let path = field.path.clone();
            if catalog.insert(path.clone(), field).is_some() {
                return Err(ContextError::DuplicatePath(path));
            }
        }
        Ok(Self {
            fields: catalog,
            ..Self::default()
        })
    }

    pub fn from_json(json: &str) -> Result<Self, ContextError> {
        let raw: Value = serde_json::from_str(json)
            .map_err(|error| ContextError::InvalidCatalog(error.to_string()))?;
        let mut caller_inputs = BTreeSet::new();
        let mut runtime_outputs = BTreeSet::new();
        let mut runtime_maps = BTreeSet::new();
        let mut owners = BTreeMap::new();
        let fields = raw
            .as_array()
            .ok_or_else(|| ContextError::InvalidCatalog("root must be an array".to_owned()))?
            .iter()
            .map(|item| {
                let object = item.as_object().ok_or_else(|| {
                    ContextError::InvalidCatalog("field entries must be objects".to_owned())
                })?;
                let path = object
                    .get("path")
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        ContextError::InvalidCatalog("field path must be a string".to_owned())
                    })?
                    .to_owned();
                let kind = object
                    .get("kind")
                    .or_else(|| object.get("type"))
                    .and_then(Value::as_str)
                    .and_then(parse_kind)
                    .ok_or_else(|| {
                        ContextError::InvalidCatalog(format!("unsupported field kind for {path}"))
                    })?;
                let nullable =
                    object
                        .get("nullable")
                        .and_then(Value::as_bool)
                        .ok_or_else(|| {
                            ContextError::InvalidCatalog(format!(
                                "nullable must be boolean for {path}"
                            ))
                        })?;
                let item_kind = object
                    .get("itemType")
                    .and_then(Value::as_str)
                    .and_then(parse_kind);
                let owner = object
                    .get("owner")
                    .and_then(Value::as_str)
                    .unwrap_or("caller");
                let owner_policy = crate::admission::owner_policy(owner).ok_or_else(|| {
                    ContextError::InvalidCatalog(format!(
                        "unsupported field owner '{owner}' for {path}"
                    ))
                })?;
                owners.insert(path.clone(), owner.to_owned());
                if !owner_policy.context_delta && owner_policy.wait_resume_output {
                    runtime_outputs.insert(path.clone());
                    if object.get("valueType").is_some_and(Value::is_string) {
                        runtime_maps.insert(path.clone());
                    }
                }
                if owner_policy.name == "caller" {
                    caller_inputs.insert(path.clone());
                }
                Ok(FieldSpec {
                    path,
                    kind,
                    nullable,
                    item_kind,
                })
            })
            .collect::<Result<Vec<_>, ContextError>>()?;
        let mut catalog = Self::new(fields)?;
        catalog.caller_inputs = caller_inputs;
        catalog.runtime_outputs = runtime_outputs;
        catalog.runtime_maps = runtime_maps;
        catalog.owners = owners;
        for row in raw.as_array().expect("catalog array checked above") {
            let path = row["path"].as_str().expect("field path checked above");
            let spec = &catalog.fields[path];
            if let Some(limits) = constraints::Constraints::parse(spec, row)? {
                catalog.constraints.insert(path.to_owned(), limits);
            }
            if let Some(value_type) = row.get("valueType").filter(|v| !v.is_null()) {
                let kind = value_type
                    .as_str()
                    .and_then(parse_kind)
                    .filter(|_| spec.kind == FieldKind::Object)
                    .ok_or_else(|| {
                        ContextError::InvalidCatalog(format!("invalid valueType for {path}"))
                    })?;
                catalog.map_values.insert(
                    path.to_owned(),
                    FieldSpec {
                        path: path.to_owned(),
                        kind,
                        nullable: false,
                        item_kind: None,
                    },
                );
            }
        }
        Ok(catalog)
    }

    pub fn declares(&self, path: &str) -> bool {
        self.field_spec(path).is_some()
    }

    /// A catalog can declare nested fields without a separate parent row.
    pub fn declares_path_or_container(&self, path: &str) -> bool {
        if self.declares(path) {
            return true;
        }
        let prefix = format!("{path}.");
        self.fields
            .range(prefix.clone()..)
            .next()
            .is_some_and(|(name, _)| name.starts_with(&prefix))
    }

    pub fn field_spec(&self, path: &str) -> Option<&FieldSpec> {
        self.fields.get(path).or_else(|| {
            let (prefix, key) = path.rsplit_once('.')?;
            if key.is_empty() {
                return None;
            }
            self.map_values.get(prefix)
        })
    }

    // Runtime snapshots can carry opaque evidence. A field catalog declaring
    // children remains closed, and caller-owned objects are always checked.
    fn opaque_snapshot(&self, path: &str) -> bool {
        self.owner(path) == Some("runtime")
            && !self.fields.keys().any(|key| {
                key.strip_prefix(path)
                    .is_some_and(|suffix| suffix.starts_with('.'))
            })
    }
    /// Return a runtime-owned field overwritten by an external projection.
    pub fn runtime_output<'a>(&'a self, path: &'a str) -> Option<&'a str> {
        if let Some(exact) = self.runtime_outputs.get(path) {
            return Some(exact);
        }
        if let Some((parent, _)) = path.rsplit_once('.')
            && self.runtime_maps.contains(parent)
        {
            return Some(path);
        }
        let ancestor_allowed = self.declares(path);
        self.runtime_outputs
            .iter()
            .find(|field| {
                field
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.starts_with('.'))
                    || (!ancestor_allowed
                        && path
                            .strip_prefix(field.as_str())
                            .is_some_and(|rest| rest.starts_with('.')))
            })
            .map(String::as_str)
    }

    pub fn is_caller_input(&self, path: &str) -> bool {
        self.caller_inputs.contains(path)
    }

    /// Return the declared ownership class, defaulting legacy programmatic specs to caller.
    pub fn owner(&self, path: &str) -> Option<&str> {
        self.owners
            .get(path)
            .or_else(|| {
                let (prefix, key) = path.rsplit_once('.')?;
                if key.is_empty() || !self.map_values.contains_key(prefix) {
                    return None;
                }
                self.owners.get(prefix)
            })
            .map(String::as_str)
    }

    fn check<'a>(&self, path: &str, root: &'a Value) -> Result<Option<&'a Value>, ContextError> {
        let spec = self
            .field_spec(path)
            .ok_or_else(|| ContextError::UnknownPath(path.to_owned()))?;
        let current = match root.as_object().and_then(|object| object.get(path)) {
            Some(value) => value,
            None => {
                let mut current = root;
                for segment in path.split('.') {
                    let Some(object) = current.as_object() else {
                        return Err(ContextError::MissingValue(path.to_owned()));
                    };
                    let Some(value) = object.get(segment) else {
                        return Err(ContextError::MissingValue(path.to_owned()));
                    };
                    current = value;
                }
                current
            }
        };
        let actual = FieldKind::of(current);
        if actual == FieldKind::Null {
            if !spec.nullable {
                return Err(ContextError::NullNotAllowed(path.to_owned()));
            }
        } else if actual != spec.kind {
            return Err(ContextError::TypeMismatch {
                path: path.to_owned(),
                expected: spec.kind,
                actual,
            });
        }
        Ok(Some(current))
    }

    pub fn validate_data(&self, root: &Value) -> Result<(), ContextError> {
        for (path, spec) in &self.fields {
            if path.contains('.')
                && root.get(path).is_some()
                && path
                    .split('.')
                    .try_fold(root, |v, key| v.get(key))
                    .is_some()
            {
                return Err(ContextError::InvalidPath(format!(
                    "context field '{path}' appears in both flat and nested form"
                )));
            }
            let value = match self.check(path, root) {
                Ok(Some(value)) => value,
                Err(ContextError::MissingValue(_)) => continue,
                // Data validation carries the declared type for CLI diagnostics.
                Err(ContextError::NullNotAllowed(path)) => {
                    return Err(ContextError::TypeMismatch {
                        path,
                        expected: spec.kind,
                        actual: FieldKind::Null,
                    });
                }
                Err(error) => return Err(error),
                Ok(None) => continue,
            };
            if let Some(limits) = self.constraints.get(path) {
                limits.validate(path, value)?;
            }
            match value {
                Value::Number(number)
                    if number.as_u64().is_some_and(|value| value > i64::MAX as u64) =>
                {
                    return Err(ContextError::IntegerOutOfRange(path.clone()));
                }
                Value::Number(number) if !number.is_i64() && !number.is_u64() => {
                    return Err(ContextError::DecimalUnsupported(path.clone()));
                }
                Value::Object(children) if self.map_values.contains_key(path) => {
                    for (key, child) in children {
                        let full = format!("{path}.{key}");
                        if key.is_empty() || key.contains('.') {
                            return Err(ContextError::InvalidPath(full));
                        }
                        self.check(&full, root)?;
                        validate_opaque_json(&full, child, 0)?;
                    }
                }
                Value::Object(_)
                    if self
                        .constraints
                        .get(path)
                        .is_some_and(|limits| !limits.allowed.is_empty()) =>
                {
                    validate_opaque_json(path, value, 0)?;
                }
                Value::Object(_) if self.opaque_snapshot(path) => {
                    validate_opaque_json(path, value, 0)?
                }
                Value::Object(children) => {
                    for key in children.keys() {
                        let child_path = format!("{path}.{key}");
                        if !self.fields.contains_key(&child_path) {
                            return Err(ContextError::UnknownPath(child_path));
                        }
                    }
                }
                Value::Array(items) => {
                    if !items.is_empty() && spec.item_kind.is_none() {
                        return Err(ContextError::InvalidCatalog(format!(
                            "array itemType is required for {path}"
                        )));
                    }
                    if let Some(item_kind) = spec.item_kind {
                        for (index, item) in items.iter().enumerate() {
                            let item_path = format!("{path}[{}]", index + 1);
                            let actual = FieldKind::of(item);
                            if actual != item_kind || item_kind == FieldKind::Array {
                                return Err(ContextError::TypeMismatch {
                                    path: item_path,
                                    expected: item_kind,
                                    actual,
                                });
                            }
                            if item_kind == FieldKind::Object {
                                validate_opaque_json(&item_path, item, 0)?;
                                continue;
                            }
                            if let Value::Number(number) = item {
                                if number.as_u64().is_some_and(|value| value > i64::MAX as u64) {
                                    return Err(ContextError::IntegerOutOfRange(item_path));
                                }
                                if !number.is_i64() && !number.is_u64() {
                                    return Err(ContextError::DecimalUnsupported(item_path));
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn parse_kind(kind: &str) -> Option<FieldKind> {
    match kind {
        "null" => Some(FieldKind::Null),
        "boolean" => Some(FieldKind::Boolean),
        "integer" => Some(FieldKind::Integer),
        "decimal" | "number" => Some(FieldKind::Decimal),
        "string" => Some(FieldKind::String),
        "array" => Some(FieldKind::Array),
        "object" => Some(FieldKind::Object),
        _ => None,
    }
}

fn is_valid_path(path: &str) -> bool {
    !path.is_empty()
        && path.split('.').all(|segment| {
            let mut chars = segment.chars();
            matches!(chars.next(), Some(ch) if ch == '_' || ch.is_ascii_alphabetic())
                && chars.all(|ch| ch == '_' || ch.is_ascii_alphanumeric())
        })
}

/// Recursively validate JSON hidden by an opaque object-array item. Hidden
/// values still obey the context's integer, decimal, and depth constraints.
fn validate_opaque_json(path: &str, value: &Value, depth: usize) -> Result<(), ContextError> {
    if depth > MAX_CONTEXT_DEPTH {
        return Err(ContextError::TooDeep(path.to_owned()));
    }
    match value {
        Value::Number(number) if number.as_u64().is_some_and(|value| value > i64::MAX as u64) => {
            Err(ContextError::IntegerOutOfRange(path.to_owned()))
        }
        Value::Number(number) if !number.is_i64() && !number.is_u64() => {
            Err(ContextError::DecimalUnsupported(path.to_owned()))
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                validate_opaque_json(&format!("{path}[{}]", index + 1), item, depth + 1)?;
            }
            Ok(())
        }
        Value::Object(children) => {
            for (key, child) in children {
                validate_opaque_json(&format!("{path}.{key}"), child, depth + 1)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

#[derive(Clone)]
struct ContextView {
    catalog: ContextCatalog,
    data: Value,
}

fn checked_context_value<'a>(
    catalog: &ContextCatalog,
    data: &'a Value,
    path: &str,
) -> mlua::Result<&'a Value> {
    catalog
        .check(path, data)
        .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?
        .ok_or_else(|| mlua::Error::RuntimeError(format!("LOOM.LUA.CONTEXT.MISSING: {path}")))
}

fn parse_strict_integer(path: &str, text: &str) -> mlua::Result<i64> {
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(mlua::Error::RuntimeError(format!(
            "LOOM.LUA.CONTEXT.INTEGER_INVALID: {path}"
        )));
    }
    text.parse::<i64>().map_err(|_| {
        mlua::Error::RuntimeError(ContextError::IntegerOutOfRange(path.to_owned()).to_string())
    })
}

impl UserData for ContextView {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("nonblank", |_, this, path: String| {
            match this.catalog.check(&path, &this.data) {
                Ok(Some(Value::String(text))) => Ok(!text.trim().is_empty()),
                Ok(_) | Err(ContextError::MissingValue(_)) => Ok(false),
                Err(error) => Err(mlua::Error::RuntimeError(error.to_string())),
            }
        });
        methods.add_method("has", |_, this, path: String| {
            match this.catalog.check(&path, &this.data) {
                Ok(Some(_)) => Ok(true),
                Ok(None) => Ok(false),
                Err(ContextError::MissingValue(_)) => Ok(false),
                Err(error) => Err(mlua::Error::RuntimeError(error.to_string())),
            }
        });
        methods.add_method("get", |lua, this, path: String| {
            let value = this
                .catalog
                .check(&path, &this.data)
                .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?
                .ok_or_else(|| {
                    mlua::Error::RuntimeError(format!("LOOM.LUA.CONTEXT.MISSING: {path}"))
                })?;
            json_to_lua(lua, value, &path, 0, &this.catalog, &this.data)
        });
        // Preserve ExpressionRuntimeContext.Get<IReadOnlyList<string>> limits
        // only when the migrated expression actually evaluates a list read.
        methods.add_method("list", |lua, this, path: String| {
            const MAX_ITEMS: usize = 32;
            const MAX_BYTES: usize = 32 * 1024;
            let value = checked_context_value(&this.catalog, &this.data, &path)?;
            if !this.catalog.field_spec(&path).is_some_and(|spec| {
                spec.kind == FieldKind::Array && spec.item_kind == Some(FieldKind::String)
            }) {
                return Err(mlua::Error::RuntimeError(format!(
                    "LOOM.LUA.CONTEXT.TYPE_MISMATCH: {path} must be a string array"
                )));
            }
            if let Value::Array(items) = value {
                if items.len() > MAX_ITEMS {
                    return Err(mlua::Error::RuntimeError(format!(
                        "LOOM.EXPR.RESOURCE.COLLECTION_ITEMS: {path} exceeds 32 items"
                    )));
                }
                // Projected UTF-8 content excludes JSON delimiters and escapes.
                // json_to_lua below also checks each declared item type.
                let bytes: usize = items.iter().filter_map(Value::as_str).map(str::len).sum();
                if bytes > MAX_BYTES {
                    return Err(mlua::Error::RuntimeError(format!(
                        "LOOM.EXPR.RESOURCE.COLLECTION_BYTES: {path} exceeds 32 KiB"
                    )));
                }
            }
            json_to_lua(lua, value, &path, 0, &this.catalog, &this.data)
        });
        methods.add_method("bool", |_, this, path: String| {
            // Lua treats every string (even "false") and zero as truthy.
            // Reject invalid tokens instead of making their negation succeed.
            match checked_context_value(&this.catalog, &this.data, &path)? {
                Value::Bool(value) => Ok(*value),
                Value::String(value) if value == "true" => Ok(true),
                Value::String(value) if value == "false" => Ok(false),
                _ => Err(mlua::Error::RuntimeError(format!(
                    "LOOM.LUA.CONTEXT.BOOLEAN_INVALID: {path} requires a boolean or exact \"true\" or \"false\" text"
                ))),
            }
        });
        methods.add_method("text", |lua, this, path: String| {
            let spec = this.catalog.field_spec(&path).ok_or_else(|| {
                mlua::Error::RuntimeError(ContextError::UnknownPath(path.clone()).to_string())
            })?;
            let value = checked_context_value(&this.catalog, &this.data, &path)?;
            if value.is_null() {
                return Ok(LuaValue::Nil);
            }
            let text = match (spec.kind, value) {
                (FieldKind::String, Value::String(text)) => text.clone(),
                (FieldKind::Boolean, Value::Bool(value)) => value.to_string(),
                (FieldKind::Integer, Value::Number(number)) => number
                    .as_i64()
                    .map(|value| value.to_string())
                    .ok_or_else(|| {
                        mlua::Error::RuntimeError(
                            ContextError::IntegerOutOfRange(path.clone()).to_string(),
                        )
                    })?,
                _ => {
                    return Err(mlua::Error::RuntimeError(format!(
                        "LOOM.LUA.CONTEXT.TEXT_UNSUPPORTED: {path}"
                    )));
                }
            };
            lua.create_string(text).map(LuaValue::String)
        });
        methods.add_method("integer", |_, this, path: String| {
            let value = checked_context_value(&this.catalog, &this.data, &path)?;
            let integer = match value {
                Value::Number(number) => number.as_i64().ok_or_else(|| {
                    if number.as_u64().is_some() {
                        mlua::Error::RuntimeError(
                            ContextError::IntegerOutOfRange(path.clone()).to_string(),
                        )
                    } else {
                        mlua::Error::RuntimeError(
                            ContextError::DecimalUnsupported(path.clone()).to_string(),
                        )
                    }
                })?,
                Value::String(text) => parse_strict_integer(&path, text)?,
                _ => {
                    return Err(mlua::Error::RuntimeError(format!(
                        "LOOM.LUA.CONTEXT.INTEGER_INVALID: {path}"
                    )));
                }
            };
            Ok(LuaValue::Integer(integer))
        });
    }
}

fn json_to_lua(
    lua: &Lua,
    value: &Value,
    path: &str,
    depth: usize,
    catalog: &ContextCatalog,
    root: &Value,
) -> mlua::Result<LuaValue> {
    if depth > MAX_CONTEXT_DEPTH {
        return Err(mlua::Error::RuntimeError(
            ContextError::TooDeep(path.to_owned()).to_string(),
        ));
    }
    match value {
        Value::Null => Ok(LuaValue::Nil),
        Value::Bool(value) => Ok(LuaValue::Boolean(*value)),
        Value::Number(number) => {
            if let Some(value) = number.as_i64() {
                Ok(LuaValue::Integer(value))
            } else if number.as_u64().is_some() {
                Err(mlua::Error::RuntimeError(
                    ContextError::IntegerOutOfRange(path.to_owned()).to_string(),
                ))
            } else {
                Err(mlua::Error::RuntimeError(
                    ContextError::DecimalUnsupported(path.to_owned()).to_string(),
                ))
            }
        }
        Value::String(value) => lua.create_string(value).map(LuaValue::String),
        Value::Array(values) => {
            let item_kind = catalog
                .fields
                .get(path)
                .and_then(|field| field.item_kind)
                .ok_or_else(|| {
                    mlua::Error::RuntimeError(format!(
                        "LOOM.LUA.CONTEXT.ARRAY_ITEM_TYPE_REQUIRED: {path}"
                    ))
                })?;
            let table = lua.create_table_with_capacity(values.len(), 0)?;
            for (index, value) in values.iter().enumerate() {
                let item_path = format!("{path}[{}]", index + 1);
                if FieldKind::of(value) != item_kind || item_kind == FieldKind::Array {
                    return Err(mlua::Error::RuntimeError(format!(
                        "LOOM.LUA.CONTEXT.TYPE_MISMATCH: {item_path}: unsupported array item type"
                    )));
                }
                let lua_item = if item_kind == FieldKind::Object {
                    // No array-item member schema exists, so expose an opaque
                    // marker instead of a table with unregistered properties.
                    LuaValue::UserData(lua.create_userdata(OpaqueArrayObject)?)
                } else {
                    json_to_lua(lua, value, &item_path, depth + 1, catalog, root)?
                };
                table.raw_set(index + 1, lua_item)?;
            }
            Ok(LuaValue::Table(table))
        }
        Value::Object(_) if catalog.opaque_snapshot(path) => {
            Ok(LuaValue::UserData(lua.create_userdata(OpaqueArrayObject)?))
        }
        Value::Object(values) => {
            let table = lua.create_table_with_capacity(0, values.len())?;
            for key in values.keys() {
                let item_path = format!("{path}.{key}");
                let value = catalog
                    .check(&item_path, root)
                    .map_err(|error| mlua::Error::RuntimeError(error.to_string()))?
                    .ok_or_else(|| {
                        mlua::Error::RuntimeError(format!("LOOM.LUA.CONTEXT.MISSING: {item_path}"))
                    })?;
                table.raw_set(
                    key.as_str(),
                    json_to_lua(lua, value, &item_path, depth + 1, catalog, root)?,
                )?;
            }
            Ok(LuaValue::Table(table))
        }
    }
}

pub(crate) fn install_context(
    lua: &Lua,
    catalog: ContextCatalog,
    data: Value,
    authoring: bool,
) -> mlua::Result<Table> {
    let view = lua.create_userdata(ContextView { catalog, data })?;
    let backing = lua.create_table()?;
    backing.set("ctx", view)?;
    if authoring {
        crate::json_value::install_helpers(lua, &backing)?;
    }
    let environment = lua.create_table()?;
    let metatable = lua.create_table()?;
    metatable.set("__index", backing)?;
    metatable.set(
        "__newindex",
        lua.create_function(|_, (_table, _key, _value): (Table, LuaValue, LuaValue)| {
            Err::<(), _>(mlua::Error::RuntimeError(
                "LOOM.LUA.ENVIRONMENT.WRITE_REJECTED: predicate environment is read-only"
                    .to_owned(),
            ))
        })?,
    )?;
    environment.set_metatable(Some(metatable))?;
    Ok(environment)
}

pub fn parse_context_json(json: &str) -> Result<Value, serde_json::Error> {
    serde_json::from_str::<Map<String, Value>>(json).map(Value::Object)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_spec_returns_the_declared_type_without_mutating_catalog() {
        let catalog = ContextCatalog::new([FieldSpec {
            path: "count".to_owned(),
            kind: FieldKind::Integer,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        assert_eq!(
            catalog.field_spec("count").unwrap().kind,
            FieldKind::Integer
        );
        assert!(catalog.field_spec("missing").is_none());
    }

    #[test]
    fn context_text_formats_only_strings_booleans_and_i64_values() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "text".into(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "yes".into(),
                kind: FieldKind::Boolean,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "no".into(),
                kind: FieldKind::Boolean,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "count".into(),
                kind: FieldKind::Integer,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "empty".into(),
                kind: FieldKind::String,
                nullable: true,
                item_kind: None,
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"text":" keep as-is ","yes":true,"no":false,"count":-9223372036854775808_i64,"empty":null}),
            false,
        ).unwrap();
        let result: (String, String, String, String, bool) = lua
            .load("return ctx:text('text'), ctx:text('yes'), ctx:text('no'), ctx:text('count'), ctx:text('empty') == nil")
            .set_environment(environment)
            .eval()
            .unwrap();
        assert_eq!(
            result,
            (
                " keep as-is ".into(),
                "true".into(),
                "false".into(),
                "-9223372036854775808".into(),
                true
            )
        );
    }

    #[test]
    fn context_text_rejects_objects_arrays_decimals_and_missing_values() {
        let cases = [
            (FieldKind::Object, serde_json::json!({"member":1})),
            (FieldKind::Array, serde_json::json!(["item"])),
            (FieldKind::Decimal, serde_json::json!(1.25)),
        ];
        for (kind, value) in cases {
            let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
            let catalog = ContextCatalog::new([FieldSpec {
                path: "value".into(),
                kind,
                nullable: false,
                item_kind: (kind == FieldKind::Array).then_some(FieldKind::String),
            }])
            .unwrap();
            let environment =
                install_context(&lua, catalog, serde_json::json!({"value":value}), false).unwrap();
            let error = lua
                .load("return ctx:text('value')")
                .set_environment(environment)
                .eval::<LuaValue>()
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("TEXT_UNSUPPORTED") || error.contains("DECIMAL_UNSUPPORTED"),
                "{kind:?}: {error}"
            );
        }

        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([FieldSpec {
            path: "value".into(),
            kind: FieldKind::String,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        let environment = install_context(&lua, catalog, serde_json::json!({}), false).unwrap();
        let error = lua
            .load("return ctx:text('value')")
            .set_environment(environment)
            .eval::<LuaValue>()
            .unwrap_err()
            .to_string();
        assert!(error.contains("LOOM.LUA.CONTEXT.MISSING: value"));
    }

    #[test]
    fn context_integer_accepts_only_signed_i64_and_strict_integer_text() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "from_text".into(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "from_number".into(),
                kind: FieldKind::Integer,
                nullable: false,
                item_kind: None,
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua, catalog,
            serde_json::json!({"from_text":"-9223372036854775808","from_number":9223372036854775807_i64}),
            false,
        ).unwrap();
        let result: (i64, i64) = lua
            .load("return ctx:integer('from_text'), ctx:integer('from_number')")
            .set_environment(environment)
            .eval()
            .unwrap();
        assert_eq!(result, (i64::MIN, i64::MAX));
    }

    #[test]
    fn context_integer_rejects_noncanonical_text_types_and_overflow() {
        for value in [
            "+1",
            " 1",
            "1 ",
            "0x10",
            "1.0",
            "1e2",
            "",
            "-",
            "9223372036854775808",
            "-9223372036854775809",
        ] {
            let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
            let catalog = ContextCatalog::new([FieldSpec {
                path: "value".into(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            }])
            .unwrap();
            let environment =
                install_context(&lua, catalog, serde_json::json!({"value":value}), false).unwrap();
            let error = lua
                .load("return ctx:integer('value')")
                .set_environment(environment)
                .eval::<i64>()
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("INTEGER_INVALID") || error.contains("INTEGER_OUT_OF_RANGE"),
                "{value:?}: {error}"
            );
        }

        for (kind, value, nullable) in [
            (FieldKind::Boolean, serde_json::json!(true), false),
            (FieldKind::String, serde_json::Value::Null, true),
        ] {
            let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
            let catalog = ContextCatalog::new([FieldSpec {
                path: "value".into(),
                kind,
                nullable,
                item_kind: None,
            }])
            .unwrap();
            let environment =
                install_context(&lua, catalog, serde_json::json!({"value":value}), false).unwrap();
            let error = lua
                .load("return ctx:integer('value')")
                .set_environment(environment)
                .eval::<i64>()
                .unwrap_err()
                .to_string();
            assert!(error.contains("INTEGER_INVALID"), "{kind:?}: {error}");
        }

        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([FieldSpec {
            path: "value".into(),
            kind: FieldKind::Integer,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        let environment = install_context(&lua, catalog, serde_json::json!({}), false).unwrap();
        let error = lua
            .load("return ctx:integer('value')")
            .set_environment(environment)
            .eval::<i64>()
            .unwrap_err()
            .to_string();
        assert!(error.contains("LOOM.LUA.CONTEXT.MISSING: value"));
    }

    #[test]
    fn context_integer_rejects_decimal_json_numbers() {
        for value in [serde_json::json!(1.25), serde_json::json!(1e2)] {
            let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
            let catalog = ContextCatalog::new([FieldSpec {
                path: "value".into(),
                kind: FieldKind::Decimal,
                nullable: false,
                item_kind: None,
            }])
            .unwrap();
            let environment =
                install_context(&lua, catalog, serde_json::json!({"value":value}), false).unwrap();
            let error = lua
                .load("return ctx:integer('value')")
                .set_environment(environment)
                .eval::<i64>()
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("LOOM.LUA.CONTEXT.DECIMAL_UNSUPPORTED"),
                "{value}: {error}"
            );
        }
    }

    #[test]
    fn catalog_distinguishes_missing_null_and_false() {
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "caller.enabled".to_owned(),
                kind: FieldKind::Boolean,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "caller.optional".to_owned(),
                kind: FieldKind::String,
                nullable: true,
                item_kind: None,
            },
        ])
        .unwrap();
        let data = serde_json::json!({"caller": {"enabled": false, "optional": null}});
        assert!(
            matches!(catalog.check("caller.enabled", &data), Ok(Some(value)) if value == &Value::Bool(false))
        );
        assert!(matches!(
            catalog.check("caller.optional", &data),
            Ok(Some(Value::Null))
        ));
        assert_eq!(
            catalog.check("caller.missing", &data),
            Err(ContextError::UnknownPath("caller.missing".to_owned()))
        );
        assert!(matches!(
            catalog.check("caller.enabled", &serde_json::json!({"caller": {}})),
            Err(ContextError::MissingValue(_))
        ));
    }

    #[test]
    fn catalog_rejects_duplicate_and_mistyped_paths() {
        let field = FieldSpec {
            path: "count".to_owned(),
            kind: FieldKind::Integer,
            nullable: false,
            item_kind: None,
        };
        assert_eq!(
            ContextCatalog::new([field.clone(), field.clone()]).unwrap_err(),
            ContextError::DuplicatePath("count".to_owned())
        );
        let catalog = ContextCatalog::new([field]).unwrap();
        assert!(matches!(
            catalog.check("count", &serde_json::json!({"count": 1.5})),
            Err(ContextError::TypeMismatch { .. })
        ));
    }

    #[test]
    fn bounded_list_checks_only_string_arrays_and_preserves_general_get() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::from_json(
            r#"[
            {"path":"items","type":"array","itemType":"string","nullable":false},
            {"path":"optional","type":"array","itemType":"string","nullable":true},
            {"path":"numbers","type":"array","itemType":"integer","nullable":false}
        ]"#,
        )
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({
                "items":vec!["x";33], "optional":null, "numbers":[1]
            }),
            false,
        )
        .unwrap();
        let read = |source: &str| {
            lua.load(source)
                .set_environment(environment.clone())
                .eval::<bool>()
        };
        assert!(read("return #ctx:get('items') == 33").unwrap());
        assert!(read("return ctx:list('optional') == nil").unwrap());
        assert!(
            read("return ctx:list('numbers') == nil")
                .unwrap_err()
                .to_string()
                .contains("TYPE_MISMATCH")
        );
        assert!(
            read("return #ctx:list('items') == 33")
                .unwrap_err()
                .to_string()
                .contains("COLLECTION_ITEMS")
        );
    }

    #[test]
    fn read_only_context_api_exposes_typed_values_and_has() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "caller.enabled".to_owned(),
                kind: FieldKind::Boolean,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "caller.optional".to_owned(),
                kind: FieldKind::String,
                nullable: true,
                item_kind: None,
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"caller": {"enabled": false, "optional": null}}),
            false,
        )
        .unwrap();
        let result: bool = lua
            .load("return ctx:has('caller.enabled') and ctx:get('caller.enabled') == false and ctx:has('caller.optional') and ctx:get('caller.optional') == nil")
            .set_environment(environment)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn object_and_array_tables_are_isolated_copies() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "payload".to_owned(),
                kind: FieldKind::Object,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "payload.name".to_owned(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "items".to_owned(),
                kind: FieldKind::Array,
                nullable: false,
                item_kind: Some(FieldKind::String),
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"payload": {"name": "original"}, "items": ["a", "b"]}),
            false,
        )
        .unwrap();
        let result: bool = lua
            .load("local payload = ctx:get('payload'); payload.name = 'changed'; return ctx:get('payload').name == 'original' and ctx:get('items')[1] == 'a' and ctx:get('items')[2] == 'b'")
            .set_environment(environment)
            .eval()
            .unwrap();
        assert!(result);
    }

    #[test]
    fn object_arrays_validate_and_expose_only_opaque_items() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([FieldSpec {
            path: "records".to_owned(),
            kind: FieldKind::Array,
            nullable: false,
            item_kind: Some(FieldKind::Object),
        }])
        .unwrap();
        let data = serde_json::json!({
            "records": [
                {"name": "first", "nested": [{"value": 1}]},
                {"name": "second"}
            ]
        });
        catalog.validate_data(&data).unwrap();
        let environment = install_context(&lua, catalog.clone(), data, false).unwrap();
        let visible: bool = lua
            .load("local rows = ctx:get('records'); return ctx:has('records') and #rows == 2 and rows[1] ~= nil and rows[2] ~= nil")
            .set_environment(environment.clone())
            .eval()
            .unwrap();
        assert!(visible);

        for expr in [
            "return ctx:get('records')[1].name",
            "ctx:get('records')[1].name = 'changed'",
        ] {
            let access = lua
                .load(expr)
                .set_environment(environment.clone())
                .eval::<LuaValue>();
            assert!(access.is_err(), "member access must fail: {expr}");
        }

        let unknown_environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"records": [{"name": "first"}]}),
            false,
        )
        .unwrap();
        let unknown_path = lua
            .load("return ctx:get('records.name')")
            .set_environment(unknown_environment)
            .eval::<LuaValue>()
            .unwrap_err()
            .to_string();
        assert!(unknown_path.contains("LOOM.LUA.CONTEXT.UNKNOWN_PATH: records.name"));
    }

    #[test]
    fn object_array_rejects_wrong_items_and_validates_hidden_numbers_and_depth() {
        let catalog = ContextCatalog::new([FieldSpec {
            path: "records".to_owned(),
            kind: FieldKind::Array,
            nullable: false,
            item_kind: Some(FieldKind::Object),
        }])
        .unwrap();
        assert!(matches!(
            catalog.validate_data(&serde_json::json!({"records": ["wrong"]})),
            Err(ContextError::TypeMismatch {
                path,
                expected: FieldKind::Object,
                actual: FieldKind::String,
            }) if path == "records[1]"
        ));
        assert_eq!(
            catalog.validate_data(&serde_json::json!({"records": [{"ratio": 1.25}]})),
            Err(ContextError::DecimalUnsupported(
                "records[1].ratio".to_owned()
            ))
        );
        assert_eq!(
            catalog.validate_data(&serde_json::json!({
                "records": [{"large": 18446744073709551615u64}]
            })),
            Err(ContextError::IntegerOutOfRange(
                "records[1].large".to_owned()
            ))
        );

        let mut nested = Value::Null;
        for _ in 0..=MAX_CONTEXT_DEPTH {
            let mut child = Map::new();
            child.insert("next".to_owned(), nested);
            nested = Value::Object(child);
        }
        assert!(matches!(
            catalog.validate_data(&serde_json::json!({"records": [nested]})),
            Err(ContextError::TooDeep(_))
        ));
    }

    #[test]
    fn object_array_rejects_nested_array_as_direct_item() {
        let catalog = ContextCatalog::new([FieldSpec {
            path: "records".to_owned(),
            kind: FieldKind::Array,
            nullable: false,
            item_kind: Some(FieldKind::Object),
        }])
        .unwrap();
        assert!(matches!(
            catalog.validate_data(&serde_json::json!({"records": [["nested"]]})),
            Err(ContextError::TypeMismatch {
                path,
                expected: FieldKind::Object,
                actual: FieldKind::Array,
            }) if path == "records[1]"
        ));
    }

    #[test]
    fn runtime_snapshot_preserves_presence_without_granting_member_access() {
        let catalog = ContextCatalog::from_json(
            r#"[{"path":"memory.snapshot","type":"object","owner":"runtime","nullable":false}]"#,
        )
        .unwrap();
        let data = serde_json::json!({"memory":{"snapshot":{"private":"not exposed"}}});
        catalog.validate_data(&data).unwrap();
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let env = install_context(&lua, catalog.clone(), data, false).unwrap();
        assert!(
            lua.load("return ctx:get('memory.snapshot') ~= nil")
                .set_environment(env.clone())
                .eval::<bool>()
                .unwrap()
        );
        assert!(
            lua.load("return ctx:get('memory.snapshot').private")
                .set_environment(env)
                .eval::<bool>()
                .is_err()
        );
        assert!(
            catalog
                .validate_data(&serde_json::json!({"memory":{"snapshot":{"n":1.25}}}))
                .is_err()
        );
    }
    #[test]
    fn object_mapping_rejects_uncatalogued_children() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "payload".to_owned(),
                kind: FieldKind::Object,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "payload.name".to_owned(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"payload": {"name": "visible", "private": "hidden"}}),
            false,
        )
        .unwrap();
        let error = lua
            .load("return ctx:get('payload')")
            .set_environment(environment)
            .eval::<LuaValue>()
            .unwrap_err()
            .to_string();
        assert!(error.contains("LOOM.LUA.CONTEXT.UNKNOWN_PATH: payload.private"));
    }

    #[test]
    fn rejects_large_integer_and_decimal_without_rounding() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([
            FieldSpec {
                path: "large".to_owned(),
                kind: FieldKind::Integer,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "decimal".to_owned(),
                kind: FieldKind::Decimal,
                nullable: false,
                item_kind: None,
            },
        ])
        .unwrap();
        let environment = install_context(
            &lua,
            catalog,
            serde_json::json!({"large": 18446744073709551615u64, "decimal": 1.25}),
            false,
        )
        .unwrap();
        let large = lua
            .load("return ctx:get('large')")
            .set_environment(environment.clone())
            .eval::<LuaValue>()
            .unwrap_err()
            .to_string();
        let decimal = lua
            .load("return ctx:get('decimal')")
            .set_environment(environment)
            .eval::<LuaValue>()
            .unwrap_err()
            .to_string();
        assert!(large.contains("INTEGER_OUT_OF_RANGE"));
        assert!(decimal.contains("DECIMAL_UNSUPPORTED"));
    }

    #[test]
    fn json_catalog_preserves_owner_and_legacy_caller_default() {
        let catalog = ContextCatalog::from_json(
            r#"[
                {"path":"input","type":"string","nullable":false,"owner":"caller"},
                {"path":"result","type":"string","nullable":false,"owner":"runtime"},
                {"path":"legacy","type":"boolean","nullable":false}
            ]"#,
        )
        .unwrap();
        assert_eq!(catalog.owner("input"), Some("caller"));
        assert_eq!(catalog.owner("result"), Some("runtime"));
        assert_eq!(catalog.owner("legacy"), Some("caller"));
        assert!(catalog.is_caller_input("input"));
        assert!(catalog.is_caller_input("legacy"));
        assert_eq!(catalog.runtime_output("result.child"), Some("result"));
        assert_eq!(catalog.runtime_output("input"), None);
    }

    #[test]
    fn json_catalog_rejects_unknown_ownership_class() {
        let error = ContextCatalog::from_json(
            r#"[{"path":"value","type":"string","nullable":false,"owner":"service"}]"#,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("unsupported field owner 'service'")
        );
    }

    #[test]
    fn context_environment_rejects_global_reassignment() {
        let lua = Lua::new_with(mlua::StdLib::NONE, mlua::LuaOptions::default()).unwrap();
        let catalog = ContextCatalog::new([FieldSpec {
            path: "ready".to_owned(),
            kind: FieldKind::Boolean,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        let environment =
            install_context(&lua, catalog, serde_json::json!({"ready": true}), false).unwrap();
        let error = lua
            .load("ctx = {}; return true")
            .set_environment(environment)
            .eval::<bool>()
            .unwrap_err()
            .to_string();
        assert!(error.contains("LOOM.LUA.ENVIRONMENT.WRITE_REJECTED"));
    }
}
