# Dynamic Surface Inventory

Status: in progress. Static source/test map for R01.3; no dynamic behavior was executed.

## Workflow script host

| Entry | Inputs and exact method contract | Output / feedback | Capabilities, side effects and evidence |
|---|---|---|---|
| Build | `WorkflowScriptHost.ExecuteBuilderAsync(scriptFile, WorkflowScriptInput)` invokes one public static non-generic `Build(WorkflowScriptInput)` returning `WorkflowInstance`. | `WorkflowScriptExecution<WorkflowInstance>` plus structured `WorkflowScriptExecutionFeedback`. | Reads the script source file; compilation uses Roslyn C# 12. Only workflow models, a fixed reference set, and synchronous pure computation are intended. File/network/process/reflection/assembly-load/thread/task APIs are rejected by syntax and semantic policy. |
| Edit | `ExecuteEditorAsync(scriptFile, WorkflowInstance workflow, WorkflowScriptInput)` invokes `Edit(WorkflowInstance, WorkflowScriptInput)` returning `WorkflowInstance`. | Same execution/feedback shape. | Workflow input is supplied by the caller; the host itself does not persist the candidate. AO/SO CLI performs external input loading, runtime identity checks, candidate validation, and output write after the script succeeds. |
| Verify | `ExecuteVerifierAsync(scriptFile, WorkflowInstance actual, WorkflowInstance reference, WorkflowModelReference model)` invokes `Verify(WorkflowInstance, WorkflowInstance, WorkflowModelReference)` returning `WorkflowScriptVerificationResult`. | Structured verifier result; built-in model result is merged with custom script result. | The model is read-only by contract. Script verifier cannot replace built-in checks or produce runtime evidence that was not observed. |
| Export | AO/SO `--workflow-script --mode export --input-file ... --output-file ...` reads an eligible workflow draft and emits a C# `Edit` starter; it does not run a caller script. | JSON status with output path and workflow instance ID; nonzero on invalid input/ownership. | `WorkflowJsonToCSharpBuilderExporter`; JSON remains external and canonical. |

`WorkflowScriptHost` validates path/existence/read, adds approved `using` directives and nullable context, checks syntax and semantic policy, compiles into an in-memory assembly, resolves exact public static method signature, invokes it, and returns feedback. It uses a 30-second default `WaitAsync` timeout. The timeout is not a sandbox and does not prove an uncooperative in-process call was terminated.

Host failure families observed in source: `LOOM.SCRIPT.INPUT.MISSING_FILE`, `FILE_NOT_FOUND`, `READ_FAILED`, `SECURITY.UNAPPROVED_API`, compiler diagnostic IDs / `LOOM.SCRIPT.COMPILE.FAILED`, `CONTRACT.MISSING_ENTRY_POINT`, `INPUT.INVALID_TIMEOUT`, `RUNTIME.TIMEOUT`, `CONTRACT.INVALID_RETURN`, `RUNTIME.EXCEPTION`, `RUNTIME.LOAD_FAILED`, and success `LOOM.SCRIPT.OK`. Errors include diagnostic, source positions when available, and suggested fixes.

## Expression compiler and evaluation

| Entry | Inputs and return | Caller / authority | Cache / side effects |
|---|---|---|---|
| `ExpressionCompilerRouter.Compile(binding, definition, field)` | Root expression binding, structured definition, location; returns `ExpressionCompileResult` with feedback and optional immutable boolean delegate. | Shared Common route used by SO validation/runtime and AO compile validation; `csharp` dispatches to `CSharpExpressionCompiler`; other languages return structured unsupported-language failure. | Router itself is stateless. |
| `CompileWithContextFieldCatalog(binding, definition, catalog, field)` | Same plus owning catalog; returns same result with typed field access evidence. | Context-aware validator/compile paths; catalog is the only path/type/nullability/ownership authority. | No catalog argument is accepted by the cache interface; catalog-aware paths call the compiler/router directly. Confirm all runtime call sites before freezing. |
| `CSharpExpressionCompiler.Compile` | C# C#12 `ExpressionDefinition`, bool predicate; successful delegate reads only `ExpressionRuntimeContext`. | Uses `RoslynCapabilityPolicy` exact symbol/signature catalog and optional context type analyzer. | Emits/loads in-memory assembly; no persistent expression state. |
| `CSharpExpressionEvaluator.Evaluate` / `EvaluateBoolean` | String compatibility shorthand plus context and optional binding; returns object/bool or throws `CSharpExpressionException` carrying structured feedback. | Legacy expression adapter used by implementation paths; explicit binding is preserved. | Owns `ExpressionCompilerCache` with default capacity 256. |

Expression failure families: `LOOM.EXPR.ROUTER.UNSUPPORTED_LANGUAGE`, `CONTRACT.UNSUPPORTED_BINDING`, `CONTRACT.UNSUPPORTED_KIND`, `SECURITY.SYNCHRONOUS_ONLY`, `CSHARP.POWERSHELL_SYNTAX`, `SECURITY.UNAPPROVED_API`, `CSHARP.<RoslynId>` / `CSHARP.UNKNOWN`, policy and context-catalog diagnostic codes, `RUNTIME.MISSING_ENTRY_POINT`, and `LOOM.EXPR.OK`. `detailedCompileFeedbackV1` carries language/version, contract identity, source span, code/category/severity, referenced symbols, capabilities, warnings, diagnostic list/count/truncation.

`ExpressionCompilerCache` is an in-memory bounded `ConcurrentDictionary` of lazy successful results. Its key includes language/version/contract/feedback identity, declared capabilities, expression kind/source/entry point/result type. Failed results are removed; an entry from the current key enumeration is removed while over capacity. It does not persist or write workflow data. `field` and any external catalog version are not in the key; the cache interface only exposes non-catalog `Compile`. The field-specific diagnostic behavior on a cache hit needs direct test evidence before relying on it.

## Verification model and merge

`WorkflowScriptModelVerifier.Verify(actual, reference, model, actualJson?, referenceJson?)` performs built-in parse/provenance, runtime binding/version, serializer round-trip, root/node/group field and enum, expression, graph, projection, producer, gate semantics, reference structure, runtime update/artifact/gate and blocked/terminal checks. Runtime-only checks may be skipped when runtime evidence is absent; skipped synthetic checks do not count as observed evidence.

`WorkflowScriptVerificationResultMerger.Merge(builtIn, custom?)` preserves named checks, disambiguates duplicate IDs, combines failures and evidence, records both normalized diffs, and passes only when all cases pass, at least one case exists, and there are no failures. A custom verifier cannot erase a built-in failure.

## CLI seams and file inputs

- AO: `AoCommandHandlers.HandleWorkflowScriptAsync` uses `--mode build|edit|export`, `--script-file`, `--input-file`, `--base-workflow-file`, optional `--verify-script`, `--reference-workflow-file`, `--verification-output-file`, `--output-file`, optional audit/workspace paths. It rejects inline content, preflights input paths, checks binding/version before accepting output, validates candidate, merges built-in and custom verification, writes candidate after success, and reports JSON path/status.
- SO: `SkillCli` in `src/dotnet/Techne.Loom.SkillOrchestrator/Program.cs` has the analogous route; it checks `dotnet-so` identity and verifies before output.
- `--input-file` and `--script-file` are path-only. Export reads external workflow JSON and writes a complete C# starter. No API is supposed to have the script perform file I/O.

## Test evidence found (not run)

- Script policy: `WorkflowScriptHostSecurityTests.FullyQualifiedFileApi_IsRejectedByWorkflowScriptHost`, `ReflectionChain_IsRejectedByWorkflowScriptHost`, `ReadOnlyJsonAndInMemoryHashingAreAllowedByWorkflowScriptHost`, `ScriptSecurityRejectsUnboundedAndSideEffectApis`, `ScriptRejectsNonUtf8EncodingAndNonDeterministicApis`, and catalogued API cases.
- Expressions: `CSharpExpressionCompilerTests.Predicate_CompilesAndExecutesAgainstReadOnlyContext`, `AsynchronousExpressionsAreRejected`, `UnapprovedApisAreRejected`, invalid-source diagnostics, regex/parse/capability and bounded-collection cases; `ExpressionCompilerRouterTests.UnsupportedLanguageFailsThroughStructuredRouterFeedback`; `ExpressionCompilerCacheTests.SuccessfulCompilationIsReused`.
- Verification: `WorkflowScriptVerificationTests` verifies passed/skipped checks, missing root/discriminator, invalid target/expression/projection/producer claims, legacy/unknown group fields, and runtime evidence; `WorkflowScriptRuntimeEvidenceTests` rejects synthetic/insufficient evidence.
- Identity/output: AO/SO `WorkflowScriptRuntimeVersionTests` and `WorkflowScriptOutputMetadataTests` cover pre-execution version rejection and missing output binding/version.
- Export: `WorkflowJsonToCSharpBuilderExporterTests.GeneratedEditor_ExecutesThroughRoslynWithoutEmbeddingWorkflowJson` and export rejection tests.

## Policy conflict to resolve before R03

The current `.github/instructions/loom-workflow.instructions.md` says only C# is supported and describes Rust+CEL as the future canonical expression route, explicitly excluding a Lua scheme. The Rust migration plan currently proposes a Lua 5.4 / `mlua` shared engine for Rust and .NET. The user authorized the Rust/.NET migration and PR, but no explicit choice between these conflicting script/expression contracts is recorded. R03 must not begin until the applicable policy and plan are reconciled; R01 inventory and R02 conformance design are independent.
