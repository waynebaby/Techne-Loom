# 原生 Rust Runtime Guide

[English](../../en/guides/rust-native-runtime-guide.md) | [根目录](../../README.md)

<!-- guide-version:start -->
版本：0.5.25-beta
构建：已发布的 0.5.25-beta 包
<!-- guide-version:end -->

> 普通 CLI 的 stdout 首行提示技能和 Designer 所需版本。脚本请用 `loom --no-compat-hint <命令>` 或为子进程设置 `LOOM_NO_COMPAT_HINT=1` 获取原始输出。MCP stdio 仅传输协议数据。

运行包、CLI、stdio MCP 和目标 Skill 均无需安装 Python。仓库的开发测试可以使用 Python。可通过 `loom --capabilities` 的 `requiresPython` 字段确认，直接调用安装好的可执行文件。
当所选 feed 中存在宿主 RID 对应的精确版本 package 时，beta 优先使用原生 Rust runtime。本源码树 guide 描述候选行为；版本号本身不证明 package 已发布。stable release 仍默认使用自包含 .NET runtime。安装精确 package 后，直接检查其 apphost：

```bash
loom --version
loom --capabilities
loom --guide
```

stable package 使用 .NET。beta package 优先匹配的 Rust package；只有权威 feed 确认该 RID 的 Rust package 缺失后，才使用同版本 .NET。网络、完整性、解压、guide 或启动失败都不能作为 fallback 理由。C# builder template 使用 .NET apphost。现有 workflow 继续绑定存储的 runtime identity。操作 package 前请阅读精确 package index 和[平台检测契约](../reference/runtime/platform-detection.md)。
## 启动原生 SO Workflow

`/loom-plan-execution` 和 `/loom-skill-enhancement` 的 beta 版 SO 模板使用 Lua 5.4 和 `rust-so`。单命令启动方式是 `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]`；它按 lock 选择 template 并启动外部 workflow 副本。可以通过 `--context-file` 传入调用方的初始数据。

跨技能增强时，`--skill-root` 指向已安装的 `loom-skill-enhancement` 目录。上下文文件的 `target_skill_path` 填写另一个技能的绝对目录，该目录直接包含 `SKILL.md`。只有增强器自我增强时才省略此字段。工作流副本须存放在两个技能目录之外。 Rust 增强器模板用 `.` 作为 `contractBinding.assetRootPath` 的可移植占位符。启动时该字段固定为增强器绝对目录，契约绑定不设 `assetRootInput`。目标检查步骤仍通过 `target_skill_path` 读取目标，根据目标自己的锁选择模板，再按该模板的 `contractBinding.path` 定位目标契约。仍以 `assetRootInput` 绑定契约的模板继续要求两个根一致。

跨技能增强使用 `target_skill_enhancement`。评审角色说明和运行会话归增强器所有。Designer 按目标技能的模板和契约生成独立候选，编译时只提交该候选。`workflow_file`、`workflow_runtime_copy_json` 和事件日志始终对应原增强会话。完成增强不会自动授权执行目标业务。

模板的运行编号以 `template:` 开头时，每次执行 `skill start` 都会为运行副本分配新 `runId`。本次运行使用响应和事件日志中的 `run_id`，恢复时保持不变。参见[连续两次启动的包测试](../../../tests/rust/consumer_smoke.py)和[编号绑定与保留测试](../../../src/rust/script-engine/src/bin/loom/local.rs)。

运行 `/loom-plan-execution` 前，先在 `caller.json` 中保存一个 JSON 对象。在它的 `plan` 子对象中，将 `requested_business_outcome` 字符串设为用户已确认的业务目标。收集治理范围时，运行时会把该值写入 `terminal_business_objective`。缺少目标时，运行时会拒绝这次提交并保留原等待点。

```bash
cp .agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json ./loom-plan-execution--trial.json
loom skill compile --workflow-file ./loom-plan-execution--trial.json
loom skill run --workflow-file ./loom-plan-execution--trial.json --context-file ./caller.json
```

运行前只复制一次 checked-in template 到 skill 目录外的新文件，命名为 `<ownerSkillSlug>--<purpose>.json`；本例 owner slug 为 `loom-plan-execution`。使用同一 apphost 编译和运行该副本，之后继续用同一 workflow 文件和 implementation resume。

候选 CLI 使用 `loom agent <command> ...` 或 `loom skill <command> ...`。普通 workflow 响应封装在 `<ao_property>` 或 `<so_property>` 中，包含一个 JSON frame，其中 `type`、`payload` 与外层 `timestampUtc` 均由两个模块使用。`current_step_kind` 使用 PascalCase 值，例如 `WaitResume`。即使 workflow 正在等待，`status` 的退出码也为 0；run/resume 到达外部等待边界时为 3；失败的 workflow 或命令操作为 2。错误 frame 带有 `diagnostic` 对象，包含 `code`、`field`、`expected` 和 `actual` 信息。仅当 legacy consumer 需要时，才添加 `--output-format rust-v1` 请求不带 wrapper 的 Rust JSON；它不改变 runtime 选择或 workflow 语义。


每个 workflow 副本都会保存 implementation 和精确 runtime version。暂停的 workflow 应继续使用该 implementation 与版本；不要用 Rust resume .NET workflow，也不要用 .NET resume Rust workflow。若要使用另一种 implementation，应从相应 template 创建新的 workflow lineage，并保留原 workflow 与 evidence。

两种 implementation 都提供 `loom agent` 和 `loom skill`；独立提问使用 `loom ask`。Rust CLI 仍是 beta implementation，描述其 evidence 时应限定到已测试的功能与平台。命令名称相同本身不代表行为已经完全一致。

## 原生命令与工作流迁移

提问、进度简报和总结优先使用用户明确指定的语言，否则跟随当前对话的语言。保留 CLI 参数、JSON 键、标识符和诊断原文。

AO 和 SO 都可通过 `commandLine` 直接启动指定程序，支持 `args` 和 `workingDirectory`。宿主不隐式调用 shell 或解释器。工作流显式指定的第三方程序需在目标机器上可用。`http` 读取 `url` 和 `method`。POST 发送 JSON，未指定请求体时使用整个参数对象，其余方法按 GET 处理。SO 也支持读取记忆、写入状态和记忆，并以 UTF-8 写出文件。产物应保存在技能目录之外。恢复 Plan 等待时需提交 `transition_id`、`wait_id` 和唯一的 `result_id`。

## Lua 条件表达式的类型

`and`、`or` 和 `not` 的操作数使用布尔标量。条件最终必须返回布尔值。存储的 JSON 和恢复请求保留契约声明的类型。

即使 `plan` 归运行时管理，agent 仍可写入契约明确交给它的 `plan.evidence_review` 子字段。agent 不能替换整个 `plan`、覆盖受保护的后代字段或写入未声明的同级字段。参见 [Rust 字段目录测试](../../../src/rust/script-engine/tests/skill_template_decisions.rs)和 [.NET 写入权限测试](../../../tests/dotnet/Techne.Loom.SkillOrchestrator.Tests/ContextFieldProjectionValidatorTests.cs)。

```lua
return (ctx:has("approved") and ctx:bool("approved")) == true
```

上例中缺少批准字段会短路返回假。`ctx:bool` 接受契约声明的布尔值，或精确的字符串 `"true"` 和 `"false"`，返回 Lua 布尔值。null、其他拼写、数字、数组和对象均无效。无效输入即使取反也不能放行。Lua 本身会将 `"false"`、空字符串和零视为真。

每个 guard、pass、分组和门禁条件都必须写成一条语句 `return (<布尔表达式>) == true` 或 `return (<布尔表达式>) == false`。右侧必须是不带引号的布尔字面量。左侧只求值一次，必须恰好产生一个布尔值。即便期望值为假，非法输入也会报错。Rust 和 .NET 的工作流编译、执行及迁移都使用这一规则。旧条件要先改写并重新编译。已启动的实例继续用原版本完成。

只有明确拒绝才算通过时，写 `return (ctx:has("approved") and not ctx:bool("approved")) == true`。如果把“已填写且已同意”整体与 `false` 比较，缺失字段也会通过。只有必填字段才能直接写 `return (ctx:bool("approved")) == false`。

| 操作 | 表达式 |
| --- | --- |
| 布尔逻辑 | `ctx:bool("approved") and not ctx:bool("cancelled")` |
| 两个上下文标量字段判等 | `ctx:text("received") == ctx:text("expected")` |
| 与契约同类型的常量比较 | `ctx:get("status") == "ready"` 或 `ctx:get("count") == 2` |
| 比较数值大小 | `ctx:integer("count") >= 10` |

仅在两个上下文标量字段判等或判不等时，双方统一取文本。字符串保留空白、大小写和前导零，布尔值转为小写文本，整数转为十进制文本。业务不接受缺失或空值时，先检查这两种情况。需要比较数值大小时，显式解析有符号 64 位整数，或范围内符合 `-?[0-9]+` 的 ASCII 十进制文本。结构化数据保留原类型。用 `ctx:has` 检查存在性，用 `ctx:get` 读取原值或允许为空的 `nil`。

例如，编号 `"0002"` 和 `"2"` 对应不同记录。编号判等时，两侧都用 `ctx:text`。先用 `ctx:integer` 再拼接 `.. ''` 会丢失原始写法，校验器会拒绝这种转换。

条件只允许直接调用上下文方法，路径必须是固定、无转义的字符串。编译器拒绝动态路径、局部变量、函数包装、直接用文本参与逻辑运算和整体反转存在性保护条件。契约按字段类型检查每个操作数，包括短路分支。编写工作流的 Build、Edit 和 Verify 脚本仍使用独立的 Lua 环境。根绑定中 `ctx:get`、`ctx:bool`、`ctx:text`、`ctx:integer`、`ctx:nonblank`、`ctx:list` 使用 `loom.expression.context.get`，`ctx:has` 使用 `loom.expression.context.has`。

旧主机上的技能模板可用 `(ctx:get("a") .. "") == (ctx:get("b") .. "")` 对两个已确认存在且非空的字符串或整数字段做文本判等。新条件优先用 `ctx:text`。只有迁移 C# 字符串列表时才需要 `ctx:list`，它在读取时执行原来的 32 项和 32 KiB UTF-8 上限。普通数组用 `ctx:get`，必要时用 `#` 取长度。

## 显式迁移条件表达式

对尚未启动的 .NET C# 12 工作流，使用 `loom skill migrate-workflow --input-file original.json --auto --output-file new.json` 或相应的 `loom agent` 命令。自动迁移支持布尔常量、括号、取反、逻辑与或、固定路径存在性检查，以及符合契约的部分布尔、字符串、对象判空和有符号整数条件。对于受支持的读取，转换会保留 C# 缺失值默认行为。转换过程不执行 C#。 支持的迁移还包括固定形式的字符串非空检查、字符串列表计数和空值检查。路径最多六段。

`--auto` 和 `--bindings-file review.json` 二选一。遇到不支持的自动转换，命令指出位置并停止写入。手动映射文件包含 `translator`、`reviewer` 和 `expressions`，逐条将原文映射为 Lua，包括组和门禁条件。可用 `source_sha256` 核对原文件。保留含检查方式、原文、译文和编译结果的回执。自动检查只覆盖受支持的写法。已启动的实例继续使用原运行时。

### 行为与回归测试对照

下表列出源码中的测试入口。前几组分别验证编译、求值和转换，最后两项使用真实 .NET 和 Rust 宿主，检查执行历史中的分支顺序。测试由开发环境运行，使用 Skill 无需运行这些测试。

| 行为 | 源文件 | 测试函数 |
| --- | --- | --- |
| 布尔值 `true` 和精确的 `"true"` 放行。布尔值 `false`、`"false"` 和缺失字段返回假。空值和非法文本报错。 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `positive_gate_accepts_only_exact_true` |
| 显式布尔期望值、返回数量和缺失字段 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `explicit_decision_requires_a_boolean_expectation_and_one_boolean_result` |
| 动态路径、隐藏读取、额外比较和整体反转存在性检查 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `workflow_decisions_reject_indirect_reads_and_negated_guard_bypasses` |
| 编号判等保留前导零，数值排序仍可用 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `numeric_identifiers_keep_leading_zeros_but_allow_integer_order` |
| 短路分支仍检查深度边界 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `decision_depth_boundary_rejects_one_extra_group_even_in_dead_code` |
| 单行注释在 Lua 换行处结束 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `short_comments_must_end_on_every_lua_line_break` |
| 长字符串仅忽略首个换行 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `long_brackets_must_not_erase_repeated_line_breaks` |
| 生成批次编号按文本匹配 | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `enhancement_generation_set_ids_must_match_as_text_or_both_be_absent` |
| 字幕参数缺失只进入一条恢复路径 | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `subtitle_missing_profile_parameters_select_exactly_one_recovery_route` |
| 错误输入保留等待状态，相同请求重放不重复执行，冲突请求被拒绝 | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `plan_bootstrap_rejects_bad_payloads_without_consuming_or_replaying_the_wait` |
| 两份技能模板的全部 guard 和 pass 条件 | [skill_template_decisions.rs](../../../src/rust/script-engine/tests/skill_template_decisions.rs) | `every_skill_template_decision_compiles_against_its_own_contract` |
| 两份技能模板中 C# 条件的逐条迁移 | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `checked_in_csharp_skill_predicates_translate_to_strict_lua` |
| 手动映射与自动迁移执行同一套校验 | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `reviewed_maps_require_the_same_decision_and_catalog_checks_as_automatic_conversion` |
| 迁移后列表读取的容量限制和短路求值 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `list_migration_enforces_projected_bytes_and_items_only_on_reads` |
| 字符串、布尔值和整数的文本形式 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_formats_only_strings_booleans_and_i64_values` |
| 容器及缺失字段的读取错误 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_rejects_objects_arrays_decimals_and_missing_values` |
| 左右操作数交换后仍能发现混比 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `mixed_typed_reads_reject_comparisons_in_both_operand_orders` |
| 字符串直接作条件 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `bare_text_guard_is_rejected_instead_of_using_lua_string_truthiness` |
| 大小写、空字符串及未知文本 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `text_values_preserve_false_true_empty_case_and_unknown_as_strings` |
| 缺失、空值和假值 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `has_and_get_distinguish_missing_nullable_null_and_false` |
| 10 和 2 的文本顺序与数值顺序 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `integer_reads_order_numeric_ten_above_two_while_text_orders_lexically` |
| 非法整数格式与溢出 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_integer_rejects_noncanonical_text_types_and_overflow` |
| 拒绝局部变量并支持显式文本判等 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `direct_aliases_require_explicit_text_for_cross_type_equality` |
| 布尔短路和拒绝容器 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `scalar_logic_rejects_containers_and_short_circuits` |
| 自动迁移区分逻辑、常量比较和字段判等 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `logical_flags_stay_boolean_and_only_field_equality_projects_text` |
| 嵌套条件、拼接与判空 | [predicate_types.rs](../../../src/rust/script-engine/src/predicate_types.rs) | `allows_matching_nil_and_nested_boolean_comparisons` |
| C# 默认值和可空语义 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `preserves_missing_defaults_and_nullable_presence` |
| 不支持的条件和动态读取 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `rejects_mixed_dynamic_and_unsupported_predicates` |
| 汇聚组和门禁条件 | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `automatic_review_is_explicit_and_covers_groups_and_gates` |
| 双端布尔分支与返工重置 | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_boolean_branch_behavior` |
| 双端正向门禁拒绝 `"false"`、允许 `"true"`，并拒绝混比 | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_string_true_false_branches` |
| Rust 和 .NET 共用的标量用例 | [shared_vectors.rs](../../../src/rust/script-engine/tests/shared_vectors.rs) · [D01](../../../plans/rust-runtime/cases/D01/vectors.json) · [LuaInteropSmoke](../../../tests/rust/LuaInteropSmoke/Program.cs) | `shared_d01_d03_vectors_match_lua_engine_contract` / `strict-scalar-comparisons` |
