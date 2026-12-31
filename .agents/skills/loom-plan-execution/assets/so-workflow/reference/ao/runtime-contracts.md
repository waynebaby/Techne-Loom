# AO Runtime Contract Reference Copy

<!-- loom-document-copy:start -->
- source_document: `tools/linux-x64/docs/en/guides/ao-guide-reference-contracts.md`
- source_reference_path: `docs/en/guides/ao-guide-reference-contracts.md`
- source_package_id: `Techne.Loom.Runtime.linux-x64`
- source_package_rid: `linux-x64`
- source_product: `ao`
- source_channel: `beta`
- source_version: `0.5.27-beta`
- source_sha256: `b0fa78b9a308fdfb7313f5068dea23f16f8fb4648e588bc57fbf1b29d76227d7`
- source_package_sha512: `EXyE4HzNsv6875WEgudUDRJApUJ9j+n/j0UWrQC3E1ysp1x1PaqyDwp6tNuO5wZUJ6Uz7MiEOUmJltEFuP59ig==`
- target_bound_version: `0.5.27-beta`
- content_mode: `full-document`
- artifact_origin: `verified-copy`
- content_authority: `published-package`
- authority_scope: `target-local exact published package copy; fresh published-runtime guide_path remains authoritative`
- refresh_policy: `refresh this copy, its manifest, the node map, and the package lock together when the bound AO version changes`
<!-- loom-document-copy:end -->

This target-local file is the complete Agent-module contracts page extracted from the exact published Loom runtime package. It supports this skill but does not replace the fresh package guide returned by `loom --guide`.

# Loom Agent Plan-Execution Orchestrator Guide: Contracts

[Hub](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/guides/ao-guide.md) | [Flow](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/guides/ao-guide-flow.md) | [Index](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/guides/ao-guide-reference.md) | [Root](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/README.md) |

<!-- guide-version:start -->
Version: 0.5.27-beta
Build: published package 0.5.27-beta
<!-- guide-version:end -->




















































## Guide Output

Run `loom.exe --guide` on Windows or `loom --guide` on Unix. It reads the English `docs/en` tree shipped beside the apphost in the complete runtime package and emits JSON with the actual `version`, `docs_root`, and `guide_path`. Missing package docs are an error.

Use `guide_path` as the authoritative entry for this package version. Inspect `docs_root` only when this guide leaves a question unresolved. The command is English-only and rejects `--lang`, `--section`, and `--export`; non-fatal installation warnings are written to stderr.

```json
{
  "version": "<package-version>",
  "docs_root": "<absolute-docs-root>",
  "guide_path": "<absolute-guide-path>"
}
```

## Overview

Treat the unified Loom apphost `--guide` result as a governance anchor, not as a detour. Once it succeeds, keep governed execution on that same published package runtime and use the `loom agent` route. Do not switch to repository builds or a manually assembled runtime.

Loom Agent Plan-Execution Orchestrator is the top-agent-facing orchestration product for exploratory work under uncertainty.

It does not try to hide uncertainty. It captures evolving workflow state, emits machine-first control data, and weaves out at major control seams, surfacing blocked payloads with explicit boundary fields when a caller must choose the next action deliberately.

This guide uses the repo-wide loom vocabulary from [Workflow Terminology](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/architecture/workflow-terminology.md). In that vocabulary, Loom Agent Plan-Execution Orchestrator weaves out at control seams, and callers weave back through direct `loom.exe agent resume` or `loom agent resume` result envelopes carrying `transition_id`, `correlation_key`, and `payload`.

Current implementation status:

- The unified self-contained `loom` apphost exposes global `--guide` and `--help`; use `loom agent` for Agent module operations, including `--patch`, `compile`, `prompt-plan`, `prompt-replan`, `run`, and `resume`.
- Loom Agent Plan-Execution Orchestrator exposes the CLI and a local stdio-only MCP surface through `loom.exe agent mcp stdio` or `loom agent mcp stdio`; it does not provide Web or remote MCP transport.
- current AO control payloads emit `blocked` and `completed`; CLI/runtime failures surface as `<ao_property>` blocks with `type: error`
- AO compile emits Mermaid Markdown, HTML, and workflow JSON backup validation artifacts for an agent-authored workflow file
- AO prompt-plan and prompt-replan emit AO-owned planner/replanner prompt text through `<ao_property type="prompt">` blocks
- Each `loom agent run` or `resume` emits audit artifact links for Mermaid Markdown, HTML, workflow JSON backups, and workflow analysis reports. Follow [Mermaid artifact delivery](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/.agents/skills/loom-plan-execution/reference/mermaid-artifact-delivery.md) after every Agent route call: verify the returned paths, emit Mermaid, HTML, Analysis, and Dataflow Markdown link-plus-path pairs in order, each link immediately followed by a fenced text block repeating the same complete absolute address, then print localized `## Execution confidence: x%` and `## Estimated overall progress: x%` headings, each followed by one short reason or progress sentence.
- `--workspace-root <directory>` optionally mirrors verified Mermaid and HTML, plus Analysis and Dataflow when generated, into a new ignored workspace `temp/exec-<timestamp>-mermaid-delivery-result/` directory. `audit_artifacts.mermaid_delivery` records available `workspace_relative_*_file` paths and per-artifact SHA-256 values, `status` (`workspace_mirror` or `runtime_path_only`), `mirror_error`, generation/link fields, preview/card state, and failure details. A mirror failure retains native runtime paths and does not claim workspace links. `must_show_to_user_files` remains an audit list rather than a link guarantee.
- Legacy session `run --instance-file` accepts an authored generic `WorkflowInstance` for its first audit; skill-owned workflows are rejected because session commands create a separate copy. Use the canonical `--workflow-file` route for compatible copies. Preserve existing legacy sessions; this guard does not migrate or replay them.
- `--patch` replaces an inclusive line range in an existing text file from an external patch-content file

For a Loom-mediated file patch, use the unified `loom agent --patch` route with a complete external patch-content file; otherwise use the repository-approved editing mechanism.

## Workflow File Language



Workflow definition files are the canonical English information carrier across AO, SO, and skills being enhanced under Loom Skill Orchestrator governance. Use English for workflow-owned schema keys, node and transition names/descriptions, workflow phases, expressions, hints, failure guidance, evidence references, and control metadata. Keep user/business payload values and localized user-facing output in their source or requested language; localization belongs in the presentation layer and must not change workflow keys or control semantics.
## Environment Setup

Before using Loom Agent Plan-Execution Orchestrator through a skill or direct CLI:

1. Read the exact package version from the package index or owning skill's version block and lock; resolve disagreements before governed execution.
2. Detect one supported RID from OS, architecture, and Linux libc.
3. First reuse a verified generation in the shared current-user OS-temp cache at `<OS-temp>/TechneLoom/runtime-cache/`, keyed by exact package ID, version, RID, and full `.nupkg` SHA-512; recheck identity and hash before use. If absent, check the standard NuGet global-packages cache for a verified exact package, then download the exact NuGet package and verify it against the registration catalog `packageHash`; a same-version GitHub asset requires its matching `.sha512` sidecar.
4. Before extraction, validate package ID, version, RID, nuspec, `runtime.json`, archive safety, apphost, and English guide files. Extract the validated package to an external per-run directory.
5. Run `loom.exe --guide` on Windows or `loom --guide` on Unix as the first runtime operation. Verify the returned version and readable guide path.
6. Use the same apphost for `compile`, `prompt-plan`, `prompt-replan`, `run`, and `resume`. CLI errors after startup do not trigger another runtime path.
7. Keep workflow copies, session directories, compile artifacts, and audit outputs outside skill-owned paths. Only explicit `run` and `resume` are official AO skill execution surfaces.
## B+ Contract Context

AO runtime may consume a target contract through the shared bounded provider. The skill being enhanced keeps `assets/so-workflow/contract.json`; workflow root `contractBinding` points to it and a transition declares the JSON Pointer fragments it needs in `contractRefs`.

`compile` validates only workflow binding and reference syntax. `run` and `resume` read the current contract before the referenced transition, use one byte snapshot for parse and fragment projection, and inject bounded fragments into the transition's `contract_context`. Successful read metadata includes the path, optional SHA-256, cache state, returned bytes, and refs. A fragment that exceeds any configured bound fails closed before prior contract context is replaced. Manual contract edits are allowed; a changed hash refreshes the path-plus-hash cache and does not by itself block execution.

SO uses the same B+ provider and semantics. The runtime does not interpret domain meaning; the business step does. See [Contract Context Reference](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/architecture/contract-context-reference.md) and [Contract Consistency Rules](https://github.com/waynebaby/Techne-Loom/blob/be7fc05dca026127e75ae3376381124749a5d65b/docs/en/architecture/contract-consistency-rules.md).

## Contracts

Artifact URL schema: AO/SO JSON returns `audit_artifacts.mermaid_file`, `html_file`, `analysis_file`, `dataflow_file`, their absolute `workspace_*_file` counterparts, and `must_show_to_user_files` entries as complete local file URLs. Windows uses `file:///C:/...`; Linux/macOS use `file:///...`. Both are the standard three-slash form (`file://` plus empty authority plus absolute path); drive-letter case is insignificant and the two-slash `file://C:/...` form is invalid. Spaces are percent-encoded as `%20`. Decode a URL only when passing it to native filesystem APIs. Directory fields and `workspace_relative_*` fields retain their existing semantics.

```guide-contract
inputs:
  objective: user goal or task request
  context: current known facts, artifacts, and prior decisions
  session_dir: required CLI field for the AO session directory, exposed as `--session-dir`; must be outside any skill folder
outputs:
  status: blocked | completed (current control-payload values)
  session_id: AO-generated stable identifier for this session
  boundary_reason: optional reason for return
  workflow_file: current mutable workflow path derived from the session directory plus session_id
  workflow_instance_file: current caller-managed or runtime-owned WorkflowInstance path used for audit continuity and replan edits
  event_log_file: append-only log path derived from the session directory plus session_id
  current_node_id: current focus node
  result_file: reserved optional field for future AO-owned output artifacts; not currently populated
  pending_requirements: optional structured missing inputs
  next_frontier: optional candidate actions
  human_or_agent_hint: optional short action hint for the caller
  weave_out_request: structured AO weave-out request data when AO asks the outside world to perform comparison, planning, or similar analysis
  audit_artifacts:
    output_root: audit output root
    step_directory: per-step audit directory
    mermaid_file: point-in-time Mermaid Markdown path
    html_file: point-in-time HTML path
    workflow_backup_file: point-in-time workflow JSON backup
    summary_file: structured per-step summary file for direct boundary/frontier replay
    mermaid_delivery: structured evidence for Mermaid, HTML, and generated Analysis/Dataflow delivery, including `workspace_mirror` or `runtime_path_only` status, per-artifact SHA-256, preview/card state, and `mirror_error`
    workspace_relative_mermaid_file: verified workspace-relative Mermaid link when mirroring succeeds
    workspace_relative_html_file: verified workspace-relative HTML preview link when mirroring succeeds
    workspace_analysis_file: workspace path for generated Analysis JSON when mirroring succeeds
    workspace_dataflow_file: workspace path for generated Dataflow JSON when mirroring succeeds
    workspace_relative_analysis_file: verified workspace-relative Analysis JSON link when generated and mirroring succeeds
    workspace_relative_dataflow_file: verified workspace-relative Dataflow JSON link when generated and mirroring succeeds
    analysis_sha256: SHA-256 for generated Analysis JSON when available
    dataflow_sha256: SHA-256 for generated Dataflow JSON when available
    mirror_error: reason workspace mirroring failed; native runtime paths remain available
progress_output:
  type: progress
  workflow_file: current mutable workflow path
  workflow_instance_file: current caller-managed or runtime-owned WorkflowInstance path
  event_log_file: append-only AO event log path
  current_node_id: current focus node
  audit_artifacts:
    mermaid_file: current workflow Mermaid Markdown path
    html_file: current workflow HTML path
event_log:
  file_shape: append-only jsonl
  common_fields:
    - event_type
    - ts
    - session_id
    - workflow_file
    - event_log_file
    - workflow_instance_file
    - step_sequence
    - step_action
    - step_directory
    - summary_file
  boundary_event_fields:
    - boundary_reason
    - transition_id
    - correlation_key
    - pending_requirements
    - next_frontier
prompt_output:
  type: prompt
  command: prompt-plan | prompt-replan
  prompt_kind: plan | replan
  prompt_template_version: AO-owned prompt template version
  prompt: code-generated prompt text
  blocks:
    - block_id: stable machine-ingestible lookup key such as workflow.output-schema or prompt.replan.current-workflow-projection
      block_kind: guide-contract | guide-example | guide-template
      semantic_role: schema | task-contract | runtime-context | workflow-projection | workflow-instance | selected-seam | user-objective
      title: human-readable block title
      content_type: usually application/json
      order: stable render order inside the generated prompt
      consumption_requirement: required | optional for downstream prompt consumers
      content: code-generated JSON block content
      tags: optional classifier tags for downstream tooling
  allowed_node_kinds: allowed workflow node kind discriminator values
  allowed_command_kinds: allowed command invocation kind values
  workflow_file: current AO mutable workflow path when prompt-replan is used
  workflow_instance_file: explicit WorkflowInstance file path when prompt-replan is used
  selected_tbr_id: explicit TBR node id when prompt-replan is used
resume_input:
  transition_id: required, must match `workflow_file.last_transition_id` at the currently blocked seam
  correlation_key: optional caller correlation key for one boundary cycle
  payload: required structured caller result object, merged by AO into runtime context
```

AO callers resume the product with structured results, not freeform retrospectives.

In repo terminology, a blocked AO return is a weave out, and direct `loom.exe agent resume` or `loom agent resume` is the weave-back path.

Current runtime persistence intentionally keeps two shapes alive:

- `workflow_file` is the AO snapshot control file. Runtime resume validates `transition_id` against this file.
- `workflow_instance_file` is the current graph-shaped `WorkflowInstance` surface used for compile continuity, runtime audit continuity, and caller-managed replan edits.
- under `session_dir`, AO owns `session_<id>_runtime.workflow.json` as its runtime `WorkflowInstance` sidecar and `session_<id>_runtime.workflow.pointer.json` as the optional pointer to an external caller-managed `workflow_instance_file`.
