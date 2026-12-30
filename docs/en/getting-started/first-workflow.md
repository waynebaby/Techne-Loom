# First Workflow

[中文](../../zh-cn/getting-started/first-workflow.md) | [Root](../README.md)

> Ordinary CLI output starts with a Skills + Designer version hint. For raw output use `loom --no-compat-hint <command>` or set `LOOM_NO_COMPAT_HINT=1` on the child process. MCP stdio stays protocol-only.

The shortest useful first workflow is an SO-owned deterministic flow.

## Path 1: Fastest Runnable Path

Use the built-in shorthand first:

```powershell
.\loom.exe skill ls .
```

What it does:

1. Compiles the shorthand into a workflow.
2. Runs a wrapped command-line directory listing.
3. Writes the completed workflow state to a temp workflow file.
4. Emits a final `<so_property>` result block.

## Path 2: Authored Workflow File

Use this when you want to see the current public workflow contract directly.

Minimal workflow file:

This historical example uses `dotnet-so` and C# and preserves its original compile evidence below. For the current Rust shape, follow the [schema and demo export](../reference/workflow-schema.md).

```json
{
  "instanceId": "sample1",
  "nodes": {
    "state.start": {
      "$kind": "state",
      "id": "state.start",
      "name": "Start",
      "workflowPhase": "01 Intake",
      "groups": [
        {
          "id": "group.main",
          "strategy": "firstPass",
          "transitionIds": [
            "transition.run"
          ]
        }
      ],
      "waitBehavior": "blockUntilComplete"
    },
    "state.done": {
      "$kind": "state",
      "id": "state.done",
      "name": "Done",
      "workflowPhase": "03 Complete",
      "groups": [],
      "waitBehavior": "blockUntilComplete"
    },
    "transition.run": {
      "$kind": "command",
      "id": "transition.run",
      "name": "Run tool",
      "targetNodeId": "state.done",
      "outputPath": "toolResult",
      "stepKind": "toolCall",
      "guardExpression": {
        "kind": "predicate",
        "source": "true",
        "resultType": "bool"
      },
      "command": {
        "kind": "tool",
        "name": "echo",
        "parameters": {
          "message": "hello"
        },
        "currentRetryCount": 0
      },
      "currentRetryCount": 0,
      "passExpression": {
        "kind": "predicate",
        "source": "true",
        "resultType": "bool"
      },
      "maxRetries": 10
    }
  },
  "startNodeId": "state.start",
  "currentNodeId": "state.start",
  "endNodeId": "state.done",
  "status": "readyToStart",
  "context": {},
  "history": [],
  "version": 0,
  "activeWaitGroups": [],
  "templateKind": "explicit-workflow-graph",
  "runtimeBinding": "dotnet-so",
  "expressionBinding": {
    "language": "csharp",
    "languageVersion": "12",
    "contractId": "loom.expression.csharp",
    "contractVersion": "1",
    "requiredExpressionCapabilities": [
      "loom.expression.context.get",
      "loom.expression.context.has",
      "loom.expression.context.indexer"
    ],
    "compileFeedbackContract": "detailedCompileFeedbackV1"
  }
}
```

Run it with:

```powershell
.\loom.exe skill run --workflow-file .\workflow.json
```

## Runtime-Generated Mermaid (SO 0.3.316-beta)

Source: Path 2 first JSON workflow block. Command: `loom.exe skill compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>`.

Mermaid artifact: `<external-audit-root>/first-audit-en-1-v1/wf-sample1/step-0001-compiled/workflow.mermaid.md`; HTML: `<external-audit-root>/first-audit-en-1-v1/wf-sample1/step-0001-compiled/workflow.html`; compile feedback: `<external-audit-root>/first-audit-en-1-v1/wf-sample1/step-0001-compiled/workflow.compile-feedback.json`.

```mermaid

flowchart TD
    subgraph phase_01_intake["01 Intake"]
    state.start["⚙️ Start"]
    end
    subgraph phase_03_complete["03 Complete"]
    state.done["📜 Done"]
    end
    state.start -->|Run tool| state.done
    style state.done fill:#f8fafc,stroke:#94a3b8,stroke-width:1px
    style state.start fill:#dbeafe,stroke:#2563eb,stroke-width:1px
    style state.start stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round
    subgraph legend[Legend]
        legend_ai["🔎 AI"]
    style legend_ai fill:#dcfce7,stroke:#16a34a,stroke-width:1px
        legend_tool["⚙️ Code/Tool"]
    style legend_tool fill:#dbeafe,stroke:#2563eb,stroke-width:1px
        legend_branch["❓ Conditional branch"]
    style legend_branch fill:#fef3c7,stroke:#a16207,stroke-width:1px
        legend_optional["💬 Optional user choice"]
    style legend_optional fill:#fef3c7,stroke:#d97706,stroke-width:1px
        legend_required["🚧 Required user input"]
    style legend_required fill:#fee2e2,stroke:#dc2626,stroke-width:1px
        legend_gate["📜 Gate"]
    style legend_gate fill:#f8fafc,stroke:#94a3b8,stroke-width:1px
    end

```



## Path 3: Weave Out Then Resume

A resumable workflow example that weaves out at an explicit seam and surfaces it through a blocked payload:

```json
{
  "instanceId": "ask1",
  "nodes": {
    "state.start": {
      "$kind": "state",
      "id": "state.start",
      "name": "Start",
      "workflowPhase": "01 Intake",
      "groups": [
        {
          "id": "group.ask",
          "strategy": "firstPass",
          "transitionIds": [
            "transition.ask"
          ]
        }
      ],
      "waitBehavior": "blockUntilComplete"
    },
    "state.review": {
      "$kind": "state",
      "id": "state.review",
      "name": "Review",
      "workflowPhase": "02 Review",
      "groups": [
        {
          "id": "group.review",
          "strategy": "firstPass",
          "transitionIds": [
            "transition.check"
          ]
        }
      ],
      "waitBehavior": "blockUntilComplete"
    },
    "state.done": {
      "$kind": "state",
      "id": "state.done",
      "name": "Done",
      "workflowPhase": "03 Complete",
      "groups": [],
      "waitBehavior": "blockUntilComplete"
    },
    "transition.ask": {
      "$kind": "command",
      "id": "transition.ask",
      "name": "Ask user",
      "description": "Need structured result",
      "targetNodeId": "state.review",
      "stepKind": "askUser",
      "command": {
        "kind": "tool",
        "name": "noop",
        "environmentKey": "",
        "parameters": {
          "requiredInputs": [
            "filePath",
            "content"
          ]
        },
        "currentRetryCount": 0
      },
      "currentRetryCount": 0,
      "passExpression": {
        "kind": "predicate",
        "source": "true",
        "resultType": "bool"
      },
      "guardExpression": {
        "kind": "predicate",
        "source": "true",
        "resultType": "bool"
      },
      "maxRetries": 10
    },
    "transition.check": {
      "$kind": "expr",
      "id": "transition.check",
      "name": "Check review",
      "targetNodeId": "state.done",
      "stepKind": "conditionBranch",
      "guardExpression": {
        "kind": "predicate",
        "source": "true",
        "resultType": "bool"
      },
      "passExpression": {
        "kind": "predicate",
        "source": "context.Get\u003Cbool\u003E(\u0022review.approved\u0022)",
        "resultType": "bool"
      }
    }
  },
  "startNodeId": "state.start",
  "currentNodeId": "state.start",
  "endNodeId": "state.done",
  "status": "readyToStart",
  "context": {},
  "history": [],
  "version": 0,
  "activeWaitGroups": [],
  "templateKind": "explicit-workflow-graph",
  "runtimeBinding": "dotnet-so",
  "expressionBinding": {
    "language": "csharp",
    "languageVersion": "12",
    "contractId": "loom.expression.csharp",
    "contractVersion": "1",
    "requiredExpressionCapabilities": [
      "loom.expression.context.get",
      "loom.expression.context.has",
      "loom.expression.context.indexer"
    ],
    "compileFeedbackContract": "detailedCompileFeedbackV1"
  }
}
```

## Runtime-Generated Mermaid (SO 0.3.316-beta)

Source: Path 3 workflow JSON block. Command: `loom.exe skill compile --workflow-file <external-workflow.json> --audit-output <external-audit-root>`.

Mermaid artifact: `<external-audit-root>/first-audit-en-2-v1/wf-ask1/step-0001-compiled/workflow.mermaid.md`; HTML: `<external-audit-root>/first-audit-en-2-v1/wf-ask1/step-0001-compiled/workflow.html`; compile feedback: `<external-audit-root>/first-audit-en-2-v1/wf-ask1/step-0001-compiled/workflow.compile-feedback.json`.

```mermaid

flowchart TD
    subgraph phase_01_intake["01 Intake"]
    state.start["🚧 Start"]
    end
    subgraph phase_02_review["02 Review"]
    state.review["❓ Review"]
    end
    subgraph phase_03_complete["03 Complete"]
    state.done["📜 Done"]
    end
    state.review -->|Check review| state.done
    state.start -->|Ask user| state.review
    style state.done fill:#f8fafc,stroke:#94a3b8,stroke-width:1px
    style state.review fill:#fef3c7,stroke:#a16207,stroke-width:1px
    style state.start fill:#fee2e2,stroke:#dc2626,stroke-width:1px
    style state.start stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round
    subgraph legend[Legend]
        legend_ai["🔎 AI"]
    style legend_ai fill:#dcfce7,stroke:#16a34a,stroke-width:1px
        legend_tool["⚙️ Code/Tool"]
    style legend_tool fill:#dbeafe,stroke:#2563eb,stroke-width:1px
        legend_branch["❓ Conditional branch"]
    style legend_branch fill:#fef3c7,stroke:#a16207,stroke-width:1px
        legend_optional["💬 Optional user choice"]
    style legend_optional fill:#fef3c7,stroke:#d97706,stroke-width:1px
        legend_required["🚧 Required user input"]
    style legend_required fill:#fee2e2,stroke:#dc2626,stroke-width:1px
        legend_gate["📜 Gate"]
    style legend_gate fill:#f8fafc,stroke:#94a3b8,stroke-width:1px
    end

```



First run:

```powershell
.\loom.exe skill run --workflow-file .\ask-workflow.json
```

Expected SO property shape on the first run:

```xml
<so_property>
{"type":"boundary","payload":{"status":"blocked","current_step_kind":"AskUser","required_inputs":["filePath","content"]}}
</so_property>
```

Resume sidecar:

```json
{
  "transition_id": "transition.ask",
  "correlation_key": null,
  "payload": {
    "review": {
      "approved": true
    }
  }
}
```

Resume command:

```powershell
.\loom.exe skill resume --workflow-file .\ask-workflow.json --result-file .\resume.json
```

Expected SO property shape after resume:

```xml
<so_property>
{"type":"result","payload":{"status":"completed","current_node_id":"state.done"}}
</so_property>
```

## Why These Three Paths Matter

1. Compile a shorthand request or write a small workflow JSON.
2. Run SO until blocked or finished.
3. If SO blocks, execute the requested external step and resume with a structured result envelope.

## Minimal Direction

- Start with a local deterministic tool step.
- Add one explicit state update.
- End with one captured result payload. Add a separate `ArtifactEmit` step only when your workflow truly needs one.

The examples section shows a narrative version of this same flow.
