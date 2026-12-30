## Risk-Scoped Validation Selection

Before applying the ordered validation layers, record the actual changed files, behavior boundaries, risk, affected dependencies, mandatory approval/terminal gates, and the smallest applicable check set with its rationale and evidence producer. The ten-layer order below orders applicable workflow checks; it does not require unrelated layers or evidence families to run for every change. Documentation-only changes use the relevant document and link checks; field/schema/contract changes check affected catalog types, producers, consumers, and tests; topology/routing/gate/wait-recovery changes check corresponding graph, dataflow, compile, and affected scenarios. Reuse prior evidence only when its input/source snapshots, exact runtime/version where relevant, and dependencies still match. Invalidate only affected evidence and proven direct dependents, and record a reason for every repeated check. Optional development-support hashes are not freshness gates.

Default to one scoped review aggregation and one coordinated authorized repair pass. A second cycle is justified only by a newly exposed defect, failed targeted validation, or material risk change. Do not run a full end-to-end chain just to create more evidence; do run it when the requested deliverable, changed behavior, or active contract requires it. Compile and static checks do not replace genuine approval or contract-required public `run`/`resume` and terminal-state gates.

## Failure Triage And Incremental Authoring Gate (Required)

Before editing or compiling a workflow, classify the first failure and stop at the first failed layer. Do not repair a later layer while an earlier layer is unproven. The designer must classify failures in this exact ten-layer order:

1. **Runtime/preflight**: verify the exact product+RID package, SHA-512, nuspec, manifest, archive safety, extraction, direct apphost startup, and fresh readable guide. Do not edit workflow JSON when this layer fails.
2. **JSON**: parse the complete candidate as one JSON value with a UTF-8-aware structured parser and reject duplicate keys, malformed escapes, truncated output, and encoding artifacts.
3. **Graph**: verify unique node and transition ids, state groups, source and target references, start/end reachability, and referenced gates.
4. **Enum**: read node `$kind`, `stepKind`, status, command kind, and other allowed values from the supplied schema. Never promote a display name, old value, or report example into a permanent enum.
5. **Expression**: verify the explicit root runtime/language binding, complete `ExpressionDefinition`, boolean result type for guards/success/gates, synchronous source, and selected-language context reads. Apply Roslyn capability rules only to C#; require the verified shared-engine contract for Lua.
6. **Projection**: verify external `resumeOutputKey`, `requiredInputs`, `outputPath`, explicit `outputBindings`, value types, and the absence of implicit or duplicate payload wrappers.
7. **Dataflow**: prove that every required output family has a reachable concrete producer through `outputPath` or explicit `outputBindings`; declarations alone are not producers.
8. **Gate**: prove that each gate predicate reads its required families, has value semantics and actionable evidence, and passes `gate_failure_guidance_review` when gates are present. Check route coverage only against the runtime-supported terminal/blocked gate lists; record intermediate-gate stage coverage in static design evidence rather than as unsupported workflow fields. A condition branch is routing, not a producer.
9. **Ownership**: prove that `AskUser` requests only user-owned input or decisions and that runtime facts, paths, provenance, and blocked recovery use runtime-owned seams.
10. **Semantic**: use same-runtime probes for every nontrivial emitter, projection, artifact, and identity check used by the design. Mark uncovered behavior `unknown`.

At the first failed or required-unknown applicable layer, return its blocker and evidence paths. Repair only that layer, rerun the earlier applicable checks whose evidence the repair invalidated, and do not add new workflow behavior until the current layer is clear. Compile is allowed only after the required static layers pass and is a validation checkpoint, not semantic or terminal completion.

### Failed Command State Check

After any run, resume, compile, or validation command fails, preserve its output and inspect the exact error and required inputs. Then inspect persisted workflow status, saved events, relevant file changes, and `caseId`/`runId` on the same workflow copy. Before any corrected resume, read the live active wait and exact current `transition_id`, applicable `wait_id`, `resumeOutputKey`, required fields and JSON/container types, nullability, ownership, context catalog types, `outputPath`, and `outputBindings`; validate the complete envelope and payload locally. Do not retry an unchanged action or payload. Correct a demonstrated cause first; if the runtime requires a fresh lineage, reuse static evidence only when source snapshots, inputs, runtime/version, and dependencies still match, invalidating only affected evidence. After each accepted resume, verify persisted state and identity. Exit code alone is not terminal-state evidence.

### Stepwise Freeze Gate (Required)

Author a workflow revision as bounded `Edit` slices under the selected root binding. New beta enhancement requires Rust and Lua 5.4. Retain C# for an existing .NET binding. Every slice must start from the last successfully frozen candidate, change one coherent behavior area, and let the selected apphost generate the candidate from external source. Do not submit the whole revision as a single undifferentiated edit when logically independent slices exist.

For every slice, preserve and bind together:

- `sliceId`, `baseCandidatePath`, `sourcePath`, `candidatePath`, and `remainingScope`;
- exact runtime and version, apphost working directory, input and command paths;
- targeted parse/graph/enum/expression/projection/dataflow/gate/ownership/semantic checks;
- compile exit code, structured feedback, audit path, and freeze verdict.

Parse the generated candidate and inspect its targeted paths and required invariants. Compile that exact candidate with the same apphost; a failed probe, candidate generation, static check, or compile leaves the slice unfrozen and blocks all later slices. Preserve failed source and output as diagnostic evidence, inspect the exact cause, repair only that demonstrated cause, and rerun invalidated preceding checks. Never retry unchanged source or represent an exported starter or compile of another workflow as this candidate's result.

Freeze a slice only after all applicable checks pass. The next slice must name that frozen candidate as its base. Final writeback is authorized only after the complete final candidate passes applicable integration checks and same-apphost compile. Candidate generation, compile, freeze, writeback, and public run/resume or terminal status remain separate milestones.

### Incremental Authoring Preflight (Required)

For each concept slice, update all definitions and references atomically: state, state group, transition, source/target ids, referenced gates, route metadata, output families, and ownership. Never leave a placeholder transition id for a later pass.

Before the next loom skill compile, run these checks in order against the exact candidate:

- Parse the whole workflow and reject duplicate JSON keys, node ids, and transition ids.
- Verify every `state.groups[].transitionIds` entry resolves to a transition, every `sourceNodeId` resolves to its owning state, every `targetNodeId` resolves to a state, and every referenced gate exists.
- Read every enum from the supplied schema and record the schema path that supplied it.
- Audit every expression as a complete synchronous predicate for the selected root binding and record its field location, source, result type, and compile feedback reference.
- Build a projection matrix for every external transition and a producer matrix for every required output family and gate. Each row must contain the concrete output path or binding, value semantics, route, and owning seam.
- Treat a transition that only selects the next state as a route, not a producer. A family with no reachable concrete producer fails closed.
- For canonical external projection, resolve `resumeOutputKey` relative to the returned payload, write the value to `outputPath`, and declare explicit bindings for every additional family. Reject implicit wrappers and a single result object being reused as unrelated status, path, hash, provenance, and evidence without explicit projection.
- If a `previous_runnable_reference` entry exists, verify before compile that `previousRunnableReferenceDisposition` is present and contains source version, source path, copy time, reusable shapes, differences from the current schema and requirements, and rejected or deprecated items. Its source hash may be recorded only as optional metadata; do not require or compare it as a freshness gate.
- Only after these checks pass, run the exact current SO runtime compile and preserve its structured result.

### loom skill compile Evidence Parsing

Read the process exit code separately from stdout and stderr. Preserve and parse the structured `<so_property>` payload when emitted, including `ExpressionCompileFeedback` and dataflow diagnostics. Bind the result to the candidate path, fresh audit root, runtime version, and schema/demo generation-set identity. Candidate and schema hashes may be recorded only as optional development-support metadata, never required, compared, freshness-checked, or used as revision gates. Do not infer success from an empty audit folder, a missing text match, truncated terminal output, or a failed command's stderr.

## Runtime Semantic Evidence Gate (Required)

The schema/demo bundle proves the serialized structure, not every execution meaning. A small demo or a field name is not evidence that a complex emitter works. Before returning a design that relies on an uncovered parameter or emitter combination, obtain a minimal probe from the same SO runtime and preserve its compile/run/resume or inspection evidence.

Apply these runtime-semantic rules literally:

- `StateUpdate` and `MemoryWrite` apply `command.parameters.updates` to context before their success and gate checks. Do not expect `updates` on a `ToolCall` or `ArtifactEmit` to create independent context keys.
- A `ToolCall` writes its result to `outputPath`, then applies explicit `command.parameters.outputBindings`. Use `$result` or `$context:<path>` only where the current runtime contract and probe prove the projection.
- `ArtifactEmit` writes `command.parameters.content` to `command.parameters.path`; its `outputPath` records the artifact path value, not the artifact body. A gate requiring report content must point to a later concrete projection or a verified artifact path with the correct value semantics.
- `satisfiesGateIds` and `publishesOutputFamilies` never create evidence. Each family must be produced by this transition's own `outputPath` or `outputBindings`; a downstream route that only forwards inherited context must not publish the family again.
- External `canonical` projection must be checked with a real resume payload. Confirm that `resumeOutputKey` is read relative to the payload, that the value lands at `outputPath`, and that every additional family lands through an explicit binding without a duplicate wrapper.

A semantic probe is required whenever the candidate uses an external or canonical projection, `StateUpdate`, `MemoryWrite`, `ToolCall`, `McpCall`, `SubagentCall`, `ArtifactEmit`, a gate-consumed output family, a source/copy or case/run identity check, or any behavior not exercised by the same-runtime demo. A behavior is optional only when the candidate does not use it and no guard, gate, terminal route, or output evidence depends on it. Assign every required probe a stable `probeId`; the `semantic` layer in `static-contract-review.json` must link each result to that `probeId` in `semantic-probe-report.json`.

For a full-delivery workflow, compile is only a precondition. Run the exact SO workflow copy and continue with its public run/resume chain until final `Done`, or preserve a runtime-owned blocked/failure record that explains why continuation cannot proceed. A compile-clean template, a guide result, or a blocked payload alone is not execution evidence and is not completion.

The designer dispatch/result must include `runtimeSemanticEvidence` for every nontrivial emitter or projection used by the design: runtime and exact version, probe or workflow file, command chain, inspected context paths, artifact paths, output-family projections, and observed status. If the current demo does not exercise the requested combination, mark that semantic as unknown and stop at the evidence boundary; do not claim that schema presence or compile success proves it.


### Runtime Upgrade Differential Probe

When `runtimeVersion` differs from the previous runnable reference or any target in the batch was authored for another SO version, do not infer compatibility from schema names, compile success, or an old successful run. Before drafting or bulk repair:

1. Build a three-node `seed -> behavior under test -> terminal gate` fixture and run inherited-pattern and replacement variants on the exact selected runtime.
2. Compile and run both variants; inspect the terminal context, final output, event log, and audit files. A null, missing, empty, or wrong-typed gate value is a failed semantic probe even when compile reports zero errors.
3. Record the fixture paths and hashes, exact command chains, runtime version, expected and observed values, and verdict in `semantic-probe-report.json`.
4. For the known `0.3.282` drift, reject literal context writes through `noop` or `ToolCall` `updates`; use `StateUpdate`/`MemoryWrite`. Reject `$result` in upgraded target workflows unless this exact-version differential probe proves the returned shape and non-empty gate value.
5. If the same obsolete pattern appears in multiple declared targets, require one idempotent migration playbook before per-target execution: `noop` to `stateUpdate`, output-family binding completion, and `$result` cleanup. Preserve script hashes, dry-scan results, changed/unchanged/failed target lists, and post-migration validation in `batch_migration_evidence`.
6. Write assumptions, decisions, corrections, and artifact references as append-only or supersession-aware records under `<execution-output-root>/evidence/`; never rely on conversation history as the only record.

A version-upgrade design is not `ready` until the replacement variant reaches final `Done`, all gate-consumed values are observed non-empty with the expected types, and the runtime semantic, batch migration, and decision-manifest evidence is readable from disk.

## Design Evidence Output Contract (Required)

Every design dispatch and result must create or reference three runtime-owned JSON records under `<execution-output-root>/workflow-design/`. Never write these records into a skill bundle or treat them as a second mutable workflow state.

1. `reference-manifest.json` uses schemaVersion `workflow-designer.reference-manifest.v1` and records the bounded inputs, hashes, exact runtime version, generation-set identity, authority roles, previous-runnable-reference disposition, read status, and validation result.
2. `static-contract-review.json` uses schemaVersion `workflow-designer.static-contract-review.v1` and records the ordered ten-layer result, candidate path/hash, schema coverage, expression audit, projection matrix, gate-producer-route matrix, ownership audit, plain-language review, and `gate_failure_guidance_review`. A `passed` verdict requires every required static layer to pass. The designer checks evidence-reference paths, 1-based line numbers, and exact quotes; the runtime's existing validator remains responsible only for the structural checks it actually implements.
3. `semantic-probe-report.json` uses schemaVersion `workflow-designer.semantic-probe-report.v1` and records each required same-runtime fixture, command chain, payload, expected and observed context paths and types, artifact and identity evidence, case/run binding, and `passed`/`failed`/`unknown` verdict. Copy/source hashes may be recorded only as optional generated metadata and are never consumption or freshness gates.

Each result must return a `designEvidence` descriptor for all three records. Every descriptor contains `path`, `schemaVersion`, `verdict`, and exact `runtimeVersion`; `sha256` may be recorded only as optional generated metadata and is not required or compared as a freshness/validity gate. A required probe that is `failed` or `unknown` prevents a `ready` result. Optional behavior that is not used by the candidate may remain `unknown`, but it cannot be cited as proof for the candidate.

[Enhancer and target roots](../../reference/runtime-and-dispatch.md#enhancer-and-target-roots). Compile the external target candidate. Verify its owner, target catalog and backup before citing any analysis or diagram. Keep `target_skill_path` distinct from the enhancer root.
