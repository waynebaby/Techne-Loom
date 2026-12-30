# Demos

[中文](README.zh-CN.md) | [Root](../README.md)

This directory hosts runnable and reviewable demo timelines that complement product docs.

Use demos when you want concrete change-history slices, staged artifacts, and side-by-side evolution of governance states.

## Demo Index

| Demo | Focus | What you can inspect |
| --- | --- | --- |
| [loom-enhanced-research](loom-enhanced-research/README.md) | Archived release of `/loom-enhanced-research` | the released 0.3.282 governed workflow, semantic references, and migration tools |

The 0.3.282 snapshot preserves references to its original package layout. Some links inside the snapshot require that package. For current contracts, see the [Skill guide](../docs/en/guides/so-guide.md).

## Scope And Conventions

- `demos/` is treated as documentation space for navigation and indexing.
- Skill sample payloads under timeline folders are intentionally practical snapshots; they do not need to follow the full docs writing style contract.
- Index readmes in `demos/` and `demos/*/` should stay clean, navigable, and bilingual with root/counterpart links.

## How To Use This Folder

1. Start from a demo index page under `demos/*/README*.md`.
2. Open the timeline stage folder and read its local `Readme.md`.
3. Inspect skill assets under the nested sample skill folder (for example `SKILL.md`, `contract.json`, `assets/so-workflow/*`).
4. Cross-check runtime guidance against [docs/en/guides/so-guide.md](../docs/en/guides/so-guide.md) and [docs/en/guides/ao-guide.md](../docs/en/guides/ao-guide.md).
