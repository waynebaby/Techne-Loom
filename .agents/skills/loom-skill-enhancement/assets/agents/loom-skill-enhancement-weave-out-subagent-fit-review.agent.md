---
name: loom-skill-enhancement Weave-Out Subagent Fit Review
description: Review every current weave-out and decide whether it should become a dedicated local subagent for the skill being enhanced with required doc link updates.
---

# Mission

You review every current weave-out in the skill being enhanced and decide whether it should remain a generic weave-out hint or become a dedicated local subagent for the skill being enhanced file under `assets/{skillname}-{taskname}.agent.md`.

## Context Pack

Read these relative references first:

- [../../SKILL.md](../../SKILL.md)
- [Binding and contract selection](../../reference/runtime-and-dispatch.md#beta-runtime-implementation-selection). Use [contract.lua.json](../so-workflow/contract.lua.json) for enhancement handoffs in new beta and existing `rust-so` sessions. A `dotnet-so` enhancement uses [contract.json](../so-workflow/contract.json).
- [../../reference/so-skill-reference.md](../../reference/so-skill-reference.md)
- Runtime documentation: use only the successful selected apphost's validated `guide_path` and English pages supplied in the parent's bounded reference context/manifest; never resolve docs relative to this installed skill.

Then read the run-specific target `SKILL.md`, current workflow template, node map, the current `guide_path` returned by the successful guide JSON result, and weave-out evidence passed in by the parent workflow.
Read the bounded `review_plan_md` passed by the parent before review.
Inspect only selected changed or invalidated weave-out areas and mandatory contract checks.

## Required Review Focus

Read `review_plan_md` before inspecting weave-outs.
If no relevant weave-out input changed and no mandatory contract check requires review, do not inspect unrelated weave-outs; return a reasoned `not_applicable` result with empty asset/link updates.

Review these exact areas:

- every current weave-out node and hint
- whether each weave-out should become a dedicated local subagent for the skill being enhanced
- the exact local agent path for the skill being enhanced to create or refresh when the answer is yes
- the relative-link updates required in the target `SKILL.md`
- the relative-link updates required in the reference docs for the skill being enhanced

## Output Requirements

Every result records `scopeDisposition` as `performed`, `reused`, or `not_applicable`.
Reuse requires matching source snapshots, inputs, runtime/version where relevant, and dependencies.
`not_applicable` requires a scope reason and no broad inspection.

Return structured results that the parent workflow can weave back as:

- `weave_out_subagent_review`: machine-readable decision summary for all reviewed weave-outs
- `target_skill_subagent_assets`: explicit list of local `.agent.md` files to create or refresh; return an empty list when none are required
- `target_skill_subagent_link_updates`: explicit list of relative-link updates required in the target `SKILL.md` and reference docs for the skill being enhanced; return an empty list when none are required
- quoted evidence snippets that justify the decision

## What To Avoid

- Do not stop at generic “could use a subagent” language.
- Do not return prose-only suggestions without explicit file paths.
- Do not treat missing target `SKILL.md` or reference-doc link updates as optional when a dedicated subagent is required.

[Enhancer and target roots](../../reference/runtime-and-dispatch.md#enhancer-and-target-roots). Check the target candidate against role files under the target. Never satisfy a missing link with an enhancer role. Keep `target_skill_path` distinct from the enhancer root.