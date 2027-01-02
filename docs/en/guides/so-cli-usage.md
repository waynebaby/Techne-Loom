# Loom Skill CLI Usage

[中文](../../zh-cn/guides/so-cli-usage.md) | [Root](../README.md)

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

This page documents the `loom skill` route for Loom Skill Orchestrator: commands, file inputs, output, and audit behavior. Loom Agent Plan-Execution Orchestrator commands are documented in [Loom Agent CLI Usage](ao-cli-usage.md). Agent and Skill remain independent modules under one public CLI and runtime package family.

The unified Loom runtime package contains one `loom` apphost per supported RID. Run `loom skill` for this module on Windows or Unix. Package selection and integrity checks are documented in [Platform Detection Steps](../reference/runtime/platform-detection.md); there is no runtime-resolution command or DLL launch mode.

## Commands

| Command | Required args | Optional args | Purpose |
| --- | --- | --- | --- |
| `--help` | none | none | Print usage and validation-output notes |
| `loom --guide` (top-level) | none | none | Return the exact version, guide, and workflow contract documentation paths |
| `mcp stdio` | none | none | Start the local newline-delimited JSON-RPC MCP server |
| `mcp generate-config` | `--output-file` | `--format vscode\|claude`, `--server-name`, `--force` | Generate optional MCP configuration from the running apphost identity |
| `loom ask start` (top-level) | `--contract-file` | none | Start a standalone structured question session without a workflow |
| `loom ask result` (top-level) | `--ask-id` | none | Read standalone ask status, typed answers, and receipt |
| `loom ask wait` (top-level) | `--ask-id` | `--wait-timeout-seconds` | Wait for a submitted standalone answer; the initial wait defaults to 5 minutes, then checks every minute |
| `--patch` | `--patch-content-file`, `--patch-target`, `--from-line`, `--to-line` | none | Replace an inclusive line range from an external patch-content file |
| `--schema-demo-output` | `<directory>` | none | Write workflow schema, demo JSON, and generated C# contract files |
| `--workflow-script` | `--mode`, `--input-file`, `--output-file` | `--script-file` (required for build/edit), `--base-workflow-file`, `--verify-script`, `--reference-workflow-file`, `--verification-output-file`, `--audit-output`, `--workspace-root` | Export a draft workflow to C# builder source, or run a disk-backed workflow Build/Edit script |
| `skeleton-check` | `--workflow-file`, `--skeleton-file` | none | Check a standalone phase skeleton against its workflow |
| `phase-compile` | `--workflow-file`, `--skeleton-file`, `--fragment-file`, `--phase-id`, `--output-file` | none | Statically validate one isolated phase |
| `impact` | `--previous-workflow-file`, `--previous-skeleton-file`, `--candidate-workflow-file`, `--candidate-skeleton-file`, `--output-file` | `--previous-result-file`, `--candidate-result-file`, `--changed-phase-id` (repeatable) | Compare structured changes and select phases to revalidate |
| `merge` | `--workflow-file`, `--skeleton-file`, `--result-file` (repeatable), `--output-file` | none | Write a new candidate from passing phase results |
| `compile` | `--workflow-file` | `--audit-output`, `--workspace-root` | Validate an SO workflow, emit compile feedback and audit views, and return a workflow JSON artifact path instead of inline JSON |
| `run` | `--workflow-file` | `--context-file`, `--operation-id`, `--audit-output`, `--workspace-root` | Run the workflow until it blocks or completes; declared non-runtime-owned fields from `--context-file` replace matching context values |
| `resume` | `--workflow-file` and exactly one of `--result-file`, `--ask-id`, or `--offline-submission-file` | `--wait-for-ask`, `--wait-timeout-seconds` (with `--ask-id`); `--operation-id` (with `--result-file`), `--audit-output`, `--workspace-root` | Optionally wait for AskUser submission before the owning runtime validates the receipt and resumes |
| `copy-audit-step` | `--source-step`, `--workflow-id`, `--sequence`, `--action`, `--audit-output`, `--reason`, `--verified-by` | none | Copy verified audit artifacts with reuse provenance; does not advance workflow state |
| `status` | `--workflow-file` | none | Emit the current workflow status |
| `inspect-workflow` | `--workflow-file` | none | Return the absolute workflow JSON file path and size metadata without printing its contents |
| `inspect-workflow-fragment` | `--workflow-file` | `--operation-id`, `--json-pointer`, size bounds | Return a bounded summary or fragment |
| `inspect-contract-fragment` | `--workflow-file` or `--contract-file` | `--json-pointer`, size bounds | Read a bounded contract fragment for diagnostics |
| `inspect-events` | `--workflow-file` | none | Print the event sidecar |
| `ls` | optional path | none | Run the built-in sample workflow |

For bounded fragment reads, the size options are `--max-bytes`, `--max-array-items`, `--max-object-properties`, and `--max-depth`. Without `--json-pointer`, workflow inspection returns summary metadata; with it, the command returns the selected bounded fragment. The default `--max-bytes` limit is `262,144` bytes (256 KiB) for both `inspect-workflow-fragment` and `inspect-contract-fragment`; raise it for one call with `--max-bytes 524288` (512 KiB).

`inspect-contract-fragment` measures `returnedBytes` from the original UTF-8 JSON fragment, including its internal whitespace and escapes. It rejects a fragment over the byte, array item, object property or depth limit and names the violated limit. The selected value is at depth zero. A contract read never returns a truncated value as a success.

Successful `compile` returns a compact JSON reference with the absolute `workflow_json_file` path, `workflow_json_bytes`, and `compile_audit_path`. `inspect-workflow` returns a reference to the existing file with its size. Neither command prints the full workflow JSON inline; read the returned path only when the full document is needed.

## File Inputs

Every `*-file` option is a path to an existing file, not inline content. Create and close the complete input set before invoking a command. This applies to scripts, JSON, workflows, objectives, contexts, and resume results. The CLI validates inputs before reading or writing; output paths are destinations owned by the CLI.

## Phase-Sliced Workflow Design

Count authored states only. Keep workflows with fewer than 40 authored `StateNode`s on the whole-workflow route. At 40 or more, create and freeze a typed `loom.workflow-skeleton.v1` before authoring isolated phases; 25 authored states per phase is a soft cap. Use the same selected `loom` apphost through the `loom skill` route for every command in this module workflow.

`skeleton-check` verifies the skeleton against its workflow. `phase-compile` checks one fragment's graph, expressions, projections, and declared interfaces only; it does not run business commands, HTTP, AskUser, or subagents. Aggregate interface-change requests centrally, update the skeleton, then run `impact`. Impact compares structured definitions and dependencies, not hashes. Revalidate affected phases and proven dependents; unknown ownership or dependencies require full revalidation.

`merge` requires exactly one passing result for each expected phase and writes a new candidate. Then run `loom skill compile` against that exact candidate. Do not modify or migrate an active `WorkflowInstance`. Limit repairs to three attempts per phase and two post-merge full-compile rounds; at either cap, preserve evidence and request an explicit decision.

The designer returns `phase_design_evidence` linked to `phaseDesignEvidence` in the existing `static-contract-review.json`. Keep detailed phase evidence in that record; do not add a fourth report. Keep skeletons, fragments, results, candidates, and audit files outside the skill bundle. See the shared [Workflow Model](../architecture/workflow-model.md) and [Agent CLI Usage](ao-cli-usage.md).

```powershell
.\loom.exe skill skeleton-check --workflow-file candidate.json --skeleton-file workflow-skeleton.json
.\loom.exe skill phase-compile --workflow-file candidate.json --skeleton-file workflow-skeleton.json --fragment-file phase-01.json --phase-id p01 --output-file phase-01.result.json
.\loom.exe skill impact --previous-workflow-file previous.json --previous-skeleton-file previous-skeleton.json --candidate-workflow-file candidate.json --candidate-skeleton-file workflow-skeleton.json --output-file impact.json
.\loom.exe skill merge --workflow-file candidate.json --skeleton-file workflow-skeleton.json --result-file phase-01.result.json --result-file phase-02.result.json --output-file merged-candidate.json
.\loom.exe skill compile --workflow-file merged-candidate.json --audit-output audit\merged-candidate
```

On Unix, run the same module commands with `./loom skill`.

## Experimental Fragment Design

For planner or designer handoff, use `fragment-design prompt --objective-file <path> [--session-dir <path>]`. The result identifies the new or edit route, points to the objective file, and includes the current generation, a bounded authorization summary, and a handoff file with the workflow and complete authorization for that generation. Keep the original SKILL requirements and evidence as the business authority.

To start a new workflow, place a blueprint JSON file beside its fragment files. Set `schema` to `loom.workflow-fragment-blueprint.v1`, give it an `instanceId`, and declare relative paths in the `states`, `transitions`, `groups`, `gates`, and `routes` arrays. The arrays can start empty. State and transition fragments use the model's `$kind` discriminator. State fragments leave group membership to group files of the form `{ "stateId": "...", "group": {...} }`. Gate and route files use `{ "id": "...", "gate": {...} }` and `{ "id": "...", "route": {...} }`.

Set `startNodeId`, the optional `endNodeId`, `contractBinding`, and any required workflow identity fields as the design takes shape. `fragment-design check --design-file <path>` reports missing references and local C# diagnostics. `fragment-design build --design-file <path> [--audit-output <directory>]` assembles the typed files and returns a candidate only after the owning compile succeeds. The blueprint itself is an authoring input.

Pass the `cache_dir` from a prior check back with `--cache-dir` to reuse successful expression checks. Keep this directory under the same trusted local OS account. The result reports `checked_expression_count` and `reused_expression_count`. Reuse requires matching expression, location, context catalog, and compiler and reference identities. In an editing session, description-only changes can reuse pinned owning validation. Changes to topology or gate logic run owning validation again. Build and compose still run the complete owning compile.

Use this pilot to revise a complete draft or unstarted SO template that matches the current apphost version. Establish the allowed fragment IDs from the original SKILL and its business contract. Review any gate predicate changes against those requirements and preserve the SKILL's existing human approval steps.

```mermaid
flowchart LR
    A["📄 Start from the existing draft and scope"] --> B["🔒 Freeze the validated revision"]
    B --> C["🛠 Apply an authorized edit file"]
    C --> D{"🔎 Validate with SO"}
    D -->|Pass| B
    D -->|Fail| C
    B --> E["📦 Compose and compile an independent candidate"]
```

The diagram shows the authoring process. 📄 and 🛠 identify file operations, 🔎 identifies validation, 🔒 identifies the edit lock, and 📦 identifies the compiled candidate.

```text
loom skill fragment-design start --workflow-file <draft.json> --scope-file <scope.json>
loom skill fragment-design status --session-dir <session_dir>
loom skill fragment-design edit --session-dir <session_dir> --edit-file <edit.json>
loom skill fragment-design compose --session-dir <session_dir> [--audit-output <directory>]
```

The scope file is an array of fragment IDs. Each ID has a `kind` and `owner`. A group also has a `slot` containing its group ID. For example, `[{"kind":"state","owner":"state.start"}]` permits edits to that state's description.

An edit file contains `expectedGeneration`, `reason`, and an `edit` object. The pilot accepts the following edit fields.

| `edit.kind` | Fields |
| --- | --- |
| `state-description` | `stateId`, `description` (string or null) |
| `transition-target` | `transitionId` for a command transition, `targetStateId` |
| `group-links` | `stateId`, `groupId`, ordered `transitionIds` |
| `gate-predicate` | `gateId`, `source` (C# predicate) |

Each content change advances the generation and replaces the lock for the revised fragment. An unchanged edit keeps its generation. An edit based on an old generation fails. If the input draft, owning context catalog, or SO version changes, start a fresh session. Keep the returned `session_dir` under the same trusted local OS account. Session snapshots record authoring history. Compose returns a separate `candidate_file` and `compile_audit_path` after the same SO compile used by `loom skill compile`. Release and execution still follow the owning SKILL contract.

## Workflow Script Modes

`--mode export` reads an eligible draft or unstarted workflow JSON from `--input-file` and writes an `Edit(WorkflowInstance, WorkflowScriptInput)` C# starter to `--output-file`; it does not use `--script-file`. `--mode build` runs a disk-backed script with `Build(WorkflowScriptInput)` to create a workflow. `--mode edit` runs a disk-backed script with `Edit(WorkflowInstance, WorkflowScriptInput)` and reads the external base JSON from `--base-workflow-file`. Build and edit require `--script-file` and the workflow-script input file; edit also requires `--base-workflow-file`. Prepare every input on disk before invoking the apphost.

Rust `--mode export` writes a Lua starter with `Build(input)` and `Edit(workflow, input)`. Use `Build(input)` for new Lua drafts and `Edit` for drafts accepted by the target runtime. The C# signatures above apply to the .NET route. The .NET compatibility runtime also supports explicit Lua 5.4. Keep the selected implementation and binding during authoring and execution.

The package's `workflow-instance-builder.csx.md` is Markdown reference text, not an executable file. New workflows use `Build`; compatible draft revisions use `Edit`. Keep scripts and candidate JSON outside the skill bundle. Ordinary authored scripts must not embed complete workflow JSON or perform file I/O: the apphost reads/deserializes the external base JSON and writes the canonical candidate. Use the same exact apphost/version to author and compile. See the [complete bilingual authoring route](skill-usage.md).

### Upgrade an unstarted legacy Rust workflow

If a newer Rust apphost rejects an older, unstarted `rust-so` draft before `Edit` runs, first use the target apphost's `--mode export` to create a temporary Lua starter, then run its `Build` with the target runtime version and unchanged graph. Compile that candidate with the same apphost and verify its behavior. If it passes, retain the graph and avoid a broad rewrite. Fix CLI or input errors at their failed layer; rebuild against the target schema only when the target Build cannot produce or compile an acceptable candidate because the graph is incompatible. Keep the original file unchanged. Do not use this route to upgrade a started workflow; resume started workflows with their original apphost and exact version. The exporter-generated starter is only a temporary probe artifact.

```sh
loom skill --workflow-script --mode export --input-file <old-unstarted-workflow.json> --output-file <external-upgrade.lua>
loom skill --workflow-script --mode build --script-file <external-upgrade.lua> --input-file <target-build-input.json> --output-file <target-candidate.json>
loom skill compile --workflow-file <target-candidate.json> --audit-output <external-audit-root>
```

Prepare the Build input from the target apphost's current workflow-script contract, including its exact `rust-so` runtime version and Lua 5.4 script binding. On Windows, use the same commands through `loom.exe`.

## File Editing

For file editing, `--patch` is the direct line-range patch path when GitHub Copilot conditions make the command interface the preferred route. On other platforms or tools, treat `--patch` as a command-line fallback when normal patch application fails. The target file must already exist; `--from-line` and `--to-line` are 1-based inclusive; when `--to-line` exceeds EOF it is clamped to the last line; and an empty patch-content file deletes the requested line range.

## Standalone Ask User

Shared XO Ask in the existing AO/SO binaries supports two peer consumers: the workflow-independent `/loom-ask-user` skill and the optional workflow `AskUser` node. XO is shorthand for AO or SO, not a third product. Standalone ask does not require or mutate a `WorkflowInstance`, a wait state, context fields, or workflow resume.

The current source implements `loom ask start`, `loom ask result`, and `loom ask wait`. Prepare the complete question contract on disk before starting. `ask result` reads current state immediately; `ask wait` returns the submitted typed answers and receipt, checking every minute after its default 5-minute initial wait. Verify the exact installed apphost's `--help` before assuming an older published package supports these commands.

For workflow-owned questions, the owning product validates the receipt, maps answers, and resumes its workflow. Use `resume --ask-id <id> --wait-for-ask` (or MCP `wait_for_ask: true`) to let the runtime wait for submission before validating and resuming; it does not hold the workflow file lock while waiting. The shared ask worker never locks, mutates, or resumes a workflow.

## Structured AskUser Resume

For a workflow-file resume, provide exactly one input source:

- `--result-file` keeps the existing result-envelope route. Raw structured `AskUser` answers must use a validated receipt or offline submission.
- `--ask-id` applies a validated receipt already stored by the ask worker.
- `--offline-submission-file` imports the versioned JSON downloaded from the offline form.

Receipt modes use the operation ID carried by the receipt or submission and reject `--operation-id`. Offline submissions use this shape; `answers` is keyed by stable question ID:

```json
{
  "schemaVersion": 1,
  "askId": "<ask-id>",
  "expectedGeneration": 4,
  "operationId": "<operation-id>",
  "answers": {
    "question-id": {
      "value": "approved",
      "skipped": false,
      "attachmentIds": []
    }
  }
}
```

The offline HTML copy includes metadata for existing attachments; the downloaded JSON keeps their IDs but contains neither metadata nor bytes. Offline copies cannot download existing attachments or upload new ones.

```powershell
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --ask-id <ask-id>
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --offline-submission-file submission.json
```

## Guide Output

Run `loom.exe --guide` on Windows or `loom --guide` on Unix. Each apphost emits one JSON object:

```json
{
  "version": "<package-version>",
  "docs_root": "<absolute-docs-root>",
  "guide_path": "<absolute-guide-path>"
}
```

The command accepts no extra arguments. Read the returned `guide_path`; inspect `docs_root` only when the guide leaves a question unresolved. Failed stderr is not guide evidence.

## Direct Apphost Examples

```powershell
.\loom.exe --guide
.\loom.exe ask start --contract-file questions.json
.\loom.exe ask result --ask-id <ask-id>
.\loom.exe ask wait --ask-id <ask-id>
.\loom.exe skill --schema-demo-output outputs\schema-demo
.\loom.exe skill compile --workflow-file my-skill--so-template.json --audit-output outputs\audit
.\loom.exe skill mcp generate-config --output-file outputs\mcp.json --format vscode
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --ask-id <ask-id>
.\loom.exe skill resume --workflow-file my-skill--workflow.current.json --offline-submission-file submission.json
```

On Unix, use `./loom --guide` for the shared guide and prefix Skill Orchestrator commands with `./loom skill`. Run `./loom skill --help` to check the exact installed version's module command surface.

## Output Shape And Execution State

`so` keeps wrapped execution output and SO-owned control data separate. Both AO and SO property envelopes use outer fields `type`, `timestampUtc`, and `payload`; `current_step_kind` uses PascalCase values such as `WaitResume`. `status` returns exit code 0 even when waiting; `run` and `resume` return 3 at an external wait boundary; failed operations return 2. Error frames include `diagnostic` details `code`, `field`, `expected`, and `actual`.

- Wrapped external command output is emitted as line-by-line XML-like fragments on stdout:
  `<wrapped_exec>`
  `<commandline>...</commandline>`
  `<exectionstream>`
  `...streamed output lines...`
  `</exectionstream>`
  `</wrapped_exec>`
- SO state, blocking guidance, and final result metadata are emitted as:
  `<so_property>`
  `{json}`
  `</so_property>`

This keeps shell-visible wrapped output streamable while still making SO guidance machine-readable.

The JSON inside `<so_property>` uses snake_case field names. `loom.exe skill resume --result-file` / `loom skill resume --result-file` expects a JSON envelope with `transition_id`, optional `correlation_key`, `result_id` for Plan results, and `payload`. Every fan-out result must also include its active entry's `wait_id` from the persisted workflow. For an external execution failure, add non-empty `execution_error` and do not send a non-empty result payload.

## Audit Output

Compile feedback uses `workflow.compile-feedback.v1`. Successful compile, run, and resume steps write audit artifacts under `{output}/wf-{wfid}/step-{seq}-{action}/`. Compile does not overwrite existing artifacts and failed compilation does not create placeholder renders. With `--workspace-root`, verified Mermaid and HTML, plus Analysis and Dataflow when generated, are mirrored for editor links. Delivery metadata reports `workspace_mirror` or `runtime_path_only` with `mirror_error`; native runtime paths remain available when a mirror fails.

## Related Documentation

- [SO Guide](so-guide.md)
- [Ask User Guide](ask-user-guide.md)
- [AO CLI Usage](ao-cli-usage.md)
