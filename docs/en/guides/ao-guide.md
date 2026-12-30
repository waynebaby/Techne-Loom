# Loom Agent Plan-Execution Orchestrator Guide

[中文](../../zh-cn/guides/ao-guide.md) | [Root](../README.md) |

<!-- guide-version:start -->
Version: 0.5.23-beta
Build: published package 0.5.23-beta
<!-- guide-version:end -->

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

## Guide Output

Run `loom.exe --guide` on Windows or `loom --guide` on Unix. It returns JSON with the actual `version`, `docs_root`, and `guide_path` for the version-matched English guide, plus absolute `contract_docs_root`, `contract_index_path`, and `builder_template_path` for version-matched workflow/task contract references.

```json
{
  "version": "<package-version>",
  "docs_root": "<absolute-docs-root>",
  "guide_path": "<absolute-guide-path>",
  "contract_docs_root": "<absolute-contract-docs-root>",
  "contract_index_path": "<absolute-contract-index-path>",
  "builder_template_path": "<absolute-builder-template-path>"
}
```

## Information Hub

This fixed `guide_path` entry is intentionally short. Read it first, then follow the linked flow for execution and the reference for complete contracts and examples.

- [AO Flow](ao-guide-flow.md)
- [AO CLI Usage](ao-cli-usage.md)
- [AO Complete Reference](ao-guide-reference.md)
- [Workflow Schema](../reference/workflow-schema.md)
- [Workflow Terminology](../architecture/workflow-terminology.md)

## Product Role

Loom Agent Plan-Execution Orchestrator coordinates exploratory work under uncertainty. It keeps workflow state, returns structured blocked control data at external seams, and continues through structured resume results.

## Core Flow

1. Bind the exact AO version and prepare a valid published runtime.
2. Run `loom.exe --guide` on Windows or `loom --guide` on Unix, then read the returned guide path.
3. Author or reuse one external workflow instance and keep runtime state and audit output outside skill folders.
4. Compile that same external workflow, then run it.
5. After a blocked return, perform the required external action and resume the same instance with structured data.
6. Stop only when the runtime is complete and requested business deliverables are verifiable.

## Official Surface

- `loom.exe agent run` / `loom.exe agent resume` on Windows and `loom agent run` / `loom agent resume` on Unix are the official AO skill runs.
- `--guide`, `compile`, `prompt-plan`, and `prompt-replan` support preparation or recovery.
- The selected exact package, apphost identity, and workflow instance must remain stable across the run/resume chain.

## Workflow File Language

Workflow definition files are the canonical English information carrier across AO, SO, and skills under Loom Skill Orchestrator governance. Keep workflow-owned schema and control metadata in English. Keep user/business payload values and localized user-facing output in their source or requested language.

## Source Boundaries

The complete operational flow, contracts, responsibilities, examples, and anti-patterns live in [AO Complete Reference](ao-guide-reference.md). The hub path remains stable for `guide_path`; the documentation bundle carries the linked flow and reference pages.
