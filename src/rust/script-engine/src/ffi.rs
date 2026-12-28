//! Versioned caller-buffer C ABI. No pointer returned by Rust crosses this ABI.

use crate::{ContextCatalog, ScriptError, compile_source, eval_bool, eval_bool_with_context};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::slice;

pub const ABI_VERSION: u32 = 1;
pub const STATUS_OK: i32 = 0;
pub const STATUS_INVALID_ARGUMENT: i32 = 1;
pub const STATUS_SCRIPT_ERROR: i32 = 2;
pub const STATUS_PANIC: i32 = 3;

#[unsafe(no_mangle)]
pub extern "C" fn loom_lua_abi_version() -> u32 {
    ABI_VERSION
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn loom_lua_compile_v1(
    source_ptr: *const u8,
    source_len: usize,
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
        match compile_source(source) {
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
            eval_bool_with_context(source, catalog, context_json, crate::EvalLimits::default())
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
        let source = b"return ctx:get('caller.enabled') == false";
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
}
