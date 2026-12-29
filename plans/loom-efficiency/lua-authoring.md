# Lua workflow authoring helper experiment

[Efficiency plan](../loom-efficiency-plan.md) · [Measurement rules](measurement.md)

## Scope and runtime seam

This is a small experiment over the existing Rust `eval_authoring_json` API. It uses the same bounded Lua 5.4 engine and the existing `loom.object`, `loom.array`, and `loom.null` markers. The standard CLI validates each candidate. The example source is [lua_workflow_builder.lua](../../src/rust/script-engine/examples/lua_workflow_builder.lua). Real Rust calls and assertions are in [lua_authoring_helpers.rs](../../src/rust/script-engine/tests/lua_authoring_helpers.rs).

The internal `build(input)` result is an envelope with `workflow` and `sourceMap`. the required CLI `Build(input)` wrapper returns only the workflow. Rust `eval_authoring_json` tests assert the envelope map. The current CLI contract has no source-map result field, so the real CLI compile test verifies only the candidate. Source-location diagnostics are verified at the authoring-engine boundary, not claimed as CLI diagnostics. The integration test invokes real `loom skill --workflow-script --mode build` and `loom skill compile` routes with the checked-in example and fixture.

A draft is the default. The fixture selects a ready workflow with `ready = true`. The Cargo integration test runs it, submits two fresh results from the persisted waits, replays both operation IDs and checks the completed instance. Only `loom.kind`, `loom.text`, `loom.slug`, `loom.fail`, `loom.pairs` and `loom.ipairs` are added to the existing read-only Lua helpers.

The experiment builds state nodes, tool transitions, `waitResume` transitions, and two-way `conditionBranch` transitions. It preserves supplied descriptions and IDs, makes IDs from stable explicit keys when omitted, checks duplicate IDs and targets, and checks declared required outputs across both condition branches. Each node requires an explicit positive Lua source line because `debug` is unavailable in the restricted engine. Error strings include the source line and generated or explicit ID where useful.

## Example input model

The helper consumes structured `input` fields rather than embedded workflow JSON. Its source defines a local `build(input)` function and exposes `Build(input)`. the engine supplies the structured JSON as the read-only `input` global. Inputs have `base`, `sourceFile`, `states`, `tasks`, and `conditions`. State `transitionIds` list outgoing transitions. A task names its target and tool. Setting `wait = true` makes its transition a single `waitResume` boundary. Conditions contain exactly two branches with target, guard, pass expression, and declared `produces` paths. `requiredOutputs` must appear in both branches. The fixture follows this route.

```mermaid
flowchart LR
    S["🟢 Start"] --> C["🧰 Collect"]
    C --> R["🔎 Review"]
    R --> W["⏸️ External wait"]
    W --> Q["🔀 Condition"]
    Q -->|"complete"| D["✅ Done"]
    Q -->|"incomplete"| D
```

Legend 🟢 state entry · 🧰 internal task · ⏸️ external wait · 🔀 condition · ✅ terminal state

The engine’s explicit table markers preserve an empty object `{}`, empty array `[]`, explicit `loom.null`, and a missing key as separate values. `base = null` is rejected. an absent `base` creates an empty object. The host still owns canonical serialization and any schema-level handling of those values.

The compile fixture uses the existing external-file CLI contract:

```text
loom skill --workflow-script --mode build --script-file src/rust/script-engine/examples/lua_workflow_builder.lua --input-file <lua_authoring_input.json> --output-file <workflow.json>
loom skill compile --workflow-file <workflow.json>
```

Both paths must be real files before the first command. The Rust test runs these commands against `CARGO_BIN_EXE_loom`. no current validation result is claimed here.

## Coverage and limits

Rust tests execute the helper with real `eval_authoring_json` calls. They cover a sequential task path, one external wait, a condition, generated and explicit IDs, retained descriptions, source locations, missing target, duplicate ID, invalid command parameters, a branch without a required producer, and a parallel projection conflict. The conflict check rejects two supplied projections that claim the same path. it does not build a parallel workflow.

States receive ordinary one-transition `firstPass` groups, but the prototype does not add fan-out, aggregation groups, merge nodes, retries, `Edit`, or `Verify`. It does not define context fields, validate expression semantics, prove workflow ownership, or perform the host’s complete compile checks. A helper-side producer check is a local early diagnostic only. the full workflow compiler remains authoritative and rejects structures the selected runtime cannot execute.

## B05 comparison using existing SO samples

The two checked-in Lua-bound SO templates provide scale and semantic anchors. These are workflow JSON templates, not Build-script baselines, so their counts do not measure authoring effort or model input.

| Sample | States | Commands | Conditions | `waitResume` transitions | Total nodes | Lines | UTF-8 bytes |
|---|---:|---:|---:|---:|---:|
| Plan-Execution SO template | 21 | 25 | 5 | 17 | 51 | 2,029 | 90,679 |
| Skill-Enhancement SO template | 31 | 35 | 8 | 13 | 74 | 3,283 | 189,043 |
| Helper source + CLI input fixture | — | — | — | — | — | 202 | 10,259 |

The helper source is 175 lines / 8,695 bytes and the standalone CLI fixture is 27 lines / 1,564 bytes (202 / 10,259 combined). That footprint is a reusable prototype plus one small test input, while each existing row is a full governance workflow JSON. the figures are not a like-for-like authoring-cost denominator. They make the difference in comparison scope explicit. The helper covers the recurring state, command, condition, and external-wait shapes visible in both samples. It intentionally does not claim to represent their workflow governance, ownership, retry policy, gates, audit, or business details. The historical B05 writing-time, repair-round, and token evidence is not present in this checkout, and these JSON templates are not a before/after authoring pair. The exact counts above are structural footprint data, not measured B05 effort. No time, token, or correction-round reduction is established. A valid B05 result needs equivalent intent in each sample, both baseline and helper source plus input, correction rounds and compile failures, and canonical graph comparison.

Until that evidence shows a net gain, keep the prototype opt-in and add no fan-out or other abstraction. The full existing Build/Edit/Verify path remains the recovery route.
