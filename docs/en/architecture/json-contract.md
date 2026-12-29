# Workflow JSON Contract

[中文](../../zh-cn/architecture/json-contract.md) | [Root](../README.md)

The canonical JSON contract is the portability layer between ecosystems and callers.

Repo-wide loom terms such as **weave out** and **weave back** are defined in [Workflow Terminology](workflow-terminology.md). This page keeps the JSON contract names explicit.

## Contract Goals

- Encode workflow structure without host-specific dependencies.
- Preserve explicit step kinds, state, history, artifacts, and waits.
- Support deterministic SO execution and AO control-state exchange.

## Minimum Direction

- A workflow instance contains identifiers, nodes, current position, context, history, and status.
- Step or transition kinds stay explicit in serialized form.
- Blocking returns are machine-first payloads with required input contracts. In repo terminology, these are weave-out surfaces.
- AO resume input and SO external step results use structured envelopes instead of prose-only callbacks. In repo terminology, those envelopes are weave-back surfaces.

## Current Public Contract Layers

### Workflow file

- The persisted workflow file currently uses camelCase property names.
- Polymorphic task nodes use the `$kind` discriminator.
- Nested `context`, command parameters, and side-loaded object values are expected to survive round-trips as dictionaries/lists rather than raw `JsonElement` payloads.

### AO and SO control payloads

- Both `<ao_property>` and `<so_property>` JSON envelopes use camelCase outer fields: `type`, `timestampUtc`, `payload`. Their public workflow payloads use snake_case stable caller-facing fields; `current_step_kind` uses PascalCase values such as `WaitResume`. Error payloads include a `diagnostic` object with `code`, `field`, `expected`, and `actual`.
- The SO payload uses snake_case fields such as `workflow_file`, `event_log_file`, `current_node_id`, `required_inputs`, and `memory_for_next_step`.

### SO resume envelope

- `loom.exe skill resume --result-file` / `loom skill resume --result-file` expects a JSON object with `transition_id`, optional `correlation_key`, and `payload`.
- Every fan-out result must include the matching uncompleted entry's `wait_id` from the persisted workflow's `activeWaitGroups`. `execution_error` reports external execution failure without a non-empty `payload`, requires `wait_id`, and applies only to fan-out groups.
- External `outputBindings` distinguish sources: `$result` is the selected result (`resumeOutputKey` when present), `$context:<path>` reads existing workflow context, and `$payload:<path>` reads a declared path from the submitted resume payload. `$payload:` is external-step-only; declare its path in both `requiredInputs` and `context_fields`.

## Current Runtime Guarantees

- Nested JSON objects from workflow files, context files, and result sidecars are normalized into runtime dictionaries/lists before evaluation.
- Unsupported model semantics fail explicitly rather than silently degrade.
- Workflow files and CLI sidecars are related, but they are not one undifferentiated JSON surface.

## Current Scope Separation

- The current public SO runtime supports one fully materialized workflow file contract.
- It does not yet expose a separate standalone schema artifact for every CLI sidecar surface.
- The current Agent control payloads are exposed through `loom agent`; use the exact runtime's fresh guide and compile/run evidence for version-specific behavior.

Schema and concrete examples are documented under the reference section. Use the exact published runtime's guide and generated schema/demo for version-specific workflow contracts.
