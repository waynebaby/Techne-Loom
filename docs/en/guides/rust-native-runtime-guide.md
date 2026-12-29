# Native Rust Runtime Guide

[中文](../../zh-cn/guides/rust-native-runtime-guide.md) | [Root](../../README.md)

<!-- guide-version:start -->
Version: 0.5.14-beta
Build: source-tree candidate documentation; this does not establish publication of package 0.5.14-beta
<!-- guide-version:end -->

The native Rust runtime is the preferred implementation for beta releases when the exact-version package is present in the selected feed for the host RID. This source-tree guide describes candidate behavior; the version shown above is not proof that a package has been published. Stable releases continue to default to the self-contained .NET runtime. Use the repository resolver to select and verify one implementation:

```bash
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64
python3 scripts/ResolveLoomRuntime.py --version 0.5.14-beta --feed ./candidate --rid linux-x64 --mcp skill
```

The first command prints the selected apphost path. The second prints MCP configuration JSON. With `--implementation auto`, stable versions select .NET; beta versions prefer Rust and use same-version .NET only after confirming the Rust package is absent for that RID. Network, integrity, extraction, guide, and startup failures stop selection. Use `--implementation dotnet` for C# builder templates. Existing workflows and recorded sessions stay bound to their stored runtime identity.

The resolver accepts `--feed DIR`, `--cache DIR`, and `--offline` for controlled local-package use. A workflow-aware selection can pass `--workflow-file PATH`; MCP output can be selected with `--mcp agent|skill`. Read the exact package index and [platform detection contract](../reference/runtime/platform-detection.md) before direct package operations.

A selected candidate CLI invocation is `loom agent <command> ...` or `loom skill <command> ...`. Each normal workflow response is emitted as an `<ao_property>` or `<so_property>` block containing a JSON frame with `type`, `payload`, and the outer `timestampUtc` field for both modules. `current_step_kind` uses PascalCase values such as `WaitResume`. `status` returns exit code 0 even while waiting; `run` and `resume` return 3 at an external wait boundary, and failed workflow or command operations return 2. For legacy consumers only, append `--output-format rust-v1` to a workflow command to request the unwrapped Rust JSON response; it does not change runtime selection or workflow semantics. Error frames include a `diagnostic` object with `code`, `field`, `expected`, and `actual` details.
## Starting a Native SO Workflow

The beta SO templates for `/loom-plan-execution` and `/loom-skill-enhancement` use Lua 5.4 and `rust-so`. Use `--context-file` to pass initial caller data to `loom skill run`.

For `/loom-plan-execution`, save a JSON object in `caller.json` with a nested `plan` object. Set its `requested_business_outcome` string to the business outcome the user confirmed. The scope step reads this value to set `terminal_business_objective`. If it is missing, the runtime rejects the submission and preserves the wait.

```bash
python3 scripts/StartLoomSkill.py loom-plan-execution ./loom-plan-execution--trial.json --context-file ./caller.json --version 0.5.14-beta --feed ./candidate
```

`StartLoomSkill.py` resolves and verifies the runtime first, then chooses the matching template from the owning skill’s lock, writes a fresh external workflow copy, compiles it, and runs it to its first boundary. The filename must be `<ownerSkillSlug>--<purpose>.json`; here `ownerSkillSlug` is `loom-plan-execution`. The file must be new and outside the skill directory. `--version` overrides the lock only with an explicit local `--feed DIR`; `--offline` and `--cache DIR` are also supported. Resume the same copy through the same selected implementation.

For a candidate invocation, use `loom agent <command> ...` or `loom skill <command> ...`. Normal output is enclosed in `<ao_property>` or `<so_property>` with one JSON frame. Both modules use outer timestamp key `timestampUtc`; `current_step_kind` values use PascalCase, including `WaitResume`. Exit code 0 means normal completion, including a waiting result from `status`; `run` or `resume` returns 3 at an external wait boundary, and errors return 2. Error frames include `diagnostic` details `code`, `field`, `expected`, and `actual`. Append `--output-format rust-v1` only when a legacy consumer needs unwrapped Rust JSON. This compatibility option does not change runtime selection, workflow state, or candidate publication status.


Every workflow copy persists its implementation and exact runtime version. Keep paused workflows on that implementation and version. Do not resume a .NET workflow with Rust or a Rust workflow with .NET. To begin on a different implementation, create a new workflow lineage from the corresponding template and retain the original workflow and evidence.

Both implementations expose `loom agent` and `loom skill`; standalone questions use `loom ask`. The Rust CLI is a beta implementation and its evidence should be described at the tested feature and platform scope. The existence of matching commands does not itself establish complete behavioral parity.
