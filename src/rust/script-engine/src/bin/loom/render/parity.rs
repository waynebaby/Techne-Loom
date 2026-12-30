use super::*;
use view::Graph;

fn chain() -> Value {
    json!({"instanceId":"chain","currentNodeId":"state.start","startNodeId":"state.start","endNodeId":"state.done",
    "nodes":{
        "state.start":{"$kind":"state","name":"Start","workflowPhase":"Plan A","groups":[{"transitionIds":["transition.tool"]}]},
        "state.mid":{"$kind":"state","name":"Mid","workflowPhase":"Plan-A","groups":[{"transitionIds":["transition.review"]}]},
        "state.done":{"$kind":"state","name":"Done","workflowPhase":"Plan/A","groups":[]},
        "transition.tool":{"$kind":"command","stepKind":"toolCall","name":"First","targetNodeId":"state.mid"},
        "transition.review":{"$kind":"command","stepKind":"modelThink","name":"Second","targetNodeId":"state.done"},
        "unowned":{"$kind":"expr","stepKind":"conditionBranch","name":"Detached","targetNodeId":"state.done"}
    }})
}
#[test]
fn mermaid_and_html_trace_only_owned_edges_and_disambiguate_swimlanes() {
    let mut w = chain();
    let graph = Graph::new(&w, "skill");
    let diagram = graph.mermaid();
    for expected in [
        "state.start -->|First| state.mid",
        "state.mid -->|Second| state.done",
        "subgraph phase_plan_a[\"Plan A\"]",
        "subgraph phase_plan_a_1[\"Plan-A\"]",
        "subgraph phase_plan_a_2[\"Plan/A\"]",
    ] {
        assert!(diagram.contains(expected), "{expected}")
    }
    assert!(!diagram.contains("state.start -->|Second| state.done"));
    assert!(!diagram.contains("-->|Detached|"));
    let html = graph.html();
    assert!(html.contains("<td>Start</td><td>First</td><td>Mid</td>"));
    assert!(html.contains("<td>Mid</td><td>Second</td><td>Done</td>"));
    for (name, phase, label) in [
        ("start", "Intake", "Intake"),
        ("mid", "Planning", "Plan"),
        ("done", "Review", "Review"),
    ] {
        let s = &mut w["nodes"][format!("state.{name}")];
        s["name"] = json!(label);
        s["workflowPhase"] = json!(phase);
    }
    w["nodes"]["transition.tool"]["stepKind"] = json!("stateUpdate");
    let m = Graph::new(&w, "skill").mermaid();
    for expected in [
        "phase_intake[\"Intake\"]",
        "phase_planning[\"Planning\"]",
        "phase_review[\"Review\"]",
        "state.start[\"📜 Intake\"]",
        "state.mid[\"🔎 Plan\"]",
        "state.done[\"✅ Review\"]",
    ] {
        assert!(m.contains(expected), "{expected}")
    }
}
#[test]
fn state_semantics_and_legends_keep_the_single_current_highlight() {
    let mut w = chain();
    for (kind, mode, icon, semantic, key, palette) in [
        (
            "modelThink",
            "",
            "🔎",
            "AI",
            "ai",
            "fill:#dcfce7,stroke:#16a34a,color:#14532d",
        ),
        (
            "toolCall",
            "",
            "⚙️",
            "Code/Tool",
            "tool",
            "fill:#dbeafe,stroke:#2563eb,color:#1e3a8a",
        ),
        (
            "conditionBranch",
            "",
            "❓",
            "Conditional branch",
            "branch",
            "fill:#fef3c7,stroke:#a16207,color:#713f12",
        ),
        (
            "conditionBranch",
            "user",
            "💬",
            "Optional user choice",
            "optional",
            "fill:#fef3c7,stroke:#d97706,color:#78350f",
        ),
        (
            "askUser",
            "",
            "🚧",
            "Required user input",
            "required",
            "fill:#fee2e2,stroke:#dc2626,color:#7f1d1d",
        ),
        (
            "stateUpdate",
            "",
            "📜",
            "Gate",
            "gate",
            "fill:#f8fafc,stroke:#94a3b8,color:#334155",
        ),
        (
            "unknown",
            "",
            "",
            "Other",
            "default",
            "fill:#f9fafb,stroke:#9ca3af,color:#374151",
        ),
    ] {
        w["nodes"]["transition.tool"]["stepKind"] = json!(kind);
        w["nodes"]["transition.tool"]["ownedInputMode"] = json!(mode);
        let graph = Graph::new(&w, "skill");
        let m = graph.mermaid();
        let label = format!("{icon} Start");
        assert!(m.contains(&format!("state.start[\"{}\"]", label.trim())));
        assert!(m.contains("subgraph legend[Legend]"));
        if !icon.is_empty() {
            assert!(m.contains(&format!("legend_{key}[\"{icon} {semantic}\"]")));
        }
        for target in ["state.start".to_owned(), format!("legend_{key}")] {
            assert!(m.contains(&format!("style {target} {palette},stroke-width:1px")));
        }
        assert!(m.contains("style state.start stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round"));
        assert_eq!(m.matches("stroke-dasharray").count(), 1);
        for text in [
            "state.done[\"✅ Done\"]",
            "legend_completion[\"✅ Completion\"]",
            "style state.done fill:#dcfce7,stroke:#15803d,color:#14532d,stroke-width:1px",
            "style legend_completion fill:#dcfce7,stroke:#15803d,color:#14532d,stroke-width:1px",
        ] {
            assert!(m.contains(text));
        }
        let html = graph.html();
        for text in [
            "wf-legend",
            "Runtime / tool",
            "data-semantic=\"Completion\"",
            "<g id=\"legend\">",
            "Legend:",
            "Completion: State Done [Completion]",
        ] {
            assert!(html.contains(text), "{text}")
        }
    }
}
#[test]
fn ao_snapshot_and_instance_styles_distinguish_blocked_from_complete() {
    for (name, id) in [
        ("state.start", "state_start"),
        ("boundary.review", "boundary_review"),
    ] {
        let w =
            json!({"status":"blocked","current_node_id":name,"pending_requirements":["decision"]});
        let graph = Graph::new(&w, "agent");
        let m = graph.mermaid();
        assert!(m.contains(&format!("style {id} fill:#fee2e2,stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round")));
        assert_eq!(m.matches("stroke-dasharray").count(), 1);
        assert!(m.contains("style legend_intake fill:#e0f2fe,stroke:#0284c7,stroke-width:1px"));
        assert!(m.contains("legend_blocked[\"🚧 Blocked / boundary\"]"));
        assert!(m.contains(&format!("🚧 {name}")));
        for text in [
            "ao-legend",
            "🚧",
            "<g id=\"legend\">",
            "Legend:",
            "Blocked / boundary",
        ] {
            assert!(graph.html().contains(text));
        }
    }
    let completed = Graph::new(
        &json!({"status":"completed","current_node_id":"state.done"}),
        "agent",
    )
    .mermaid();
    assert!(completed.contains("✅ state.completed"));
    assert!(completed.contains("legend_completion[\"✅ Completion\"]"));
    assert!(!completed.contains("stroke-dasharray"));
    let instance = Graph::new(&json!({"currentNodeId":"state.review"}), "agent").mermaid();
    assert!(instance.contains("style state.review fill:#fff7ed,stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round"));
}
#[test]
fn analyzer_reports_switch_loop_ownership_and_artifact_seams() {
    let mut w = chain();
    let nodes = &mut w["nodes"];
    nodes.as_object_mut().unwrap().remove("unowned");
    nodes["state.start"]["groups"][0]["transitionIds"] =
        json!(["transition.tool", "transition.review", "loop"]);
    nodes["state.mid"]["groups"] = json!([]);
    nodes["transition.tool"] = json!({"$kind":"command","stepKind":"askUser","ownedInputMode":"user","targetNodeId":"state.done","guardExpression":"requiresUserChoice","satisfiesGateIds":["gate.workflow"],"publishesOutputFamilies":["workflow_json"],"command":{"parameters":{"requiredInputs":["plan_confirmation"]}}});
    nodes["transition.review"]["stepKind"] = json!("waitResume");
    nodes["loop"] =
        json!({"$kind":"expr","stepKind":"conditionBranch","targetNodeId":"state.start"});
    w["validation"] = json!({"declaredUserOwnedFields":["plan_confirmation"],"reservedRuntimeOwnedFields":["workflow_file"],"gates":{"gate.workflow":{"requiredOutputFamilies":["workflow_json"]}}});
    let a = analysis(&w, "analysis");
    assert_eq!(a["stateCount"], 3);
    assert_eq!(a["transitionCount"], 3);
    assert_eq!(a["branches"][0]["stateId"], "state.start");
    assert_eq!(a["branches"][0]["isSwitchLike"], true);
    assert!(
        a["branches"][0]["guardExpressions"]
            .as_array()
            .unwrap()
            .contains(&json!("requiresUserChoice"))
    );
    assert_eq!(a["loops"][0]["transitionId"], "loop");
    assert_eq!(a["loops"][0]["isSelfLoop"], true);
    assert_eq!(a["requestedInputFields"], json!(["plan_confirmation"]));
    assert_eq!(a["publishedOutputFamilies"], json!(["workflow_json"]));
    assert_eq!(a["userSeams"][0]["transitionId"], "transition.tool");
    assert_eq!(a["runtimeSeams"][0]["transitionId"], "transition.review");
    assert_eq!(a["gateIds"], json!(["gate.workflow"]));
    assert_eq!(a["declaredUserOwnedFields"], json!(["plan_confirmation"]));
    assert_eq!(a["reservedRuntimeOwnedFields"], json!(["workflow_file"]));
    assert!(
        a["nodeArtifactMap"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["nodeId"] == "transition.tool"
                && n["outputFamilies"] == json!(["workflow_json"])
                && n["gateIds"] == json!(["gate.workflow"]))
    );
    assert_eq!(a["hasTuringCompleteControlRisk"], true);
}
#[test]
fn business_labels_and_diagnostics_escape_authored_content() {
    let mut w = chain();
    w["caseId"] = json!("case-audit-1");
    w["nodes"]["state.start"]["name"] = json!("CK1 - Concept direction review");
    w["nodes"]["state.start"]["description"] = json!(
        "[review](https://example.invalid) ![diagram](https://example.invalid/x.png) `inline` *bold* _italic_ ~~strike~~ | note\nnext"
    );
    let m = Graph::new(&w, "skill").mermaid();
    for t in [
        "## Workflow Business Summary",
        "Phase",
        "CK1 - Concept direction review",
        "Not provided",
        r"\[review\]\(https://example.invalid\)",
        r"\!\[diagram\]\(https://example.invalid/x.png\)",
        r"\`inline\`",
        r"\*bold\*",
        r"\_italic\_",
        r"\~\~strike\~\~",
        r"\| note next",
    ] {
        assert!(m.contains(t), "{t}")
    }
    w["nodes"]["state.start"]["description"] = json!("<script>alert('x')</script>");
    let t = &mut w["nodes"]["transition.tool"];
    t["satisfiesGateIds"] = json!(["gate.review"]);
    t["terminalRoutes"] = json!(["route.assessment"]);
    t["blockedRoutes"] = json!(["route.blocked"]);
    w["validation"] = json!({"gates":{"gate.review":{"description":"Review package completeness","passExpression":{"source":"context.Has(\"assessment\")","resultType":"bool"},"requiredOutputFamilies":["assessment"],"requiredHumanReviewableOutputFamilies":["assessment.report.md"],"requiredMachineReadableOutputFamilies":["assessment.json"],"instanceBinding":"caseId/runId","valueSemantics":{"assessment":"non-empty JSON"},"failureGuidance":{"nextAction":"Create the assessment artifact","evidenceReferences":[{"path":"docs/review.md","startLine":4,"endLine":5,"quote":"Review required fields."}]}}},"routes":{"route.assessment":{"description":"Assessment completion route","requiredTerminalGateIds":["gate.review"],"requiredBlockedGateIds":["gate.review"]}}});
    let mut a = analysis(&w, "analysis");
    a["branches"] = json!([{"transitionIds":["transition.tool","transition.review"]}]);
    let report = json!({"workflow_hash":"hash","runtime_identity":"Techne.Loom.SkillOrchestrator","truncated":true,"diagnostics":[{"category":"authoring","suggestedFix":"Use a concise business label.","blockedBy":["compile.phase.expressions"],"expressionFeedback":{"gateId":"gate.review","field":"validation.gates.review.passExpression","message":"Root expression feedback message","sourceSpan":{"startLine":2,"startColumn":3,"endLine":2,"endColumn":8},"truncated":true,"diagnostics":[{"message":"Nested expression diagnostic detail","code":"EXPR001","sourceSpan":{"startLine":1,"startColumn":2,"endLine":1,"endColumn":5}}]}}]});
    let rendered = format!(
        "{}{}{}",
        html("id", "skill", "compiled", Path::new("file"), &m),
        Graph::new(&w, "skill").html(),
        report::audit(&w, &report, &a)
    );
    for expected in [
        "Compile Audit",
        "<span lang=\"zh-CN\">编译审计</span>",
        "<span lang=\"zh-CN\">诊断</span>",
        "Workflow SHA-256",
        "Runtime identity",
        "Techne.Loom.SkillOrchestrator",
        "case-audit-1",
        "Diagnostics",
        "Incomplete diagnostic detail",
        "Use a concise business label.",
        "Dataflow evidence",
        "Info",
        "Analyzer control-risk flag",
        "Step-kind counts",
        "Requested input fields",
        "Published output families",
        "Projection and resume contract",
        "Produced context paths",
        "Unresolved output families",
        "Declared ownership",
        "transition.tool, transition.review",
        "Review package completeness",
        "context.Has(&quot;assessment&quot;)",
        "caseId/runId",
        "assessment.json",
        "non-empty JSON",
        "Create the assessment artifact",
        "docs/review.md:4-5 Review required fields.",
        "Category",
        "authoring",
        "compile.phase.expressions",
        "2:3-2:8",
        "Blocked by",
        "Root expression feedback message",
        "gate=gate.review",
        "validation.gates.review.passExpression",
        "Nested expression diagnostic detail",
        "Nested expression diagnostics are truncated",
        "EXPR001",
        "1:2-1:5",
        "route.assessment",
        "Assessment completion route",
        "Terminal gates",
        "Blocked gates",
        "Satisfied gates",
        "Terminal routes",
        "Blocked routes",
        "route.blocked",
        "Dataflow route names",
        "kind=predicate",
        "entryPoint=Not declared",
        "resultType=bool",
        "Human-reviewable outputs",
        "assessment.report.md",
        "Input paths",
        "Payload paths",
        "&lt;script&gt;",
        "@media(max-width:640px)",
    ] {
        assert!(rendered.contains(expected), "{expected}");
    }
    assert!(!rendered.contains("<script>alert('x')</script>"));
}

#[test]
fn concurrent_writers_publish_only_one_verified_pair() {
    let root = std::env::temp_dir().join(format!("loom-audit-race-{}", unique_suffix()));
    let w = chain();
    let gate = std::sync::Barrier::new(2);
    let outputs = std::thread::scope(|scope| {
        let run = || {
            gate.wait();
            write(
                &w,
                "skill",
                "rendered",
                Path::new("blank.json"),
                Some(&root),
            )
            .map_err(|e| e.to_string())
        };
        let a = scope.spawn(run);
        let b = scope.spawn(run);
        [a.join().unwrap(), b.join().unwrap()]
    });
    assert_eq!(outputs.iter().filter(|v| v.is_ok()).count(), 1);
    let err = outputs.iter().find_map(|v| v.as_ref().err()).unwrap();
    assert!(err.contains("Refusing to overwrite"));
    let out = outputs.iter().find_map(|v| v.as_ref().ok()).unwrap();
    let step = root.join("wf-chain/step-0001-rendered");
    let a = &out["audit_artifacts"];
    assert_eq!(a["step_directory"], json!(step.canonicalize().unwrap()));
    let saved: Value =
        serde_json::from_slice(&fs::read(step.join("workflow.json")).unwrap()).unwrap();
    assert_eq!(saved, w);
    for (field, file) in [
        ("mermaid", "workflow.mermaid.md"),
        ("html", "workflow.html"),
        ("analysis", "workflow.analysis.json"),
        ("dataflow", "workflow.dataflow.json"),
    ] {
        let bytes = fs::read(step.join(file)).unwrap();
        assert_eq!(
            a["mermaid_delivery"][format!("{field}_sha256")],
            super::super::ask::sha256(&bytes)
        );
    }
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn truncated_render_reports_structured_failure_and_cleans_the_reserved_step() {
    let root = std::env::temp_dir().join(format!("loom-audit-failed-{}", unique_suffix()));
    for (graph, html) in [
        ("flowchart TD", "<html>"),
        ("flowchart TD\n a[A]", "<html>"),
        ("flowchart TD", "<html></html>"),
        ("broken [node]", "<html></html>"),
    ] {
        let (out, step, _) = audit_step(Some(&root), "delivery-failed", "rendered").unwrap();
        let failure = publish_step(&step, graph, html, || {
            panic!("truncated input cannot be published")
        })
        .unwrap_err();
        let typed = &failure.downcast_ref::<DeliveryError>().unwrap().0;
        let serialized: Value = serde_json::from_str(&failure.to_string()).unwrap();
        for event in [typed, &serialized] {
            let d = &event["mermaid_delivery"];
            assert_eq!(d["status"], "delivery_failed");
            assert_eq!(d["artifact_generated"], false);
            assert_eq!(d["link_resolvable"], false);
            assert_eq!(d.get("card_input_file"), Some(&Value::Null));
            assert_eq!(d.get("card_fallback"), Some(&Value::Null));
            assert!(d["error"].as_str().unwrap().contains("truncated"));
            assert_eq!(
                event["step_directory"],
                json!(out.join("wf-delivery-failed/step-0001-rendered"))
            );
        }
        assert!(!step.exists());
    }
    let (_, step, _) = audit_step(Some(&root), "delivery-failed", "rendered").unwrap();
    let error = publish_step(&step, "flowchart TD\n a[A]", "<html></html>", || {
        write_new(&step.join("workflow.html"), b"partial")?;
        Err("interrupted".into())
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "interrupted");
    assert!(!step.exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn legacy_snapshots_accept_both_casings_without_reclassifying_runtime_instances() {
    for (key, pending, blocked) in [
        ("currentNodeId", "pendingRequirements", true),
        ("current_node_id", "pending_requirements", true),
        ("currentNodeId", "pendingRequirements", false),
        ("current_node_id", "pending_requirements", false),
    ] {
        let mut w = json!({"objective":"Test","status":"drafting"});
        w[key] = json!("boundary.clarification");
        w[pending] = if blocked { json!(["scope"]) } else { json!([]) };
        let m = Graph::new(&w, "agent").mermaid();
        assert!(m.contains("legend_intake[\"🧭 Intake / navigation\"]"));
        assert!(m.contains("style state_start fill:#e0f2fe,stroke:#0284c7,stroke-width:1px"));
        assert!(m.contains("state_start --> boundary_clarification"));
        assert_eq!(
            m.contains("boundary_clarification[\"🚧 boundary.clarification\"]"),
            blocked
        );
        assert_eq!(
            m.contains("style boundary_clarification fill:#fee2e2,stroke:#ea580c,stroke-width:9px"),
            blocked
        );
        assert_eq!(m.matches("stroke-dasharray").count(), 1);
        assert!(m.ends_with("\n\n```\n\n"));
    }
    let mut runtime = chain();
    runtime["pendingRequirements"] = json!(["scope"]);
    runtime["objective"] = json!("Test");
    let graph = Graph::new(&runtime, "agent").mermaid();
    assert!(graph.contains("state.start -->|First| state.mid"));
    assert!(!graph.contains("state_start"));
}
