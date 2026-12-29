# Loom Agent Plan-Execution Orchestrator Guide: Anti-Patterns

[中文](../../zh-cn/guides/ao-guide-reference-anti-patterns.md) | [Hub](ao-guide.md) | [Flow](ao-guide-flow.md) | [Index](ao-guide-reference.md) | [Root](../README.md) |

<!-- guide-version:start -->
Version: 0.5.16-beta
Build: published package 0.5.16-beta
<!-- guide-version:end -->




















































## Anti-Patterns

- Treating AO as a general-purpose chat wrapper.
- Returning prose that omits workflow, node, or artifact state.
- Using AO to execute deterministic step-by-step skill logic that belongs in SO.
- Replacing the documented CLI/package control path with a private wrapper without a clear reason.
- Letting AO imply a weave-out request informally instead of emitting an explicit structured boundary for it.
- Letting a skill under Loom Skill Orchestrator governance ask users to choose package/channel when the runtime version is already bound by the CI/CD-managed skill package version block or checked-in runtime lock.
