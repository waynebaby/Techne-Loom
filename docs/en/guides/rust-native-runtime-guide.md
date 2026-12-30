# Native Rust Runtime Guide

[中文](../../zh-cn/guides/rust-native-runtime-guide.md) | [Root](../../README.md)

<!-- guide-version:start -->
Version: 0.5.26-beta
Build: published package 0.5.26-beta
<!-- guide-version:end -->

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

The native Rust runtime is the preferred implementation for beta releases when the exact-version package is present for the host RID. This source-tree guide describes candidate behavior; the version shown above is not proof that a package has been published. Stable releases continue to default to the self-contained .NET runtime. After installing the exact package, inspect its apphost directly:

The published runtime, CLI, stdio MCP, and target skills do not require Python. Repository tests may use Python drivers. Check `requiresPython` in `loom --capabilities` and invoke the installed executable directly.

```bash
loom --version
loom --capabilities
loom --guide
```

Stable packages use .NET. Beta packages prefer the matching Rust package; use same-version .NET only after the authoritative feed confirms that Rust is absent for the host RID. Network, integrity, extraction, guide, and startup failures do not justify a fallback. Use the .NET apphost for C# builder templates. Keep existing workflows bound to their stored runtime identity. Read the exact package index and [platform detection contract](../reference/runtime/platform-detection.md) before package operations.

A selected candidate CLI invocation is `loom agent <command> ...` or `loom skill <command> ...`. Each normal workflow response is emitted as an `<ao_property>` or `<so_property>` block containing a JSON frame with `type`, `payload`, and the outer `timestampUtc` field for both modules. `current_step_kind` uses PascalCase values such as `WaitResume`. `status` returns exit code 0 even while waiting; `run` and `resume` return 3 at an external wait boundary, and failed workflow or command operations return 2. For legacy consumers only, append `--output-format rust-v1` to a workflow command to request the unwrapped Rust JSON response; it does not change runtime selection or workflow semantics. Error frames include a `diagnostic` object with `code`, `field`, `expected`, and `actual` details.
## Starting a Native SO Workflow

The beta SO templates for `/loom-plan-execution` and `/loom-skill-enhancement` use Lua 5.4 and `rust-so`. The one-command route is `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]`; it selects the locked template and starts an external workflow copy. Use `--context-file` to pass initial caller data.

For cross-skill enhancement, `--skill-root` is the installed `loom-skill-enhancement` directory. Set `target_skill_path` in the context file to the absolute directory of the other skill containing `SKILL.md`. Omit the field only for self-enhancement. Use an external workflow path outside both directories. The Rust enhancement template uses `contractBinding.assetRootPath` set to `.` for portability. At startup it becomes the absolute enhancing skill root. The binding has no `assetRootInput`. Target inspection steps still use `target_skill_path`. Resolve the target template from its own lock and the target contract from that template’s `contractBinding.path`. A template that binds its contract through `assetRootInput` still requires matching roots.

Cross-skill runs use `target_skill_enhancement`. The enhancer owns the reviewer instructions and the active session. Designer reads the target’s template and catalog, then returns a separate target-owned candidate for compilation. Keep `workflow_file`, `workflow_runtime_copy_json` and the event log tied to the original enhancement run. Completing this run does not authorize execution of the target’s business workflow.

When a template has a `template:` run ID, each `skill start` assigns a fresh `runId` to the runtime copy. Use the `run_id` in the response and event log for that run. Resume keeps the same ID. See [the two-start package test](../../../tests/rust/consumer_smoke.py) and [the binding and preservation tests](../../../src/rust/script-engine/src/bin/loom/local.rs).

For `/loom-plan-execution`, save a JSON object in `caller.json` with a nested `plan` object. Set its `requested_business_outcome` string to the business outcome the user confirmed. The scope step reads this value to set `terminal_business_objective`. If it is missing, the runtime rejects the submission and preserves the wait.

```bash
cp .agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json ./loom-plan-execution--trial.json
loom skill compile --workflow-file ./loom-plan-execution--trial.json
loom skill run --workflow-file ./loom-plan-execution--trial.json --context-file ./caller.json
```

Copy the checked-in template once to a fresh file outside the skill directory, named `<ownerSkillSlug>--<purpose>.json`; here the owner slug is `loom-plan-execution`. Compile and run that copy through the same apphost, then use the same workflow file and implementation for resume.

For a candidate invocation, use `loom agent <command> ...` or `loom skill <command> ...`. Normal output is enclosed in `<ao_property>` or `<so_property>` with one JSON frame. Both modules use outer timestamp key `timestampUtc`; `current_step_kind` values use PascalCase, including `WaitResume`. Exit code 0 means normal completion, including a waiting result from `status`; `run` or `resume` returns 3 at an external wait boundary, and errors return 2. Error frames include `diagnostic` details `code`, `field`, `expected`, and `actual`. Append `--output-format rust-v1` only when a legacy consumer needs unwrapped Rust JSON. This compatibility option does not change runtime selection, workflow state, or candidate publication status.


Every workflow copy persists its implementation and exact runtime version. Keep paused workflows on that implementation and version. Do not resume a .NET workflow with Rust or a Rust workflow with .NET. To begin on a different implementation, create a new workflow lineage from the corresponding template and retain the original workflow and evidence.

Both implementations expose `loom agent` and `loom skill`; standalone questions use `loom ask`. The Rust CLI is a beta implementation and its evidence should be described at the tested feature and platform scope. The existence of matching commands does not itself establish complete behavioral parity.

## Native commands and reviewed migration

Use the language explicitly requested by the user for questions, progress and summaries. Otherwise follow the language of their current conversation. Keep CLI flags, JSON keys, identifiers and diagnostics intact.

AO and SO can launch an authored `commandLine` executable directly with `args` and `workingDirectory`. The host supplies no shell or interpreter. A workflow that invokes a third-party program needs that program on the target machine. For `http`, specify `url` and `method`. POST sends JSON, with the parameter object as the default body. Other methods use GET. SO also handles memory reads, state and memory writes, and UTF-8 artifact emission. Put artifacts outside skill directories. Resume a Plan wait with its `transition_id`, `wait_id` and a distinct `result_id`.

## Lua predicate types

Use a boolean scalar for each operand of `and`, `or` and `not`. A predicate must return a boolean. Keep stored JSON and resume payloads in their catalog types.

An agent can write a declared leaf such as `plan.evidence_review` when that leaf belongs to the agent, even when `plan` belongs to the runtime. The agent cannot replace `plan`, overwrite a protected descendant, or write an undeclared sibling. Both [the Rust catalog tests](../../../src/rust/script-engine/tests/skill_template_decisions.rs) and [the .NET projection tests](../../../tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/ContextFieldProjectionValidatorTests.cs) exercise this boundary.

```lua
return (ctx:has("approved") and ctx:bool("approved")) == true
```

Here an absent approval short-circuits to false. `ctx:bool` accepts a declared boolean or the exact strings `"true"` and `"false"`. It returns a Lua boolean. Null, unknown spellings, numeric values, arrays and objects are invalid. Invalid input must not grant approval under negation. In Lua even `"false"`, `""` and zero are truthy.

Every guard, pass, group and gate predicate requires one statement, `return (<boolean expression>) == true` or `return (<boolean expression>) == false`. The right operand must be an unquoted boolean literal. The left operand runs once and must yield exactly one boolean. Invalid inputs raise errors even when the expectation is false. Rust and .NET enforce this during workflow compilation, execution and migration. Rewrite and compile older predicates before starting a new instance. Complete active instances on their original version.

To require explicit denial, write `return (ctx:has("approved") and not ctx:bool("approved")) == true`. Comparing the whole presence-and-approval condition to false would also match a missing field. Use `return (ctx:bool("approved")) == false` only when the field is required.

| Operation | Expression |
| --- | --- |
| Boolean logic | `ctx:bool("approved") and not ctx:bool("cancelled")` |
| Equality between two scalar context fields | `ctx:text("received") == ctx:text("expected")` |
| Field compared with a literal of its declared type | `ctx:get("status") == "ready"` or `ctx:get("count") == 2` |
| Numeric ordering | `ctx:integer("count") >= 10` |

Only normalize both operands as text for field-to-field scalar equality or inequality. Strings retain whitespace, case and leading zeros. Booleans become lowercase text and integers become decimal text. Check presence and nullable null separately before comparing if either is disallowed. For numeric ordering, explicitly parse signed 64-bit integers or in-range ASCII decimal strings matching `-?[0-9]+`. Keep structured data typed. Use `ctx:has` for presence and `ctx:get` for a typed value or nullable `nil`.

For example, `"0002"` and `"2"` identify different records. Use `ctx:text` on both fields to compare identifiers. Converting a parsed `ctx:integer` back to text with `.. ''` loses the original spelling and fails validation.

Use direct context methods with literal, unescaped paths. The compiler rejects dynamic paths, aliases, wrapper functions, text used as a condition and negation of a whole presence guard. It checks types in short-circuited branches too. Build, Edit and Verify scripts keep their own Lua environment. Declare `loom.expression.context.get` for `ctx:get`, `ctx:bool`, `ctx:text`, `ctx:integer`, `ctx:nonblank` and `ctx:list`, and `loom.expression.context.has` for `ctx:has`.

For compatibility with older hosts, skill templates can compare two present, non-null string or integer fields as text using `(ctx:get("a") .. "") == (ctx:get("b") .. "")`. Prefer `ctx:text` for new predicates. Migrated C# string lists use `ctx:list` to enforce the original 32-item and 32 KiB UTF-8 limits on read. Use `ctx:get` for ordinary arrays and `#` for their length.

## Explicit predicate migration

For an unstarted .NET C# 12 graph use `loom skill migrate-workflow --input-file original.json --auto --output-file new.json` or the equivalent `loom agent` command. This authoring step supports boolean literals, parentheses, negation, conjunction, disjunction, literal-path presence tests and a restricted set of catalog-matched boolean, string, object-null and signed integer predicates. It preserves C# missing-value defaults for the supported reads. It never executes C#. The converter also supports specific nonblank string checks, string list counts and null tests. Context paths are limited to six segments.

Use exactly one of `--auto` and `--bindings-file review.json`. An unsupported automatic conversion reports its location and leaves the output unwritten. For reviewed mappings supply `translator`, `reviewer` and `expressions` mapping each exact source to Lua, including group and gate predicates. Optional `source_sha256` pins the input. Keep the receipt with the review mode, sources and compile results. An automatic check covers only the supported forms. Keep active instances on the original runtime.

### Behavior and regression coverage

The tests below cover compilation, evaluation and translation. The last two use real .NET and Rust apphosts and check the order of branches in execution history. These are development tests. Using the skill does not require running them.

| Behavior | Source | Test function |
| --- | --- | --- |
| Boolean `true` and exact `"true"` pass. False and absence return false. Null and malformed text raise errors. | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `positive_gate_accepts_only_exact_true` |
| Boolean expectations, result count and absent fields | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `explicit_decision_requires_a_boolean_expectation_and_one_boolean_result` |
| Computed paths, hidden reads, extra comparisons and negated presence guards | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `workflow_decisions_reject_indirect_reads_and_negated_guard_bypasses` |
| Preserve identifier text and leading zeros while permitting numeric order | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `numeric_identifiers_keep_leading_zeros_but_allow_integer_order` |
| Check depth limits even in branches skipped at runtime | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `decision_depth_boundary_rejects_one_extra_group_even_in_dead_code` |
| End short comments at each Lua newline | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `short_comments_must_end_on_every_lua_line_break` |
| Ignore at most one initial line break in a long string | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `long_brackets_must_not_erase_repeated_line_breaks` |
| Require matching generation identifiers as text | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `enhancement_generation_set_ids_must_match_as_text_or_both_be_absent` |
| Route missing subtitle parameters to a single recovery path | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `subtitle_missing_profile_parameters_select_exactly_one_recovery_route` |
| Keep the active wait on invalid input, replay identical results once and reject conflicting retries | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `plan_bootstrap_rejects_bad_payloads_without_consuming_or_replaying_the_wait` |
| Guards and passes in both installed skill templates | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `every_skill_template_decision_compiles_against_its_own_contract` |
| C# conditions from both published skill templates | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `checked_in_csharp_skill_predicates_translate_to_strict_lua` |
| Manual and automatic migration share one compiler | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `reviewed_maps_require_the_same_decision_and_catalog_checks_as_automatic_conversion` |
| Migrated list limits and short-circuit evaluation | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `list_migration_enforces_projected_bytes_and_items_only_on_reads` |
| String, boolean and integer projection | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_formats_only_strings_booleans_and_i64_values` |
| Containers and missing reads | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_rejects_objects_arrays_decimals_and_missing_values` |
| Mismatched literals in both operand orders | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `mixed_typed_reads_reject_comparisons_in_both_operand_orders` |
| Bare string in a guard | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `bare_text_guard_is_rejected_instead_of_using_lua_string_truthiness` |
| Case, empty and unknown tokens | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `text_values_preserve_false_true_empty_case_and_unknown_as_strings` |
| Missing, null and false | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `has_and_get_distinguish_missing_nullable_null_and_false` |
| Ordering 10 and 2 as text and as integers | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `integer_reads_order_numeric_ten_above_two_while_text_orders_lexically` |
| Invalid integer formats and overflow | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_integer_rejects_noncanonical_text_types_and_overflow` |
| Reject aliases and allow explicit text equality | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `direct_aliases_require_explicit_text_for_cross_type_equality` |
| Boolean short-circuiting and container rejection | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `scalar_logic_rejects_containers_and_short_circuits` |
| Migration of logic, literal tests and field comparison | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `logical_flags_stay_boolean_and_only_field_equality_projects_text` |
| Nested expressions, concatenation and null checks | [predicate_types.rs](../../../src/rust/script-engine/src/predicate_types.rs) | `allows_matching_nil_and_nested_boolean_comparisons` |
| C# defaults and nullability | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `preserves_missing_defaults_and_nullable_presence` |
| Unsupported or dynamic C# reads | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `rejects_mixed_dynamic_and_unsupported_predicates` |
| Group joins and gates | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `automatic_review_is_explicit_and_covers_groups_and_gates` |
| Managed and native boolean routes | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_boolean_branch_behavior` |
| Both hosts reject `"false"` and pass `"true"` at a positive gate. Mixed comparisons fail migration. | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_string_true_false_branches` |
| Scalar cases shared by Rust and .NET | [shared_vectors.rs](../../../src/rust/script-engine/tests/shared_vectors.rs) · [D01](../../../plans/rust-runtime/cases/D01/vectors.json) · [LuaInteropSmoke](../../../tests/rust/LuaInteropSmoke/Program.cs) | `shared_d01_d03_vectors_match_lua_engine_contract` / `strict-scalar-comparisons` |
