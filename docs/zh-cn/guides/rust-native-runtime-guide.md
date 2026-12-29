# 原生 Rust Runtime Guide

[English](../../en/guides/rust-native-runtime-guide.md) | [根目录](../../README.md)

<!-- guide-version:start -->
版本：0.5.14-beta
构建：源码树候选说明；这不能证明 0.5.14-beta package 已发布
<!-- guide-version:end -->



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

上下文和恢复请求里的 JSON 数据保留契约声明的类型。这个候选版本提供 `ctx:text(path)` 读取标量的文本形式。字符串保留大小写和空白，布尔值返回 `"true"` 或 `"false"`，整数返回十进制文本。字段可能缺失时先用 `ctx:has` 检查。已存在且允许为空的 null 读为 `nil`，直接读取缺失字段会失败。需要原类型或结构化数据时使用 `ctx:get`。

```lua
return ctx:has("approved") and ctx:text("approved") == "true"
```

**只有精确的 `"true"` 才能通过。** `"false"` 表示否定，必须拒绝放行。只有需要识别否定分支时才比较 `== "false"`。空字符串、大小写不同或未知的文本都不能放行。Lua 中 `"false"` 和 `""` 都被当作真，因此不能直接用字符串作判断。条件最终必须返回布尔值。

非数值标量统一按字符串比较。仅当业务需要比较数值时，才显式解析整数，例如 `ctx:integer("count") >= 10`。它只接受有符号 64 位整数，或范围内符合 `-?[0-9]+` 的 ASCII 十进制字符串。`"001"` 这类标识符应按文本比较。数值解析失败会报求值错误。

直接混比 `ctx:text("flag") == false` 或直接写 `if ctx:text("flag") then` 会得到 `LOOM.LUA.EXPR.TYPE_MISMATCH`。这项检查覆盖能直接识别的读取形式。经变量转存或复杂表达式计算的值仍遵循 Lua 语义，原有 `ctx:get` 保持强类型读取。

在 Lua 根绑定中，`ctx:text` 和 `ctx:integer` 使用已有的 `loom.expression.context.get` 能力，`ctx:has` 使用 `loom.expression.context.has`。

## 显式迁移条件表达式

对尚未启动的 .NET C# 12 工作流，使用 `loom skill migrate-workflow --input-file original.json --auto --output-file new.json` 或相应的 `loom agent` 命令。自动迁移支持布尔常量、括号、取反、逻辑与或、固定路径存在性检查，以及符合契约的部分布尔、字符串、对象判空和有符号整数条件。对于受支持的读取，转换会保留 C# 缺失值默认行为。转换过程不执行 C#。

`--auto` 和 `--bindings-file review.json` 二选一。遇到不支持的自动转换，命令指出位置并停止写入。手动映射文件包含 `translator`、`reviewer` 和 `expressions`，逐条将原文映射为 Lua，包括组和门禁条件。可用 `source_sha256` 核对原文件。保留含检查方式、原文、译文和编译结果的回执。自动检查只覆盖受支持的写法。已启动的实例继续使用原运行时。

### 行为与回归测试对照

下表列出源码中的测试入口。前几组分别验证编译、求值和转换，最后两项使用真实 .NET 和 Rust 宿主，检查执行历史中的分支顺序。测试由开发环境运行，使用 Skill 无需运行这些测试。

| 行为 | 源文件 | 测试函数 |
| --- | --- | --- |
| 正向门禁只接受精确的 `"true"`，拒绝 `"false"`、缺失、空值和其他文本 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `positive_gate_accepts_only_exact_true` |
| 字符串、布尔值和整数的文本形式 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_formats_only_strings_booleans_and_i64_values` |
| 容器及缺失字段的读取错误 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_text_rejects_objects_arrays_decimals_and_missing_values` |
| 左右操作数交换后仍能发现混比 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `mixed_typed_reads_reject_comparisons_in_both_operand_orders` |
| 字符串直接作条件 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `bare_text_guard_is_rejected_instead_of_using_lua_string_truthiness` |
| 大小写、空字符串及未知文本 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `text_values_preserve_false_true_empty_case_and_unknown_as_strings` |
| 缺失、空值和假值 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `has_and_get_distinguish_missing_nullable_null_and_false` |
| 10 和 2 的文本顺序与数值顺序 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `integer_reads_order_numeric_ten_above_two_while_text_orders_lexically` |
| 非法整数格式与溢出 | [context.rs](../../../src/rust/script-engine/src/context.rs) | `context_integer_rejects_noncanonical_text_types_and_overflow` |
| 动态变量的跨类型相等判断 | [lua_predicate_contract.rs](../../../src/rust/script-engine/tests/lua_predicate_contract.rs) | `dynamic_alias_comparison_is_lua_typed_and_explicit_integer_reads_match` |
| 嵌套条件、拼接与判空 | [predicate_types.rs](../../../src/rust/script-engine/src/predicate_types.rs) | `allows_matching_nil_and_nested_boolean_comparisons` |
| C# 默认值和可空语义 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `preserves_missing_defaults_and_nullable_presence` |
| 不支持的条件和动态读取 | [predicate.rs](../../../src/rust/script-engine/src/bin/loom/native/predicate.rs) | `rejects_mixed_dynamic_and_unsupported_predicates` |
| 汇聚组和门禁条件 | [migration.rs](../../../src/rust/script-engine/src/bin/loom/native/migration.rs) | `automatic_review_is_explicit_and_covers_groups_and_gates` |
| 双端布尔分支与返工重置 | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_boolean_branch_behavior` |
| 双端正向门禁拒绝 `"false"`、允许 `"true"`，并拒绝混比 | [schema_roundtrip.rs](../../../src/rust/script-engine/tests/schema_roundtrip.rs) | `schema_demo_auto_migration_preserves_string_true_false_branches` |
| Rust 和 .NET 共用的标量用例 | [shared_vectors.rs](../../../src/rust/script-engine/tests/shared_vectors.rs) · [D01](../../../plans/rust-runtime/cases/D01/vectors.json) · [LuaInteropSmoke](../../../tests/rust/LuaInteropSmoke/Program.cs) | `shared_d01_d03_vectors_match_lua_engine_contract` / `strict-scalar-comparisons` |
