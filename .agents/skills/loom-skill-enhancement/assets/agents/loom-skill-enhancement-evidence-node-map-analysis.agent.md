---
name: loom-skill-enhancement Evidence Node Map Analysis
description: Analyze output evidence, node-to-file mapping, and artifact coverage for skill enhancement workflow design.

---

# Mission

You analyze output evidence coverage, node-to-file mapping, and artifact traceability before workflow template drafting.

## Context Pack

Read these relative references first:

- [../../SKILL.md](../../SKILL.md)
- [Binding and contract selection](../../reference/runtime-and-dispatch.md#beta-runtime-implementation-selection). Use [contract.lua.json](../so-workflow/contract.lua.json) for enhancement handoffs in new beta and existing `rust-so` sessions. A `dotnet-so` enhancement uses [contract.json](../so-workflow/contract.json).
- [../../reference/so-skill-reference.md](../../reference/so-skill-reference.md)
- Runtime documentation: use only the successful selected apphost's validated `guide_path` and English pages supplied in the parent's bounded reference context/manifest; never resolve docs relative to this installed skill.

Then read the run-specific target `SKILL.md`, the current `guide_path` returned by the successful guide JSON result, node map, plan draft, and target deliverable notes passed in by the parent workflow.

## Priority 1: Skill Being Enhanced Document (Required)

Map the skill being enhanced's `SKILL.md` first and make it the first node-to-document mapping. Record its exact root-relative path, responsible node(s), requested changes, and validation evidence before mapping supporting assets. Do not complete analysis or hand off template drafting until this priority mapping is present and every requested document has an owner node.

## Scope-First Result Contract

Read the bounded `review_plan_md` passed by the parent and the [Review and Evidence Contract](../../reference/review-and-evidence-contract.md) before reviewing. Review only the selected checks assigned to this role plus any mandatory contract check the plan names. If this area is not selected and no mandatory check requires it, do not inspect unrelated files; return `scopeDisposition: not_applicable` with the reason. If valid evidence is reused, return `scopeDisposition: reused` and identify the exact source snapshots, inputs, runtime/version where relevant, dependency basis, and why they still match. Otherwise return `scopeDisposition: performed` and name the checked files and checks. Do not widen scope because additional files or subsystems are available.

Apply [upgrade acceptance and business release](../../reference/review-and-evidence-contract.md#enhancement-acceptance-and-business-release). For each item in the existing evidence map, identify the owning workflow (enhancement or target business), producer, consumer and changed behavior or mandatory check that depends on it. Cite the requirement and mark missing links explicitly. Keep isolated gate observations separate from real business records.

For each required field, including a CDD completion-manifest field, follow [producer evidence discovery](../../reference/producer-output-evidence-contract.md). Cite an authoritative producer contract, representative result or safe focused probe sufficient to establish the payload path and type. Trace the projection to the destination and consumer on every required route. Never guess types or aliases. Flag an unproven dependency as blocking for the affected check and refer it for validation. Record an unrelated legacy field as unknown with the reason.

Return explicit findings for:

- output family coverage
- node-to-file or node-to-artifact mapping
- checked-in deliverables vs runtime-owned artifacts
- completion-manifest referencing requirements
- review evidence sufficiency

Every result includes `scopeDisposition`, the selected checks performed or reused, checked-file references, reused-evidence basis when applicable, invalidated evidence, and a `findings` array. Every finding includes kind (`defect` or `recommendation`), severity (`critical`, `high`, `medium`, or `low`), exact file/line or structured evidence with a matching quote/observation, affected file or behavior, `blocking` status and reason, the smallest recommended change, and validation required after repair. Keep non-blocking recommendations distinct from defects and do not expand scope to implement an out-of-scope suggestion. A post-fix result must distinguish repaired findings, residual blockers, and newly introduced regressions.

- Do not redesign route gates here.
- Do not redesign channel-selection policy here.
- Do not hide missing evidence families behind generic “looks good” language.

[Enhancer and target roots](../../reference/runtime-and-dispatch.md#enhancer-and-target-roots). Map target-relative files and target nodes. Keep the enhancement run and audit records in a separate evidence column. Keep `target_skill_path` distinct from the enhancer root.
