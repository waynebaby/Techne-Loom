# Native Rust Runtime Guide

[中文](../../zh-cn/guides/rust-native-runtime-guide.md) | [Root](../../README.md)

<!-- guide-version:start -->
Version: 0.5.14-beta
Build: published package 0.5.14-beta
<!-- guide-version:end -->


The native Rust runtime is the preferred implementation for beta releases when the exact-version package is published for the host RID. Stable releases continue to default to the self-contained .NET runtime. Use the repository resolver to select and verify one implementation:

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

The first command prints the selected apphost path. The second prints MCP configuration JSON. With `--implementation auto`, stable versions select .NET; beta versions prefer Rust and use same-version .NET only after confirming the Rust package is absent for that RID. Network, integrity, extraction, guide, and startup failures stop selection. Use `--implementation dotnet` for C# builder templates. Existing workflows and recorded sessions stay bound to their stored runtime identity.

The resolver accepts `--feed DIR`, `--cache DIR`, and `--offline` for controlled local-package use. A workflow-aware selection can pass `--workflow-file PATH`; MCP output can be selected with `--mcp agent|skill`. Read the exact package index and [platform detection contract](../reference/runtime/platform-detection.md) before direct package operations.

## Starting a Native SO Workflow

The beta-native SO templates for `/loom-plan-execution` and `/loom-skill-enhancement` are Lua 5.4 workflows bound to `rust-so`. Create an external execution copy and start it with:

```bash
python3 scripts/StartLoomSkill.py loom-plan-execution ./workflow.json --version 0.5.14-beta --feed ./candidate
```

The helper reads the owning skill's exact runtime lock by default, materializes its Rust beta or legacy .NET template according to the selected package, pins the runtime version, compiles the external copy, and runs it to its first boundary. `--version` overrides the lock only with an explicit local `--feed DIR`; `--offline` and `--cache DIR` are also supported. Resume the same external workflow copy through the same selected implementation.

## Runtime Identity

Every workflow copy persists its implementation and exact runtime version. Keep paused workflows on that implementation and version. Do not resume a .NET workflow with Rust or a Rust workflow with .NET. To begin on a different implementation, create a new workflow lineage from the corresponding template and retain the original workflow and evidence.

Both implementations expose `loom agent` and `loom skill`; standalone questions use `loom ask`. The Rust CLI is a beta implementation and its evidence should be described at the tested feature and platform scope. The existence of matching commands does not itself establish complete behavioral parity.
