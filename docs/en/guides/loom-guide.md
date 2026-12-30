# Techne Loom CLI and Runtime Guide

[中文](../../zh-cn/guides/loom-guide.md) | [Root](../README.md) |

<!-- guide-version:start -->
Version: 0.5.22-beta
Build: published package 0.5.22-beta
<!-- guide-version:end -->

## CLI output and version matching

Ordinary commands print one line on stdout before the command output, even on errors or when redirected. It names the running package version required by the skill and its bundled Designer. If either is missing or mismatched, update the **whole skill directory**, including its agents, contracts, templates and locks, from the [beta catalog](https://github.com/waynebaby/Techne-Loom/tree/development/.agents/skills) or [stable catalog](https://github.com/waynebaby/Techne-Loom/tree/main/.agents/skills). Check the exact version before starting a new session. Catalogs advance with releases. Keep an existing session on its original version and apphost.

For scripts, put `--no-compat-hint` **before** the command, as in `loom --no-compat-hint --guide` or `loom --no-compat-hint skill status --workflow-file run.json`. Alternatively set `LOOM_NO_COMPAT_HINT=1` on the child process. The environment setting also works with older apphosts that lack the switch. Parse JSON, property frames, Ask responses and progress URLs in this mode. MCP stdio and the internal Ask worker always omit the line. The hint does not verify or install files.

## Guide Output

Run `loom.exe --guide` on Windows or `loom --guide` on Unix. It returns the actual `version`, `docs_root`, and `guide_path` for the version-matched English guide, plus the workflow/task contract reference paths.

## One CLI, Entry Points and Shared Utilities

- `loom agent <command>` runs Loom Agent Plan-Execution Orchestrator commands.
- `loom skill <command>` runs Loom Skill Orchestrator commands.
- `loom ask <start|result|wait>` is the single workflow-independent question entry point. Do not use `agent ask` or `skill ask`.
- `loom --guide` reports the shared runtime guide and package version.
- `loom progress append --entry-file <entry-file> --output-root <execution-output-root>` appends a complete prepared entry to the existing output root's `progress-report.md` and prints its complete file URL.

Examples:

```powershell
loom.exe agent compile --workflow-file .\workflow.json
loom.exe skill run --workflow-file .\workflow.json
loom.exe ask start --contract-file .\question-contract.json
```

```bash
loom agent compile --workflow-file ./workflow.json
loom skill run --workflow-file ./workflow.json
loom ask start --contract-file ./question-contract.json
```

File-valued arguments are paths, not inline content. Create and close each input file before command start; `loom progress append` also requires the output root to already exist.

## Runtime Package

Stable ships eight .NET runtimes and one Abstractions SDK. Beta adds eight `Techne.Loom.Runtime.Rust.<rid>` packages at the same beta version. Beta auto-selection prefers Rust. New `/loom-skill-enhancement` beta sessions require Rust and Lua 5.4 throughout. Keep existing sessions on their original implementation and version. Use the [stable](../../../packages.released.md) and [beta](../../../packages.beta.md) indexes to choose the exact RID package.

Verify the exact package identity, version, RID, checksum, manifest, and archive paths before extraction. Invoke the extracted apphost directly; do not launch a DLL or switch to another package or source build.

## Module Guides

- [Lua predicate types, approval gates and regression tests](rust-native-runtime-guide.md#lua-predicate-types)

- [Loom Agent Plan-Execution Orchestrator](ao-guide.md)
- [Loom Skill Orchestrator](so-guide.md)
- [Workflow-independent Ask](ask-user-guide.md)
- [CLI and Hosts](../architecture/cli-and-hosts.md)
- [Runtime Platform Detection](../reference/runtime/platform-detection.md)
