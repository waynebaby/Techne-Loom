# Exit Codes And Error Model

[中文](../../zh-cn/reference/exit-codes.md) | [Root](../README.md)

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

The shared `loom agent` and `loom skill` workflow CLI uses a compact exit-code model. Interpret the code together with the command and its JSON property frame.

## Direction

- `0`: normal completion. A `status` command returns 0 even when the workflow is waiting.
- `2`: failed workflow or command operation, including validation and runtime errors.
- `3`: `run` or `resume` reached an external wait boundary and requires continuation.


The richer machine-readable detail belongs in JSON payloads, diagnostic files, or event logs rather than in a larger numeric exit-code taxonomy.
