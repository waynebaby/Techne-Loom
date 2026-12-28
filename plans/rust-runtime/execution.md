# Rust Runtime Migration Execution Log

## R01.1 — CLI route inventory

### Current item: complete R01.1 top-level route mapping

- Status: 完成 (static inventory)
- Source commit: `a6aef209b1cf33707e3503a72d1bc79d1390a28b`
- Preflight: `feature/rust-runtime`; clean worktree at start; plan baseline `origin/development` = `de44457b3218b4fbdb0442a978edd809d6536b74`.
- Scope: read-only route trace for standalone ask start; no source changes.
- Evidence read: `src/dotnet/Techne.Loom/Program.cs` (`LoomCli.RunAsync`, `HandleAskAsync`); `src/dotnet/Techne.Loom.AgentOrchestrator/Cli/AoCli.cs`; `src/dotnet/Techne.Loom.AgentOrchestrator/Cli/AoAskCommand.cs`; `src/dotnet/Techne.Loom.Common/TaskTracking/Runtime/AskScopedStandaloneSessionService.cs`; `AskScopedSubmissionStore.cs`; `tests/dotnet/Techne.Loom.AgentOrchestrator.Tests/UnifiedLoomCliTests.cs`; `tests/dotnet/Techne.Loom.AgentOrchestrator.Tests/AoStandaloneAskCliTests.cs`; `tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/AskScopedSubmissionStoreTests.cs`.
- Static finding: `loom ask start --contract-file <path>` routes through top-level `LoomCli.HandleAskAsync` to `AoCli` and `AoAskCommand.StartAsync`; it requires an existing file, deserializes a `UserInputContract`, creates a standalone ask store record and starts a worker. The standalone record has no workflow instance ID. CLI success emits an AO `result` property with `action`, `askId`, `url`, and expiry. Errors are caught by `AoCli`, emitted as an AO `error` property, and return exit code 2. Static only; no apphost run performed.
- Tests located: `UnifiedLoomCliTests.AskHelpUsesOnlyTheUnifiedEntryPoint`, `UnknownAskCommandReportsUnifiedUsage`; `AoStandaloneAskCliTests` (standalone start/result/wait coverage through `ao.dll`, not unified `loom`); `AskScopedSubmissionStoreTests.CreateStandaloneAsk_DoesNotRequireWorkflowAndReturnsAnswersAndReceipt`; workflow-node separation coverage in `WorkflowFileExecutionServiceTests.ResumeFromStandaloneAskReceipt_RejectsWithoutMutatingWorkflow`.
- Command / exit: `rg` source and test searches — exit 0. No runtime command in this read-only subcase.
- Report: this record and `cli-inventory.md`.
- Unverified: actual apphost stdout/stderr, exit codes, filesystem side effects, and complete ask start/result/wait lifecycle.
- Validation: `git diff --check -- plans/rust-runtime` exited 0. Source/test searches exited 0.
- Next: R01.2 wire-contract inventory; no further R01.1 action required. Runtime integration test gaps remain explicit evidence, not inferred passes.

### Ask subroutes traced statically

- `ask result`: `AoAskCommand.GetResultAsync` requires `--ask-id`, then reads `GetStandaloneResultAsync`; no workflow file parameter or mutation. Return envelope is `action=result`; service/store rejects IDs that are not standalone.
- `ask wait`: requires `--ask-id`, optional initial wait timeout; store waits for a submitted receipt then returns standalone result. No workflow instance is involved.
- `ask` without subcommand or with help prints top-level usage and returns 0; unknown ask subcommand is rejected by `LoomCli.HandleAskAsync` with stderr and exit 2.
- Test mapping: `AoStandaloneAskCliTests.AskStartSubmitResult_DoesNotRequireWorkflowAndReturnsTypedReceipt` exercises the AO module start, browser submission, wait, and result using `ao.dll` processes and an isolated ask-store root; it does not launch the unified `loom` apphost. This test was read, not run. `UnifiedLoomCliTests.AskHelpUsesOnlyTheUnifiedEntryPoint` and `UnknownAskCommandReportsUnifiedUsage` cover help and unknown behavior. Workflow-node boundary test: `WorkflowFileExecutionServiceTests.ResumeFromStandaloneAskReceipt_RejectsWithoutMutatingWorkflow`.
- Still unverified: actual apphost outputs/exit codes/side effects in this execution; test suite has not been run.

### Top-level `progress append` traced statically

- `progress append --entry-file --output-root` validates option uniqueness/values, requires an existing regular output directory, rejects reparse points, validates strict UTF-8/nonempty/LF-terminated entry, appends to `progress-report.md`, flushes, prints file URI, returns 0. Validation errors return 1; unknown command/option returns 2.
- Tests located: `UnifiedLoomCliTests.ProgressAppendPreservesPriorBytesAndReturnsEncodedFileUrl`, `ProgressAppendRejectsInvalidEntryWithoutChangingTarget`, `ProgressAppendDoesNotCreateOutputRoot`, `ProgressHelpUsesUnifiedEntryPoint`. No unknown-progress-subcommand test found.
- No test or CLI execution performed in this pass; filesystem behavior remains static/test-source evidence only.

### User requirement: CI, package parity, and version governance

- The requested delivery also requires Rust in the `development` beta CI/package flow, a shared version calculation for the full package closure, and function-level compatibility evidence alongside .NET packages.
- Existing plan evidence: §5 defines shared feature/conformance coverage; §10–10.1 preserves the current nine .NET packages and proposes an eventual 8 Rust + 8 .NET RID + one Abstractions closure at one exact channel version; §11 requires all eight Rust RID jobs plus the existing .NET release gate. This is a planned transition and not implemented or validated yet.
- Current repository runtime rules require `development` to use the published beta channel, one exact version, and no unpublished candidate in checked-in locks. Any Rust package-set integration must update CI/release-set/version logic coherently and keep existing .NET packages buildable.
- Open-source documentation requirement: R08 must reconcile actual dependencies, lock files, SBOM, copyright/third-party license notices, and bilingual install/integration/release documentation against actual candidate artifacts.
- Status: accepted into this task; R01.5 must freeze exact package/version and license decisions; R06/R08 must produce evidence. No package or CI files changed yet.

### Remaining top-level routes traced statically

- Help, guide, top-level `agent` / `skill`, internal exact-argument worker, and unknown top-level route are now listed in `cli-inventory.md` with their handler chains and tests found.
- `--guide` copies/installs its English documentation bundle and returns path/version JSON. `agent` and `skill` forward to independent module CLIs after top-level guards for standalone ask and guide. Internal worker reads a single bootstrap JSON line from stdin and starts an Ask HTTP worker.
- AO/SO dispatch names were recorded. The module route table still needs detailed command-level parameter/output/side-effect/test mapping if R01.1 acceptance requires that depth.
- No runtime apphost command was run. Tool preflight: environment is Linux x86_64; `dotnet`, `rustc`, `cargo`, and `wsl` are absent; Docker is present. This is an environment observation, not a code failure.

## R01.2 — wire contract inventory

- Status: 完成 (static inventory).
- Source commit: `a6aef209b1cf33707e3503a72d1bc79d1390a28b` on `feature/rust-runtime`; base remains `origin/development` `de44457b3218b4fbdb0442a978edd809d6536b74`.
- Scope: read-only field and serializer inventory; no source/schema edits.
- Evidence read: the root workflow, expression, script, compile-feedback and pending-wait models; polymorphic node models; `WorkflowJsonSerializer`, `InferredTypeJsonConverter`, `ConcurrencyStrategyJsonConverter`; `ExpressionContractJsonTests`; serializer call sites in canonical store, runtime, schema/demo and audit paths.
- Findings: `WorkflowInstance` default camelCase wire naming; null omission on write; no `[JsonRequired]` on reviewed fields; node `$kind` discriminator; `ExpressionDefinition` shorthand-to-object conversion; explicit snake_case compile feedback; ordinary enum numeric acceptance due converter defaults; context number/date inference; legacy concurrency, expression, and retry-field support.
- Output: `plans/rust-runtime/wire-contract.md` (static draft). It lists fields, defaults/nulls, ownership evidence, call sites, named tests, and remaining checks.
- Commands/searches: targeted `rg`/`cat` reads and `git diff --check -- plans/rust-runtime`, all exited 0. Tests were not run.
- Validation: source/test searches and `git diff --check -- plans/rust-runtime` exited 0. Tests were not run.
- Remaining evidence gaps: no focused tests for generic unknown properties, missing-vs-null defaults, or undefined numeric enum values; `endNodeId` producer ownership needs later caller review.
- Next: R01.3 dynamic-surface inventory; no further R01.2 action required.

## R01.3 — dynamic surfaces

- Status: 完成 (static inventory).
- Source commit: `a6aef209b1cf33707e3503a72d1bc79d1390a28b` on `feature/rust-runtime`; base `origin/development` = `de44457b3218b4fbdb0442a978edd809d6536b74`.
- Scope: read-only inventory of script host, expression compiler/router/cache, built-in verifier and result merger, AO/SO invocation seams and tests.
- Output: `plans/rust-runtime/dynamic-surfaces.md` records exact method parameter order/return types, capability and file boundaries, feedback/error families, cache key and eviction behavior, evidence tests, and current limitations.
- Key finding: .NET currently supports C# 12 builders and C# predicate expressions. The user has now authorized this branch to revise the C#-only / Rust+CEL rule baseline to the new plan: C# remains the .NET default, Lua 5.4 is the shared-engine target, and Lua remains unavailable until R03 proves it. Normative instructions and bilingual docs are being updated under D04.
- Commands: targeted source/test `rg` and `sed` reads exited 0. No tests run.
- Next: R01.4 feature-to-test inventory; R01.5 will consolidate the scripting architecture and license/version decisions.

## R01.4 — feature inventory

- Status: 完成 (static source/test mapping).
- Source commit: `a6aef209b1cf33707e3503a72d1bc79d1390a28b` on `feature/rust-runtime`; base `origin/development` = `de44457b3218b4fbdb0442a978edd809d6536b74`.
- Output: `plans/rust-runtime/feature-inventory.md`, with stable candidate IDs, current contract revisions, expected positive/negative behavior, source/test references, .NET/Rust status, stable-release requirement, approved deviations, and R02 case-family linkage.
- Evidence: §5 and §14 of the plan, `docs/en/architecture/execution-model.md`, `docs/en/architecture/json-contract.md`, workflow/ask/MCP/package test path inventories, and current `release-set.json`.
- Commands: targeted `rg`/`sed` reads exited 0. No tests run.
- Gaps: no `tests/conformance` registry or fixtures exist; no tests are verified by this turn; exact per-case mapping remains R02.1/R02.4 work. This is recorded rather than inferred.
- Next: R01.5 dependency/license assessment and decisions; no further R01.4 action required.

## R01.5 — OSS dependency and license review

- Status: complete for static screening; exact Rust dependency graph and license closure remain pending actual implementation.
- Added `open-source-dependency-assessment.md` covering repository license baseline, screened Rust/Lua candidates, official source links, required lock-time and distribution checks, and the explicit no-dependency-approved status.
- Added `decisions.md` recording the user-required shared development version/release-set parity and OSS/SBOM requirements. The authoring-engine decision is now resolved by D04, with R03 implementation gates still pending.
- CI baseline: development validates the `development` branch and GitVersion `beta` metadata, then resolves a monotonic shared beta version from `release-set.json`. Existing runtime and Abstractions packages receive the same `Version`, `PackageVersion`, and `InformationalVersion`, and a release-set validator checks exact closure before publication. Planned Rust integration must join that same shared output and validator; it must not establish an independent version line.
- No tests were run in this static inventory slice. No package or source dependency was added.

## R02.1 — Conformance registry skeleton

- Status: structural gate implemented; recorded cases remain inventory-only.
- Added `feature-registry.json` with 20 stable feature IDs, contract identifiers, required-for-stable flags, case mappings, exact .NET source/test paths, runtime state, and deviation records. Added 14 case records for D01–D03, S01–S03, W01–W06, and X01–X02 under `cases/<id>/case.json`.
- Added `validate-registry.py`; it rejects duplicate IDs, missing case fixtures, unreferenced cases, absent evidence paths, and deviations without approval references. A baseline cannot be marked passed without a pinned expected result.
- Validation: `python plans/rust-runtime/validate-registry.py` passed (20 features, 14 cases); Python syntax compilation passed; UTF-8, final-newline, and whitespace checks passed. These checks validate registry structure only. The existing .NET test suite was run in a .NET 9 Docker SDK container: Abstractions 12 passed; focused SkillOrchestrator catalog/expression/script/package tests 66 passed; workflow execution/recovery tests 37 passed; focused AgentOrchestrator sessionless/Ask/unified CLI/MCP tests 30 passed. One unfiltered solution run was stopped after the SkillOrchestrator process showed prolonged high CPU without completion output; the focused groups passed. No .NET apphost cross-runtime baseline was executed and no conformance case is marked passed.
- R02.1 remains partially complete until baseline cases are converted from inventory descriptions to executable fixtures with reviewed expected results.

## R02.2–R02.3 — Process runner and semantic comparison skeleton

- Status: tools implemented and unit-tested; no Rust-vs-.NET case result exists.
- Added `conformance_runner.py`, which refuses inventory-only cases, requires an executable apphost, invokes that apphost in a workspace, copies case inputs, captures each operation stdout/stderr/exit code, records selected state hashes before/after, and refuses to overwrite prior evidence. Fixtures remain non-executable until reviewed inputs and expected baseline are pinned.
- Added `compare_conformance.py`, which compares exact JSON shapes/order/value semantics and only permits caller-declared JSON Pointer paths for volatile values or one-to-one ID remapping. It does not sort arrays or treat false/null as equivalent.
- Validation: `python -m unittest discover -s plans/rust-runtime -p 'test_*.py' -v` passed (6 tests), covering real apphost invocation, pinned-output mismatch rejection, evidence recording, inventory-only refusal, ID relationship mapping, array order, false/null distinction and narrow volatile-field paths. Registry validator still passes.
- Existing .NET test evidence: Abstractions 12 passed; focused SkillOrchestrator set 66 passed and workflow execution/recovery 37 passed; focused AgentOrchestrator set 30 passed. A full unfiltered solution test attempt was stopped after prolonged CPU use without completion output. These are project test results, not cross-language conformance results.
- Remaining: pin expected .NET outputs from reviewed apphost runs; add real multi-operation canonical state/audit/event snapshots, exact comparator negative controls, Rust adapter and full all-case execution.

## R02.4 — First pinned apphost baseline

- Status: one Linux x64 .NET baseline captured; complete case matrix remains pending.
- Built the unified .NET apphost from `Techne.Loom.sln` project source in the .NET 9 SDK container with RID `linux-x64`, `--self-contained true`, and `UseAppHost=true`. The normal CLI project disables its apphost by default, so the baseline build explicitly enabled it without changing project files.
- X01 runs the real self-contained apphost twice: `loom ask` and an unknown top-level command. Exact stdout, stderr, and exit expectations are pinned in `cases/X01/case.json`; captured bytes and apphost SHA-256 are in `baselines/X01/`. The runner reported both expected matches. This does not cover successful Ask start/result/wait or workflow AskUser.
- Validation: registry checker reports 20 features / 14 cases / 1 captured .NET baseline; runner and comparator unit tests pass (6). No Windows/WSL host is available here.
- Remaining: add the rest of D/S/W/X baseline operations, capture approved state/event/audit expectations and test negative controls, execute each target apphost, then add the Rust adapter and prove Rust results against these exact baselines.

## D04 — New plan adopted as branch rule baseline

- Status: in progress. The user explicitly instructed this new attempt to comprehensively modify branch rules according to the new plan.
- Updated `.github/instructions/loom-workflow.instructions.md` to specify C# .NET compatibility default, planned Lua 5.4 shared engine, root-only explicit bindings, typed host boundaries, strict booleans, feedback contract, and no second evaluator/CEL route.
- Updated `.github/instructions/loom-runtime.instructions.md` with the target 17-package closure and shared development version/channel requirement, while retaining current nine-package set until the target closure validates.
- Replaced both bilingual Rust+CEL architecture pages with the Rust/.NET shared-Lua target and its actual unimplemented status. Updated bilingual roadmap and SO expression-governance pages. Updated AO/SO skill rules and workflow-designer prompts to allow Lua only behind a verified root binding and exact package guide.
- Validation pending in this slice: scan for obsolete normative statements, validate reciprocal links/Markdown and rerun registry/unit tests. No implementation capability is being claimed by these rule edits.

## D04 — Normative rule baseline updated

- Status: baseline edits in progress; implementation remains explicitly unclaimed.
- Changed the core workflow instruction to C# as the .NET compatibility default and Lua 5.4 as the shared-engine target, with one root binding, strict runtime rejection, typed/read-only host boundaries, strict boolean predicates, detailed compile feedback, resource constraints, and no separate CEL evaluator.
- Changed runtime instructions to require one shared development version/channel for the planned 17-package closure. Kept today's nine published packages authoritative until all 17 candidate artifacts and validation surfaces exist.
- Replaced the bilingual Rust+CEL architecture pages with the dual-runtime shared-Lua architecture and updated bilingual roadmaps and AO/SO expression-governance/CLI notes. Updated AO/SO skill references, designer prompts, validators, and review contracts to select source language from the root binding while keeping C# as the current default and requiring a verified package guide before Lua use.
- Updated `decisions.md` D03/D04 and the plan's §8/§12/R05.3 text to record the user's rule-baseline authorization and remove the old policy-conflict stop.
- Validation: conflict scan found no remaining Rust+CEL policy or C#-only route in active workflow/rule docs; English/Chinese architecture, roadmap, CLI and expression-governance pages have reciprocal links; Markdown link/whitespace checks passed across changed docs; registry checker passed (20 features / 14 cases / 1 .NET baseline); Python runner/comparator tests passed (6). `git diff --check` passed.
- Remaining: finish the branch-wide rule baseline review for any applicable skill references, commit this rule slice, then implement R03 and the shared package/CI closure. No Rust/Lua capability is claimed yet.
