# Native Rust Runtime Guide

[中文](../../zh-cn/guides/rust-native-runtime-guide.md) | [Root](../../README.md)

<!-- guide-version:start -->
Version: 0.5.14-beta
Build: source-tree candidate documentation; this does not establish publication of package 0.5.14-beta
<!-- guide-version:end -->

The native Rust runtime is the preferred implementation for beta releases when the exact-version package is present for the host RID. This source-tree guide describes candidate behavior; the version shown above is not proof that a package has been published. Stable releases continue to default to the self-contained .NET runtime. After installing the exact package, inspect its apphost directly:

The published runtime, CLI, stdio MCP, and target skills do not require Python. Repository tests may use Python drivers. Check `requiresPython` in `loom --capabilities` and invoke the installed executable directly.

```bash
loom --version
loom --capabilities
loom --guide
```

Stable packages use .NET. Beta packages prefer the matching Rust package; use same-version .NET only after the authoritative feed confirms that Rust is absent for the host RID. Network, integrity, extraction, guide, and startup failures do not justify a fallback. Use the .NET apphost for C# builder templates. Keep existing workflows bound to their stored runtime identity. Read the exact package index and [platform detection contract](../reference/runtime/platform-detection.md) before package operations.

A selected candidate CLI invocation is `loom agent <command> ...` or `loom skill <command> ...`. Each normal workflow response is emitted as an `<ao_property>` or `<so_property>` block containing a JSON frame with `type`, `payload`, and the outer `timestampUtc` field for both modules. `current_step_kind` uses PascalCase values such as `WaitResume`. `status` returns exit code 0 even while waiting; `run` and `resume` return 3 at an external wait boundary, and failed workflow or command operations return 2. For legacy consumers only, append `--output-format rust-v1` to a workflow command to request the unwrapped Rust JSON response; it does not change runtime selection or workflow semantics. Error frames include a `diagnostic` object with `code`, `field`, `expected`, and `actual` details.
## Starting a Native SO Workflow

The beta SO templates for `/loom-plan-execution` and `/loom-skill-enhancement` use Lua 5.4 and `rust-so`. The one-command route is `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]`; it selects the locked template and starts an external workflow copy. Use `--context-file` to pass initial caller data.

For `/loom-plan-execution`, save a JSON object in `caller.json` with a nested `plan` object. Set its `requested_business_outcome` string to the business outcome the user confirmed. The scope step reads this value to set `terminal_business_objective`. If it is missing, the runtime rejects the submission and preserves the wait.

```bash
cp .agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json ./loom-plan-execution--trial.json
loom skill compile --workflow-file ./loom-plan-execution--trial.json
loom skill run --workflow-file ./loom-plan-execution--trial.json --context-file ./caller.json
```

Copy the checked-in template once to a fresh file outside the skill directory, named `<ownerSkillSlug>--<purpose>.json`; here the owner slug is `loom-plan-execution`. Compile and run that copy through the same apphost, then use the same workflow file and implementation for resume.

For a candidate invocation, use `loom agent <command> ...` or `loom skill <command> ...`. Normal output is enclosed in `<ao_property>` or `<so_property>` with one JSON frame. Both modules use outer timestamp key `timestampUtc`; `current_step_kind` values use PascalCase, including `WaitResume`. Exit code 0 means normal completion, including a waiting result from `status`; `run` or `resume` returns 3 at an external wait boundary, and errors return 2. Error frames include `diagnostic` details `code`, `field`, `expected`, and `actual`. Append `--output-format rust-v1` only when a legacy consumer needs unwrapped Rust JSON. This compatibility option does not change runtime selection, workflow state, or candidate publication status.


Every workflow copy persists its implementation and exact runtime version. Keep paused workflows on that implementation and version. Do not resume a .NET workflow with Rust or a Rust workflow with .NET. To begin on a different implementation, create a new workflow lineage from the corresponding template and retain the original workflow and evidence.

Both implementations expose `loom agent` and `loom skill`; standalone questions use `loom ask`. The Rust CLI is a beta implementation and its evidence should be described at the tested feature and platform scope. The existence of matching commands does not itself establish complete behavioral parity.

## Native commands and reviewed migration

Use the language explicitly requested by the user for questions, progress and summaries. Otherwise follow the language of their current conversation. Keep CLI flags, JSON keys, identifiers and diagnostics intact.

AO and SO can launch an authored `commandLine` executable directly with `args` and `workingDirectory`. The host supplies no shell or interpreter. A workflow that invokes a third-party program needs that program on the target machine. For `http`, specify `url` and `method`. POST sends JSON, with the parameter object as the default body. Other methods use GET. SO also handles memory reads, state and memory writes, and UTF-8 artifact emission. Put artifacts outside skill directories. Resume a Plan wait with its `transition_id`, `wait_id` and a distinct `result_id`.

For an unstarted .NET C# 12 graph, use `loom skill migrate-workflow --input-file original.json --bindings-file review.json --output-file new.json` or the corresponding `loom agent` command. Supply a review file containing `translator`, `reviewer` and an `expressions` object mapping every exact C# predicate to its reviewed Lua 5.4 source, including gate predicates. The optional `source_sha256` pins the original bytes. The command checks the mapping and compiles the Lua predicates before creating a new file. Retain the receipt with both sources and verify behavior on representative inputs. A successful compile alone cannot establish semantic equivalence. Keep active instances on their original runtime and version.
