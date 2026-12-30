## Deterministic Transition Contract (Required)

### Expression Producer Contract (Required)

Every workflow-designer dispatch must receive and preserve one root expression contract. The machine-readable dispatch payload must include `runtimeBinding`, `expressionBinding.language`, `languageVersion`, `contractId`, `contractVersion`, `requiredExpressionCapabilities`, `compileFeedbackContract`, and `allowedExpressionForms`. Use the selected apphost's verified binding and `detailedCompileFeedbackV1`. Rust uses Lua 5.4 through the shared engine. New beta enhancement requires Rust and Lua 5.4. Retain C# for an existing .NET binding.

For a C# binding, allowed forms are `predicate`, `lambda`, and `method`; each generated `ExpressionDefinition` must include `kind`, `source`, `entryPoint`, and `resultType`, with boolean result type for guards, success predicates, and gate pass expressions. Lua uses the shared engine’s versioned expression forms and typed read-only context API, and is permitted only when the root binding selects that verified engine. The designer must not emit implicit bare context identifiers, unsupported language values, or per-node language overrides. Before writing expressions, read the owning contract's versioned `context_fields` catalog; declare every path, match each `Get<T>` type and output projection to its JSON type, and use `context.Has(path)` only for presence checks.

The dispatch must also include the contract code fragment used to author expressions. `skillHint` may explain the skill being enhanced context, but it is not a substitute for these machine-readable fields. Every expression compile response must preserve `ExpressionCompileFeedback` fields and the `detailedCompileFeedbackV1` contract; raw compiler text alone is insufficient.

### Gate Failure Guidance Hard Gate (Required)

Every `validation.gates` entry is incomplete unless it contains a `failureGuidance` object with `summary`, an immediately executable `nextAction`, and one or more verified `evidenceReferences`. Each evidence reference must contain a target-relative `path`, 1-based inclusive `startLine`, 1-based inclusive `endLine`, and an exact `quote` copied from that file.

The references must point to the specific contract, guide, target `SKILL.md`, workflow source, or artifact instruction that explains how to repair this gate. Absolute paths, estimated line numbers, directory-only citations, bare filenames, and paraphrases in place of quoted source are invalid. A failed gate must leave the next agent with enough information to act without rediscovering the governing rule.

Before returning a workflow template or dispatch success, enumerate every key under `validation.gates` and self-review every gate. Verify the summary, nextAction, and evidence references; reread each cited file; verify that every line range is 1-based and that the exact quote occurs within that range; and verify that the guidance is specific to the gate's required outputs and route. Emit a machine-readable `gate_failure_guidance_review` listing every reviewed gate and its verification status. If any gate fails this self-review, reject the template as incomplete and do not weave it back as successful evidence.

For every transition, require an operator-executable contract instead of descriptive prose.

Each transition must include:

- `id`, source node, and `targetNodeId`
- `stepKind` aligned to real runtime behavior (`ModelThink`, `SubagentCall`, `AskUser`, `WaitResume`, `ToolCall`, or current equivalent)
- concrete `guardExpression` over named context fields (boolean predicate only; no natural-language guards)
- structured `passExpression` over produced output fields, declared as a concrete boolean predicate
- `outputPath` and explicit produced evidence keys/artifact paths
- explicit seam-ownership declaration for required inputs (`user-owned` vs `runtime-owned`)
- explicit fallback transition or blocked seam when success predicates fail

Reject transitions that contain only verbs such as "analyze", "review", "handle", or "continue" without predicates, ownership, and evidence outputs.

### Lua scalar and presence rules

Keep the catalog's JSON types for storage, output bindings and resume payloads. Decide missing and nullable-null behavior before writing each guard, pass expression, group join or gate. Every Lua guard, pass, group and gate predicate must use one final Boolean comparison, `return (<boolean expression>) == true` or `return (<boolean expression>) == false`, with the right-hand Boolean literal unquoted. Use direct calls with literal field paths. Reject local aliases, computed paths and wrapper functions, including reads inside short-circuited branches.

- For a Boolean scalar, a positive condition is `return (ctx:has("approved") and ctx:bool("approved")) == true`. `ctx:bool` accepts a native Boolean or the exact lowercase text `"true"` / `"false"`; it rejects nil, invalid text, numbers, arrays and objects. Calling it on a missing field throws, so guard every read with `ctx:has` unless the field is guaranteed present.
- For a negative route when the field may be missing, use `return (ctx:has("approved") and not ctx:bool("approved")) == true`; missing then denies the route. Do not write `(ctx:has("approved") and ctx:bool("approved")) == false`, because a missing field would pass that negative condition. If the flag is guaranteed present, `return (ctx:bool("approved")) == false` is valid.
- `has` is true for a present nullable null, while `bool` rejects that null. For a nullable Boolean that must be non-null, use `return (ctx:has("approved") and ctx:get("approved") ~= nil and ctx:bool("approved")) == true`; handle an intentional null case separately.
- For equality or inequality between two scalar context fields, guard both fields with `ctx:has` and normalize both with `ctx:text`, for example `return (ctx:has("left") and ctx:has("right") and ctx:text("left") == ctx:text("right")) == true`. Do not use `ctx:text` for a field-to-literal comparison. A present nullable null becomes nil; both null values compare equal. If null must not match, also require each `ctx:get` value to be non-nil.
- For a field compared with a constant, use `ctx:get` and keep the constant in the field's declared type: a string field against `"ready"`, or an integer field against an integer literal. Guard possibly missing values with `ctx:has`; a present nullable null reads as nil and does not equal a non-null constant. Wrap the complete comparison in the required final Boolean comparison.
- For numeric ordering, explicitly parse with `return (ctx:integer("count") >= 10) == true`. Preserve leading zeros when an identifier is compared as text. Invalid, null or out-of-range numeric values must not become zero.
- Never rely on Lua truthiness: `"false"`, `""` and `0` are truthy. Never stringify a table or guess a dynamic value's type. Use these helpers only under the verified Lua 5.4 root binding; keep C# expressions typed and use no per-node language override.

## Canonical Resume Envelope (Required)

Before every resume, inspect the live wait's `requiredInputs`, the owning `context_fields` definitions, `resumeOutputKey`, `outputPath`, and `outputBindings`. Submit missing caller-owned inputs and the newly produced result required by the projection; do not fabricate or duplicate runtime-owned values already present in the same workflow context. Keep required sibling fields at the top level of `payload`; place only the declared projected value under `resumeOutputKey`.

Illustrative envelope only: these payload keys are valid only if the current wait declares them. Use the live contract for correlation nullability, identifiers, field placement, and required new results; never copy this sample blindly. Omit caller-owned inputs already satisfied in context unless the live contract explicitly requires a new value.

```json
{
  "transition_id": "transition.review",
  "correlation_key": null,
  "payload": {
    "target_scope": "...",
    "result": { "status": "complete" }
  }
}
```

For fan-out include the matching uncompleted `wait_id` from the persisted workflow, and refresh it for each retry; the example above is a non-fan-out result. Validate the complete envelope and field types locally before calling resume, preserve the same workflow/case/run lineage, then query persisted status and events. A command's nonzero exit does not by itself establish the resulting workflow state.

## Deterministic Gate Contract (Required)

For `validation.gates` and route gate usage, require machine-checkable criteria.

Every gate must define:

- gate id and applicability class (`terminal`, `blocked-strongest-earned`, or `intermediate`) recorded in the `gate-producer-route matrix` as design evidence; do not add classification fields to workflow JSON unless the exact runtime schema declares them
- explicit pass predicates over context keys and/or artifact existence
- required evidence references (artifact path and/or payload field path)
- missing-data ownership route (`AskUser` only for user-owned fields; runtime facts/artifact paths must use runtime-owned seams)
- runtime-supported route mapping: map terminal gates to `requiredTerminalGateIds` and blocked gates to `requiredBlockedGateIds` on applicable `validation.routes`; map intermediate gates to their stage and producer transitions in the `gate-producer-route matrix` without adding them to the terminal/blocked route lists
- `failureGuidance` satisfying the Gate Failure Guidance Hard Gate above

Reject gate definitions that only state generic outcomes like "approved", "validated", or "complete" without predicates and evidence.

[Enhancer and target roots](../../reference/runtime-and-dispatch.md#enhancer-and-target-roots). For target transitions inspect the target catalog. For an actual enhancement resume inspect the enhancer catalog and the active wait on the original external copy. Keep `target_skill_path` distinct from the enhancer root.
