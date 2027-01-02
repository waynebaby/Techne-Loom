# Legacy Rust SO Workflow Upgrade

This is the supported upgrade path for an unstarted `rust-so` template or draft that an exact newer Rust apphost refuses to load through `Edit` before the Lua script runs. It does not migrate a started `WorkflowInstance`, change a saved session's runtime binding, or replace the existing .NET compatibility path.

## Keep Existing Runtime Rules

- Preserve the original workflow file and its recorded runtime version. Existing started workflows continue on their original apphost, implementation, and exact version; never bump their version to resume them on a newer runtime.
- Use `Edit(workflow, input)` for drafts the target runtime accepts. The legacy path below applies only when a not-yet-started Rust draft is rejected before `Edit` can execute.
- The target apphost's fresh guide, schema, demo, and successful demo compile remain authoritative. The older workflow is a `previous_runnable_reference`, never schema or runtime authority.
- Keep script, input, candidate, and audit files outside the skill bundle. Do not edit canonical workflow JSON directly or use this path to mutate a live workflow instance.

## Stage 1: Probe A Version-Only Build

Try the smallest supported upgrade before rewriting the graph:

1. Select the exact target Rust `loom skill` apphost/version. Capture its guide and generate/compile its schema demo with that same apphost.
2. Keep a read-only copy of the old, unstarted workflow. With the target apphost, run `--workflow-script --mode export` against that file to create an external Lua starter.
3. Run the exported starter through `--workflow-script --mode build`, using an input for the target apphost with `runtimeBinding: rust-so`, the exact target `runtimeVersion`, and Lua 5.4 workflow-script binding. This stamps the target version onto a new Build candidate while retaining the old graph. Do not hand-edit the original JSON. Do not invoke `--mode edit` on the incompatible old base: edit validates the base before calling `Edit`.
4. Compile the exact Build-produced candidate with the same target apphost. Compare the candidate's graph and workflow behavior with the old reference; a successful Build or compile proves structural acceptance only.

The command shape is:

```sh
loom skill --workflow-script --mode export --input-file <old-unstarted-workflow.json> --output-file <external-upgrade.lua>
loom skill --workflow-script --mode build --script-file <external-upgrade.lua> --input-file <target-build-input.json> --output-file <target-candidate.json>
loom skill compile --workflow-file <target-candidate.json> --audit-output <external-audit-root>
```

Use the target apphost's exact syntax and complete file inputs from its fresh guide. On Windows, invoke the same commands through `loom.exe`.

The Rust exporter currently emits both `Build(input)` and `Edit(workflow, input)` and carries the source graph into its generated Lua starter. That generated source may contain the full old graph as a Lua literal. This is a narrow exception for a one-time, apphost-generated legacy probe: keep it external, do not hand-author or check it into a skill, and do not relax the no-embedded-workflow rule for ordinary scripts.

If Build and compile pass with the existing graph, keep that graph and proceed to semantic verification. Check node kinds and IDs, parameters, transitions, guards, projections, ownership, outputs, and terminal behavior against current requirements. Repair only demonstrated semantic differences. Report compile and semantic results separately.

## Stage 2: Rebuild Only When The Probe Cannot Produce A Candidate

If export, Build, or compile fails, preserve the exact diagnostic and identify the first failed layer. Correct invocation, input, or preflight errors at that layer; do not begin a broad rewrite from a tooling error or retry unchanged input. Rebuild a fresh candidate with `Build(input)` only when the target Build cannot produce or compile an acceptable candidate because the old graph is incompatible with the target contract. Use the old workflow only to recover intended behavior and reusable shapes. Preserve compatible IDs and graph structure; change unsupported or behaviorally incompatible parts as required. Compile and run the applicable semantic probes on the exact target apphost before treating the candidate as ready.

Track results per target runtime/RID. A failure reproduced on one target does not establish the same result for other targets. If the old runtime is available, use the original apphost/version to capture a baseline; otherwise record baseline behavior as unknown rather than inferring it from the file alone.
