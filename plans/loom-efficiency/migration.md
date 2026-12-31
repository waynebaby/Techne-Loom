# Skill migration inventory and isolated candidate

[Efficiency plan](../loom-efficiency-plan.md) · [Lua authoring experiment](lua-authoring.md)

## Tool behavior

The following commands are optional repository maintenance tools. Keep them outside skill directories. Candidate creation and verification reject Python files, bytecode, caches and links into external tooling. Move local tools out of the skill before retrying. Normal execution uses `loom skill start` on the verified Rust apphost.

[scripts/LoomSkillMigration.py](../../scripts/LoomSkillMigration.py) provides four separate steps:

- `inspect` reads `SKILL.md`, package locks, templates, contracts, install/bootstrap files, MCP-named files, and references. It records hashes, exact runtime and expression bindings, lock versions, module, RID policy, contract field types/owners, and paths for old entrypoints.
- `migrate --dry-run` reports each file as deterministic copy, manual decision, unsupported, or preserved. It records binding/version conflicts and never writes into the skill root. `--report-file` may save the report outside the source root; a report path inside the skill is rejected.
- `candidate --preview <report>` can bind candidate creation to a prior dry-run report. It rechecks the report’s source hashes before copying. Candidate output is rejected when it is nested in the source skill, including a symlinked path. Only explicit Lua 5.4 templates at the lock’s exact `resolved_version` and in drafting/readyToStart state at their start node are eligible. History, any operation ledger, active waits, and fan-out signals reject a template.
- `verify` validates all manifest-relative source, candidate, template, and contract paths; rejects empty lists and changed preview/candidate/source files before starting the apphost. It creates a short-lived compile input outside both source and candidate, applies the apphost-required `assetRootPath` mapping there, and rechecks candidate and source hashes after compile.
- `candidate` copies the selected Lua template, installation instructions, locks, contract and reference files unchanged into a new isolated directory. It does not translate C#, edit source skills, or copy active workflow instances.
- `verify` checks that the selected apphost is Rust Lua 5.4, requires its exact version to match each candidate template, compiles every candidate template, and checks source hashes before and after. `rollback` checks the source hashes and reports whether the candidate can be discarded. It never restores over source files.

```mermaid
flowchart LR
    I["🔎 Inspect skill"] --> P["🧾 Preview changes"]
    P --> C["🧪 Isolated candidate"]
    C --> V["✅ Verify with bound apphost"]
    V --> R["↩️ Check rollback"]
```

Legend: 🔎 read-only inventory · 🧾 dry-run preview · 🧪 isolated files · ✅ exact binding verification · ↩️ source-preserving rollback check

Example commands:

```text
python3 scripts/LoomSkillMigration.py inspect --skill-root .agents/skills/loom-plan-execution
python3 scripts/LoomSkillMigration.py migrate --skill-root .agents/skills/loom-plan-execution --dry-run --report-file /tmp/plan-preview.json
python3 scripts/LoomSkillMigration.py candidate --skill-root .agents/skills/loom-plan-execution --candidate-dir /tmp/loom-r5/loom-plan-execution --preview /tmp/plan-preview.json
python3 scripts/LoomSkillMigration.py verify --skill-root .agents/skills/loom-plan-execution --candidate-dir /tmp/loom-r5/loom-plan-execution --apphost /tmp/loom-r5-app
python3 scripts/LoomSkillMigration.py rollback --skill-root .agents/skills/loom-plan-execution --candidate-dir /tmp/loom-r5/loom-plan-execution
```

Replace paths with complete files and directories for the current run. `candidate` refuses an existing destination. `verify` and `rollback` refuse a manifest tied to another source or candidate root.

## Sample and apphost evidence

The inventory and dry-run tests inspect both local samples: `loom-plan-execution` and `loom-skill-enhancement`. Each currently has an explicit `rust-so` / Lua 5.4 template at the package-lock version `0.5.14-beta`, plus a legacy .NET template. The legacy .NET files are classified for manual review; no C# expressions, reflection, I/O, command behavior, ownership, or control flow are guessed or translated.

The installed apphost reported Rust, Lua 5.4, version `0.5.14-beta`, and returned a readable guide. It compiled one isolated Lua candidate for each sample with exit code 0. Both `rollback` checks reported `sourceUnchanged: true` and no mismatched paths. After the hardening changes, candidates were built from hash-bound dry-run reports under `/tmp/loom-r5-3/loom-plan-execution` and `/tmp/loom-r5-3/loom-skill-enhancement`; the source skill files were not rewritten.

This version of `skill compile` requires `assetRootPath`; the source templates use `assetRootInput`. The tool resolves that input in a short-lived external compile file. Neither source nor candidate workflow JSON is modified. The exact apphost used for the checks was:

```text
/tmp/TechneLoom/runtime-cache/1000/hosts/rust/linux-x64/0.5.14-beta/7dd5b3a75477e9d4fc9527af/loom
```

Focused Python tests passed: `python3 scripts/tests/test_loom_skill_migration.py` (10 tests). They cover both local skill inventories and dry-runs, isolated copying, rollback hashes, C# preservation, apphost version selection, compile result reporting, symlink/source path escapes, active copies, incompatible bindings, stale preview hashes, candidate tampering, and unsafe contract paths. The two real sample apphost compiles were run separately against the installed binary.

The real owned Skill-Enhancement Lua template and its isolated candidate were then run in separate temporary roots against the same installed Rust host. `python3 plans/loom-efficiency/migration_probe.py --apphost <exact-0.5.14-beta-rust-apphost> --candidate-dir <isolated-skill-enhancement-candidate>` produced matching summaries. The probe covered initial `waitingExternal` at `transition.classify_governance`, a valid governance resume, rejection of an unexpected output at `transition.inspect_existing_skill_markdown` with workflow bytes unchanged, valid recovery at that same wait, identical operation replay without further state changes, and arrival at `transition.inspect_existing_package_lock`. Both runs exited 0 for accepted commands and 2 for the rejected payload. Both copies must already bind the exact host version. The template and contract bytes are checked before each probe. All writes and fixture assets were in temporary directories; source skill and candidate files were only read. This is source-Lua versus copied-candidate behavior on one exact host, not C# to Lua parity.

## Development recheck

The Rust host enforces the skill owner and purpose in each external workflow filename. The probe now uses `loom-skill-enhancement--migration-probe.json`. The previous `workflow.json`, a different skill prefix, a missing purpose and a non-JSON extension must each produce an error frame and leave the file unchanged. These checks run on both the source and isolated copy. The rejected payload, recovery and replay checks remain separate. On both `0.5.16-beta` and `0.5.17-beta` the valid run paused at an external wait with exit code 3 and invalid names returned 2. With the published Linux x64 Rust `0.5.17-beta` apphost, both owned skill candidates compiled, both rollback checks found zero changed source files, and the Skill-Enhancement source and candidate reached the same next wait at `transition.inspect_existing_package_lock`.

## Limits

Both local templates were already Lua-bound, so these results prove isolated-copy, contract-root relocation, and exact-version compile behavior. The source-binding classifier rejects missing or non-5.4 language versions, missing template versions, and lock/runtime version mismatches. Candidate verification rejects a template outside drafting/readyToStart or with execution state. They do not establish a C# to Lua migration. Both local samples were compile-checked. The Skill-Enhancement source Lua template and its isolated copy were also compared on one host through the two handoff boundaries and rejected-payload recovery described above. This does not compare the legacy C# template, and it does not cover later handoffs, branch outcomes, retries, Ask, cancellation, or active workflow migration. The paired .NET/Rust comparison performed in CI at `970e76e1` is separate runtime evidence, not part of this migration probe. Historical subtitles are not used as migration proof. No automatic writeback is offered; if a candidate is approved later, it must be reviewed and copied through an explicit separate change with source hashes checked again.
