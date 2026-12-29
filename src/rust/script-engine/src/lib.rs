//! Shared Lua 5.4 engine foundation.
//!
//! Each compile/evaluation creates a fresh Lua state. The crate exposes no I/O,
//! process, network, or persistence capability. Resource quotas and the stable
//! cross-host feedback ABI are added in later R03 slices.

use mlua::chunk::ChunkMode;
use mlua::{HookTriggers, Lua, LuaOptions, StdLib, Value, VmState};
use std::cell::Cell;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub mod admission;
mod context;
pub mod decisions;
pub mod diagnostic;
mod ffi;
pub mod handoff_policy;
pub mod journal;
mod json_value;
mod predicate_types;
pub mod workflow_output;
pub mod workflow_policy;
pub use context::{ContextCatalog, ContextError, FieldKind, FieldSpec, parse_context_json};
pub use predicate_types::context_capabilities;

const HOOK_INTERVAL: u32 = 1_000;
const MAX_COMPILE_SOURCE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct EvalLimits {
    pub source_bytes_limit: usize,
    pub context_bytes_limit: usize,
    pub memory_bytes: usize,
    pub instruction_limit: usize,
    pub timeout: Duration,
}

impl Default for EvalLimits {
    fn default() -> Self {
        Self {
            source_bytes_limit: 256 * 1024,
            context_bytes_limit: 1024 * 1024,
            memory_bytes: 8 * 1024 * 1024,
            instruction_limit: 1_000_000,
            timeout: Duration::from_millis(250),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptError {
    InvalidUtf8,
    BinaryChunkRejected,
    UndeclaredField(String),
    Syntax(String),
    PredicateType(String),
    Evaluation(String),
    NonBooleanResult,
    ResourceLimit(String),
    Cancelled,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUtf8 => write!(f, "LOOM.LUA.SOURCE.INVALID_UTF8: source must be UTF-8"),
            Self::BinaryChunkRejected => write!(
                f,
                "LOOM.LUA.SOURCE.BINARY_REJECTED: binary Lua chunks are not accepted"
            ),
            Self::UndeclaredField(path) => write!(f, "LOOM.LUA.CONTEXT.FIELD_UNDECLARED: {path}"),
            Self::Syntax(message) => write!(f, "LOOM.LUA.COMPILE.SYNTAX: {message}"),
            Self::PredicateType(message) => write!(f, "LOOM.LUA.EXPR.TYPE_MISMATCH: {message}"),
            Self::Evaluation(message) => write!(f, "LOOM.LUA.RUNTIME.ERROR: {message}"),
            Self::NonBooleanResult => write!(
                f,
                "LOOM.LUA.EXPR.NON_BOOLEAN: expression must return exactly one boolean"
            ),
            Self::ResourceLimit(message) => {
                write!(f, "LOOM.LUA.RUNTIME.RESOURCE_LIMIT: {message}")
            }
            Self::Cancelled => write!(f, "LOOM.LUA.RUNTIME.CANCELLED: evaluation cancelled"),
        }
    }
}

impl std::error::Error for ScriptError {}

fn new_state() -> Result<Lua, ScriptError> {
    Lua::new_with(StdLib::NONE, LuaOptions::default())
        .map_err(|error| ScriptError::Evaluation(error.to_string()))
}

/// Parse a UTF-8 Lua source chunk as text without executing it.
pub fn compile_source(source: &[u8]) -> Result<(), ScriptError> {
    compile_checked(source, None).map(|_| ())
}

/// Compile a workflow predicate against its owning catalog on either host.
pub fn compile_predicate(source: &[u8], catalog: &ContextCatalog) -> Result<(), ScriptError> {
    compile_checked(source, Some(catalog)).map(|_| ())
}

/// New generated predicates state their expectation explicitly. Existing
/// reviewed predicates can still use the original compile_predicate API.
pub fn compile_decision(source: &[u8], catalog: &ContextCatalog) -> Result<(), ScriptError> {
    compile_checked(source, Some(catalog))?.ok_or_else(|| {
        ScriptError::PredicateType(
            "Expected return (<boolean expression>) == true or == false".into(),
        )
    })?;
    Ok(())
}

fn check_reads(text: &str, catalog: &ContextCatalog) -> Result<(), ScriptError> {
    for (method, path) in predicate_types::static_reads(text) {
        let spec = catalog
            .field_spec(&path)
            .ok_or_else(|| ScriptError::UndeclaredField(path.clone()))?;
        let valid = match method.as_str() {
            "text" => matches!(
                spec.kind,
                FieldKind::Boolean | FieldKind::Integer | FieldKind::String
            ),
            "integer" => matches!(spec.kind, FieldKind::Integer | FieldKind::String),
            "bool" => matches!(spec.kind, FieldKind::Boolean | FieldKind::String),
            _ => true,
        };
        if !valid {
            return Err(ScriptError::PredicateType(format!(
                "ctx:{method} cannot read {path} declared as {:?}",
                spec.kind
            )));
        }
    }
    Ok(())
}

fn compile_checked(
    source: &[u8],
    catalog: Option<&ContextCatalog>,
) -> Result<Option<predicate_types::Decision>, ScriptError> {
    if source.len() > MAX_COMPILE_SOURCE_BYTES {
        return Err(ScriptError::ResourceLimit(
            "source input exceeds configured byte limit".to_owned(),
        ));
    }
    if source.starts_with(b"\x1bLua") {
        return Err(ScriptError::BinaryChunkRejected);
    }
    let text = std::str::from_utf8(source).map_err(|_| ScriptError::InvalidUtf8)?;
    let lua = new_state()?;
    lua.load(text)
        .set_name("loom-expression")
        .set_mode(ChunkMode::Text)
        .into_function()
        .map_err(|error| ScriptError::Syntax(error.to_string()))?;
    if let Some(fields) = catalog {
        check_reads(text, fields)?;
    }
    predicate_types::check_with_catalog(text, catalog)
}

/// Evaluate one trusted predicate in a fresh state and require a strict bool.
pub fn eval_bool(source: &str) -> Result<bool, ScriptError> {
    eval_bool_with_limits(source, EvalLimits::default())
}

/// Evaluate a predicate with read-only, catalog-checked context access.
pub fn eval_bool_with_context(
    source: &str,
    catalog: ContextCatalog,
    context_json: &str,
    limits: EvalLimits,
) -> Result<bool, ScriptError> {
    if context_json.len() > limits.context_bytes_limit {
        return Err(ScriptError::ResourceLimit(
            "context input exceeds configured byte limit".to_owned(),
        ));
    }
    let context = parse_context_json(context_json)
        .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.CONTEXT.JSON: {error}")))?;
    eval_value_inner(
        source,
        limits,
        Some((catalog, context)),
        None,
        None,
        false,
        expect_boolean,
    )
}

/// Evaluate a context-backed predicate and poll caller cancellation from the Lua instruction hook.
pub fn eval_bool_with_context_cancelled<F>(
    source: &str,
    catalog: ContextCatalog,
    context_json: &str,
    limits: EvalLimits,
    is_cancelled: F,
) -> Result<bool, ScriptError>
where
    F: Fn() -> bool + 'static,
{
    if context_json.len() > limits.context_bytes_limit {
        return Err(ScriptError::ResourceLimit(
            "context input exceeds configured byte limit".to_owned(),
        ));
    }
    let context = parse_context_json(context_json)
        .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.CONTEXT.JSON: {error}")))?;
    eval_value_inner(
        source,
        limits,
        Some((catalog, context)),
        None,
        Some(Box::new(is_cancelled)),
        false,
        expect_boolean,
    )
}

/// Evaluate a predicate with state-local memory, instruction and wall-clock limits.
pub fn eval_bool_with_limits(source: &str, limits: EvalLimits) -> Result<bool, ScriptError> {
    eval_value_inner(source, limits, None, None, None, false, expect_boolean)
}

fn expect_boolean(value: Value) -> Result<bool, ScriptError> {
    match value {
        Value::Boolean(result) => Ok(result),
        _ => Err(ScriptError::NonBooleanResult),
    }
}

/// Evaluate a builder/editor table with explicit object, array and null markers and canonical JSON output.
pub fn eval_json_with_context(
    source: &str,
    catalog: ContextCatalog,
    context_json: &str,
    limits: EvalLimits,
) -> Result<String, ScriptError> {
    eval_json_with_context_controlled(source, catalog, context_json, limits, None)
}

pub fn eval_json_with_context_cancelled<F>(
    source: &str,
    catalog: ContextCatalog,
    context_json: &str,
    limits: EvalLimits,
    is_cancelled: F,
) -> Result<String, ScriptError>
where
    F: Fn() -> bool + 'static,
{
    eval_json_with_context_controlled(
        source,
        catalog,
        context_json,
        limits,
        Some(Box::new(is_cancelled)),
    )
}

fn eval_json_with_context_controlled(
    source: &str,
    catalog: ContextCatalog,
    context_json: &str,
    limits: EvalLimits,
    cancellation: Option<Box<dyn Fn() -> bool>>,
) -> Result<String, ScriptError> {
    if context_json.len() > limits.context_bytes_limit {
        return Err(ScriptError::ResourceLimit(
            "context input exceeds configured byte limit".to_owned(),
        ));
    }
    let context = parse_context_json(context_json)
        .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.CONTEXT.JSON: {error}")))?;
    eval_value_inner(
        source,
        limits,
        Some((catalog, context)),
        None,
        cancellation,
        true,
        |value| {
            let json = json_value::to_json(value).map_err(ScriptError::Evaluation)?;
            serde_json::to_string(&json)
                .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.OUTPUT.JSON: {error}")))
        },
    )
}

/// Evaluate Build/Edit/Verify source with a bounded structured JSON argument object.
/// Inputs are copied into a fresh Lua state and recursively marked as Loom objects/arrays.
pub fn eval_authoring_json(
    source: &str,
    inputs_json: &str,
    limits: EvalLimits,
) -> Result<String, ScriptError> {
    eval_authoring_json_controlled(source, inputs_json, limits, None)
}

pub fn eval_authoring_json_cancelled<F>(
    source: &str,
    inputs_json: &str,
    limits: EvalLimits,
    is_cancelled: F,
) -> Result<String, ScriptError>
where
    F: Fn() -> bool + 'static,
{
    eval_authoring_json_controlled(source, inputs_json, limits, Some(Box::new(is_cancelled)))
}

fn eval_authoring_json_controlled(
    source: &str,
    inputs_json: &str,
    limits: EvalLimits,
    cancellation: Option<Box<dyn Fn() -> bool>>,
) -> Result<String, ScriptError> {
    if inputs_json.len() > limits.context_bytes_limit {
        return Err(ScriptError::ResourceLimit(
            "authoring input exceeds configured byte limit".to_owned(),
        ));
    }
    let inputs = serde_json::from_str::<serde_json::Value>(inputs_json)
        .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.INPUT.JSON: {error}")))?;
    eval_value_inner(
        source,
        limits,
        None,
        Some(inputs),
        cancellation,
        true,
        |value| {
            let json = json_value::to_json(value).map_err(ScriptError::Evaluation)?;
            serde_json::to_string(&json)
                .map_err(|error| ScriptError::Evaluation(format!("LOOM.LUA.OUTPUT.JSON: {error}")))
        },
    )
}

fn eval_value_inner<T>(
    source: &str,
    limits: EvalLimits,
    context: Option<(ContextCatalog, serde_json::Value)>,
    authoring_inputs: Option<serde_json::Value>,
    cancellation: Option<Box<dyn Fn() -> bool>>,
    authoring: bool,
    convert: impl FnOnce(Value) -> Result<T, ScriptError>,
) -> Result<T, ScriptError> {
    if source.len() > limits.source_bytes_limit {
        return Err(ScriptError::ResourceLimit(
            "source input exceeds configured byte limit".to_owned(),
        ));
    }
    if limits.source_bytes_limit == 0
        || limits.context_bytes_limit == 0
        || limits.memory_bytes == 0
        || limits.instruction_limit == 0
        || limits.timeout.is_zero()
    {
        return Err(ScriptError::ResourceLimit(
            "all execution limits must be positive".to_owned(),
        ));
    }
    let decision = if authoring {
        None
    } else {
        predicate_types::check_with_catalog(source, context.as_ref().map(|(fields, _)| fields))?
    };
    let lua = new_state()?;
    lua.set_memory_limit(limits.memory_bytes)
        .map_err(|error| ScriptError::ResourceLimit(error.to_string()))?;
    let environment = if let Some((catalog, data)) = context {
        catalog
            .validate_data(&data)
            .map_err(|error| ScriptError::Evaluation(error.to_string()))?;
        Some(
            context::install_context(&lua, catalog, data, authoring)
                .map_err(|error| ScriptError::Evaluation(error.to_string()))?,
        )
    } else if authoring_inputs.is_some() {
        Some(
            json_value::install_authoring_inputs(&lua, authoring_inputs.unwrap())
                .map_err(|error| ScriptError::Evaluation(error.to_string()))?,
        )
    } else {
        None
    };
    let instruction_count = Rc::new(Cell::new(0usize));
    let hook_instruction_count = Rc::clone(&instruction_count);
    let cancellation = cancellation;
    let started = Instant::now();
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INTERVAL),
        move |_, _| {
            let instructions = hook_instruction_count
                .get()
                .saturating_add(HOOK_INTERVAL as usize);
            hook_instruction_count.set(instructions);
            if cancellation
                .as_ref()
                .is_some_and(|is_cancelled| is_cancelled())
            {
                return Err(mlua::Error::RuntimeError(
                    "LOOM.LUA.RUNTIME.CANCELLED: evaluation cancelled".to_owned(),
                ));
            }
            if instructions > limits.instruction_limit || started.elapsed() > limits.timeout {
                return Err(mlua::Error::RuntimeError(
                    "configured Lua execution budget exceeded".to_owned(),
                ));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(|error| ScriptError::Evaluation(error.to_string()))?;
    // Lua equality silently turns a wrong type into false. For an explicit
    // decision, validate the original syntax and evaluate its operand once.
    // Keep all return values until the boolean / arity checks have passed.
    let body;
    let executable = if let Some(ref decision) = decision {
        lua.load(source)
            .set_name("loom-expression")
            .set_mode(ChunkMode::Text)
            .into_function()
            .map_err(classify_evaluation_error)?;
        body = format!("return {}", &source[decision.body.clone()]);
        body.as_str()
    } else {
        source
    };
    let chunk = lua.load(executable).set_name("loom-expression");
    let chunk = if let Some(environment) = environment {
        chunk.set_environment(environment)
    } else {
        chunk
    };
    let chunk = chunk.set_mode(ChunkMode::Text);
    if authoring {
        return convert(chunk.eval::<Value>().map_err(classify_evaluation_error)?);
    }
    let mut results = chunk
        .eval::<mlua::MultiValue>()
        .map_err(classify_evaluation_error)?;
    if results.len() != 1 {
        return Err(ScriptError::NonBooleanResult);
    }
    let result = results.pop_front().ok_or(ScriptError::NonBooleanResult)?;
    if let Some(decision) = decision {
        return convert(Value::Boolean(expect_boolean(result)? == decision.expected));
    }
    convert(result)
}

fn classify_evaluation_error(error: mlua::Error) -> ScriptError {
    let message = error.to_string();
    if message.contains("LOOM.LUA.RUNTIME.CANCELLED") {
        ScriptError::Cancelled
    } else if matches!(&error, mlua::Error::MemoryError(_))
        || message.contains("configured Lua execution budget exceeded")
    {
        ScriptError::ResourceLimit(message)
    } else {
        ScriptError::Evaluation(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_text_source() {
        assert_eq!(compile_source(b"return true"), Ok(()));
    }

    #[test]
    fn linked_lua_is_puc_54() {
        // Ask the compiled interpreter itself; this fails if feature selection
        // silently changes the linked engine.
        let lua = Lua::new_with(StdLib::ALL_SAFE, LuaOptions::default()).unwrap();
        let version: String = lua.globals().get("_VERSION").unwrap();
        assert_eq!(version, "Lua 5.4");
    }

    #[test]
    fn syntax_failure_has_source_location() {
        let error = compile_source(b"local = true").unwrap_err().to_string();
        assert!(error.contains("LOOM.LUA.COMPILE.SYNTAX"));
        assert!(
            error.contains(":1:"),
            "missing Lua source location: {error}"
        );
    }

    #[test]
    fn rejects_binary_chunk_signature() {
        assert_eq!(
            compile_source(b"\x1bLua\x54\0"),
            Err(ScriptError::BinaryChunkRejected)
        );
    }

    #[test]
    fn compile_rejects_oversized_source() {
        let source = vec![b' '; MAX_COMPILE_SOURCE_BYTES + 1];
        assert!(
            compile_source(&source)
                .unwrap_err()
                .to_string()
                .contains("RESOURCE_LIMIT")
        );
    }

    #[test]
    fn each_evaluation_has_an_isolated_state() {
        let source = "counter = (counter or 0) + 1; return counter == 1";
        assert_eq!(eval_bool(source), Ok(true));
        assert_eq!(eval_bool(source), Ok(true));
    }

    #[test]
    fn predicate_must_return_a_boolean() {
        assert_eq!(
            eval_bool("return 'yes'"),
            Err(ScriptError::NonBooleanResult)
        );
        assert_eq!(eval_bool("return 1"), Err(ScriptError::NonBooleanResult));
    }

    #[test]
    fn predicate_reads_only_catalogued_typed_context() {
        let catalog = ContextCatalog::new([FieldSpec {
            path: "caller.enabled".to_owned(),
            kind: FieldKind::Boolean,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        let result = eval_bool_with_context(
            "return ctx:has('caller.enabled') and ctx:get('caller.enabled') == false",
            catalog.clone(),
            r#"{"caller":{"enabled":false}}"#,
            EvalLimits::default(),
        );
        assert_eq!(result, Ok(true));
        let error = eval_bool_with_context(
            "return ctx:get('caller.other') == nil",
            catalog,
            r#"{"caller":{"enabled":false}}"#,
            EvalLimits::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("LOOM.LUA.CONTEXT.UNKNOWN_PATH"));
    }

    #[test]
    fn invalid_context_is_rejected_before_script_execution() {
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
        let error = eval_bool_with_context(
            "return true",
            catalog,
            r#"{"payload":{"name":"ok","private":"hidden"}}"#,
            EvalLimits::default(),
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("LOOM.LUA.CONTEXT.UNKNOWN_PATH: payload.private"));
    }

    #[test]
    fn instruction_budget_stops_an_infinite_loop_and_state_is_discarded() {
        let limits = EvalLimits {
            memory_bytes: 8 * 1024 * 1024,
            instruction_limit: 10_000,
            timeout: Duration::from_secs(1),
            ..EvalLimits::default()
        };
        let error = eval_bool_with_limits("while true do end; return true", limits).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("LOOM.LUA.RUNTIME.RESOURCE_LIMIT")
        );
        assert_eq!(eval_bool("return true"), Ok(true));
    }

    #[test]
    fn context_enabled_evaluation_keeps_instruction_budget() {
        let catalog = ContextCatalog::new([]).unwrap();
        let result = eval_bool_with_context(
            "while true do end; return true",
            catalog,
            "{}",
            EvalLimits {
                instruction_limit: 10_000,
                ..EvalLimits::default()
            },
        );
        assert!(matches!(result, Err(ScriptError::ResourceLimit(_))));
    }

    #[test]
    fn authoring_tables_serialize_with_explicit_object_array_and_null_types() {
        let catalog = ContextCatalog::new([]).unwrap();
        let json = eval_json_with_context(
            "return loom.object({active=false, none=loom.null, items=loom.array({'a','b'}), empty=loom.array({})})",
            catalog,
            "{}",
            EvalLimits::default(),
        )
        .unwrap();
        assert_eq!(
            json,
            r#"{"active":false,"empty":[],"items":["a","b"],"none":null}"#
        );
    }

    #[test]
    fn authoring_json_inputs_support_nested_objects_arrays_null_and_false() {
        let inputs = r#"{"workflow":{"instanceId":"wf.input","context":{"enabled":false,"optional":null},"history":[{"nodeId":"state.start"}]}}"#;
        let result = eval_authoring_json(
            "return loom.object({instanceId=workflow.instanceId, enabled=workflow.context.enabled, optional=workflow.context.optional, history=workflow.history})",
            inputs,
            EvalLimits::default(),
        )
        .unwrap();

        assert_eq!(
            result,
            r#"{"enabled":false,"history":[{"nodeId":"state.start"}],"instanceId":"wf.input","optional":null}"#
        );
    }

    #[test]
    fn authoring_json_inputs_reject_decimal_values_without_rounding() {
        let error = eval_authoring_json(
            "return loom.object({ok=true})",
            r#"{"input":{"score":1.5}}"#,
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("LOOM.LUA.INPUT.DECIMAL_UNSUPPORTED")
        );
    }

    #[test]
    fn authoring_input_tables_are_private_copies_and_globals_are_read_only() {
        let result = eval_authoring_json(
            "workflow.items[1].name = 'changed'; return loom.object({name=workflow.items[1].name, copied=workflow.items[2].name})",
            r#"{"workflow":{"items":[{"name":"first"},{"name":"second"}]}}"#,
            EvalLimits::default(),
        )
        .unwrap();
        assert_eq!(result, r#"{"copied":"second","name":"changed"}"#);

        let error = eval_authoring_json(
            "workflow = {}; return loom.object({})",
            r#"{"workflow":{}}"#,
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("LOOM.LUA.ENVIRONMENT.WRITE_REJECTED")
        );
    }

    #[test]
    fn authoring_output_rejects_unmarked_cycles_and_sparse_arrays() {
        let catalog = ContextCatalog::new([]).unwrap();
        let unmarked =
            eval_json_with_context("return {}", catalog.clone(), "{}", EvalLimits::default())
                .unwrap_err();
        assert!(unmarked.to_string().contains("TABLE_KIND_REQUIRED"));

        let cycle = eval_json_with_context(
            "local value=loom.object({}); value.self=value; return value",
            catalog.clone(),
            "{}",
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(cycle.to_string().contains("OUTPUT.CYCLE"));

        let sparse = eval_json_with_context(
            "return loom.array({[1]='a',[3]='c'})",
            catalog,
            "{}",
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(sparse.to_string().contains("ARRAY_SPARSE"));
    }

    #[test]
    fn authoring_output_rejects_invalid_keys_and_non_finite_numbers() {
        let catalog = ContextCatalog::new([]).unwrap();
        let invalid_key = eval_json_with_context(
            "return loom.object({[1]='not-an-object-key'})",
            catalog.clone(),
            "{}",
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(invalid_key.to_string().contains("OBJECT_KEY_INVALID"));

        let non_finite = eval_json_with_context(
            "return loom.object({value=0/0})",
            catalog.clone(),
            "{}",
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(non_finite.to_string().contains("NUMBER_INVALID"));

        let helper_write = eval_json_with_context(
            "loom.array=nil; return loom.object({})",
            catalog,
            "{}",
            EvalLimits::default(),
        )
        .unwrap_err();
        assert!(
            helper_write
                .to_string()
                .contains("ENVIRONMENT.WRITE_REJECTED")
        );
    }

    #[test]
    fn memory_budget_rejects_growth_and_state_is_discarded() {
        let limits = EvalLimits {
            memory_bytes: 128 * 1024,
            instruction_limit: 1_000_000,
            timeout: Duration::from_secs(1),
            ..EvalLimits::default()
        };
        let error = eval_bool_with_limits(
            "local values = {}; for i = 1, 1000000 do values[i] = i end; return true",
            limits,
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("LOOM.LUA.RUNTIME.RESOURCE_LIMIT")
        );
        assert_eq!(eval_bool("return true"), Ok(true));
    }

    #[test]
    fn source_and_context_byte_limits_reject_oversized_inputs() {
        let source_limits = EvalLimits {
            source_bytes_limit: 8,
            ..EvalLimits::default()
        };
        assert!(
            eval_bool_with_limits("return true", source_limits)
                .unwrap_err()
                .to_string()
                .contains("RESOURCE_LIMIT")
        );

        let context_limits = EvalLimits {
            context_bytes_limit: 8,
            ..EvalLimits::default()
        };
        let catalog = ContextCatalog::new([FieldSpec {
            path: "ready".to_owned(),
            kind: FieldKind::Boolean,
            nullable: false,
            item_kind: None,
        }])
        .unwrap();
        assert!(
            eval_bool_with_context("return true", catalog, r#"{"ready":true}"#, context_limits,)
                .unwrap_err()
                .to_string()
                .contains("RESOURCE_LIMIT")
        );
    }
}
