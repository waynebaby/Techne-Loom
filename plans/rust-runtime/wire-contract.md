# Wire Contract Inventory

Status: complete for R01.2 (static inventory). No schema copy is being created. The .NET Abstractions models and `WorkflowJsonSerializer` remain the current authority. Unknown/missing/null test gaps and uncertain field ownership are called out explicitly.

## Serializer behavior

| Rule | Evidence | Effect |
|---|---|---|
| Property names | `WorkflowJsonSerializer.CreateDefaultOptions`: camelCase, except explicit attributes | Normal CLR properties write lower camel case; `[JsonPropertyName]` is authoritative. |
| Nulls | `DefaultIgnoreCondition = WhenWritingNull` | Null-valued properties are omitted on write; absent optional properties read as null/default. |
| Enums | `JsonStringEnumConverter(JsonNamingPolicy.CamelCase)` plus custom `ConcurrencyStrategyJsonConverter` | Ordinary enums write camel-case strings and reject unknown string names; the configured converter allows numeric enum inputs by default, so numeric/undefined values need validation evidence. Concurrency strategy has a specific canonical/legacy mapping below and rejects non-string inputs. |
| Nodes | `ITaskNode` polymorphism uses `$kind`: `state`, `command`, `expr`, `tbr` | Unknown or missing polymorphic kind is rejected by System.Text.Json. Node dictionary keys are node IDs; validation checks model consistency. |
| Expressions | `ExpressionDefinitionJsonConverter` | Reads a string shorthand or an object; writes an object with `kind`, `source`, optional `entryPoint`, `resultType`. Unknown object properties are ignored by the converter. |
| Context / `object?` | `InferredTypeJsonConverter` | JSON booleans/null/strings/numbers/arrays/objects infer to bool/null/string or ISO-like `DateTimeOffset`, Int64/decimal/double, `List<object?>`, and ordinal dictionaries. Large numeric values may fall back to double; round-trip precision requires conformance evidence. |
| Unknown properties | Default `System.Text.Json` options; no `UnmappedMemberHandling=Disallow` | Unknown fields are skipped for ordinary model deserialization unless a type-specific converter says otherwise. |
| Required fields | No `[JsonRequired]` on reviewed model fields | Missing fields receive initializer/default values; business validity is enforced by owning validators, not JSON requiredness. |

## `WorkflowInstance` root

Default serialized names are camelCase. CLR non-nullability is not a required-on-wire marker; nulls are omitted when writing.

| Wire field | CLR type | Default / nullability | Ownership evidence |
|---|---|---|---|
| `instanceId` | string | empty string; non-null | Runtime instance identity. |
| `nodes` | `Dictionary<string, ITaskNode>` | empty map; non-null | Authored workflow graph, then runtime-owned instance copy. Polymorphic `$kind` applies to values. |
| `templateKind`, `ownerSkillSlug` | string? | null / omitted | Skill ownership/template fields; validator enforces required values for owned templates. |
| `taskType`, `workflowKind` | string? | null / omitted | Governed business identity; validation required by runtime policy for governed instances. |
| `caseId`, `runId` | string? | null / omitted | Business execution lineage IDs; preserved on one external copy. |
| `runtimeBinding`, `runtimeVersion` | string? | null / omitted | Runtime identity/binding; compile/runtime selector validates supported values. |
| `expressionBinding` | `ExpressionBinding` | new default contract | Authored runtime/expression contract; nested fields below. |
| `contractBinding` | `ContractBinding?` | null / omitted | Authored contract location and format. |
| `validation` | `WorkflowValidationContract?` | null / omitted | Authored validation/gate contract. |
| `lastGateEvaluation` | `GateEvaluationResult?` | null / omitted | Runtime-produced evaluation state. |
| `startNodeId`, `currentNodeId` | string | empty string | Start is authored; current node is runtime state after execution begins. |
| `endNodeId` | string? | null / omitted | Authored or derived terminal endpoint; ownership requires caller-specific verification. |
| `status` | `WorkflowStatus` | `ReadyToStart` | Runtime-owned execution state. Enum serialized as camel-case string. |
| `context` | `Dictionary<string, object?>` | empty ordinal map | Business context; field ownership/type/nullability comes only from the owning context catalog. |
| `history` | `List<WorkflowHistoryEntry>` | empty list | Runtime-owned append-only execution history. |
| `version` | int | 0 | Runtime state/concurrency version. |
| `activeWaitGroups` | `List<PendingWaitGroup>` | empty list | Runtime-owned pending wait state. |
| `fanoutCancellationSignals` | `List<FanoutCancellationSignal>` | empty list | Runtime-owned cancellation state. |
| `lastActivityUtc`, `lastHeartbeatUtc`, `leaseExpiresUtc` | `DateTimeOffset?` | null / omitted | Runtime-owned timestamps/lease. |
| `leaseOwner` | string? | null / omitted | Runtime-owned lease. |

## Expression and scripting contracts

### `ExpressionBinding`

| Wire field | Type | Default / nullability |
|---|---|---|
| `language` | string | `csharp`; non-null |
| `languageVersion` | string | `12`; non-null |
| `contractId` | string | `loom.expression.csharp`; non-null |
| `contractVersion` | string | `1`; non-null |
| `requiredExpressionCapabilities` | string[] | empty; non-null |
| `compileFeedbackContract` | string | `detailedCompileFeedbackV1`; non-null |

Capability literals are constants in `ExpressionCapabilityIds` and include context get/has/indexer, ordinal string operations, math, timespan, regex, invariant parsing, and bounded collections. Unknown capability behavior is compiler-specific and must be recorded in R01.3.

### `ExpressionDefinition`

| Wire field | Type | Default / nullability | Notes |
|---|---|---|---|
| `kind` | string | `predicate`; non-null | String shorthand reads with this default. |
| `source` | string | `true` for constructed default; object-converter read missing source becomes empty string | String shorthand maps to source. |
| `entryPoint` | string? | null / omitted | Optional. |
| `resultType` | string | `bool`; non-null | Object-converter read missing value becomes `bool`. |

### Workflow script model types

| Type | Fields (camelCase unless explicit) | Default/nullability summary |
|---|---|---|
| `WorkflowScriptInput` | `runtimeBinding`, `runtimeVersion`, `contractBinding`, `context`, `options` | Binding defaults empty string; optional version/binding null; context/options empty read-only maps. |
| `WorkflowModelReference` | `schemaId`, `schemaVersion`, `runtimeBinding`, `runtimeVersion`, `rootFields`, `nodeFields`, `requiredRootFields`, `requiredNodeFields`, `transitionGroupFields`, `requiredTransitionGroupFields`, `allowedValues`, `expressionDefinitionFields`, `commandParameterContracts` | IDs/binding default empty strings; version nullable; lists/maps default empty. |
| `WorkflowScriptVerificationResult` | `passed`, `checks`, `failures`, `testCases`, `totalChecks`, `passedChecks`, `failedChecks`, `skippedChecks`, `runtimeEvidenceObserved`, `normalizedDiff`, `evidenceReferences` | False/zero/empty collection defaults; `normalizedDiff` is ordinal map. |
| `WorkflowScriptDiagnostic` | `id`, `severity`, `message`, `startLine`, `startColumn`, `endLine`, `endColumn` | Strings default empty; source positions nullable integers. |
| `WorkflowScriptExecutionFeedback` | `status`, `scriptFile`, `entryPoint`, `compilerIdentity`, `diagnosticCode`, `diagnosticCategory`, `suggestedFix`, `error`, `diagnostics` | Status defaults `failed`; compiler defaults `Microsoft.CodeAnalysis.CSharp`; optional strings null; diagnostics empty. |
| `WorkflowScriptExecution<T>` | `value`, `feedback` | Value nullable; feedback defaults new object; `IsSuccess` is computed and not serialized. |

### `ExpressionCompileFeedback` wire names

Explicit snake_case `JsonPropertyName` overrides camelCase. All fields below serialize even when nullable (the current serializer omits nulls).

| Wire fields | Type/default summary |
|---|---|
| `status`, `language`, `language_version`, `contract_id`, `contract_version`, `field`, `diagnostic_code`, `diagnostic_category`, `severity`, `message`, `compiler_identity` | string, default empty |
| `workflow_id`, `gate_id`, `transition_id`, `suggested_fix`, `kind`, `entry_point`, `result_type` | nullable string, default null / omitted |
| `source_span` | nullable `ExpressionSourceSpan` |
| `referenced_symbols`, `capabilities`, `warnings` | string lists, default empty |
| `diagnostics` | `ExpressionCompileDiagnostic[]`, default empty |
| `truncated` | bool, default false |
| `diagnostic_count` | int, default 0 |

`ExpressionSourceSpan` uses `start_line`, `start_column`, `end_line`, `end_column` integers (default 0). `ExpressionCompileDiagnostic` uses `code`, `category`, `severity`, `message`, nullable `source_span`, nullable `suggested_fix`.

## Pending wait state

All names are camelCase and all members are on the serialized workflow instance; runtime owns this state.

| Type | Wire field | CLR type | Default / nullability |
|---|---|---|---|
| `PendingWaitGroup` | `instanceId`, `transitionId` | string | empty string |
|  | `concurrencyGroupId`, `correlationKey`, `targetStateId`, `timeoutTargetStateId`, `errorMessage` | string? | null / omitted |
|  | `expectedTransitionIds`, `projectedOutputPaths`, `entries` | list | empty; non-null |
|  | `createdAt` | DateTimeOffset | `UtcNow` at object creation |
|  | `originStrategy` | `ConcurrencyStrategy` | `WhenAllPass`; canonical/legacy conversion below |
|  | `completed`, `completionLogged`, `timedOut`, `cancelLosers` | bool | false except `cancelLosers=true` |
|  | `completedAt` | DateTimeOffset? | null / omitted |
|  | `passed` | bool? | null / omitted |
|  | `gateEvaluation` | `GateEvaluationResult?` | null / omitted |
|  | `projectedContext`, `aggregatedContext` | `Dictionary<string, object?>` | empty maps |
| `PendingWaitEntry` | `waitId` | string | empty string |
|  | `expireAt`, `completedAt` | DateTimeOffset? | null / omitted |
|  | `completed` | bool | false |
|  | `resultContext` | `Dictionary<string, object?>?` | null / omitted |
|  | `error` | string? | null / omitted |

`TryCompleteEntry` writes one result context and aggregates its values. `FirstPass` and `WhenAnyResponse` complete the group on the first response; other strategies wait for all entries at this model layer. Runtime semantics and ordering are recorded in R04.

## Concurrency strategy values

| Input wire value | Parsed enum | Write value |
|---|---|---|
| `firstPass`, `whenAnyResponse`, `whenAnyPass`, `whenAllPass`, `whenExpression` | Canonical enum members | Same canonical value |
| `firstSuccess`, `firstResponse`, `all` | Legacy enum members for migration diagnostics | Same legacy value |
| Any other value or non-string | Rejected with `JsonException` | Unsupported enum values reject on write |

## Source and tests reviewed

- Models: `WorkflowInstance.cs`, `ExpressionContract.cs`, `WorkflowScriptContracts.cs`, `ExpressionCompileFeedback.cs`, `PendingWaitGroup.cs`, `PendingWaitEntry.cs`, `ContractBinding.cs`, `WorkflowValidationContract.cs`, `ITaskNode.cs`, `StateNode.cs`, `TransitionBase.cs`, and enum/converter definitions.
- Serialization: `WorkflowJsonSerializer.cs`, `InferredTypeJsonConverter.cs`.
- Tests: `ExpressionContractJsonTests` covers canonical/legacy concurrency values, explicit legacy migration fields, string expression shorthand, full nested snake_case feedback wire names, and clone behavior.
- The field layouts for referenced nested gate/history/fan-out/node types and primary serialization call sites are now recorded below; deeper validators and ownership evidence remain under review.


## Referenced nested workflow types

| Type | Wire fields and behavior | Ownership |
|---|---|---|
| `WorkflowHistoryEntry` | `timestamp`, `nodeId`, `nodeType`, `status`, optional `contextChanges`, optional `message`, optional `fanoutCancellationSignal` | Runtime history; enum values follow ordinary enum handling. |
| `FanoutCancellationSignal` | `signalId`, `instanceId`, `concurrencyGroupId`, `transitionId`, `waitId`, `cancellationRequested`, `lateResultsIgnored`, `reason`, `requestedAtUtc` | Runtime-generated cancellation lineage. |
| `GateEvaluationResult` | `passed`, `instanceId`, `transitionId`, optional `stepKind`, `gateId`, `instanceBinding`, `failedCheck`, `expectedPayloadShape`, lists `receivedPayloadTopLevelKeys`, `requiredInputs`, optional `resumeOutputKey`, `outputPath`, lists `projectedContextPaths`, `missingOutputFamilies`, `emptyOutputFamilies`, map `resolvedOutputPaths`, optional `passExpressionSource`, `nextAction` | Runtime-generated gate result; required-input and context path rules derive from the owning catalog/contract. |
| `TransitionGroup` | `id`, `strategy`, optional `passExpression`, optional `groupTimeout`, `cancelLosers`, optional polymorphic `timeoutTransition`, optional `timeoutTargetStateId`, `joinTargetStateId`, `noPassTargetStateId`, `errorHandlingTargetStateId`, `transitionIds` | Authored graph contract. |
| `StateNode` | `$kind=state`; `id`, `name`, optional `description`, `workflowPhase`, `groups`, optional `expiration`, `entranceTime`, `waitBehavior`, `correlationKeyPath`, `stateFailedExpression` | Authored graph fields plus runtime entrance time. |
| `TransitionBase` / derived | `$kind` is `command`, `expr`, or `tbr`; base fields: `id`, `name`, `description`, `workflowPhase`, `targetNodeId`, `outputPath`, `contractRefs`, `priority` (100), `passExpression`, `guardExpression`, `stepKind`, `terminalRoutes`, `blockedRoutes`, `satisfiesGateIds`, `publishesOutputFamilies`, `publishesBlockedOutputFamilies`, `ownedInputMode`. `CommandTransition` adds `command`, `plan`, `userInput`, `executionTimeout`, `currentRetryCount`, `maxRetries` (10). `ToBeRefinedTransition` adds `designNotes`. | Graph fields are authored; retry count becomes runtime state. |

For transitions, `passExpression` is the wire field and `succeedExpression` is a legacy read marker only; `WorkflowJsonSerializer.Deserialize` inspects raw JSON to preserve legacy declaration flags. `maxRetry` is a legacy ignored CLR alias; `maxRetries` is canonical. `[JsonIgnore]` declaration flags and aliases do not appear on the wire.

## Serialization call sites and evidence map

- Canonical workflow file load/save: `CanonicalWorkflowFileStore.LoadAsync` / `SaveAsync` call `WorkflowJsonSerializer.Deserialize` / `Serialize`; `WorkflowFileExecutionService` routes run/resume/status through that store.
- Script verification/round-trip: `WorkflowScriptModelVerifier`; schema/demo output: `WorkflowSchemaDemoExporter`; fragment design and import paths: `WorkflowFragmentBlueprint`, `WorkflowFragmentDesignSession`, `WorkflowDraftImport`.
- Audit copies read and normalize workflow JSON via `WorkflowAuditArtifactWriter`; workflow events and operation ledger use separate JSONL records and are companion evidence, not a second workflow state authority.
- Relevant tests: `ExpressionContractJsonTests` checks expression shorthand, legacy/canonical strategy values and snake_case feedback. `WorkflowJsonSerializer_MarksLegacyFieldsForExplicitMigration` verifies legacy field declarations. Model and runtime tests under `tests/dotnet/` cover workflow execution, wait persistence and replay; this report has not executed them.

## Ownership notes and remaining R01.2 checks

- `currentNodeId` is seeded from `startNodeId` by AO/SO and then advanced by runtime engines; it is runtime-owned after execution starts. `endNodeId` is a graph/business endpoint and can be set by the AO workflow bridge; verify the remaining producers before freezing.
- `caseId` is copied from the selected workflow/template input; `runId` is refreshed by runtime materialization when the input carries a template run ID. SO governed templates require both before execution.
- `runtimeBinding` and `runtimeVersion` are supplied/filled by the owning CLI runtime for builder input and checked against the selected runtime before accepting script output. They identify the runtime contract and cannot be freely changed by user script output.
- `WorkflowIdentityValidationTests.WorkflowJsonSerializer_RoundTripsWorkflowIdentity` covers task/workflow/case/run IDs; `ExpressionContractJsonTests` covers the listed expression and feedback contracts. No focused tests were found for generic unknown-property skipping, missing-vs-null defaults, or undefined numeric enum values.
- Confirm nested gate/history/fan-out fields against tests and ownership callers; capture any unresolved field as unknown rather than assuming. No new schema or duplicate Rust model has been authored.

## Binding and validation contracts

| Type | Wire field | Type / default | Owner / validation |
|---|---|---|---|
| `ContractBinding` | `path` | string; `assets/so-workflow/contract.json` | Authored reference; owning runtime validates path/asset ownership. |
|  | `format` | string; `json` | Authored format identifier. |
|  | `assetRootInput`, `assetRootPath` | nullable string; omitted when null | Authored/configured asset root facts; resolver validates actual path. |
| `WorkflowValidationContract` | `gates` | ordinal map string → `WorkflowValidationGate`; empty | Authored contract. |
|  | `routes` | ordinal map string → `WorkflowRouteValidationProfile`; empty | Authored contract. |
|  | `declaredUserOwnedFields`, `reservedRuntimeOwnedFields` | string lists; empty | Authored ownership declarations, checked against current context catalog. |
| `WorkflowValidationGate` | `description`, `passExpression`, `instanceBinding`, `failureGuidance` | nullable | Authored gate contract. `passExpression` uses `ExpressionDefinition` converter. |
|  | `requiredOutputFamilies`, `requiredMachineReadableOutputFamilies`, `requiredHumanReviewableOutputFamilies` | string lists; empty | Authored evidence requirements. |
|  | `valueSemantics` | ordinal map string → string; empty | Authored declared value meaning. |
| `WorkflowRouteValidationProfile` | `description` | nullable string | Authored route description. |
|  | `requiredTerminalGateIds`, `requiredBlockedGateIds` | string lists; empty | Authored gate requirements. |

For contract and validation references, nullable reference annotations and defaults are source evidence; the JSON reader does not mark these fields required. Owning validators determine accepted values and ownership.
