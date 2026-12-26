# Techne Loom Rust-first Runtime & .NET Compatibility — 立项与交付计划

> 状态：用户确认规划方向并要求提交到功能分支；尚未批准代码实施、依赖采购/安装、正式发布或主线合并。日期：2026-12-26。
> 基线：`origin/development` at `de44457b3218b4fbdb0442a978edd809d6536b74`（0.5.13-beta release-doc refresh）；隔离分支 `feature/rust-runtime`。长期定位：Rust-first、Lua-powered、.NET-compatible；现有 .NET 实现是迁移、兼容和一致性验证基线，不承诺永久维护两套完整执行核心。

## 1. 目标与边界

- 以原生 Rust runtime 作为未来主力实现，降低部署门槛、拓展 Loom 的开发者受众，不分裂产品品牌；.NET 主要用于兼容既有 C# workflow、既有客户端和 .NET SDK 集成。
- 迁移期间两个 runtime 实现同一套可观察的 workflow、CLI、执行、审计与外部参与契约，以 .NET 的成熟行为和共同 conformance 测试为基线；Rust 完成验证后，评估逐步共享核心和 .NET compatibility host，而非永久双份开发。保留受支持的历史行为，未批准不得删改 Roslyn 路线、既有包或 SDK。
- Node.js、Python 与其他环境原则上直接通过平台匹配的原生 `loom` CLI 或 MCP 使用 Loom；不新建独立 Runtime，不默认新增 Binding/SDK。Rust 支持编译目标不代表 Loom 及所有 native dependency 可运行于任意系统，实际支持以平台验证为准。
- 以 NuGet 为主发布渠道、GitHub Releases 为既有镜像/审批后的 fallback；面向 Rust 开发者的 crates.io SDK 或 CLI 后续按需要评估，不要求用户安装 Rust 或 .NET 工具链。稳定 Rust 发布的目标为现有八种 RID 全覆盖。
- 保留统一 `loom` 产品入口；AO（Loom Agent Plan-Execution Orchestrator）与 SO（Loom Skill Orchestrator）独立，XO Ask 为共享能力；Loom 不调用模型 API。
- 首选实验路线：Rust + Lua 5.4 + `mlua`（vendored，非 LuaJIT）构造共享 Loom Script Engine，由 Rust 以原生 API 调用、.NET 以 C ABI 调用；两者共享同版 Lua、宿主 API、脚本与诊断。须通过原型验证后冻结；迁移期间保留现有 C# + Roslyn 路线。
- Build/Edit/Verify 优先使用 Lua Table 构造/修改模型，由宿主进行 typed validation 和 canonical JSON 序列化；不要求 C# 与 Lua 源码兼容，不自动翻译脚本。统一 Lua 的长期目标是同一 Lua source 能在两个 runtime 上执行；不预先承诺跨 runtime 恢复运行中实例，不弱化现有 .NET 的诊断、安全或发布契约。
- 规划决策和最终开源交付都须有引用评估、依赖来源、许可证与落地文档；不能把候选依赖或原型当成已选定、合规或可发布的依赖。
- 不在本规划阶段修改 runtime、技能、发布流水线、现有架构文档或发布锁。

## 2. 工作区与 Git 策略

| 分支 | 职责 |
|---|---|
| `main` | 正式发布，遵循现有 promotion gate |
| `development` | 唯一集成桥头堡，现有 beta 持续发布 |
| `feature/rust-runtime` | 从 development 分出的独立 worktree；规划、原型及分阶段实现 |

同一 monorepo 内推进，不创建第二个 GitHub repository。本次仅提交/推送计划到 `origin/feature/rust-runtime`（plan-only commit `[skip ci]`），不合并或发布。后续按获批切片将 development 新增变更同步至 feature 分支，核对最新 contract 和 conformance 基线；优先非破坏性合并，不重写共享历史。切片完成、验证通过且获准后才合回 development；main promotion 仍需明确批准。

## 3. 基线证据与架构决策

当前仓库事实：`src/dotnet/` 包含 Abstractions、Common、AO/SO 及统一 CLI/runtime；`tests/dotnet/` 包含 Abstractions 与两模块测试。现有 `docs/en/architecture/rust-cel-runtime.md` 和中文镜像把 Rust + CEL 定义为未来路线，并非已实现能力。`release-set.json` 的现有 .NET 发布集合是八种 runtime RID 与一个 Abstractions SDK，共九个同版本包。

原始资料：

- `AGENTS.md`（执行、分支、发布及 authoring 规则）；
- `docs/en/architecture/{rust-cel-runtime,execution-model,json-contract,workflow-model,contract-consistency-rules,contract-context-reference,cli-and-hosts,ask-user-design,package-layout}.md`；
- `docs/en/guides/{loom-guide,ao-guide-reference-tools,so-guide-reference-tools}.md`；
- `src/dotnet/Techne.Loom.Abstractions/`、`tests/dotnet/`、`release-set.json`、`.github/workflows/`。

上述目录和文档存在；目前只核实结构、Git 基线及部分架构文档，未完成逐文件审计、全量 feature inventory 或运行验证。原型前必须冻结对照清单和基准证据。

| 决策 | 建议 | 冻结条件 |
|---|---|---|
| Runtime language / product | Rust-first；.NET 兼容及 SDK；不新增 Node.js/Python Runtime | Rust 主力切换须通过完整 feature parity、兼容性审查、发布与迁移门；现有 .NET 生命周期另行批准 |
| Expression / authoring | Shared Lua Script Engine：Lua 5.4 via `mlua`，优先 Rust API + versioned C ABI | 同一源码/构建配置、条件、Build/Edit/Verify、typed Table、反馈、资源控制和 .NET/Rust 调用原型通过 |
| Contract authority | 单一跨语言可验证规范；逐步从现有 Abstractions 提炼，不维护两套互相漂移的模型 | 确认生成/校验方向及 wire compatibility |
| Runtime selector | 保留 runtimeBinding / expressionBinding；语言明确版本化 | 拒绝未知或不兼容绑定；现有 C# 实例行为不变 |
| Release version | 独立 experimental Rust 产物，正式阶段共享产品版本、独立 runtime identity 与版本化 script/contract metadata | 17 包同版本目标须经 release-set、锁、CI、安装、校验和兼容测试验证后启用 |
| Project / package naming | 保持 Techne Loom 品牌和 `loom` 命令；Rust NuGet `Techne.Loom.Runtime.Rust.<rid>`；crate 前缀 `techne-loom-*` | 核实 NuGet 名称所有权、crate 名称（如需发布）、与既有 NuGet 包/CLI 共存方案，用户确认实际注册/发布 |

## 4. 建议结构（待审核）

```text
src/rust/                 Cargo workspace，按职责拆 crate
  crates/                 techne-loom-abstractions / techne-loom-common /
                         techne-loom-ao / techne-loom-so /
                         techne-loom-script-engine / techne-loom (CLI)
src/dotnet/               现有 runtime / SDK，加兼容的 Script Engine adapter
contracts/                跨语言规范及共享机器契约（位置待决策）
tests/conformance/        共享 fixture、runner adapters、结果规范化与差异报告
tests/dotnet/             现有单元与集成测试，保留
```

Rust 核心负责状态、事件、持久化、权限、外部调用及错误分类；Lua 通过受控宿主 API 计算同步条件和操作工作流模型，不直接进行文件、网络、进程或状态持久化操作。AO 与 SO 都通过自己的实现使用共享基础能力，不互相调用。共享 Script Engine 候选架构须通过 .NET C ABI 与 Rust 原生 API 互通测试，包括 ABI 版本、缓冲区所有权/释放、panic/error boundary、线程与 state 生命周期、平台链接与装载、内存/执行预算。不得让异常穿越 FFI，不确定的 ABI 行为拒绝并结构化报告；.NET Native AOT 是独立可行性验证，而非本计划已经实现的事实。

### 4.1 目标演进与迁移门

以下为架构演进示意，不是已编译的 workflow route。颜色图例：蓝色=现存兼容基线、橙色=规划中的原生实现、绿色=共享组件；节点 emoji 同时表达含义。

```mermaid
flowchart TD
  D["⚙️ .NET Runtime / Roslyn"]:::legacy --> C["📜 Shared Contract"]:::shared
  E["⚙️ Rust Runtime"]:::native --> C
  D --> A["⚙️ .NET Lua C ABI Adapter"]:::legacy
  A --> L["⚙️ Shared Lua Script Engine"]:::shared
  E --> L
  C --> V["✅ Cross-runtime Conformance"]:::shared
  L --> V
  V --> P["❓ Approve Rust-first cutover"]:::native
  P --> N["⚙️ Rust primary Runtime"]:::native
  P --> K["⚙️ .NET compatibility / SDK"]:::legacy
  classDef legacy fill:#e2eaf8,stroke:#345c95,color:#172b4d
  classDef native fill:#fce9dc,stroke:#b65f23,color:#582500
  classDef shared fill:#e1f2e5,stroke:#35804b,color:#184928
```

1. 以 C# runtime 及现有 Roslyn 行为形成可复现基线，不改变当前默认选择。
2. 先开发共享 Rust+Lua 引擎，在 .NET 端通过版本化 C ABI 接入原型；在成熟 .NET host 中证明真实 Lua workflow、Build/Edit/Verify、diagnostics、失败语义且 Roslyn regression 不受影响。共享引擎不包含 AO/SO 执行控制及持久化。
3. Rust 通过 Rust API 静态集成同一引擎，补齐 runtime core、MCP、XO Ask 和两类技能，执行共同 conformance；不复制脚本引擎实现。锁定 `Lua` 精确 patch/source hash、构建 flags、host capability contract 与 ABI，不能仅锁 major/minor。
4. 八平台通过完整发布门后，提报默认运行时切换为 Rust、.NET compatibility lifecycle 和 Roslyn 支持期限。Legacy .NET 独立 CLI、仅 .NET SDK/adapter 或共享 Rust Core 的 .NET facade 是未来可选生命周期路径；不预先执行删除、降级或停止安全更新，不允许破坏仍受支持 workflow。
5. Rust-first 之后 feature 优先在共享 contract/测试和 Rust core 落实；仍受支持的 .NET 行为按兼容矩阵维护，不要求所有新增 Rust-only 实现细节复制到 .NET。对用户可观察功能的差异须明确列出、评审，且公告适用 runtime 与版本。

## 5. Feature parity 与 conformance

先记录现有 feature，再实现 Rust。为每个 feature 定义稳定 ID、contract revision、可观测行为、正反例、.NET/Rust 实现状态、fixture 路径、最后通过的提交及已批准差异。已有 .NET 测试可提取代表行为但不能简单认为其内部实现是跨语言规范。

| 范围 | 必须一致的内容 |
|---|---|
| Wire / catalog | schema、绑定、类型、缺失/null/false、ownership、路径、有效输入及拒绝规则 |
| AO / SO | 各自控制语义、状态转换、terminal/blocked/failure、no-progress、weave out/back |
| Fan-out | firstPass、whenAnyResponse、whenAnyPass、whenAllPass、whenExpression；retry、wait_id、timeout、取消、迟到结果、冲突写入 |
| Persistence / audit | canonical WorkflowInstance、caseId/runId continuity、append-only history、失败前后是否发生 mutation、事件相对顺序及中断恢复 |
| CLI / external seams | loom agent、loom skill、loom ask；结构化输出、退出行为、MCP、输入/输出及文档能力 |
| XO Ask | 独立 ask session、浏览器表单、验证、receipt；workflow node adapter 与独立调用分离 |
| Expressions / authoring | strict boolean、typed context reads、capability validation、Build/Edit/Verify 与版本化诊断；迁移期间 C# / Lua 源允许不同，最终同一 Lua source 对两端行为等价 |
| Packaging / skills | 可安装、启动、fresh guide、版本/校验和、runtime 选择、现有技能继续可用 |

Conformance harness 必须能以同一语义 fixture 分别驱动两个 apphost；语言相关条件使用显式审核的 C# / Lua 对照源，不篡改 workflow 原始绑定。结果比较只对明确列出的非语义差异（例如 wall clock 时间和随机标识）规范化；标识的唯一性、连续性及相互引用关系仍须断言。严格比较结果、状态、错误类别、输出类型、审计相对顺序、拒绝时无副作用。同一个 paused instance 跨语言恢复是独立兼容目标，未证明前由原 runtime 恢复。

CI 为每个 feature 记录 implemented / verified / planned / blocked / approved-deviation；测试通过才标 verified，不因 Rust 编译成功或文档存在就宣称同步。记录 feature contract、Rust target、.NET supported-compatibility 范围、required-for-stable 标志，以及审批过的差异/终止支持范围；新功能从契约及测试开始。迁移期间对既有承诺的 feature 执行两端一致性测试，Rust stable 默认要求全部既有公共 feature 验证通过；不可避免的差异须经用户明确批准，不得按删除测试处理。Rust-first 切换后按上节的兼容策略维护，不承诺永久两份实现。

## 6. Lua 原型的必验项目

- 建立只读 typed context API，依据同一个 `context_fields` catalog 校验静态可识别路径及类型，区分 missing、null、false、数组、对象、精确数字及 UTF-8。
- Lua 条件结果必须是 boolean；禁止 truthiness 代替；固定语法、版本及 capability；使用现有 `detailedCompileFeedbackV1` 契约映射稳定诊断、span、符号、result type、suggested fixes。明确哪些解析/静态检查可证明、哪些运行期拒绝或需要新的契约版本。
- Host API 实现 Build/Edit/Verify 代表性操作与 workflow model ownership；Lua `Build(input)` 返回 Table、`Edit(workflow,input)` 返回候选 Table、`Verify(workflow,input)` 输出结构化报告（暂拟签名）。宿主识别 array/object/null 标记、拒绝循环/非法 key/稀疏或歧义结构、处理数字精度；由 apphost 负责外置 JSON 读写、强类型反序列化、完整契约验证和 canonical 序列化/编译；不得静默 fallback 到 AI 直接生成 JSON、接受原始 JSON 字符串或使脚本访问文件系统。先少量公开 helper，不给每个模型字段另做语言 binding。
- 验证内存、执行量、输入大小、嵌套、超时、取消；防止 coroutine、protected call 或 host callback 绕开限制。脚本标准库白名单，默认不提供 I/O、package loader、网络或进程访问；不把嵌入解释器当完整安全沙箱。根据威胁模型评估独立进程隔离。
- 迁移保留原 C# source、Lua source、translator identity、review 和 compile evidence。旧绑定不能标成 Lua 后直接执行。

## 7. 实施阶段与验收门

以下是固定规划任务 ledger；目前不代表已批准实施。每项完成需证据，未开始均尚无完成证据。2026-12-26 范围变更：加入共享 Script Engine 及开源引用评估、发布落地文档交付；由 R00–R07 重基线为 R00–R08（9 项），不改变既有技术阶段完成状态。

| ID | 阶段 | 验收门 | 状态 / 下一步 |
|---|---|---|---|
| R00 | 规划与基线 | development SHA 与隔离 worktree 可验证；计划包含决策及验收 | 完成：Git worktree 基线及本文；无进一步规划基础设施动作 |
| R01 | 源码与功能盘点 | 现有 CLI、契约、全部 feature 与测试映射，定义 contract authority；形成开源候选评估及落地设计初稿，审核后冻结 | 未开始；逐模块 inventory、兼容分级、候选依赖评估 |
| R02 | 对照验证框架 | .NET 基线能用真实 apphost 驱动；测试含正常和失败路线，规范化不隐藏语义问题 | 未开始；设计 fixtures 与 runner adapters |
| R03 | Shared Lua Script Engine PoC | vendored Lua 构建、两端调用同一源码、类型、诊断、Build/Edit/Verify、资源限制及 C ABI 实测；先在 .NET host 证明 Lua 可用且 Roslyn regression 通过；记录包体和冷启动；单独评估 Native AOT | 未开始；确定依赖版本与原型边界 |
| R04 | Rust runtime 核心 | shared models、AO/SO 独立执行、wait/resume、fan-out、持久化/恢复/审计通过 conformance | 未开始；按行为切片实现 |
| R05 | 公共能力与技能适配 | 统一 CLI、MCP、XO Ask、API、fresh guide、代表 AO/SO 真实技能及显式 language/runtime binding 选择通过；旧 C# workflow 保持 .NET 恢复与执行 | 未开始；确定公共接口与锁策略 |
| R06 | 八平台与发布候选 | 八种现有 RID 均构建、真实目标平台 smoke + 恢复测试、包校验/提取、CLI guide 和开源声明验证；产物机器架构/libc、包体及性能数据可核查；失败平台标 blocked 不冒充通过 | 未开始；按 §11 CI matrix 构建验证、NuGet packing 与发布候选 |
| R07 | 持续同步与主力切换决策 | feature-registry、跨 runtime CI、贡献流程、release policy、Rust default/.NET compatibility lifecycle 的明确批准；通过审核的切片集成 development | 未开始；确认兼容支持矩阵和切换/合并门；并入前 R08 文档与合规验收必须通过 |
| R08 | 开源引用评估及发布落地文档 | 基于实际锁定依赖及发布产物更新评估、SBOM、第三方声明、双语集成/发布文档并验证示例；无未处理的合规或安全阻断项 | 未开始；定义交付文件与验收证据，R01 起持续维护 |

## 8. 已确认的方向及仍需实施审批的决策

- 方向已确认：Rust-first、.NET 兼容、统一 Lua 动态执行、不开发其他独立 runtime、NuGet 为主及 GitHub fallback、八种 RID 正式覆盖、单仓库单品牌。具体 Lua/依赖 patch 与 ABI 由原型证据冻结，不因方向获批就宣称技术可行。
- 门限尚需确认：preview 的公开发布范围、首次 stable 的批准差异、现有 C# 迁移批次和 Roslyn support policy、技能默认 runtime 切换时点、.NET CLI/SDK 的未来生命周期及共享 Rust Core ABI 是否扩展。不得先删除 Roslyn 或 C# 支持再请求批准。
- 发布前核实包名所有权、通道/版号与锁方案；17 包为正式兼容过渡期的目标，不修改现有九包 closure，直到新的 release set 及验证通过并获准。

## 9. 开源引用评估与落地文档（必交付）

评估应从 R01 即开始，先于正式依赖集成，R03 实测更新，R08 按实际锁文件、构建配置和发布包完成最终核对。区分第三方直接依赖、间接依赖、构建/测试工具、vendored C 源码、fork/补丁、借鉴但未引入代码的项目与公共规范。Lua、mlua、lua-src、Serde、serde_json、CLI/MCP/异步、持久化、安全/发布工具按需列入；候选列表不表示已决定引入。

- `open-source-dependency-assessment.md`：逐项记录 upstream URL、用途、替代/自研比较、确切版本/commit、许可证及 SPDX、linking/vendoring/修改方式、传递依赖、维护与安全风险、已知漏洞及处置、升级/替换策略、与仓库现行 MIT 许可及具体分发方式的兼容性审查、采用/拒绝/待确认决定和来源证据。必要时转交法律或安全专业审查，不作无证据的合规结论。
- `THIRD-PARTY-NOTICES`（最终路径待定）及原始许可/版权文本：与实际所分发二进制、共享 C ABI 组件、NuGet/crates/archives 一一对应，保留上游署名与源码/修改义务（如适用）。未明确授权的源码不复制入仓库。
- 每个发布目标的机器可读 SBOM（SPDX 或 CycloneDX 待选）及依赖锁、构建材料、哈希、漏洞扫描证据；验证确实覆盖实际发布产物，不能只检查直接 crates。
- `docs/en/architecture/` 与 `docs/zh-cn/architecture/`：更新 Rust+CEL 未来路线为最终批准架构并保留迁移说明，双语互链；共享 engine、ABI、脚本端点、数据转换、版本、信任与安全模型、兼容性及设计取舍。
- `docs/en/guides/` 与 `docs/zh-cn/guides/`：双语 runtime 选择、安装、首次运行、共享 Lua Build/Edit/Verify、C# 迁移、CLI 示例、故障诊断与已知差异；示例需针对实际对应版本 apphost 验证。
- 发布/维护落地文档：构建和 CI/CD、包与 RID 命名规则、校验和及验证方式、发布/升级/回滚流程、依赖升级/SBOM/notice 刷新、feature 同步和贡献者复现步骤。最终归档在仓库，英文与中文公开文档互链。

最终验收：引用候选与实际集成差异明确；每个实际发布 artifact 的依赖台账、锁文件、SBOM、声明和证据相符；实际平台安装、脚本及恢复示例通过；文档列出未实现能力及风险，不把计划中的可用性写成现实。所有阻断结论和例外必须明确，R08 未通过不得宣称正式发布就绪。

## 10. 发布、命名及包契约

| 层级 | 候选名称 / 规则 |
|---|---|
| GitHub 仓库与产品 | `waynebaby/Techne-Loom`；Techne Loom，保留原项目与社区 |
| 实现名 | Loom Runtime (.NET) / Loom Runtime (Rust)，不拆出新产品 |
| 公共 CLI | `loom`；同时安装时可显式使用分离路径或经批准的 shim/alias，禁止静默覆盖 |
| Rust 安装项目 | `techne-loom` crate（源码内部名，公开注册待核实），产出 `loom` executable；internal library crates 使用 `techne-loom-*` 前缀；不要求公开 crates.io SDK |
| 共享脚本组件 | `techne-loom-script-engine` crate / `Techne.Loom.ScriptEngine` .NET wrapper；内部组件默认随 runtime 打包，不要求用户安装独立 script-engine 包 |
| 现有 .NET NuGet | 原 `Techne.Loom.Runtime.<rid>` 及 `Techne.Loom.Abstractions` 不破坏；先不变更现有九包 release set |
| Rust NuGet | `Techne.Loom.Runtime.Rust.<rid>`，每个 RID 自包含、无额外 NuGet package dependency 目标；正式阶段八 RID，共同发布集合过渡期可为 8+8+1=17 包 |
| Rust GitHub 资产 | 精确同版本 `.nupkg` 与 `.nupkg.sha512`，同现有 fallback 规则；独立 archive 若确需发布则 `techne-loom-rust-<version>-<rid>.<archive>`，归档内 `loom` / `loom.exe` |
| 渠道 | NuGet.org 为主，GitHub Releases 为条件 fallback；crates.io/Homebrew/WinGet/Scoop 等不作为初版交付依赖。Preview 独立识别，稳定交付共享产品版本、channel 和发布基线 |

公开名字未注册、可用性未完整验证。R01 评估时核对 NuGet 名称所有权及冲突；仅在另行批准公开 Rust crate 时检查 crates.io；已有 `loom` crate 名被其他项目使用，因此不用其作为注册名。R06 实测安装共存、升级/回滚、产物识别与发布矩阵；R08 将批准的名字、渠道和版本策略写入可操作交付文档。既有 development/main 发布规则继续生效。

### 10.1 NuGet 兼容打包

现有 `src/dotnet/Techne.Loom.Runtime/Techne.Loom.Runtime.csproj` 已设置 `IncludeBuildOutput=false`、`SuppressDependenciesWhenPacking=true`，由 `Techne.Loom.RuntimePackage.targets` 将 self-contained apphost、`runtime.json`、direct docs 和 contract docs 放入 `tools/<rid>/`；使 NuGet 成为原生二进制分发载体，而不要求消费者安装 .NET SDK。Rust 采用同一包布局，Cargo 先生成对应 target 的 apphost，再由公共 staging/packing 逻辑构造 `.nupkg`，不通过 `dotnet publish` 编译 Rust 源码；pack 可以在 CI 使用适配的 NuGet/MSBuild 工具链。最终包须包含 LICENSE/NOTICE/SBOM 相关必要材料；NuGet 零依赖不等于无第三方或系统依赖。

- `runtime.json` 兼容现有 product/entrypoint/runtime package identity/guide/doc roots，并版本化扩展 implementation（dotnet/rust）、workflow/CLI contract version、Lua engine version/ABI、builder source language 与可信 provenance；旧包不得臆造新字段。C# 与 Lua 的 builder template 必须有正确语言、版本绑定，不得让 Rust 的 fresh guide 暗示会执行 C#。
- Rust apphost 独立运行，初版不要求额外安装共享 engine；Rust 静态链接的可行性与所有平台系统依赖须测试，不能无依据标注 `single_file=true` 或声称完全静态。若必须携带 native sidecar，先版本化包合同并适配现有验证器。
- 检查 `release-set.json`、ReleaseSetValidator、MSBuild targets、release workflows、索引双语镜像、两技能 package locks、document-copy manifests、acquisition/cache selectors 和 fresh-guide handoff。先参数化 implementation 再增加包；保留 product `loom`，package ID/RID/version/hash 区分 runtime generation。
- NuGet 下载使用确切版本 registration/catalog 的 `packageHash`（SHA-512）；GitHub fallback 仅在明确人工批准后使用精确 `.nupkg` 及对应 `.nupkg.sha512`，不可混用来源的 hash authority 或按 latest 猜测版本。保持现有缓存不可变 generation 与恢复安全要求。
- 现有 beta/stable 单调版本线、development 发布 beta、main 发布 stable 规则继续有效；Rust prototype/preview 可单独构建或采用清晰独立 preview 标识，但未经批准不 push package。发布集合切换时，先证明完整 17 包闭环及选定 channel/version 的锁、索引、guide 和 provenance，后据实际支持期限决定是否减少 .NET CLI 包。
- 用户获得任一 RID 的自包含包即可运行 `loom`；通过显式选择/安装位置区分两个实现，`loom --version`/guide/manifest 暴露 runtime 和 contract/engine identity。不得让一套安装静默覆盖另一套。默认切换和旧 workflow migration 需批准，未知 binding fail closed。

## 11. GitHub Copilot 开发与八目标 CI 矩阵

GitHub Copilot Cloud Agent（GHCP）主要负责在支持的开发 runner 编码、单元测试、维护 CI；ARM/macOS 正式构建和运行验证交给普通 GitHub Actions 矩阵。可配置 `copilot-setup-steps.yml` 固定 Rust toolchain 和构建依赖；不能假设 Agent 本身能跑 macOS/ARM 原生测试。交叉编译即使成功也不能代替实际目标平台运行验证。

| RID / NuGet package suffix | Rust target triple | 建议 GitHub Actions runner | 构建方式 / 注意 |
|---|---|---|---|
| win-x64 | `x86_64-pc-windows-msvc` | `windows-2025` | Windows/MSVC native |
| win-arm64 | `aarch64-pc-windows-msvc` | `windows-11-arm` | ARM64 native；核对 C toolchain |
| linux-x64 | `x86_64-unknown-linux-gnu` | `ubuntu-24.04` | GNU libc；确定最老支持 glibc 版本，不仅测试 runner |
| linux-arm64 | `aarch64-unknown-linux-gnu` | `ubuntu-24.04-arm` | ARM64 native；GNU libc 兼容基线 |
| linux-musl-x64 | `x86_64-unknown-linux-musl` | `ubuntu-24.04` | musl linker/C compiler，目标 libc 环境运行 smoke |
| linux-musl-arm64 | `aarch64-unknown-linux-musl` | `ubuntu-24.04-arm` | ARM64 musl toolchain，目标 libc 环境运行 smoke |
| osx-x64 | `x86_64-apple-darwin` | `macos-15-intel` | Intel native；最低支持 macOS SDK/版本验证 |
| osx-arm64 | `aarch64-apple-darwin` | `macos-15` | Apple Silicon native；最低系统版本验证 |

官方文档参考（2026-12-26 查阅，仅证明目标及 runner 能力，尚未运行 Loom 构建）：[GitHub-hosted runners](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)、[Copilot agent environment](https://docs.github.com/en/copilot/how-tos/copilot-on-github/customize-copilot/customize-cloud-agent/customize-the-agent-environment)、[Rust platform support](https://doc.rust-lang.org/rustc/platform-support.html)、[Windows MSVC targets](https://doc.rust-lang.org/rustc/platform-support/windows-msvc.html)、[Lua 5.4 manual](https://www.lua.org/manual/5.4/)、[mlua](https://github.com/mlua-rs/mlua)；R01 评估时核实版本、维护状态、许可证和当前 runner 供应。

每个 matrix job 记录 toolchain/target、Lua 源码与链接配置、lock hash、CI run/commit、架构与 ABI 检查、unit/conformance/smoke、实际 apphost guide 与 workflow compile/run/resume、package manifest/hash/SBOM/NOTICE 和产物。GNU libc 的最低系统版本、musl 运行环境和 macOS deployment target 单独验证；不支持的平台保留明确 blocked 记录。正式发布 gate 要求 8/8 RID 证据通过、开源引用验收、compatibility baseline 与既有 .NET 发布门全部满足；不得用 agent 本地 x64 成功替代 ARM 或 macOS 结果。

下一步仅在用户审阅规划后开始 R01，不提前执行代码修改、依赖安装、package 发布或合并。
