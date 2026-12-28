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

- Status: complete for the branch-wide rules and bilingual documentation; implementation remains gated by the R03–R08 evidence.
- Changed the core workflow instruction to C# as the .NET compatibility default and Lua 5.4 as the shared-engine target, with one root binding, strict runtime rejection, typed/read-only host boundaries, strict boolean predicates, detailed compile feedback, resource constraints, and no separate CEL evaluator.
- Changed runtime instructions to require one shared development version/channel for the planned 17-package closure. Kept today's nine published packages authoritative until all 17 candidate artifacts and validation surfaces exist.
- Replaced the bilingual Rust+CEL architecture pages with the dual-runtime shared-Lua architecture and updated bilingual roadmaps and AO/SO expression-governance/CLI notes. Updated AO/SO skill references, designer prompts, validators, and review contracts to select source language from the root binding while keeping C# as the current default and requiring a verified package guide before Lua use.
- Updated `decisions.md` D03/D04 and the plan's §8/§12/R05.3 text to record the user's rule-baseline authorization and remove the old policy-conflict stop.
- Validation: conflict scan found no remaining Rust+CEL policy or C#-only route in active workflow/rule docs; English/Chinese architecture, roadmap, CLI and expression-governance pages have reciprocal links; Markdown link/whitespace checks passed across changed docs; registry checker passed (20 features / 14 cases / 1 .NET baseline); Python runner/comparator tests passed (6). `git diff --check` passed.
- Remaining: R03–R08 implementation and validation; the rule baseline was committed as `a6716322` before the Rust engine work began.

## R03.1 — Rust/Lua 5.4 engine foundation

- Status: complete for the Linux x64 prototype scope; R03 overall remains in progress.
- Source: `src/rust/` workspace; toolchain pin `1.90.0`; `mlua 0.12.3` with `lua54` and `vendored` features; locked `lua-src 551.1.1` embeds Lua 5.4.9. `mlua-sys`'s vendored feature also resolves `luajit-src 210.7.5+63c8f1a`, but its own vendored build code compiles that source only with the separate `luajit` feature. The test queries the linked interpreter's `_VERSION` and requires `Lua 5.4`.
- Build evidence: Linux x64 in `rust:1.90-bookworm`; `rustc 1.90.0 (1159e78c4 2025-09-14)`, Cargo 1.90.0, Debian GCC 12.2.0, target `x86_64-unknown-linux-gnu`. Source package checksum for `lua-src` is recorded in `Cargo.lock`. Build flags are the locked Cargo feature selection (`default-features=false`, `lua54`, `vendored`); cross-compilation and other platform flags remain unverified.
- Implemented: UTF-8 validation, text-only chunk loading, binary chunk rejection, source-located syntax errors, isolated fresh states, strict Boolean predicate results, state-local memory/instruction/wall-clock budgets, and state recovery after limit errors. Standard libraries are not exposed to predicate scripts.
- Validation: `cargo fmt --all`; `cargo test --workspace --locked` — 8 passed, 0 failed; doc tests — 0; `cargo clippy --workspace --all-targets --locked -- -D warnings` — passed. Tests ran in the pinned Docker toolchain described above.
- License record: updated `open-source-dependency-assessment.md` with the exact locked mlua/Lua source and build-only dependency. The root MIT license and bilingual license policy remain in force. Package-level third-party notices/SBOM are still R08 work.

## R03.2 / R03.5–R03.6 — Typed context, versioned C ABI, and .NET smoke

- Status: prototype slice complete on Linux x64; the full R03 acceptance gate remains in progress.
- Implemented Rust `ctx:get` / `ctx:has` against a typed, catalog-checked context; exact `i64` handling; null/missing/false separation; object/array copying with declared array item types; source/catalog/context/memory/instruction/time limits; and caller-buffer C ABI v1. Added an explicit Lua binding route in the .NET expression router while preserving C# as the default. Added a .NET smoke executable that compiles and evaluates the same Lua source through the native ABI.
- Regression found and fixed: the C ABI compile entrypoint wrote a syntax diagnostic into the caller buffer but returned `STATUS_OK`. It now returns `STATUS_SCRIPT_ERROR`; an ABI unit test locks this behavior, and the .NET smoke asserts structured code, category, and field mapping for invalid syntax.
- Validation: `cargo fmt --all -- --check` — passed; `cargo test --workspace --locked` — 23 passed, 0 failed; `cargo clippy --workspace --all-targets --locked -- -D warnings` — passed; `cargo build --release --workspace --locked` — passed; `dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj -c Release` with the release library on `LD_LIBRARY_PATH` — passed; focused .NET `ExpressionCompilerRouterTests` — 3 passed; registry validation — 20 features / 14 cases / 1 captured baseline; conformance Python tests — 6 passed; `git diff --check` — passed.
- Not established: C ABI ownership/concurrency/cancellation comprehensive coverage; source spans/symbol diagnostics; static expression analyzer parity; Build/Edit/Verify host APIs; Native AOT; cross-platform builds, artifact size, cold-start, or package release integration. Current package release closure and version source remain unchanged; the prototype CI does not publish packages.
- Superseded checkpoint: this initial combined entry was written before the typed-context/C ABI implementation and .NET smoke were completed. Its “not covered” and “no Lua route” statements were accurate only at that checkpoint; current implementation and remaining gates are recorded in the following R03.2 and R03.5/R03.6 entries.

## R03.2 — Typed context and table boundary (prototype slice)

- Status: prototype API implemented and unit-tested; card remains in progress until shared D01–D03 fixtures and .NET host behavior are connected.
- Changed: `script-engine/src/context.rs` adds explicit field kinds, a duplicate/path-checked catalog, catalog-gated `ctx:get/has`, JSON scalar/array/object mapping into Lua values, and stable path-bearing errors. Every object child must be catalogued; arrays require a supported primitive `itemType`. Context data is validated before script execution, and a script can mutate only its per-call Lua copy without writing back to host data. `ctx:has` distinguishes missing from present-null and preserves `false` as a Boolean.
- Numeric policy: signed `i64` maps exactly to Lua integer; `u64 > i64::MAX` returns `INTEGER_OUT_OF_RANGE`; JSON decimals return `DECIMAL_UNSUPPORTED`. No floating-point coercion or silent rounding is performed. Deep values fail after 32 levels. These choices are prototype policy, not yet the frozen cross-runtime contract.
- Dependencies: added direct `serde_json 1.0.157`, updated Cargo.lock, and added it to the exact dependency assessment. The full locked prototype dependency graph must still feed an R08 SPDX notice/SBOM.
- Validation at this checkpoint: Rust unit suite had 22 tests, all passed under pinned Rust 1.90.0 Linux x64. The later ABI regression fix and added tests are recorded in the latest R03.5/R03.6 entry below.
- Superseded checkpoint: this 22-test snapshot predates the later .NET interop, ABI, diagnostic, and static literal-path work. Full D01–D03 shared host mapping, Build/Edit/Verify and type analysis remain open.

## R03.5/R03.6 — Resource limits and first .NET C ABI proof

- Status: partial prototypes; R03 remains in progress.
- ABI: added `src/rust/ABI-v1.md` and `src/rust/include/techne_loom_script_engine.h`. The `cdylib` exports ABI version, text compile, strict bool evaluation, and typed context evaluation using caller-owned buffers. Rust tests cover version, false result, non-boolean diagnostic, null non-empty pointer rejection, zero-capacity error output, and catalog/context execution. No Rust-owned pointer crosses the ABI.
- .NET integration: added `LuaScriptEngineNative`, `LuaExpressionCompiler`, explicit `lua` binding route in `ExpressionCompilerRouter`, and Lua binding constants in Abstractions. The default C# compiler route is unchanged. The .NET adapter passes current `ContextFieldCatalog` path/type/nullability and `ExpressionRuntimeContext` values as JSON.
- Executed interop proof: `cargo build --release --workspace --locked`, then `LD_LIBRARY_PATH=src/rust/target/release dotnet run --project tests/rust/LuaInteropSmoke/LuaInteropSmoke.csproj`. Result: “Lua 5.4 .NET C ABI interop passed: true/false typed context results matched.” This is one Linux x64 process/platform and does not prove full detailed feedback parity.
- .NET verification: focused `ExpressionCompilerRouterTests` passed 3/3 under SDK 9.0.321; two pre-existing xUnit analyzer warnings were emitted by unrelated tests. The interop smoke above also built the referenced Common and Abstractions projects successfully.
- CI: added `.github/workflows/rust-runtime-ci.yml` for the feature branch and PRs to development. It runs pinned Rust format/test/Clippy, builds the Linux x64 shared library, runs the .NET interop smoke, and verifies .NET router behavior. It has no package publish step and does not change the active nine-package release set or shared version resolver.
- Validation update: added Rust ABI tests for malformed UTF-8, caller-buffer truncation/full required length, and eight simultaneous independent calls. `cargo fmt --all -- --check`, `cargo test --workspace --locked` (26 passed), Clippy `-D warnings`, and release cdylib build all passed. The focused .NET router suite passed 3/3; the .NET interop smoke passed after those tests completed. Running the two .NET builds concurrently first caused an `obj/Release` file-sharing collision; the focused suite completed and the smoke passed when rerun sequentially.
- Source diagnostic update: named Rust Lua chunks `loom-expression` so parser locations point into the submitted script instead of the Rust call site. The .NET adapter now maps the parser's line into both feedback and primary diagnostic `source_span`; because Lua's parser reports line but not column, the span covers the full source line. The .NET smoke asserts line-level span mapping for invalid syntax.
- Validation: Rust checks above passed again after naming chunks; focused .NET router tests passed 3/3; cross-language smoke passed, including syntax diagnostic code/category/field/span.
- Context isolation update: context-enabled chunks now run inside an environment proxy that exposes only `ctx` and rejects global writes. The shared instruction/time hook applies to context and context-free evaluations; added tests verify environment write rejection and instruction-budget enforcement with context enabled.
- Validation: Rust `cargo test --workspace --locked` — 28 passed; `cargo clippy --workspace --all-targets --locked -- -D warnings` — passed; release build — passed; .NET interop smoke — passed. The global environment boundary is an expression host restriction, not a hostile-code sandbox; `_ENV` reassignment and full sandbox guarantees remain outside what this prototype proves.
- R03.3 partial: added a bounded Lua token scan in `LuaExpressionCompiler` that finds direct `ctx:get/has` calls with unescaped short-string or Lua long-string literal paths and rejects catalog-undeclared paths before native compilation. It skips short/long comments and string bodies, enforces that each used context operation appears in the root binding's declared capabilities, and reports referenced host symbols/resolved capabilities in successful feedback. Runtime validation remains authoritative for dynamic paths and nested/object value checks; this is not a general Lua semantic/type analyzer.
- Validation: focused .NET `ExpressionCompilerRouterTests` — 5 passed, including long-comment/long-string decoys, undeclared literal path spans, and missing capability rejection; cross-language smoke passed with `ctx:get('ready')` in referenced symbols. Existing unrelated xUnit2012 warnings remain in two other tests.
- R03.5 cancellation update: added caller-owned atomic cancellation flags and `loom_lua_eval_context_cancellable_v1`; the Rust instruction hook polls the flag every 1,000 instructions and returns `LOOM.LUA.RUNTIME.CANCELLED`. The .NET adapter allocates/frees the flag around the synchronous call, wires `CancellationToken.Register` to the ABI request function, and throws `OperationCanceledException` with the original token.
- Validation: Rust locked suite — 31 passed, including cancellation requested from another thread; `cargo fmt --all -- --check`, Clippy `-D warnings`, and release build — passed. .NET focused router suite — 5 passed; .NET C ABI smoke — passed, including cancellation mapping. The smoke uses an already-cancelled token to deterministically prove the ABI path; Rust separately proves mid-evaluation cancellation from another thread.
- R03.4 partial: added read-only `loom.object`, `loom.array`, and `loom.null` helpers to authoring environments; Rust converts returned values to canonical JSON with exact integer handling and rejects unmarked/ambiguous tables, non-string object keys, non-contiguous arrays, cycles, unsupported values, excessive depth, non-finite numbers and output over 1 MiB. Added normal and cancellable JSON-output C ABI entrypoints and `LuaScriptEngineNative.EvaluateJson`; this is a typed JSON bridge, not yet the Build/Edit/Verify host or workflow model validator.
- Validation: Rust locked suite — 37 passed, including explicit object/array/null serialization, sparse/cyclic/unmarked/key/number/helper-write rejection, output-buffer sizing, and cancelled authoring evaluation; Clippy `-D warnings` and release build — passed. .NET focused router suite — 5 passed; interop smoke passed and checked canonical JSON from the C ABI alongside predicate diagnostics and cancellation. .NET smoke tests cancellation for both predicate and JSON authoring calls.
- R03.4 host-routing partial: added a .NET `LuaWorkflowScriptHost` with Build/Edit/Verify entrypoint wrappers. It reads script files on the host, invokes local Lua functions with typed `ctx` inputs, returns JSON through the shared C ABI, and maps engine failures into workflow-script feedback. It does not yet deserialize/validate `WorkflowInstance`, merge custom verification results with the built-in model verifier, or connect to AO/SO file-execution callers.
- Host validation: new .NET tests exercise all three named entrypoints against typed context fields and explicit table markers; focused route + host tests passed 7/7. Updated feature CI path triggers and test filter so the new host tests run with the built native library on `LD_LIBRARY_PATH`. YAML parsed and `git diff --check` passed.
- Remaining: full `detailedCompileFeedbackV1` source-span/symbol mapping; callback cancellation and additional buffer-lifecycle coverage; full script host Build/Edit/Verify; Rust and .NET CI package closure/version parity; Native AOT and the seven other RIDs.

## R03.2/R03.3 — Context environment and literal path preflight

- Status: prototype gate expanded; static literal path checking is implemented, while general Lua semantic/type analysis remains incomplete.
- Rust runtime changes: context-aware chunks use a restricted environment proxy exposing `ctx` and rejecting ordinary global writes. The instruction/time hook remains active for both context-enabled and context-free evaluation. Rust tests cover attempted `ctx` reassignment and an infinite loop with context enabled.
- .NET compiler changes: a bounded tokenizer skips short/long comments and strings, then checks direct `ctx:get/has` calls with unescaped short-string or long-string literal paths against the root catalog. An undeclared literal fails before native compilation with `LOOM.LUA.CONTEXT.FIELD_UNDECLARED` and a source span. Dynamic paths remain runtime-checked.
- Validation: Rust locked tests — 28 passed; Clippy `-D warnings` — passed; release build and .NET interop smoke — passed. Focused .NET router tests — 4 passed, including long comment/string decoys and exact path-span mapping. Two unrelated existing xUnit2012 warnings remain.
- Limits: this does not prove a hostile-code sandbox; `_ENV` reassignment is not blocked. The tokenizer does not infer types or symbols, and dynamic path expressions plus object/array member semantics remain checked by the Rust host.
- Host typed-output update: added typed `WorkflowInstance` results for Lua Build/Edit and typed `WorkflowScriptVerificationResult` for Verify on top of the existing JSON bridge. Invalid JSON/model conversion maps to `LOOM.SCRIPT.CONTRACT.INVALID_RETURN`; failed engine execution keeps its original feedback. Validation: focused `ExpressionCompilerRouterTests` + `LuaWorkflowScriptHostTests` passed 7/7 after the change. This is still only typed deserialization: built-in `WorkflowScriptModelVerifier` composition and AO/SO execution wiring remain open.
- Host typed-boundary regression: added a test proving a Lua Build that returns an array instead of a workflow object is rejected as `LOOM.SCRIPT.CONTRACT.INVALID_RETURN`. Focused `LuaWorkflowScriptHostTests` passed 3/3; the prior combined router+host run passed router cases but exposed the temporary verifier wiring attempt's incomplete nested context catalog, so that incomplete wiring was reverted. The host currently deserializes custom Verify output but does not merge the built-in model verifier; full catalog projection and caller wiring are still required.
- Post-host checkpoint validation: Rust 1.90.0 local toolchain — format check passed, workspace tests 37/37, Clippy with `-D warnings` passed, release build passed. .NET ABI smoke passed (“predicates, authoring JSON, diagnostics, and cancellation matched”). Router + Lua workflow host focused tests passed 8/8. Python conformance registry validated 20 features / 14 cases / 1 baseline; conformance runner/comparator tests passed 6/6. `git diff --check` passed.
- Broader .NET test limit: the unfiltered SkillOrchestrator project run first encountered stale `contract.json.lock` files owned by the Docker UID; after removing stale generated locks, the previously affected `WorkflowFragmentEditPilotTests.GovernedGateEditCannotDropRequiredEvidenceReferences`, `WorkflowBuilderExportCliTests.ExportMode_ProducesAndExecutesEditScriptAgainstExternalDraft`, and `SkillOrchestratorValidationTests.CliRun_InvalidGovernedWorkflow_IsRejectedOnLoadWithoutCompile` each passed alone. A subsequent whole-project attempt completed 299 tests before the VSTest host crashed at 300; this is not recorded as a full-suite pass. Focused feature tests and the interop smoke are green.
- License-inventory CI update: added `validate-rust-notices.py` to compare every registry package/version in `Cargo.lock` with `THIRD-PARTY-NOTICES.md`, reject duplicate or stale/missing rows, and require PUC-Rio attribution. Wired it into feature CI and added notice/lock paths to workflow triggers. Validation: all 36 locked registry packages matched; Python syntax check, YAML parse/job presence, and `git diff --check` passed. Artifact-specific SBOM and shipped-package notice closure remain R08 work.
- Cross-project .NET validation: after restoring missing environment-only NuGet assets, `dotnet build Techne.Loom.sln -c Release --no-restore` passed with 0 warnings/errors. Abstractions tests passed 12/12. AO workflow script runtime-version/output-metadata/export tests passed 6/6. The targeted router + Lua host suite remains 8/8. These results verify current .NET compatibility/build boundaries; they do not mean AO/SO CLI calls are routed to the Lua host yet.
- Shared package version baseline: `python3 scripts/tests/ResolveSharedPackageVersion.test.py -v` passed 19/19, including the nine runtime RID packages plus one no-RID Abstractions package, beta/stable high-water selection, and fail-closed cases. This verifies the current nine-package release policy only. The target 17-package Rust/.NET candidate closure and packaging of the Rust native engine remain unimplemented and must pass R06 before package parity is claimed.
- Public license documentation: both English and Chinese license policy pages now link to the Rust third-party notice and dependency assessment, and state that per-package notice/SBOM work remains a distribution gate. Relative link validation and `git diff --check` passed.
- R02.4 CLI process baseline extension: added executable X03 for unified CLI `agent --help` and `skill --help`. Built a real framework-dependent Linux x64 apphost with `UseAppHost=true`, invoked it directly through `conformance_runner.py`, pinned exact stdout/stderr/exit codes, and saved immutable evidence with apphost SHA-256. Repeated execution matched byte-for-byte. Registry now validates 20 features / 15 cases / 2 captured .NET baselines. This adds a routing baseline only; it does not claim workflow, MCP, or Rust conformance.
- R02.4 MCP process baseline extension: added executable X04 with one real unified-apphost SO MCP stdio session containing initialize, initialized notification, and tools/list. Captured request input, exact output frames, empty stderr and exit code; repeat execution matched the pinned evidence. Registry validates 20 features / 16 cases / 3 captured .NET baselines. Package release closure remains separately pending in X02/R06.
- R02.4 AO MCP baseline extension: added executable X05 with a real unified-apphost AO MCP initialize, initialized notification, and tools/list exchange. Captured input and output, validated each returned frame as JSON, repeated the runner with exact evidence match, and updated MCP/CLI feature mappings. Registry now validates 20 features / 17 cases / 4 captured .NET baselines. Rust MCP parity and X02 package release closure remain pending.
- R02 baseline replay CI: feature workflow now triggers on `plans/rust-runtime/**`, publishes a Linux x64 self-contained unified apphost, and reruns X03–X05 through `conformance_runner.py`. Local framework-dependent real-apphost replays for all three cases passed; workflow YAML parsed with all replay steps present. GitHub-hosted self-contained execution remains pending the branch CI run.
