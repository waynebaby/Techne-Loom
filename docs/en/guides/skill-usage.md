# Using Techne Loom Skills

[中文](../../zh-cn/guides/skill-usage.md) | [Root](../README.md)

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

This guide is the operator-facing entry for using Techne Loom skills in practice.

## Start With The Right Skill

Choose the entry by uncertainty and risk. The `/loom-skill-enhancement` **enhancing skill** turns a deterministic request into a skill under Loom Skill Orchestrator governance. `/loom-plan-execution` uses the **Loom Agent Plan-Execution Orchestrator** while the route is still exploratory.

| Need | Start with |
| --- | --- |
| Share concise instructions with an existing host | Agent Skills: `SKILL.md`, `AGENTS.md`, or the host's native plugin surface |
| Create or upgrade a deterministic skill | `/loom-skill-enhancement` (enhancing skill) |
| Use a skill that already has a governed workflow | The skill being enhanced, now under Loom Skill Orchestrator governance |
| Prefer one shared AskUser form by default for agent-facing structured questions and decisions, without a workflow dependency | `/loom-ask-user` |
| Explore an uncertain route before it becomes deterministic | `/loom-plan-execution` and Loom Agent Plan-Execution Orchestrator |

```mermaid
flowchart TD
    A["🧭 Intake request"] --> B{"❓ Is the route already known?"}
    B -- "Yes" --> C["⚙️ Use the skill being enhanced"]
    B -- "No" --> D["📝 Use /loom-skill-enhancement\nEnhancing skill"]
    D --> E["📜 Bind SO version and workflow contract"]
    E --> F["⚙️ Compile, review, run, and resume"]
    F --> G["✅ Skill under Loom Skill Orchestrator governance"]
    B -- "Still exploratory" --> H["🔎 Use /loom-plan-execution\nLoom Agent Plan-Execution Orchestrator"]
    H --> I["🧭 Plan and compare frontiers"]
    I --> J{"❓ Needs outside action?"}
    J -- "Yes" --> K["🚧 Weave out and preserve the saved run"]
    K --> L["🔁 Weave back with structured data"]
    L --> I
    J -- "No" --> M["✅ Verified business result"]

    classDef intake fill:#e0f2fe,stroke:#0284c7,color:#0c4a6e;
    classDef design fill:#dcfce7,stroke:#16a34a,color:#14532d;
    classDef runtime fill:#dbeafe,stroke:#2563eb,color:#1e3a8a;
    classDef decision fill:#fef3c7,stroke:#a16207,color:#713f12;
    classDef blocked fill:#fee2e2,stroke:#dc2626,color:#7f1d1d;
    classDef contract fill:#f8fafc,stroke:#94a3b8,color:#334155;
    classDef done fill:#ede9fe,stroke:#7c3aed,color:#4c1d95;
    class A intake;
    class D,I design;
    class C,F,H,L runtime;
    class B,J decision;
    class K blocked;
    class E contract;
    class G,M done;
    subgraph legend["Legend"]
        LE1["🧭 intake / navigation"]
        LE2["📝 drafting / enhancement"]
        LE3["⚙️ runtime action"]
        LE4["❓ decision"]
        LE5["🚧 blocked / boundary"]
        LE6["✅ completion"]
    end
    class LE1 intake;
    class LE2 design;
    class LE3 runtime;
    class LE4 decision;
    class LE5 blocked;
    class LE6 done;
```

The diagram uses emoji and labels as the meaning channel. Colors reinforce the categories but are never the only signal.

## Choose The Right Entry

| Situation | Use this | Read first | Official run surface |
| --- | --- | --- | --- |
| The route is still unclear | `/loom-plan-execution` | `packages.released.md` or `packages.beta.md`, then the guide from the exact unified Loom runtime package | `loom.exe agent run` / `loom.exe agent resume` on Windows; `loom agent run` / `loom agent resume` on Unix |
| You want to create or upgrade a deterministic skill | `/loom-skill-enhancement` | the unified Loom runtime package index, then the guide from the exact unified Loom runtime package | after enhancement, `loom.exe skill run` / `loom.exe skill resume` on Windows; `loom skill run` / `loom skill resume` on Unix; `compile` is validation only |
| Collect agent questions across agents in one form (the default route) | `/loom-ask-user` | [XO Ask guide](ask-user-guide.md) | One ordered submission through the single top-level `loom ask` entry; no workflow required. |
| The skill already has a governed workflow | the skill being enhanced | its `SKILL.md` and `assets/so-workflow/so-package-lock.json` | `loom.exe skill run` / `loom.exe skill resume` on Windows or `loom skill run` / `loom skill resume` on Unix, against an external workflow copy |

## Reading Large JSON

For JSON larger than 16 KiB (16,384 UTF-8 bytes), inspect only what the task needs by default:

- Use search or regex to locate the target key or path, then read a bounded line window and expand only as needed.
- For minified JSON or unsafe line slices, use JSON Pointer or a structured parser to extract the needed subtree.
- Read the full document only when the user asks for it or whole-document validation requires it.
- This policy applies to JSON data; `.agent.md` role contracts still require a full read.

## XO Ask Consumer Boundaries

`XO Ask` is the shared ask capability in either AO or SO runtime binary. It is not a third product. `/loom-ask-user` and the `AskUser` workflow node are independent peer consumers:

| Consumer | Role | Workflow required? |
| --- | --- | --- |
| `/loom-ask-user` | Returns session answers plus receipt, or warned unattended answers without a receipt | No |
| `AskUser` node | Maps its result to workflow context and delegates resume to its owning runtime | Yes, for the node adapter only |

The skill and node do not call or depend on each other. Use `/loom-ask-user` by default for agent-facing structured questions. Reserve an `AskUser` node for a workflow-owned user value that must be projected into that same `WorkflowInstance`; runtime-owned facts and artifact paths stay on runtime-owned boundaries.

Skills created or updated by `/loom-skill-enhancement` also carry an unattended AskUser preference in their own `SKILL.md`, local ask-calling agents, and workflow caller hints. When the host explicitly reports autopilot, use the same active runtime-returned HTTP session if available and genuine human approval is not required; otherwise return the best-supported agent-generated answers with an unconfirmed warning instead of blocking. Preserve an absence explanation in writable caller-provided additional context, or in question `context` before session start; do not mutate an active contract. Never submit an agent-generated approval or consume an active session when genuine human approval is required. Never invent a workflow receipt or human approval: if a validated receipt or real approval remains required, the workflow stays waiting. Normal interactive behavior is unchanged.

## Dependency Acquisition Policy

Every skill uses the shared acquisition order: L0 existing local artifacts/cache; L1 Agent/Host-controlled fetch; L2 already-installed `nuget.exe` for an exact NuGet package; L3 an existing runtime's in-process HTTP API; L4 a known, approved GitHub Release MCP asset; L5 another approved Host/MCP source; and L6 a generic network CLI only after L0-L5 are unavailable and the user explicitly approves that exact operation.

PowerShell `Invoke-WebRequest`/`Invoke-RestMethod`, `curl`, `gh`, `wget`, BITS tools/cmdlets, and equivalent first- or third-party download CLIs are all L6. Do not install a runtime or downloader solely to acquire a dependency. After a failed request, do not automatically switch transports to repeat the same artifact/source; if a source is blocked or denied, stop all access to it through every transport and continue only with an independently configured and approved source. User approval does not override host security policy or guarantee that an alert will not fire.

Downloading a missing exact-version NuGet package is allowed and required for `/loom-ask-user`, `/loom-plan-execution`, `/loom-skill-enhancement`, and every skill created or updated by `/loom-skill-enhancement`; a local miss never ends the run or permits a substitute version. At L3 the agent uses an already-installed runtime's in-process HTTP API (.NET `HttpClient` hosted by PowerShell or `dotnet`, or Node `fetch`) instead of calling `curl` or a PowerShell web cmdlet directly, and retries through that same API; an approved L6 CLI is used only when no installed runtime offers an in-process HTTP API. The run never completes, skips, or terminates without the verified exact package: a policy block or denial, a denied L6 approval, an exact version not yet published, or repeated integrity mismatch is never bypassed and only places the run in a resumable pause that asks the user for an approved way forward, never reported as complete.

For development-support references, hashes may be generated as optional metadata, but consumers must not calculate, compare, re-attest, freshness-check, or gate on them. Exact package SHA-512 verification and every artifact hash required by the target business contract remain mandatory. See the [XO Ask guide](ask-user-guide.md) for the detailed ladder and flow.

## Workflow Runtime Setup Rules

The following setup steps apply to AO/SO workflow-running skills and the optional `AskUser` node adapter. They are not prerequisites for standalone XO Ask.

1. Run [Platform Detection Steps](../reference/runtime/platform-detection.md) before runtime acquisition.
2. Bind one exact product/RID package from the lock. Verify its package hash and use that same apphost for `--guide`, `compile`, `run`, and `resume`.
3. Use a fresh `--guide` result before planning or editing skill deliverables.
4. Keep runtime copies, audit output, event sidecars, and compile artifacts outside skill directories.
5. For a fresh beta Lua template, `loom skill start --skill-root <owning-skill-directory> --workflow-file <fresh-external-owner--run.json> [--context-file <path>]` selects the locked template and starts an external copy. To run explicit steps, copy the template once outside the skill directory, then use `loom skill compile --workflow-file <path>` and `loom skill run --workflow-file <path>`. Treat `compile` as validation; only `run` and `resume` execute a workflow. For cross-skill enhancement, `--skill-root` is the installed `loom-skill-enhancement` directory. Set `target_skill_path` in the context file to the absolute directory of the other skill containing `SKILL.md`. Omit the field only for self-enhancement. Use an external workflow path outside both directories.

Cross-skill runs use `target_skill_enhancement`. The enhancer owns the reviewer instructions and the active session. Designer reads the target’s template and catalog, then returns a separate target-owned candidate for compilation. Keep `workflow_file`, `workflow_runtime_copy_json` and the event log tied to the original enhancement run. Completing this run does not authorize execution of the target’s business workflow.

## Version-Matched Workflow Builder And Contract References

New Rust workflows use Lua 5.4 `Build(input)` with the exact apphost; accepted Rust drafts may use `Edit(workflow, input)`. For an unstarted older Rust draft rejected before Edit runs, use the [legacy Rust upgrade route](so-cli-usage.md) first. The following C# builder instructions apply to .NET sessions only. Workflow JSON remains the canonical persisted `WorkflowInstance`. New workflows use `Build(WorkflowScriptInput input)`; compatible revisions use `Edit(WorkflowInstance workflow, WorkflowScriptInput input)`. Designers author C# source, not workflow JSON. The selected apphost reads external JSON when needed, supplies typed objects to the script, and writes the candidate JSON. Never ask a model to emit the full workflow JSON directly, embed a complete JSON document in C#, or put file reads, writes, or JSON deserialization in the script.

The exporter and restricted Roslyn host are compiled into the runtime. Each published runtime package carries its version-matched `docs/contracts/index.md`, fenced Abstractions references (`.cs.md`), and fenced builder template (`workflow-instance-builder.csx.md`). The package must not contain standalone `.cs` or `.csx` sample files.

Use one exact unified Loom apphost for the whole operation; AO and SO remain independent implementation modules. Read its fresh `--guide` JSON and use the returned `contract_docs_root`, `contract_index_path`, and `builder_template_path`. Verify the paths are readable, contained by the returned package docs layout, and match the apphost version. Read the index first and follow its links only within `contract_docs_root`. Treat `.cs.md` pages and the fenced `.csx.md` template as reference text; do not execute Markdown fences.

For a new workflow, author a `Build` script. To revise an existing draft, either author an `Edit` script directly or export an `Edit` starter from that draft. Keep every file in an external run directory:

```text
<selected-ao-or-so-apphost> --workflow-script --mode build --script-file <external-build.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
<selected-ao-or-so-apphost> --workflow-script --mode export --input-file <draft-workflow.json> --output-file <external-edit.csx>
<selected-ao-or-so-apphost> --workflow-script --mode edit --base-workflow-file <draft-workflow.json> --script-file <external-edit.csx> --input-file <workflow-script-input.json> --output-file <external-workflow.json>
<selected-ao-or-so-apphost> compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
```

`--mode export` reads an eligible draft or unstarted workflow JSON and writes C# source for an `Edit` entry point; it does not read or embed JSON in the script. `--mode edit` reads and deserializes the external `--base-workflow-file` before invoking the script. Use the same apphost and exact version for authoring and compile. Accept the apphost-generated JSON only after same-apphost compile succeeds; keep the existing AO/SO lifecycle and workflow governance unchanged.

> Explanatory authoring route only; this diagram is not runtime compile evidence.

```mermaid
flowchart LR
    A["👤 Workflow design request"] --> B["⚙️ Bind one exact unified Loom apphost"]
    B --> C["📖 Read fresh --guide and package paths"]
    C --> D["📚 Read contract index, linked .cs.md, and fenced workflow-instance-builder.csx.md template"]
    D --> E{"🧭 New workflow or revision?"}
    E -->|"New"| F["✍️ Author Build(WorkflowScriptInput)"]
    E -->|"Revise"| G["✍️ Author Edit(WorkflowInstance, WorkflowScriptInput)"]
    D -->|"Optional revision starter"| H["🔄 Export external draft to Edit script"]
    H --> G
    F --> I["🏗️ Run --mode build"]
    G --> J["🛠️ Run --mode edit with external base JSON"]
    I --> K["📦 Apphost writes candidate JSON"]
    J --> K
    K --> L["✅ Compile with the same apphost"]
    L -->|"Pass"| M["📦 Keep canonical workflow JSON"]
    L -->|"Repair"| E
    C -->|"Missing or mismatched docs"| X(["🛑 Stop and report version blocker"])
    classDef request fill:#172554,stroke:#60a5fa,color:#eff6ff
    classDef authority fill:#312e81,stroke:#a78bfa,color:#f5f3ff
    classDef edit fill:#78350f,stroke:#fbbf24,color:#fffbeb
    classDef validated fill:#14532d,stroke:#4ade80,color:#f0fdf4
    classDef blocked fill:#7f1d1d,stroke:#f87171,color:#fef2f2
    class A,B request
    class C,D authority
    class F,G,H,E edit
    class I,J,K,L,M validated
    class X blocked
```

Color legend: 🟦 request/runtime selection; 🟪 versioned package authority; 🟨 C# authoring source; 🟩 generated and validated JSON; 🟥 blocked version or reference state.
## `/loom-plan-execution`

Use this entry when the route needs exploration, clarification, frontier comparison, or a structured handoff before deterministic work begins.

### Inputs

- a rich plan with at least 10 non-empty lines, or a detailed plan file path
- the requested language
- an optional audit output root

### Official Run

```powershell
.\loom.exe --guide
.\loom.exe agent compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>
.\loom.exe agent run --workflow-file <external-workflow.json>
.\loom.exe agent resume --workflow-file <external-workflow.json> --result-file <result.json>
# On Unix, use the `ao` apphost instead.
```

`--guide`, `compile`, `prompt-plan`, and `prompt-replan` support preparation or recovery. Only `run` and `resume` count as official AO runs.

## `/loom-skill-enhancement`

Use this **enhancing skill** to create or upgrade the **skill being enhanced**.

### Inputs

- the skill being enhanced path or repository path
- a deterministic goal or upgrade request
- requested skill changes
- the exact Loom runtime version from its lock and version block
- an optional context file and audit output root

### Governed Route

```mermaid
sequenceDiagram
    participant Caller as "👤 Caller"
    participant Enhance as "📝 Enhancing skill"
    participant SO as "⚙️ SkillOrchestrator"
    participant Review as "💬 Review and repair"
    participant Skill as "✅ Skill being enhanced"

    Caller->>Enhance: Provide goal, inputs, and requested changes
    Enhance->>SO: Bind exact version and capture guide
    SO->>SO: Compile workflow template
    SO->>Review: Expose Mermaid, HTML, and contract evidence
    Review-->>SO: Structured findings and repair decision
    SO->>SO: Run the same external workflow copy
    SO-->>Caller: Blocked seam when outside information is needed
    Caller->>SO: Resume with structured payload
    SO->>Skill: Publish governed skill deliverables
```

The official success path must continue through direct `loom.exe skill run` and `loom.exe skill resume` on Windows, or `loom skill run` and `loom skill resume` on Unix, until final completion evidence exists.

### If a Named Agent Is Unavailable

Follow the [Named Agent Resolution rule](../../../.agents/skills/loom-skill-enhancement/SKILL.md#named-agent-resolution) and [Subagent Authority Rules](../../../.github/instructions/loom-skill-governance.instructions.md#subagent-authority-rules); `/loom-plan-execution` uses the same [Named Agent Resolution rule](../../../.agents/skills/loom-plan-execution/SKILL.md#named-agent-resolution). Host registration only decides how a role is dispatched; it never replaces or invalidates the named `.agent.md` contract. Before dispatch, compare the exact frontmatter `name` with the host's registered agent list. Skill-local `assets/agents/` files are usually not registered, so treat a missing name, `agent not found`, an unknown agent, a subagent tool with no `agentName` parameter, or a silent default-agent response as not registered and switch to the driver route in the same step. The driver is an available general-purpose agent that can edit and validate, never a read-only agent or a similar role. Give it the exact name, a link to the file, and either the full file contents (inline) or a path-only reference without a hash that it must read in full and confirm by echoing the frontmatter name; pass the reference manifest, runtime inputs, and expected output contract, large ones by path. A 408, request-size error, or timeout is a transport failure, not a missing agent; retry once path-only. Driver fallback does not require user approval. Stop only if the file is missing or ambiguous, or no driver can do the required design, review, repair, or validation work; then report the blocker and do not claim the handoff succeeded or advance dependent work. Doing the role's work directly without any subagent driver requires explicit user approval.

### Enhancing Skill Agent Contracts

Each link opens the full checked-in `.agent.md` contract. Use the listed `assets/agents/` path relative to the active `/loom-skill-enhancement` skill root when dispatching; pass the complete file contents and required inputs to the agent or generic driver.

| Agent contract | Skill-relative call path | Responsibility |
| --- | --- | --- |
| [loom-skill-enhancement-workflow-designer.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-workflow-designer.agent.md) | `assets/agents/loom-skill-enhancement-workflow-designer.agent.md` | Design or revise the governed workflow graph. |
| [loom-skill-enhancement-mcp-startup.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-mcp-startup.agent.md) | `assets/agents/loom-skill-enhancement-mcp-startup.agent.md` | Configure optional MCP only after guide capture. |
| [loom-skill-enhancement-scope-input-output-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md) | `assets/agents/loom-skill-enhancement-scope-input-output-analysis.agent.md` | Analyze scope, inputs, outputs, and business deliverables. |
| [loom-skill-enhancement-route-gate-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md) | `assets/agents/loom-skill-enhancement-route-gate-analysis.agent.md` | Analyze branches, loops, ownership joins, and required checks. |
| [loom-skill-enhancement-evidence-node-map-analysis.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md) | `assets/agents/loom-skill-enhancement-evidence-node-map-analysis.agent.md` | Map workflow nodes to deliverables and evidence. |
| [loom-skill-enhancement-reenhancement-conflict-judgment.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md) | `assets/agents/loom-skill-enhancement-reenhancement-conflict-judgment.agent.md` | Choose patch, refactor, or template regeneration for re-enhancement. |
| [loom-skill-enhancement-skill-markdown-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-skill-markdown-gap-review.agent.md` | Review SKILL.md governance wording against the current guide. |
| [loom-skill-enhancement-package-lock-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-package-lock-gap-review.agent.md` | Review the exact unified Loom runtime lock against the guide and bound version. |
| [loom-skill-enhancement-workflow-governance-gap-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md) | `assets/agents/loom-skill-enhancement-workflow-governance-gap-review.agent.md` | Review workflow governance assets against the current guide. |
| [loom-skill-enhancement-weave-out-subagent-fit-review.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md) | `assets/agents/loom-skill-enhancement-weave-out-subagent-fit-review.agent.md` | Decide whether a handoff needs its own local agent contract. |
| [loom-skill-enhancement-review-findings-aggregator.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-review-findings-aggregator.agent.md) | `assets/agents/loom-skill-enhancement-review-findings-aggregator.agent.md` | Aggregate parallel findings without performing repairs. |
| [loom-skill-enhancement-review-fix-loop.agent.md](../../../.agents/skills/loom-skill-enhancement/assets/agents/loom-skill-enhancement-review-fix-loop.agent.md) | `assets/agents/loom-skill-enhancement-review-fix-loop.agent.md` | Coordinate accepted repairs and post-fix readiness evidence. |

### Example

```text
/loom-skill-enhancement
Language: en
Skill being enhanced: {agentskillfolder}/my-skill
Goal: upgrade this deterministic skill under Loom Skill Orchestrator governance
Requested skill changes:
- refresh SKILL.md governance wording
- create the runtime-owned plan under <execution-output-root>/plan/skill-plan.md
- create or refresh assets/so-workflow/my-skill--so-template.json
- align assets/so-workflow/so-package-lock.json
```

## Continue Reading

- [Loom Agent Plan-Execution Orchestrator Guide](ao-guide.md)
- [SkillOrchestrator Guide](so-guide.md)
- [Loom Skill Enhancement Call Examples](../examples/skill-enhancement-calls.md)
- [Structured AskUser Guide](ask-user-guide.md)
- [Workflow Terminology](../architecture/workflow-terminology.md)
- [Skill Under Loom Skill Orchestrator Governance Run Example](../examples/so-enhanced-skill-run.md)
