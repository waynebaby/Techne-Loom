//! Explicit, bounded Lua table-to-JSON conversion for workflow authoring hosts.

use mlua::{Lua, Table, UserData, Value};
use serde_json::{Map, Number, Value as JsonValue};
use std::collections::{BTreeMap, HashSet};

const TABLE_KIND_KEY: &str = "__loom_table_kind_v1";
const MAX_OUTPUT_DEPTH: usize = 64;
const MAX_OUTPUT_BYTES: usize = 1024 * 1024;

pub(crate) struct JsonNull;

impl UserData for JsonNull {}

pub(crate) fn install_helpers(lua: &Lua, backing: &Table) -> mlua::Result<()> {
    let helpers = lua.create_table()?;
    helpers.set("null", lua.create_userdata(JsonNull)?)?;
    // Expose only iteration and scalar operations. Keep package, IO, debug,
    // metatable mutation and the unrestricted standard libraries unavailable.
    for key in ["pairs", "ipairs"] {
        helpers.set(key, lua.globals().get::<mlua::Function>(key)?)?;
    }
    helpers.set(
        "kind",
        lua.create_function(|_, value: Value| {
            Ok(match value {
                Value::Table(table) => table
                    .metatable()
                    .and_then(|mt| mt.get::<String>(TABLE_KIND_KEY).ok())
                    .unwrap_or_else(|| "table".to_owned()),
                Value::UserData(ref item) if item.is::<JsonNull>() => "null".to_owned(),
                Value::Integer(_) | Value::Number(_) => "number".to_owned(),
                other => other.type_name().to_owned(),
            })
        })?,
    )?;
    helpers.set(
        "slug",
        lua.create_function(|_, text: String| {
            let mut id = String::new();
            for part in text
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|p| !p.is_empty())
            {
                if !id.is_empty() {
                    id.push('_');
                }
                id.push_str(part);
            }
            id.make_ascii_lowercase();
            Ok(id)
        })?,
    )?;
    helpers.set(
        "text",
        lua.create_function(|_, value: Value| match value {
            Value::Integer(v) => Ok(v.to_string()),
            Value::Boolean(v) => Ok(v.to_string()),
            Value::Number(v) => Ok(v.to_string()),
            Value::String(v) => Ok(v.to_str()?.to_string()),
            Value::Nil => Ok("nil".to_owned()),
            _ => Err(mlua::Error::runtime("loom.text expects a scalar")),
        })?,
    )?;
    helpers.set(
        "fail",
        lua.create_function(|_, message: String| Err::<(), _>(mlua::Error::runtime(message)))?,
    )?;
    helpers.set(
        "object",
        lua.create_function(|lua, table: Table| {
            mark_table(lua, &table, "object")?;
            Ok(table)
        })?,
    )?;
    helpers.set(
        "array",
        lua.create_function(|lua, table: Table| {
            mark_table(lua, &table, "array")?;
            Ok(table)
        })?,
    )?;
    let proxy = lua.create_table()?;
    let metatable = lua.create_table()?;
    metatable.set("__index", helpers)?;
    metatable.set(
        "__newindex",
        lua.create_function(|_, (_table, _key, _value): (Table, Value, Value)| {
            Err::<(), _>(mlua::Error::RuntimeError(
                "LOOM.LUA.ENVIRONMENT.WRITE_REJECTED: Loom authoring helpers are read-only"
                    .to_owned(),
            ))
        })?,
    )?;
    proxy.set_metatable(Some(metatable))?;
    backing.set("loom", proxy)
}

pub(crate) fn install_authoring_inputs(lua: &Lua, inputs: JsonValue) -> mlua::Result<Table> {
    let JsonValue::Object(values) = inputs else {
        return Err(mlua::Error::RuntimeError(
            "LOOM.LUA.INPUT.OBJECT_REQUIRED: authoring inputs must be one JSON object".to_owned(),
        ));
    };
    let backing = lua.create_table_with_capacity(0, values.len() + 1)?;
    for (key, value) in values {
        backing.raw_set(key, from_json(lua, value, 0)?)?;
    }
    install_helpers(lua, &backing)?;
    let environment = lua.create_table()?;
    let metatable = lua.create_table()?;
    metatable.set("__index", backing)?;
    metatable.set(
        "__newindex",
        lua.create_function(|_, (_table, _key, _value): (Table, Value, Value)| {
            Err::<(), _>(mlua::Error::RuntimeError(
                "LOOM.LUA.ENVIRONMENT.WRITE_REJECTED: authoring globals are read-only".to_owned(),
            ))
        })?,
    )?;
    environment.set_metatable(Some(metatable))?;
    Ok(environment)
}

fn from_json(lua: &Lua, value: JsonValue, depth: usize) -> mlua::Result<Value> {
    if depth > MAX_OUTPUT_DEPTH {
        return Err(mlua::Error::RuntimeError(
            "LOOM.LUA.INPUT.TOO_DEEP: authoring input exceeds 64 levels".to_owned(),
        ));
    }
    match value {
        JsonValue::Null => Ok(Value::UserData(lua.create_userdata(JsonNull)?)),
        JsonValue::Bool(value) => Ok(Value::Boolean(value)),
        JsonValue::Number(value) => {
            if let Some(integer) = value.as_i64() {
                Ok(Value::Integer(integer))
            } else if value.as_u64().is_some() {
                Err(mlua::Error::RuntimeError(
                    "LOOM.LUA.INPUT.INTEGER_OUT_OF_RANGE: integer exceeds signed 64-bit range"
                        .to_owned(),
                ))
            } else {
                Err(mlua::Error::RuntimeError(
                    "LOOM.LUA.INPUT.DECIMAL_UNSUPPORTED: decimal input is not supported without rounding".to_owned(),
                ))
            }
        }
        JsonValue::String(value) => lua.create_string(value).map(Value::String),
        JsonValue::Array(values) => {
            let table = lua.create_table_with_capacity(values.len(), 0)?;
            for (index, value) in values.into_iter().enumerate() {
                table.raw_set(index + 1, from_json(lua, value, depth + 1)?)?;
            }
            mark_table(lua, &table, "array")?;
            Ok(Value::Table(table))
        }
        JsonValue::Object(values) => {
            let table = lua.create_table_with_capacity(0, values.len())?;
            for (key, value) in values {
                table.raw_set(key, from_json(lua, value, depth + 1)?)?;
            }
            mark_table(lua, &table, "object")?;
            Ok(Value::Table(table))
        }
    }
}

fn mark_table(lua: &Lua, table: &Table, kind: &str) -> mlua::Result<()> {
    let metatable = lua.create_table()?;
    metatable.set(TABLE_KIND_KEY, kind)?;
    metatable.set("__metatable", "TechneLoomTableV1")?;
    table.set_metatable(Some(metatable))
}

pub(crate) fn to_json(value: Value) -> Result<JsonValue, String> {
    let mut ancestors = HashSet::new();
    let result = to_json_inner(value, 0, &mut ancestors)?;
    let encoded =
        serde_json::to_vec(&result).map_err(|error| format!("LOOM.LUA.OUTPUT.JSON: {error}"))?;
    if encoded.len() > MAX_OUTPUT_BYTES {
        return Err(format!(
            "LOOM.LUA.OUTPUT.RESOURCE_LIMIT: serialized output exceeds {MAX_OUTPUT_BYTES} bytes"
        ));
    }
    Ok(result)
}

fn to_json_inner(
    value: Value,
    depth: usize,
    ancestors: &mut HashSet<usize>,
) -> Result<JsonValue, String> {
    if depth > MAX_OUTPUT_DEPTH {
        return Err("LOOM.LUA.OUTPUT.TOO_DEEP: output exceeds 64 levels".to_owned());
    }
    match value {
        Value::Nil => Ok(JsonValue::Null),
        Value::Boolean(value) => Ok(JsonValue::Bool(value)),
        Value::Integer(value) => Ok(JsonValue::Number(Number::from(value))),
        Value::Number(value) => Number::from_f64(value)
            .map(JsonValue::Number)
            .ok_or_else(|| "LOOM.LUA.OUTPUT.NUMBER_INVALID: non-finite numbers are not JSON".to_owned()),
        Value::String(value) => value
            .to_str()
            .map(|value| JsonValue::String(value.to_owned()))
            .map_err(|error| format!("LOOM.LUA.OUTPUT.INVALID_UTF8: {error}")),
        Value::UserData(value) if value.is::<JsonNull>() => Ok(JsonValue::Null),
        Value::Table(table) => table_to_json(table, depth, ancestors),
        _ => Err("LOOM.LUA.OUTPUT.VALUE_UNSUPPORTED: output contains a function, userdata, thread, or unsupported value".to_owned()),
    }
}

fn table_to_json(
    table: Table,
    depth: usize,
    ancestors: &mut HashSet<usize>,
) -> Result<JsonValue, String> {
    let pointer = table.to_pointer() as usize;
    if !ancestors.insert(pointer) {
        return Err("LOOM.LUA.OUTPUT.CYCLE: output tables cannot contain cycles".to_owned());
    }
    let metatable = table.metatable().ok_or_else(|| {
        "LOOM.LUA.OUTPUT.TABLE_KIND_REQUIRED: use loom.object(table) or loom.array(table)"
            .to_owned()
    })?;
    let kind = metatable.get::<String>(TABLE_KIND_KEY).map_err(|_| {
        "LOOM.LUA.OUTPUT.TABLE_KIND_REQUIRED: use loom.object(table) or loom.array(table)"
            .to_owned()
    })?;
    let entries = table
        .pairs::<Value, Value>()
        .collect::<mlua::Result<Vec<_>>>()
        .map_err(|error| format!("LOOM.LUA.OUTPUT.TABLE_READ: {error}"))?;
    let result = match kind.as_str() {
        "object" => {
            let mut object = Map::new();
            for (key, value) in entries {
                let Value::String(key) = key else {
                    return Err(
                        "LOOM.LUA.OUTPUT.OBJECT_KEY_INVALID: object table keys must be strings"
                            .to_owned(),
                    );
                };
                let key = key
                    .to_str()
                    .map_err(|error| format!("LOOM.LUA.OUTPUT.INVALID_UTF8: {error}"))?
                    .to_owned();
                let value = to_json_inner(value, depth + 1, ancestors)?;
                object.insert(key, value);
            }
            JsonValue::Object(object)
        }
        "array" => {
            let mut array = BTreeMap::new();
            for (key, value) in entries {
                let Value::Integer(index) = key else {
                    return Err("LOOM.LUA.OUTPUT.ARRAY_KEY_INVALID: array table keys must be positive integers".to_owned());
                };
                if index < 1 {
                    return Err(
                        "LOOM.LUA.OUTPUT.ARRAY_KEY_INVALID: array table keys must start at 1"
                            .to_owned(),
                    );
                }
                array.insert(index as usize, value);
            }
            if array.keys().copied().ne(1..=array.len()) {
                return Err(
                    "LOOM.LUA.OUTPUT.ARRAY_SPARSE: array table keys must be contiguous from 1"
                        .to_owned(),
                );
            }
            JsonValue::Array(
                array
                    .into_values()
                    .map(|value| to_json_inner(value, depth + 1, ancestors))
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        _ => {
            return Err("LOOM.LUA.OUTPUT.TABLE_KIND_INVALID: unknown Loom table marker".to_owned());
        }
    };
    ancestors.remove(&pointer);
    Ok(result)
}
