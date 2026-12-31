# Package Layout

[中文](../../zh-cn/architecture/package-layout.md) | [Root](../README.md)

Both stable and beta require `Techne.Loom.Runtime.Rust.<rid>` for every new session. Use one verified Rust apphost for CLI, Ask, MCP, design, review and execution. New workflows use Lua 5.4. Missing or invalid Rust blocks startup. Resume existing Rust and .NET sessions with their original implementation and exact version.

Techne Loom keeps its implementation modules independent while publishing one unified runtime package family.

## Release set

Both channels publish eight `Techne.Loom.Runtime.Rust.<rid>` packages for new sessions, eight `Techne.Loom.Runtime.<rid>` compatibility packages and one `Techne.Loom.Abstractions` SDK at the same exact version.

| Published package | Scope |
| --- | --- |
| `Techne.Loom.Runtime.Rust.<rid>` | Unified `loom` apphost, Agent and Skill module commands, shared runtime, and RID-specific self-contained dependencies |
| `Techne.Loom.Runtime.<rid>` | Resume existing .NET sessions at the recorded version only |
| `Techne.Loom.Abstractions` | Public workflow/task contracts and the version-matched SDK |

Supported RIDs are `win-x64`, `win-arm64`, `linux-x64`, `linux-arm64`, `linux-musl-x64`, `linux-musl-arm64`, `osx-x64`, and `osx-arm64`.

## Implementation Modules

| Module | Responsibility | Public route |
| --- | --- | --- |
| `Techne.Loom.AgentOrchestrator` | Agent planning, re-planning, workflow execution, and continuation | `loom agent ...` |
| `Techne.Loom.SkillOrchestrator` | Skill-governed workflow authoring, validation, execution, and continuation | `loom skill ...` |

The Agent and Skill modules retain distinct workflow semantics and do not call each other or form a parent/child runtime pair. They share the published `loom` apphost and package release boundary.

## Shared Runtime Capability

| Capability | Responsibility | Public route |
| --- | --- | --- |
| Shared XO Ask | Workflow-independent structured questions | `loom ask ...` |

Shared XO Ask is a shared capability of the `loom` runtime, not a third implementation module or a separate package family.

## Future Ecosystem Packages

`src/nodejs` and `src/python` remain reserved for future ecosystem work. Their package names and invocation forms are plans only; they are not part of the current .NET release set.

## Dependency And Boundary Rules

- `Techne.Loom.Abstractions` remains protocol-neutral.
- `Techne.Loom.Common` holds reusable runtime helpers and is not a separately published apphost family.
- Protocol adapters belong outside the public core when they are product- or transport-specific.
- Package indexes and the exact-version runtime locks are the authority for currently published versions and assets.
