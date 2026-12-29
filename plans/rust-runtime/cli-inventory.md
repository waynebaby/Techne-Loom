# CLI Route Inventory

This inventory describes the original managed routes. See the [shared executable contract](cli-parity.md) for the revised output, query exit codes, diagnostics and paired tests.

Status: complete for R01.1. Static source/test mapping only; every top-level route is marked static where no unified apphost observation exists. The top-level standalone ask lifecycle currently lacks a test that launches the unified `loom` apphost.

## Top-level `loom ask start`

| Entry and arguments | Input / output | Side effects | Handler chain | Tests | Evidence status |
|---|---|---|---|---|---|
| `loom ask start --contract-file <path>` | Required existing contract file; stdout is an AO `result` envelope containing `action=start`, ask ID, URL, expiry. Errors are AO `error` envelope, exit 2. | Deserializes and validates contract, creates standalone ask-scoped record, starts worker; no `WorkflowInstance` association. | `Program.cs`: `LoomCli.RunAsync` → `HandleAskAsync` → `AoCli.RunAsync` → `AoAskCommand.RunAsync` → `StartAsync` → `AskScopedStandaloneSessionService.StartFromContractFileAsync` → store `CreateStandaloneAsync`. | `AoStandaloneAskCliTests` invokes `ao.dll`, so it covers AO module behavior but not the unified `loom` apphost; `AskScopedSubmissionStoreTests.CreateStandaloneAsk_DoesNotRequireWorkflowAndReturnsAnswersAndReceipt`; unified help/unknown cases in `UnifiedLoomCliTests` (in-process `LoomCli.RunAsync`). | Static only; no unified apphost success/lifecycle test located or run. |

## Top-level `loom ask result` and `loom ask wait`

| Entry and arguments | Input / output | Side effects | Handler chain | Tests | Evidence status |
|---|---|---|---|---|---|
| `loom ask result --ask-id <id>` | Required ask ID; stdout AO `result` envelope with `action=result` and the standalone result snapshot. | Reads the ask-scoped submission store; rejects missing, expired, or non-standalone IDs; no workflow file read/write. | `Program.cs` → `AoCli.RunAsync` → `AoAskCommand.RunAsync` → `GetResultAsync` → `AskScopedStandaloneSessionService.GetResultAsync` → store `GetStandaloneResultAsync`. | `AoStandaloneAskCliTests.AskStartSubmitResult_DoesNotRequireWorkflowAndReturnsTypedReceipt`; store result tests in `AskScopedSubmissionStoreTests`. | Static only; no unified apphost lifecycle test located or rerun. |
| `loom ask wait --ask-id <id> [--wait-timeout-seconds <seconds>]` | Required ask ID; optional initial wait seconds; stdout AO `result` envelope with `action=wait` and result snapshot after submitted receipt. | Watches/polls ask store state until receipt, expiry, or wait handling; no `WorkflowInstance` association. | `Program.cs` → `AoCli.RunAsync` → `AoAskCommand.RunAsync` → `WaitForResultAsync` → `AskScopedStandaloneSessionService.WaitForResultAsync` → store wait and read result. | `AoStandaloneAskCliTests.AskStartSubmitResult_DoesNotRequireWorkflowAndReturnsTypedReceipt`; `AskScopedSubmissionStoreTests` wait cases. | Static only; no unified apphost lifecycle test located or rerun. |
| `loom ask`, `loom ask help`, or any ask argument containing `--help` / `-h` | No files; prints top-level ask usage and returns 0. | None. | `Program.cs` → `HandleAskAsync`. | `UnifiedLoomCliTests.AskHelpUsesOnlyTheUnifiedEntryPoint`. | Static only. |
| `loom ask <unknown>` | Writes unknown ask command plus usage to stderr and returns 2. | None. | `Program.cs` → `HandleAskAsync`. | `UnifiedLoomCliTests.UnknownAskCommandReportsUnifiedUsage`. | Static only. |

Standalone Ask and workflow `AskUser` are separate paths: standalone `CreateStandaloneAsync` creates a store record with no workflow instance ID; workflow receipts are consumed by the owning workflow resume service. Tests explicitly reject resuming a workflow with a standalone receipt (`WorkflowFileExecutionServiceTests.ResumeFromStandaloneAskReceipt_RejectsWithoutMutatingWorkflow`).

## Top-level `loom progress append`

| Entry and arguments | Input / output | Side effects | Handler chain | Tests | Evidence status |
|---|---|---|---|---|---|
| `loom progress append --entry-file <path> --output-root <existing-dir>` | Entry file must be nonempty strict UTF-8 ending in LF. Writes/prints the absolute file URI for `<output-root>/progress-report.md`. | Appends one leading LF plus entry bytes; flushes to disk. Rejects symlink/reparse roots, entry, and target; does not create output root. | `Program.cs`: `LoomCli.RunAsync` → `HandleProgressAsync` → `RunProgressAppend`. | `UnifiedLoomCliTests.ProgressAppendPreservesPriorBytesAndReturnsEncodedFileUrl`, `ProgressAppendRejectsInvalidEntryWithoutChangingTarget`, `ProgressAppendDoesNotCreateOutputRoot`, `ProgressHelpUsesUnifiedEntryPoint`. | Static; tests read but not run. |
| `loom progress` / `progress help` / help option | Prints usage; returns 0. | None. | `Program.cs` → `HandleProgressAsync`. | `UnifiedLoomCliTests.ProgressHelpUsesUnifiedEntryPoint`. | Static only. |
| `loom progress <unknown>` / malformed append | Unknown subcommand and unknown option return 2; argument/input validation errors return 1. | Invalid input is rejected before target append; valid append is the only write path. | `Program.cs` → `HandleProgressAsync` → `RunProgressAppend` / `ProgressError`. | No explicit unknown-subcommand test located; invalid entry and missing output-root tests cover rejected writes. | Static only; coverage gap recorded. |

## Top-level help, guide, modules, and internal worker

| Entry and arguments | Input / output | Side effects | Handler chain | Tests | Evidence status |
|---|---|---|---|---|---|
| `loom`, `loom --help`, `loom -h`, `loom help` | Prints usage to stdout; returns 0. | None. | `Program.cs` → `LoomCli.RunAsync`. | Help string is source-visible; no dedicated `LoomCli` top-level no-args test located yet. | Static only; test mapping gap. |
| `loom --guide` | No arguments; prints one JSON object with version and installed docs/contract/template paths; warnings go to stderr; returns 0. Additional args return 2 on stderr. | `DocumentationBundleInstaller.InstallAsync` installs/copies the English guide bundle from the app assembly to a readable docs root. | `Program.cs` → `HandleGuideAsync`. | `AgentOrchestratorBehaviorTests.CliGuide_ReturnsInstalledEnglishBundlePaths`, `CliGuide_LegacyArguments_AreRejected`, and `SkillOrchestratorCliBehaviorTests.CliGuide_ReturnsInstalledEnglishBundlePaths` launch `ao.dll` / `so.dll`; they do not test unified `loom --guide`. No direct unified-guide test located. | Static and test-source evidence only; no installed apphost run. |
| `loom agent <args>` | Module args are forwarded to AO; no args/help are re-rendered as unified `loom agent` help and return 0. Top-level `ask` and module `--guide` are rejected (exit 2); AO exceptions become AO error envelope/exit 2. | Depends on selected AO handler. | `Program.cs` → `RunModuleAsync` → `AoCli.RunAsync` → AO dispatch in `src/dotnet/Techne.Loom.AgentOrchestrator/Cli/AoCli.cs`. | `UnifiedLoomCliTests.ModuleHelpOmitsTopLevelGuideAndAskCommands`, `ModuleGuideCommandDirectsUsersToTopLevelGuide`; agent behavior tests cover subcommands. | Static only. |
| `loom skill <args>` | Module args are forwarded to SO; no args/help are re-rendered as unified `loom skill` help and return 0. Top-level `ask` and module `--guide` are rejected (exit 2); SO exceptions become SO error envelope/exit 2. | Depends on selected SO handler. | `Program.cs` → `RunModuleAsync` → `SkillCli.RunAsync` → SO dispatch in `src/dotnet/Techne.Loom.SkillOrchestrator/Program.cs`. | `UnifiedLoomCliTests.ModuleHelpOmitsTopLevelGuideAndAskCommands`, `ModuleGuideCommandDirectsUsersToTopLevelGuide`, `SkillOrchestratorCliBehaviorTests.CliHelp_ListsDirectApphostCommands`. | Static only. |
| exact process args `--ask-user-worker` | Reads one JSON bootstrap line from stdin; writes endpoint or sanitized error JSON; waits for worker completion; exit 0/2. | Starts an Ask HTTP worker from the bootstrap’s store root and ask capability. It is internal and workflow-independent at process boundary. | Top-level `Program.cs` guard → `AskScopedWorkerCommand.RunFromStandardInputAsync`; also callable from module dispatch. | Worker setup/endpoint coverage in `AskScopedHttpWorkerTests`; process argument assertions in `AskScopedHttpWorkerTests`. | Static only; exact standalone process mode not run. |
| unknown top-level command | Writes unknown command and top-level usage to stderr; returns 2. | None. | `Program.cs` → final `LoomCli.RunAsync` fallback. | Module unknown-command tests exist; no dedicated top-level `LoomCli` unknown command test located. | Static only; test mapping gap. |

AO supported dispatch entries identified: `ask`, `compile`, `fragment-design`, `skeleton-check`, `phase-compile`, `merge`, `impact`, `prompt-plan`, `prompt-replan`, `run`, `resume`, `status`, `inspect-workflow-fragment`, `inspect-contract-fragment`, `mcp stdio`; special options are `--patch`, `--workflow-script`, and `--schema-demo-output`.

SO supported dispatch entries identified: `ask`, `compile`, `skeleton-check`, `phase-compile`, `merge`, `impact`, `fragment-design`, `copy-audit-step`, `run`, `resume`, `status`, `inspect-workflow`, `inspect-workflow-fragment`, `inspect-contract-fragment`, `inspect-events`, `ls`, `mcp stdio`, `mcp generate-config`; special options are `--patch`, `--workflow-script`, and `--schema-demo-output`. This is a dispatch list, not yet the card’s complete per-command argument/side-effect inventory.


## Test boundary notes

- `AgentOrchestratorBehaviorTests` launches `ao.dll`; `SkillOrchestratorCliBehaviorTests` launches `so.dll`. Their CLI route tests are module-level evidence, not unified apphost tests.
- `UnifiedLoomCliTests` invokes `LoomCli.RunAsync` directly and covers the unified wrapper for module help/guards, ask help/unknown, and progress. It does not launch the published self-contained `loom` apphost.
- The unified `loom --guide`, top-level unknown command, top-level help, and successful ask lifecycle have no direct unified apphost test found in this pass.
