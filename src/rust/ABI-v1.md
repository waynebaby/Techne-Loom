# Loom Script Engine C ABI v1

The Rust engine exposes `include/techne_loom_script_engine.h`. The ABI is
caller-buffer only: Rust returns no owned pointer and no Rust allocation may be
freed by .NET. `loom_lua_abi_version()` returns `1`; the adapter must reject a
different value before invoking another entry point.

## Status and buffers

Status values are `0` success, `1` invalid argument, `2` source/catalog/runtime
error, `3` caught Rust panic, and `4` output buffer too small. Pointers must refer to readable or writable
memory for their supplied byte lengths. A null pointer is accepted only with a
zero length, except `result` and `error_len`, which are required. The `error`
buffer can be null only when its capacity is zero. `error_len` receives the
full UTF-8 byte length required; at most `error_capacity` bytes are copied, so
the caller must not read beyond `min(error_len, error_capacity)`. Result bytes
are `0` or `1` and are written only on success. Inputs are never retained after
the call returns.

## Workflow output catalog

The companion export `loom_workflow_policy_catalog_v1` uses the same buffer,
length and status conventions. It produces an immutable UTF-8 JSON object with
`version` 1 and required `diagnostics`, `admission` and `handoff` sections. It
accepts no user data. The managed host checks the version and sections before
writes and caps the response at 65,536 bytes. The same export example refreshes
both standalone snapshots. Native builds require both symbols.

`loom_workflow_output_catalog_v1` returns the public output policy from
[the Rust core](script-engine/src/workflow_output.rs) in the same shared
library. Call `loom_lua_abi_version()` first and require version 1.
The call creates no Lua state, takes no workflow input and performs no I/O.
It emits a UTF-8 JSON object keyed by canonical workflow status. Each row
contains `cli`, `mcp`, `agentFrame`, `agentExit` and `skillExit`. The exit
codes apply to execution. A successful status query exits 0.

The caller owns both the output buffer and a required writable length.
The size excludes a trailing NUL. Null output with zero capacity is a valid
size query. Status 4 reports the required size without writing a partial
document. Status 1 indicates an invalid pointer or capacity, and status 3
indicates a caught panic. A successful v1 document fits in 4096 bytes.
The .NET host reads this once before execution and rejects missing or
incompatible libraries in native builds.

Builds without `LoomLuaEngine` embed the checked-in projection generated
by Rust. To refresh it, run `cargo run --locked --example export_workflow_output`
from `src/rust`. The workspace tests check for drift. The generated file
is excluded from native builds.

## Entry points

- `loom_lua_compile_v1` parses a UTF-8 text chunk without executing it.
- `loom_lua_eval_bool_v1` evaluates a strict boolean predicate with no context.
- `loom_lua_eval_context_v1` evaluates a strict boolean predicate with a JSON
  catalog and a JSON context. Catalog entries use `path`, `kind`, and
  `nullable`; supported kind strings are `null`, `boolean`, `integer`,
  `decimal`, `string`, `array`, and `object`. The .NET `type` field is accepted
  as an alias for `kind`. Nonempty arrays require a supported `itemType`.
  Primitive items are projected as ordinary Lua values. `array<object>` items
  are validated recursively for signed-integer range, unsupported decimals,
  and maximum context depth, then exposed as read-only opaque Lua userdata.
  Scripts can count items and test their presence. Item fields are private.
  This preserves the declared object-item shape without exposing undeclared
  nested paths. Direct array items of type `array` remain unsupported. For an
  ordinary `object` field, every accessed child must have a corresponding
  catalog path. Lua scripts access registered fields through `ctx:get(path)`
  and `ctx:has(path)`.
- `loom_lua_cancel_flag_init_v1` initializes one caller-allocated byte as an
  atomic cancellation flag; `loom_lua_cancel_flag_request_v1` sets it. The
  caller must keep that byte allocated until the evaluation call returns and
  must not access it directly after initialization.
- `loom_lua_eval_context_cancellable_v1` has the same inputs as the context
  evaluator plus the initialized cancellation flag. The Lua hook polls it
  every 1,000 instructions. A request returns the stable
  `LOOM.LUA.RUNTIME.CANCELLED` error through the ordinary caller buffer.
- `loom_lua_eval_context_json_v1` evaluates an authoring chunk with the same
  typed context and serializes the returned Lua value to canonical JSON. The
  environment provides `loom.object(table)`, `loom.array(table)`, and
  `loom.null`. Every returned table must carry an explicit object/array marker;
  arrays must have contiguous one-based integer keys, object keys must be
  strings, and cycles/unsupported values are rejected. On status `4`,
  `output_len` reports the required capacity and no partial JSON is returned.
- `loom_lua_eval_context_json_cancellable_v1` adds the initialized cancellation
  flag to that JSON-output call and uses the same instruction-hook polling.
- `loom_lua_eval_authoring_json_cancellable_v1` evaluates Build/Edit/Verify
  source with a bounded JSON object of host-owned arguments. JSON objects and
  arrays are copied into the fresh Lua state and marked as Loom tables;
  integers outside signed 64-bit range and decimal values are rejected rather
  than rounded. Global bindings are read-only, while the script may mutate its
  private copies before returning canonical JSON. Output buffer and cancellation
  behavior match the context-backed JSON call.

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

Rust `rlib` callers use the same predicate, context, and JSON-value functions
directly. The .NET adapter is connected to the explicit Lua expression route,
passes cancellation through the C ABI for predicates and JSON authoring output,
and can request JSON output. The
workflow Build/Edit/Verify host route is still incomplete; Native AOT and all
non-Linux targets are unverified.
