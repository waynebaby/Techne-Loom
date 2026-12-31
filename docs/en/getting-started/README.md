# Getting Started

[中文](../../zh-cn/getting-started/README.md) | [Root](../README.md)

Both stable and beta require `Techne.Loom.Runtime.Rust.<rid>` for every new session. Use one verified Rust apphost for CLI, Ask, MCP, design, review and execution. New workflows use Lua 5.4. Missing or invalid Rust blocks startup. Resume existing Rust and .NET sessions with their original implementation and exact version.

Start here if you want the shortest path from repository clone to a first runnable workflow.

## Read In Order

- [Install And Run](install.md)
- [First Workflow](first-workflow.md)

The first public release is `.NET` first. Node.js and Python roots are reserved, documented, and schema-aligned, but they are not implemented runtimes in v1.

## What "Runnable" Means Right Now

The current reviewed SO slice supports two useful starting points:

1. `loom.exe skill ls <path>` on Windows or `loom skill ls <path>` on Unix
Details:
This is the fastest end-to-end smoke path. It compiles shorthand input into a workflow, runs a wrapped command-line listing, and emits a `<so_property>` result block.

2. `loom.exe skill run --workflow-file ...` on Windows or `loom skill run --workflow-file ...` on Unix
Details:
This is the general path for authored workflows. Use it when you want to control step kinds, blocked payload surfaces, and resume envelopes explicitly.

Use [First Workflow](first-workflow.md) for both paths.
