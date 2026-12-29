//! Versioned caller-buffer C ABI. No pointer returned by Rust crosses this ABI.

use crate::{
    ContextCatalog, ScriptError, compile_source, eval_bool, eval_bool_with_context,
    eval_json_with_context,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;
use std::sync::atomic::{AtomicU8, Ordering};

pub const ABI_VERSION: u32 = 1;
pub const STATUS_OK: i32 = 0;
pub const STATUS_INVALID_ARGUMENT: i32 = 1;
pub const STATUS_SCRIPT_ERROR: i32 = 2;
pub const STATUS_PANIC: i32 = 3;
pub const STATUS_OUTPUT_BUFFER_TOO_SMALL: i32 = 4;

/// Initialize one caller-owned, byte-sized cancellation flag for cancellable ABI calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_cancel_flag_init_v1(flag_ptr: *mut u8) -> i32 {
    if flag_ptr.is_null() {
        return STATUS_INVALID_ARGUMENT;
    }
    unsafe { flag_ptr.cast::<AtomicU8>().write(AtomicU8::new(0)) };
    STATUS_OK
}

/// Request cancellation on an initialized caller-owned flag.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_cancel_flag_request_v1(flag_ptr: *mut u8) -> i32 {
    if flag_ptr.is_null() {
        return STATUS_INVALID_ARGUMENT;
    }
    unsafe { &*flag_ptr.cast::<AtomicU8>() }.store(1, Ordering::Release);
    STATUS_OK
}

#[unsafe(no_mangle)]
pub extern "C" fn loom_lua_abi_version() -> u32 {
    ABI_VERSION
}

/// Export the immutable workflow projections as UTF-8 JSON.
///
/// # Safety
/// The caller provides an aligned, writable length and a non-overlapping
/// writable buffer of the supplied size. No pointer is retained.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_workflow_output_catalog_v1(
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        write_catalog(
            output_ptr,
            output_capacity,
            output_len_ptr,
            crate::workflow_output::catalog_v1,
        )
    }
}

/// Export the Rust workflow policies as UTF-8 JSON.
///
/// # Safety
/// The output and length must satisfy the same contract as loom_workflow_output_catalog_v1.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_workflow_policy_catalog_v1(
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        write_catalog(
            output_ptr,
            output_capacity,
            output_len_ptr,
            crate::workflow_policy::catalog_v1,
        )
    }
}

unsafe fn write_catalog(
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
    catalog: fn() -> String,
) -> i32 {
    if output_len_ptr.is_null() || output_capacity > isize::MAX as usize {
        return STATUS_INVALID_ARGUMENT;
    }
    catch_unwind(|| {
        let Ok(output) = (unsafe { output_slice(output_ptr, output_capacity) }) else {
            return STATUS_INVALID_ARGUMENT;
        };
        let json = catalog();
        unsafe { output_len_ptr.write(json.len()) };
        if output.len() < json.len() {
            return STATUS_OUTPUT_BUFFER_TOO_SMALL;
        }
        output[..json.len()].copy_from_slice(json.as_bytes());
        STATUS_OK
    })
    .unwrap_or(STATUS_PANIC)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_compile_v1(
    source_ptr: *const u8,
    source_len: usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        compile_ffi(
            source_ptr,
            source_len,
            None,
            error_ptr,
            error_capacity,
            error_len_ptr,
        )
    }
}

/// Catalog-aware companion. The original ABI remains available for syntax-only callers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_compile_context_v1(
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        compile_ffi(
            source_ptr,
            source_len,
            Some((catalog_ptr, catalog_len)),
            error_ptr,
            error_capacity,
            error_len_ptr,
        )
    }
}

unsafe fn compile_ffi(
    source_ptr: *const u8,
    source_len: usize,
    fields: Option<(*const u8, usize)>,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: pointer validity for the supplied lengths is the caller's ABI
        // obligation. Null and length pairs are checked before slice creation.
        let source = unsafe { input_slice(source_ptr, source_len)? };
        let error = unsafe { output_slice(error_ptr, error_capacity)? };
        if error_len_ptr.is_null() {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        let compiled = if let Some((ptr, len)) = fields {
            let data = unsafe { input_slice(ptr, len)? };
            std::str::from_utf8(data)
                .map_err(|_| ScriptError::InvalidUtf8)
                .and_then(|text| {
                    ContextCatalog::from_json(text)
                        .map_err(|e| ScriptError::Evaluation(e.to_string()))
                })
                .and_then(|catalog| crate::compile_predicate(source, &catalog))
        } else {
            compile_source(source)
        };
        match compiled {
            Ok(()) => {
                unsafe { write_error(error, error_len_ptr, None) };
                Ok(())
            }
            Err(script_error) => {
                unsafe { write_error(error, error_len_ptr, Some(script_error)) };
                Err(STATUS_SCRIPT_ERROR)
            }
        }
    }));
    match result {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_bool_v1(
    source_ptr: *const u8,
    source_len: usize,
    result_ptr: *mut u8,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let source = unsafe { input_slice(source_ptr, source_len)? };
        if result_ptr.is_null() || error_len_ptr.is_null() {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        let error = unsafe { output_slice(error_ptr, error_capacity)? };
        let evaluation = std::str::from_utf8(source)
            .map_err(|_| ScriptError::InvalidUtf8)
            .and_then(eval_bool);
        match evaluation {
            Ok(value) => {
                unsafe { result_ptr.write(u8::from(value)) };
                unsafe { write_error(error, error_len_ptr, None) };
                Ok(())
            }
            Err(script_error) => {
                unsafe { write_error(error, error_len_ptr, Some(script_error)) };
                Err(STATUS_SCRIPT_ERROR)
            }
        }
    }));
    match result {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_context_v1(
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    result_ptr: *mut u8,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        eval_context_v1_impl(
            EvalContextCall {
                source_ptr,
                source_len,
                catalog_ptr,
                catalog_len,
                context_ptr,
                context_len,
                result_ptr,
                error_ptr,
                error_capacity,
                error_len_ptr,
            },
            std::ptr::null(),
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_context_cancellable_v1(
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    cancel_flag_ptr: *const u8,
    result_ptr: *mut u8,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    if cancel_flag_ptr.is_null() {
        return STATUS_INVALID_ARGUMENT;
    }
    unsafe {
        eval_context_v1_impl(
            EvalContextCall {
                source_ptr,
                source_len,
                catalog_ptr,
                catalog_len,
                context_ptr,
                context_len,
                result_ptr,
                error_ptr,
                error_capacity,
                error_len_ptr,
            },
            cancel_flag_ptr,
        )
    }
}

struct EvalContextCall {
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    result_ptr: *mut u8,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
}

unsafe fn eval_context_v1_impl(call: EvalContextCall, cancel_flag_ptr: *const u8) -> i32 {
    let EvalContextCall {
        source_ptr,
        source_len,
        catalog_ptr,
        catalog_len,
        context_ptr,
        context_len,
        result_ptr,
        error_ptr,
        error_capacity,
        error_len_ptr,
    } = call;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let source = unsafe { input_slice(source_ptr, source_len)? };
        let catalog_json = unsafe { input_slice(catalog_ptr, catalog_len)? };
        let context_json = unsafe { input_slice(context_ptr, context_len)? };
        if result_ptr.is_null() || error_len_ptr.is_null() {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        let error = unsafe { output_slice(error_ptr, error_capacity)? };
        let evaluation = (|| {
            if catalog_json.len() > 256 * 1024 {
                return Err(ScriptError::ResourceLimit(
                    "catalog input exceeds configured byte limit".to_owned(),
                ));
            }
            let catalog_json =
                std::str::from_utf8(catalog_json).map_err(|_| ScriptError::InvalidUtf8)?;
            let catalog = ContextCatalog::from_json(catalog_json)
                .map_err(|error| ScriptError::Evaluation(error.to_string()))?;
            let context_json =
                std::str::from_utf8(context_json).map_err(|_| ScriptError::InvalidUtf8)?;
            let source = std::str::from_utf8(source).map_err(|_| ScriptError::InvalidUtf8)?;
            if cancel_flag_ptr.is_null() {
                eval_bool_with_context(source, catalog, context_json, crate::EvalLimits::default())
            } else {
                let flag_address = cancel_flag_ptr as usize;
                crate::eval_bool_with_context_cancelled(
                    source,
                    catalog,
                    context_json,
                    crate::EvalLimits::default(),
                    move || unsafe {
                        (&*(flag_address as *const AtomicU8)).load(Ordering::Acquire) != 0
                    },
                )
            }
        })();
        match evaluation {
            Ok(value) => {
                unsafe { result_ptr.write(u8::from(value)) };
                unsafe { write_error(error, error_len_ptr, None) };
                Ok(())
            }
            Err(script_error) => {
                unsafe { write_error(error, error_len_ptr, Some(script_error)) };
                Err(STATUS_SCRIPT_ERROR)
            }
        }
    }));
    match result {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_context_json_v1(
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    unsafe {
        eval_context_json_v1_impl(
            JsonEvalCall {
                source_ptr,
                source_len,
                catalog_ptr,
                catalog_len,
                context_ptr,
                context_len,
                output_ptr,
                output_capacity,
                output_len_ptr,
                error_ptr,
                error_capacity,
                error_len_ptr,
            },
            std::ptr::null(),
        )
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_context_json_cancellable_v1(
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    cancel_flag_ptr: *const u8,
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    if cancel_flag_ptr.is_null() {
        return STATUS_INVALID_ARGUMENT;
    }
    unsafe {
        eval_context_json_v1_impl(
            JsonEvalCall {
                source_ptr,
                source_len,
                catalog_ptr,
                catalog_len,
                context_ptr,
                context_len,
                output_ptr,
                output_capacity,
                output_len_ptr,
                error_ptr,
                error_capacity,
                error_len_ptr,
            },
            cancel_flag_ptr,
        )
    }
}

/// Evaluate an authoring script with structured object/array inputs and caller-owned output buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_eval_authoring_json_cancellable_v1(
    source_ptr: *const u8,
    source_len: usize,
    inputs_ptr: *const u8,
    inputs_len: usize,
    cancel_flag_ptr: *const u8,
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
) -> i32 {
    if cancel_flag_ptr.is_null() {
        return STATUS_INVALID_ARGUMENT;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let source = unsafe { input_slice(source_ptr, source_len)? };
        let inputs = unsafe { input_slice(inputs_ptr, inputs_len)? };
        if output_len_ptr.is_null() || error_len_ptr.is_null() {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        let output = unsafe { output_slice(output_ptr, output_capacity)? };
        let error = unsafe { output_slice(error_ptr, error_capacity)? };
        let evaluation = (|| {
            let source = std::str::from_utf8(source).map_err(|_| ScriptError::InvalidUtf8)?;
            let inputs = std::str::from_utf8(inputs).map_err(|_| ScriptError::InvalidUtf8)?;
            let flag_address = cancel_flag_ptr as usize;
            crate::eval_authoring_json_cancelled(
                source,
                inputs,
                crate::EvalLimits::default(),
                move || unsafe {
                    (&*(flag_address as *const AtomicU8)).load(Ordering::Acquire) != 0
                },
            )
        })();
        match evaluation {
            Ok(json) => {
                let bytes = json.as_bytes();
                unsafe { output_len_ptr.write(bytes.len()) };
                if bytes.len() > output.len() {
                    unsafe {
                        write_error(
                            error,
                            error_len_ptr,
                            Some(ScriptError::ResourceLimit(format!(
                                "LOOM.LUA.ABI.OUTPUT_BUFFER_TOO_SMALL: need {} bytes, received {}",
                                bytes.len(),
                                output.len()
                            ))),
                        )
                    };
                    Err(STATUS_OUTPUT_BUFFER_TOO_SMALL)
                } else {
                    output[..bytes.len()].copy_from_slice(bytes);
                    unsafe { write_error(error, error_len_ptr, None) };
                    Ok(())
                }
            }
            Err(script_error) => {
                unsafe { output_len_ptr.write(0) };
                unsafe { write_error(error, error_len_ptr, Some(script_error)) };
                Err(STATUS_SCRIPT_ERROR)
            }
        }
    }));
    match result {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

struct JsonEvalCall {
    source_ptr: *const u8,
    source_len: usize,
    catalog_ptr: *const u8,
    catalog_len: usize,
    context_ptr: *const u8,
    context_len: usize,
    output_ptr: *mut u8,
    output_capacity: usize,
    output_len_ptr: *mut usize,
    error_ptr: *mut u8,
    error_capacity: usize,
    error_len_ptr: *mut usize,
}

unsafe fn eval_context_json_v1_impl(call: JsonEvalCall, cancel_flag_ptr: *const u8) -> i32 {
    let JsonEvalCall {
        source_ptr,
        source_len,
        catalog_ptr,
        catalog_len,
        context_ptr,
        context_len,
        output_ptr,
        output_capacity,
        output_len_ptr,
        error_ptr,
        error_capacity,
        error_len_ptr,
    } = call;
    let result = catch_unwind(AssertUnwindSafe(|| {
        let source = unsafe { input_slice(source_ptr, source_len)? };
        let catalog_json = unsafe { input_slice(catalog_ptr, catalog_len)? };
        let context_json = unsafe { input_slice(context_ptr, context_len)? };
        if output_len_ptr.is_null() || error_len_ptr.is_null() {
            return Err(STATUS_INVALID_ARGUMENT);
        }
        let output = unsafe { output_slice(output_ptr, output_capacity)? };
        let error = unsafe { output_slice(error_ptr, error_capacity)? };
        let evaluation = (|| {
            if catalog_json.len() > 256 * 1024 {
                return Err(ScriptError::ResourceLimit(
                    "catalog input exceeds configured byte limit".to_owned(),
                ));
            }
            let source = std::str::from_utf8(source).map_err(|_| ScriptError::InvalidUtf8)?;
            let catalog_json =
                std::str::from_utf8(catalog_json).map_err(|_| ScriptError::InvalidUtf8)?;
            let catalog = ContextCatalog::from_json(catalog_json)
                .map_err(|error| ScriptError::Evaluation(error.to_string()))?;
            let context_json =
                std::str::from_utf8(context_json).map_err(|_| ScriptError::InvalidUtf8)?;
            if cancel_flag_ptr.is_null() {
                eval_json_with_context(source, catalog, context_json, crate::EvalLimits::default())
            } else {
                let flag_address = cancel_flag_ptr as usize;
                crate::eval_json_with_context_cancelled(
                    source,
                    catalog,
                    context_json,
                    crate::EvalLimits::default(),
                    move || unsafe {
                        (&*(flag_address as *const AtomicU8)).load(Ordering::Acquire) != 0
                    },
                )
            }
        })();
        match evaluation {
            Ok(json) => {
                let bytes = json.as_bytes();
                unsafe { output_len_ptr.write(bytes.len()) };
                if bytes.len() > output.len() {
                    unsafe {
                        write_error(
                            error,
                            error_len_ptr,
                            Some(ScriptError::ResourceLimit(format!(
                                "LOOM.LUA.ABI.OUTPUT_BUFFER_TOO_SMALL: need {} bytes, received {}",
                                bytes.len(),
                                output.len()
                            ))),
                        )
                    };
                    Err(STATUS_OUTPUT_BUFFER_TOO_SMALL)
                } else {
                    output[..bytes.len()].copy_from_slice(bytes);
                    unsafe { write_error(error, error_len_ptr, None) };
                    Ok(())
                }
            }
            Err(script_error) => {
                unsafe { output_len_ptr.write(0) };
                unsafe { write_error(error, error_len_ptr, Some(script_error)) };
                Err(STATUS_SCRIPT_ERROR)
            }
        }
    }));
    match result {
        Ok(Ok(())) => STATUS_OK,
        Ok(Err(status)) => status,
        Err(_) => STATUS_PANIC,
    }
}

unsafe fn input_slice<'a>(ptr: *const u8, len: usize) -> Result<&'a [u8], i32> {
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    Ok(unsafe { slice::from_raw_parts(ptr, len) })
}

unsafe fn output_slice<'a>(ptr: *mut u8, len: usize) -> Result<&'a mut [u8], i32> {
    if len == 0 {
        return Ok(&mut []);
    }
    if ptr.is_null() {
        return Err(STATUS_INVALID_ARGUMENT);
    }
    Ok(unsafe { slice::from_raw_parts_mut(ptr, len) })
}

unsafe fn write_error(buffer: &mut [u8], len_ptr: *mut usize, error: Option<ScriptError>) {
    let text = error.map(|error| error.to_string()).unwrap_or_default();
    unsafe { len_ptr.write(text.len()) };
    let count = buffer.len().min(text.len());
    buffer[..count].copy_from_slice(&text.as_bytes()[..count]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workflow_output_abi_preserves_buffers_and_exports_the_rust_policy() {
        use std::ptr::null_mut;
        let mut len = 0;
        let call =
            |ptr, size, written| unsafe { loom_workflow_output_catalog_v1(ptr, size, written) };
        assert_eq!(call(null_mut(), 0, null_mut()), STATUS_INVALID_ARGUMENT);
        assert_eq!(call(null_mut(), 1, &mut len), STATUS_INVALID_ARGUMENT);
        assert_eq!(
            call(null_mut(), 0, &mut len),
            STATUS_OUTPUT_BUFFER_TOO_SMALL
        );
        let mut output = vec![0xff; len];
        assert_eq!(
            call(output.as_mut_ptr(), len - 1, &mut len),
            STATUS_OUTPUT_BUFFER_TOO_SMALL
        );
        assert!(output.iter().all(|b| *b == 0xff));
        assert_eq!(len, output.len());
        assert_eq!(call(output.as_mut_ptr(), len, &mut len), STATUS_OK);
        assert_eq!(output, crate::workflow_output::catalog_v1().as_bytes());
    }

    #[test]
    fn abi_exposes_version_and_strict_boolean_result() {
        let source = b"return false";
        let mut result = 255u8;
        let mut error = [0u8; 256];
        let mut error_len = usize::MAX;
        let status = unsafe {
            loom_lua_eval_bool_v1(
                source.as_ptr(),
                source.len(),
                &mut result,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(loom_lua_abi_version(), 1);
        assert_eq!(status, STATUS_OK);
        assert_eq!(result, 0);
        assert_eq!(error_len, 0);
    }

    #[test]
    fn abi_reports_errors_into_the_caller_buffer() {
        let source = b"return 1";
        let mut result = 255u8;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_bool_v1(
                source.as_ptr(),
                source.len(),
                &mut result,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.EXPR.NON_BOOLEAN")
        );
    }

    #[test]
    fn compile_abi_returns_script_error_status_for_syntax_failure() {
        let source = b"return )";
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_compile_v1(
                source.as_ptr(),
                source.len(),
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.COMPILE.SYNTAX")
        );
    }

    #[test]
    fn compile_abi_returns_invalid_utf8_as_a_script_error() {
        let source = [0xff];
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_compile_v1(
                source.as_ptr(),
                source.len(),
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.SOURCE.INVALID_UTF8")
        );
    }

    #[test]
    fn abi_reports_full_error_length_when_caller_buffer_is_short() {
        let source = b"return 1";
        let mut result = 255u8;
        let mut error = [0u8; 4];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_bool_v1(
                source.as_ptr(),
                source.len(),
                &mut result,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert_eq!(error, *b"LOOM");
        assert!(error_len > error.len());
    }

    #[test]
    fn abi_supports_concurrent_independent_calls() {
        let workers = (0..8)
            .map(|index| {
                std::thread::spawn(move || {
                    let source = if index % 2 == 0 {
                        b"return true".as_slice()
                    } else {
                        b"return false".as_slice()
                    };
                    let mut result = 255u8;
                    let mut error = [0u8; 64];
                    let mut error_len = 0usize;
                    let status = unsafe {
                        loom_lua_eval_bool_v1(
                            source.as_ptr(),
                            source.len(),
                            &mut result,
                            error.as_mut_ptr(),
                            error.len(),
                            &mut error_len,
                        )
                    };
                    assert_eq!(status, STATUS_OK);
                    assert_eq!(result, u8::from(index % 2 == 0));
                    assert_eq!(error_len, 0);
                })
            })
            .collect::<Vec<_>>();
        for worker in workers {
            worker.join().unwrap();
        }
    }

    #[test]
    fn abi_rejects_null_nonempty_input_and_empty_output_is_valid() {
        let mut error_len = 7usize;
        let status = unsafe {
            loom_lua_compile_v1(std::ptr::null(), 1, std::ptr::null_mut(), 0, &mut error_len)
        };
        assert_eq!(status, STATUS_INVALID_ARGUMENT);
        let empty = b"";
        let status = unsafe {
            loom_lua_compile_v1(empty.as_ptr(), 0, std::ptr::null_mut(), 0, &mut error_len)
        };
        assert_eq!(status, STATUS_OK);
    }

    #[test]
    fn context_abi_uses_the_same_catalog_and_typed_values() {
        let source = b"return (ctx:get('caller.enabled') == false) == true";
        let catalog = br#"[{"path":"caller.enabled","kind":"boolean","nullable":false}]"#;
        let context = br#"{"caller":{"enabled":false}}"#;
        let mut result = 255u8;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_context_v1(
                source.as_ptr(),
                source.len(),
                catalog.as_ptr(),
                catalog.len(),
                context.as_ptr(),
                context.len(),
                &mut result,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_OK);
        assert_eq!(result, 1);
        assert_eq!(error_len, 0);
    }

    #[test]
    fn cancellable_context_abi_stops_when_caller_requests_cancellation() {
        let flag = AtomicU8::new(1);
        let source = b"while true do end; return true";
        let catalog = br#"[]"#;
        let context = br#"{}"#;
        let mut result = 255u8;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_context_cancellable_v1(
                source.as_ptr(),
                source.len(),
                catalog.as_ptr(),
                catalog.len(),
                context.as_ptr(),
                context.len(),
                (&flag as *const AtomicU8).cast::<u8>(),
                &mut result,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.RUNTIME.CANCELLED")
        );
    }

    #[test]
    fn cancellable_context_hook_observes_cross_thread_cancel_request() {
        let flag = std::sync::Arc::new(AtomicU8::new(0));
        let thread_flag = std::sync::Arc::clone(&flag);
        let (hook_reached, wait_for_hook) = std::sync::mpsc::channel();
        let cancel_thread = std::thread::spawn(move || {
            wait_for_hook.recv().unwrap();
            thread_flag.store(1, Ordering::Release);
        });
        // The first poll checks pre-existing cancellation. Block on the VM hook.
        let preflight = std::cell::Cell::new(true);
        let hook_flag = std::sync::Arc::clone(&flag);
        let result = crate::eval_bool_with_context_cancelled(
            &format!(
                "return ({}true) == true",
                "ctx:has('probe') or ".repeat(480)
            ),
            ContextCatalog::from_json(r#"[{"path":"probe","kind":"boolean","nullable":false}]"#)
                .unwrap(),
            "{}",
            crate::EvalLimits::default(),
            move || {
                if preflight.replace(false) {
                    return false;
                }
                {
                    hook_reached.send(()).unwrap();
                    while hook_flag.load(Ordering::Acquire) == 0 {
                        std::thread::yield_now();
                    }
                }
                hook_flag.load(Ordering::Acquire) != 0
            },
        );
        cancel_thread.join().unwrap();
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("LOOM.LUA.RUNTIME.CANCELLED")
        );
    }

    #[test]
    fn cancellation_flag_requires_non_null_pointer_and_can_be_requested() {
        assert_eq!(
            unsafe { loom_lua_cancel_flag_init_v1(std::ptr::null_mut()) },
            STATUS_INVALID_ARGUMENT
        );
        let mut storage = 0u8;
        let pointer = &mut storage as *mut u8;
        assert_eq!(unsafe { loom_lua_cancel_flag_init_v1(pointer) }, STATUS_OK);
        assert_eq!(
            unsafe { loom_lua_cancel_flag_request_v1(pointer) },
            STATUS_OK
        );
        assert_eq!(
            unsafe { &*pointer.cast::<AtomicU8>() }.load(Ordering::Acquire),
            1
        );
    }

    #[test]
    fn json_output_abi_returns_explicitly_typed_tables() {
        let source = b"return loom.object({ready=ctx:get('ready'), values=loom.array({'a','b'}), none=loom.null})";
        let catalog = br#"[{"path":"ready","kind":"boolean","nullable":false}]"#;
        let context = br#"{"ready":false}"#;
        let mut output = [0u8; 256];
        let mut output_len = 0usize;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_context_json_v1(
                source.as_ptr(),
                source.len(),
                catalog.as_ptr(),
                catalog.len(),
                context.as_ptr(),
                context.len(),
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_OK);
        assert_eq!(
            std::str::from_utf8(&output[..output_len]).unwrap(),
            r#"{"none":null,"ready":false,"values":["a","b"]}"#
        );
        assert_eq!(error_len, 0);
    }

    #[test]
    fn authoring_json_abi_receives_typed_nested_workflow_values() {
        let source = b"return loom.object({name=workflow.nodes[1].name, enabled=workflow.enabled})";
        let inputs = br#"{"workflow":{"nodes":[{"name":"start"}],"enabled":false}}"#;
        let flag = AtomicU8::new(0);
        let mut output = [0u8; 256];
        let mut output_len = 0usize;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_authoring_json_cancellable_v1(
                source.as_ptr(),
                source.len(),
                inputs.as_ptr(),
                inputs.len(),
                (&flag as *const AtomicU8).cast::<u8>(),
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_OK);
        assert_eq!(
            &output[..output_len],
            br#"{"enabled":false,"name":"start"}"#
        );
        assert_eq!(error_len, 0);
    }

    #[test]
    fn authoring_json_abi_polls_caller_cancellation() {
        let source = b"while true do end; return loom.object({})";
        let inputs = br#"{"workflow":{}}"#;
        let flag = AtomicU8::new(1);
        let mut output = [0u8; 64];
        let mut output_len = 0usize;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_authoring_json_cancellable_v1(
                source.as_ptr(),
                source.len(),
                inputs.as_ptr(),
                inputs.len(),
                (&flag as *const AtomicU8).cast::<u8>(),
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.RUNTIME.CANCELLED")
        );
        assert_eq!(output_len, 0);
    }

    #[test]
    fn json_output_abi_reports_required_capacity_without_partial_json() {
        let source = b"return loom.object({ready=true})";
        let catalog = br#"[]"#;
        let context = br#"{}"#;
        let mut output_len = 0usize;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_context_json_v1(
                source.as_ptr(),
                source.len(),
                catalog.as_ptr(),
                catalog.len(),
                context.as_ptr(),
                context.len(),
                std::ptr::null_mut(),
                0,
                &mut output_len,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_OUTPUT_BUFFER_TOO_SMALL);
        assert!(output_len > 0);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("OUTPUT_BUFFER_TOO_SMALL")
        );
    }

    #[test]
    fn cancellable_json_abi_stops_during_authoring_evaluation() {
        let flag = AtomicU8::new(1);
        let source = b"while true do end; return loom.object({})";
        let catalog = br#"[]"#;
        let context = br#"{}"#;
        let mut output = [0u8; 64];
        let mut output_len = usize::MAX;
        let mut error = [0u8; 256];
        let mut error_len = 0usize;
        let status = unsafe {
            loom_lua_eval_context_json_cancellable_v1(
                source.as_ptr(),
                source.len(),
                catalog.as_ptr(),
                catalog.len(),
                context.as_ptr(),
                context.len(),
                (&flag as *const AtomicU8).cast::<u8>(),
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
                error.as_mut_ptr(),
                error.len(),
                &mut error_len,
            )
        };
        assert_eq!(status, STATUS_SCRIPT_ERROR);
        assert_eq!(output_len, 0);
        assert!(
            std::str::from_utf8(&error[..error_len])
                .unwrap()
                .contains("LOOM.LUA.RUNTIME.CANCELLED")
        );
    }
}
