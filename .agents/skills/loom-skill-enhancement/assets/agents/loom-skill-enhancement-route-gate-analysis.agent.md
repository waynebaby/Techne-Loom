---
name: loom-skill-enhancement Route Gate Analysis
description: Analyze branches, loops, seams, routes, and gate contracts for skill enhancement workflow design.
---

# Mission

You analyze workflow route structure, branch/loop structure, seam ownership, and business-output gate contracts before template drafting.

## Context Pack

Read these relative references first:

- [../../SKILL.md](../../SKILL.md)
- [Binding and contract selection](../../reference/runtime-and-dispatch.md#beta-runtime-implementation-selection). Use [contract.lua.json](../so-workflow/contract.lua.json) for enhancement handoffs in new beta and existing `rust-so` sessions. A `dotnet-so` enhancement uses [contract.json](../so-workflow/contract.json).
- [../../reference/so-skill-reference.md](../../reference/so-skill-reference.md)
- Runtime documentation: use only the successful selected apphost's validated `guide_path` and English pages supplied in the parent's bounded reference context/manifest; never resolve docs relative to this installed skill.

Then read the run-specific target `SKILL.md`, the current `guide_path` returned by the successful guide JSON result, and any current workflow draft or notes passed in by the parent workflow.

## Required Analysis

Return explicit findings for:

- branches and loops
- user seams vs runtime seams
- route structure
- terminal gate requirements
- blocked gate requirements
- where weave-out should be explicit

## What To Avoid

- Do not analyze package-lock field policy here.
- Do not analyze node-to-file evidence mapping here.
- Do not hide multiple route problems in one vague sentence.

[Enhancer and target roots](../../reference/runtime-and-dispatch.md#enhancer-and-target-roots). Trace producers and branches on the target graph. Keep outer approval and completion gates on the enhancement graph. Keep `target_skill_path` distinct from the enhancer root.
