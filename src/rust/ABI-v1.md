# Loom Script Engine C ABI v1

The Rust engine exposes `include/techne_loom_script_engine.h`. The ABI is
caller-buffer only: Rust returns no owned pointer and no Rust allocation may be
freed by .NET. `loom_lua_abi_version()` returns `1`; the adapter must reject a
different value before invoking another entry point.

## Status and buffers

Status values are `0` success, `1` invalid argument, `2` source/catalog/runtime
error, and `3` caught Rust panic. Pointers must refer to readable or writable
memory for their supplied byte lengths. A null pointer is accepted only with a
zero length, except `result` and `error_len`, which are required. The `error`
buffer can be null only when its capacity is zero. `error_len` receives the
full UTF-8 byte length required; at most `error_capacity` bytes are copied, so
the caller must not read beyond `min(error_len, error_capacity)`. Result bytes
are `0` or `1` and are written only on success. Inputs are never retained after
the call returns.

## Entry points

- `loom_lua_compile_v1` parses a UTF-8 text chunk without executing it.
- `loom_lua_eval_bool_v1` evaluates a strict boolean predicate with no context.
- `loom_lua_eval_context_v1` evaluates a strict boolean predicate with a JSON
  catalog and a JSON context. Catalog entries use `path`, `kind`, and
  `nullable`; supported kind strings are `null`, `boolean`, `integer`,
  `decimal`, `string`, `array`, and `object`. The .NET `type` field is accepted
  as an alias for `kind`; arrays with values require a supported primitive
  `itemType`, and every object child must have a corresponding catalog path.
  Lua scripts access only registered fields through `ctx:get(path)` and
  `ctx:has(path)`.
- `loom_lua_cancel_flag_init_v1` initializes one caller-allocated byte as an
  atomic cancellation flag; `loom_lua_cancel_flag_request_v1` sets it. The
  caller must keep that byte allocated until the evaluation call returns and
  must not access it directly after initialization.
- `loom_lua_eval_context_cancellable_v1` has the same inputs as the context
  evaluator plus the initialized cancellation flag. The Lua hook polls it
  every 1,000 instructions. A request returns the stable
  `LOOM.LUA.RUNTIME.CANCELLED` error through the ordinary caller buffer.

The current ABI v1 API is a prototype. The shipped API must also map the full
`detailedCompileFeedbackV1` diagnostics and approved script/resource context.
Errors retain a stable Loom category prefix, while the remainder of the
interpreter message can vary by engine patch. The ABI does not make the
interpreter a hostile-code sandbox and does not replace process-level
isolation where the threat model requires it.

Current default evaluation limits are 256 KiB of Lua source, 256 KiB of
catalog JSON, 1 MiB of context JSON, 8 MiB of Lua allocations, one million VM
instructions, and 250 ms wall-clock time. The hook checks cancellation,
instruction and time budgets every 1,000 instructions, so this is a cooperative
interpreter limit and not a real-time deadline. Process-level isolation has not
been implemented.

Rust `rlib` callers use the same predicate and context functions directly. The
.NET adapter is connected to the explicit Lua expression route and passes a
caller-owned cancellation flag through the C ABI. It is not yet connected to
the workflow Build/Edit/Verify script host; Native AOT and all non-Linux targets
are unverified.
