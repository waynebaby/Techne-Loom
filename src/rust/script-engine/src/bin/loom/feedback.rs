use super::*;

const PHASES: &[(&str, &[&str])] = &[
    ("parse", &[]),
    ("structure", &["parse"]),
    ("local_contracts", &["structure"]),
    ("expressions", &["structure", "local_contracts"]),
    ("governance", &["structure", "expressions"]),
    ("dataflow", &["structure", "governance"]),
    ("reachability", &["structure", "dataflow"]),
];

fn full_path(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn phase_feedback(module: &str, failed: &str, diagnostic_count: usize, parse_ok: bool) -> Vec<V> {
    let mut phases = Vec::new();
    for (index, (name, prerequisites)) in PHASES.iter().enumerate() {
        if !parse_ok && index == 0 {
            phases.push(json!({"name":name,"status":"failed","prerequisites":prerequisites,"diagnostic_count":diagnostic_count,"blocked_by":[]}));
            continue;
        }
        // Overlap is reported only after the remaining independent Rust checks
        // (contract, expressions, route ownership) have completed.
        if module == "skill" && failed == "structure" && index >= 2 {
            let blocked = matches!(*name, "dataflow" | "reachability");
            let deps = if blocked { vec!["structure"] } else { vec![] };
            phases.push(
                json!({"name":name,"status":if blocked {"blocked"} else {"completed"},
                "prerequisites":deps,"diagnostic_count":usize::from(blocked),"blocked_by":deps}),
            );
            continue;
        }
        if failed == "validate" && index == 1 {
            phases.push(json!({"name":"validate","status":"failed","prerequisites":["parse"],"diagnostic_count":diagnostic_count,"blocked_by":[]}));
            break;
        }

        if !parse_ok {
            phases.push(json!({"name":name,"status":"blocked","prerequisites":prerequisites,"diagnostic_count":1,"blocked_by":["parse"]}));
            continue;
        }
        if *name == "parse" {
            phases.push(json!({"name":name,"status":"completed","prerequisites":prerequisites,"diagnostic_count":0,"blocked_by":[]}));
            continue;
        }
        if *name == failed {
            phases.push(json!({"name":name,"status":"failed","prerequisites":prerequisites,"diagnostic_count":diagnostic_count,"blocked_by":[]}));
            continue;
        }
        let blocked = match module {
            "skill"
                if failed == "structure" && (*name == "dataflow" || *name == "reachability") =>
            {
                vec!["structure"]
            }
            "agent" if index >= 2 => prerequisites
                .iter()
                .copied()
                .filter(|prerequisite| {
                    *prerequisite == failed || phase_was_blocked(module, prerequisite, failed)
                })
                .collect(),
            _ => vec![],
        };
        if blocked.is_empty() {
            continue;
        }
        phases.push(json!({"name":name,"status":"blocked","prerequisites":prerequisites,"diagnostic_count":1,"blocked_by":blocked}));
    }
    phases
}

fn phase_was_blocked(module: &str, phase: &str, failed: &str) -> bool {
    if phase == failed {
        return true;
    }
    let Some((_, prerequisites)) = PHASES.iter().find(|(name, _)| *name == phase) else {
        return false;
    };
    if module == "skill" && failed == "structure" {
        return phase == "structure";
    }
    prerequisites
        .iter()
        .any(|prerequisite| phase_was_blocked(module, prerequisite, failed))
}

/// Keep CLI success artifacts self-describing like failed compile artifacts.
/// Only the completed parse and integrated validator are reported.
pub(super) fn success(path: &Path, module: &str, validated: &V) -> Result<V> {
    let bytes = fs::read(path)?;
    if serde_json::from_slice::<V>(&bytes)? != *validated {
        return Err("workflow changed during compile".into());
    }
    let hash = ask::sha256(&bytes);
    let workflow_path = full_path(path);
    Ok(json!({
        "schema_version":"workflow.compile-feedback.v1",
        "product":if module=="agent" {"agent-orchestrator"}else{"skill-orchestrator"},
        "runtime":if module=="agent" {"rust-ao"} else {"rust-so"}, "status":"succeeded",
        "workflow_path":workflow_path, "workflow_hash":hash,
        "candidate_path":workflow_path, "candidate_hash":hash,
        "runtime_identity":"Techne.Loom.ScriptEngine", "runtime_version":VERSION,
        "counts":{"total":0,"errors":0,"warnings":0,"info":0,"blocked":0},
        "diagnostics":[],"truncated":false,
        "phases":[
            {"name":"parse","status":"completed","prerequisites":[],"diagnostic_count":0,"blocked_by":[]},
            {"name":"validate","status":"completed","prerequisites":["parse"],"diagnostic_count":0,"blocked_by":[]}
        ]
    }))
}

pub(super) fn compile(path: &Path, module: &str, message: &str) -> V {
    let bytes = fs::read(path).unwrap_or_default();
    let hash = super::ask::sha256(&bytes);
    let workflow_path = full_path(path);
    let (
        product,
        runtime,
        identity,
        rule,
        code,
        category,
        phase,
        location,
        suggested_fix,
        diagnostic_message,
        parsed,
    ) = match serde_json::from_slice::<V>(&bytes) {
        Err(error) => (
            if module == "agent" {
                "agent-orchestrator"
            } else {
                "skill-orchestrator"
            },
            if module == "agent" {
                "rust-ao"
            } else {
                "rust-so"
            },
            "Techne.Loom.ScriptEngine",
            "LOOM.COMPILE.PARSE",
            "LOOM.COMPILE.PARSE",
            "syntax",
            "parse",
            workflow_path.clone(),
            "Fix the JSON syntax or workflow JSON root shape, then run compile again.",
            format!("Workflow JSON could not be parsed: {error}"),
            None,
        ),
        Ok(workflow) => {
            let is_overlap = message.contains("overlapping outputs");
            let found = if is_overlap {
                workflow::overlapping_outputs(&workflow)
            } else {
                None
            };
            let context_catalog_invalid = message.contains("context_fields.fields[")
                && message.contains(".description must be a non-empty string");
            let (rule, code, category, phase, location, suggested_fix, diagnostic_message) =
                if let Some([state, group, left, right, left_path, right_path]) = found {
                    let conflict = if left == right {
                        format!(
                            "Transition '{left}' declares overlapping output projections '{left_path}' and '{right_path}'."
                        )
                    } else {
                        format!(
                            "Transitions '{left}' and '{right}' declare overlapping output projections '{left_path}' and '{right_path}'."
                        )
                    };
                    (
                        if module == "agent" {
                            "AO1000"
                        } else {
                            "SO1000"
                        },
                        if module == "agent" {
                            "AO1000"
                        } else {
                            "SO1000"
                        },
                        "syntax",
                        "structure",
                        format!("state:{state}/group:{group}"),
                        "Choose disjoint outputPath and outputBindings paths for branches that may be merged.",
                        format!("Transition group '{group}' {conflict}"),
                    )
                } else if message.starts_with("Dataflow validation failed:") {
                    (
                        "SO3000",
                        "SO3000",
                        "contract",
                        "dataflow",
                        "workflow.dataflow.json".to_owned(),
                        "Check gate declarations and supply a concrete output on every path before the gate.",
                        message.to_owned(),
                    )
                } else if message.starts_with("Workflow file '")
                    || message.contains("ownerSkillSlug")
                {
                    (
                        "SO3000",
                        "SO3000",
                        "contract",
                        "governance",
                        "ownerSkillSlug/workflowFile".to_owned(),
                        "Name each skill workflow template and execution copy '<ownerSkillSlug>--<purpose>.json' and set ownerSkillSlug to the exact skill directory slug.",
                        message.to_owned(),
                    )
                } else if context_catalog_invalid {
                    (
                        if module == "agent" {
                            "AO2002"
                        } else {
                            "SO1000"
                        },
                        if module == "agent" {
                            "AO_CONTEXT_FIELDS_REQUIRED"
                        } else {
                            "SO_CONTEXT_FIELDS.REQUIRED"
                        },
                        "contract",
                        "local_contracts",
                        "contractBinding/context_fields".to_owned(),
                        if module == "agent" {
                            "Declare the owning skill root and a valid versioned context_fields catalog."
                        } else {
                            "Declare the owning contract root and a valid versioned context_fields catalog."
                        },
                        format!(
                            "The owning context_fields catalog is required and could not be loaded. {message}"
                        ),
                    )
                } else if message.starts_with("LOOM.LUA.") {
                    let (code, detail) = message
                        .split_once(": ")
                        .unwrap_or(("LOOM.LUA.COMPILE.SYNTAX", message));
                    let location = detail
                        .split_once(": ")
                        .map(|(key, _)| key)
                        .unwrap_or("workflow");
                    let fix = match code {
                        "LOOM.LUA.EXPR.TYPE_MISMATCH" => {
                            "Use boolean operands for logic, compare scalar fields via ctx:text on both sides, and parse numeric operands with ctx:integer."
                        }
                        "LOOM.LUA.CONTEXT.FIELD_UNDECLARED" => {
                            "Declare the field in the owning context catalog or correct the path."
                        }
                        _ => {
                            "Correct the indicated Lua predicate using the root expression binding."
                        }
                    };
                    (
                        code,
                        code,
                        if code.ends_with(".SYNTAX") {
                            "syntax"
                        } else {
                            "contract"
                        },
                        "expressions",
                        location.to_owned(),
                        fix,
                        message.to_owned(),
                    )
                } else if message.starts_with("LOOM.CONTEXT.PROJECTION.") {
                    let code = message
                        .split_once(": ")
                        .map_or("LOOM.CONTEXT.PROJECTION.INVALID", |(code, _)| code);
                    (
                        code,
                        code,
                        "contract",
                        "local_contracts",
                        message
                            .split_once(": ")
                            .and_then(|(_, detail)| {
                                detail.split_once(' ').map(|(location, _)| location)
                            })
                            .unwrap_or("outputBindings")
                            .to_owned(),
                        "Use a declared destination and a declared, type-compatible source; list each $payload path in requiredInputs and avoid reading sibling binding destinations.",
                        message.to_owned(),
                    )
                } else {
                    (
                        "LOOM.RUST.VALIDATION",
                        "LOOM.RUST.VALIDATION",
                        "validation",
                        "validate",
                        "workflow".to_owned(),
                        "Correct the reported workflow validation issue and run compile again.",
                        message.to_owned(),
                    )
                };
            (
                if module == "agent" {
                    "agent-orchestrator"
                } else {
                    "skill-orchestrator"
                },
                if module == "agent" {
                    "rust-ao"
                } else {
                    "rust-so"
                },
                "Techne.Loom.ScriptEngine",
                rule,
                code,
                category,
                phase,
                location,
                suggested_fix,
                diagnostic_message,
                Some(workflow),
            )
        }
    };
    let parse_ok = parsed.is_some();
    let diagnostic = json!({
        "rule_id": rule,
        "code": code,
        "category": category,
        "severity": "error",
        "message": diagnostic_message,
        "location": location,
        "suggested_fix": suggested_fix,
        "phase": phase,
        "blocked_by": [],
        "expression_feedback": if phase=="expressions"{expression_feedback(parsed.as_ref(),&location,code,category,&diagnostic_message,suggested_fix)}else{V::Null}
    });
    let phases = if parse_ok {
        phase_feedback(module, phase, 1, true)
    } else {
        phase_feedback(module, "parse", 1, false)
    };
    let mut diagnostics = vec![diagnostic];
    let reason = if parse_ok {
        "one or more prerequisite checks failed"
    } else {
        "workflow JSON parsing failed"
    };
    for blocked_phase in phases.iter().filter(|phase| phase["status"] == "blocked") {
        let name = blocked_phase["name"].as_str().unwrap_or("unknown");
        let blocked_by = blocked_phase["blocked_by"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        diagnostics.push(json!({
            "rule_id": "LOOM.COMPILE.PHASE_BLOCKED",
            "code": "LOOM.COMPILE.PHASE_BLOCKED",
            "category": "resource",
            "severity": "blocked",
            "message": format!("Validation phase '{name}' was blocked because its prerequisite phase reported an unsafe workflow: {reason}"),
            "location": format!("phase:{name}"),
            "suggested_fix": "Repair the prerequisite diagnostics before rerunning compile.",
            "phase": name,
            "blocked_by": blocked_by,
            "expression_feedback": null
        }));
    }
    let blocked = diagnostics
        .iter()
        .filter(|d| d["severity"] == "blocked")
        .count();
    json!({
        "schema_version": "workflow.compile-feedback.v1",
        "product": product,
        "runtime": runtime,
        "status": "failed",
        "workflow_path": workflow_path,
        "workflow_hash": hash,
        "candidate_path": workflow_path,
        "candidate_hash": hash,
        "runtime_identity": identity,
        "runtime_version": super::VERSION,
        "counts": {"total":diagnostics.len(), "errors":1, "warnings":0, "info":0, "blocked":blocked},
        "diagnostics": diagnostics,
        "phases": phases,
        "truncated": false
    })
}

fn expression_feedback(
    workflow: Option<&V>,
    location: &str,
    code: &str,
    category: &str,
    message: &str,
    fix: &str,
) -> V {
    let Some(w) = workflow else { return V::Null };
    let binding = &w["expressionBinding"];
    let node = location
        .strip_prefix("nodes[")
        .and_then(|s| s.split_once("]."));
    let gate = location
        .strip_prefix("validation.gates[")
        .and_then(|s| s.split_once("]."));
    let definition = if let Some((id, key)) = node {
        if let Some(group) = key.strip_prefix("groups[").and_then(|k| k.split_once(']')) {
            w["nodes"][id]["groups"]
                .as_array()
                .and_then(|gs| gs.iter().find(|g| g["id"] == group.0))
                .map(|g| &g["passExpression"])
        } else {
            Some(&w["nodes"][id][key])
        }
    } else {
        gate.map(|(id, key)| &w["validation"]["gates"][id][key])
    };
    let source = definition
        .and_then(|v| v["source"].as_str())
        .unwrap_or_default();
    let span = if source.is_empty() {
        V::Null
    } else {
        json!({"start_line":1,"start_column":1,"end_line":source.lines().count(),
        "end_column":source.lines().last().unwrap_or_default().encode_utf16().count()+1})
    };
    let symbols = techne_loom_script_engine::static_reads(source)
        .into_iter()
        .map(|(method, path)| format!("ctx:{method}('{path}')"))
        .collect::<std::collections::BTreeSet<_>>();
    json!({"status":"failed","language":binding["language"],"language_version":binding["languageVersion"],
        "contract_id":binding["contractId"],"contract_version":binding["contractVersion"],"workflow_id":w["instanceId"],
        "gate_id":gate.map(|p|p.0),"transition_id":node.map(|p|p.0),"field":location,"source_span":span,
        "diagnostic_code":code,"diagnostic_category":category,"severity":"error","message":message,"suggested_fix":fix,
        "referenced_symbols":symbols,"compiler_identity":"Techne.Loom.ScriptEngine","kind":"predicate","entry_point":null,
        "result_type":"bool","capabilities":techne_loom_script_engine::context_capabilities(source),
        "warnings":[],"diagnostics":[{"code":code,"category":category,"severity":"error","message":message,
        "source_span":span,"suggested_fix":fix}],"truncated":false,"diagnostic_count":1})
}
#[cfg(test)]
mod tests {
    use super::*;

    fn file(contents: &str) -> std::path::PathBuf {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let sequence = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "loom-compile-feedback-{}-{sequence}.json",
            std::process::id()
        ));
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn reports_overlapping_projection_with_real_state_and_transition_ids() {
        let path = file(
            r#"{"nodes":{"state.start":{"groups":[{"id":"group.main","strategy":"whenAllPass","transitionIds":["first","second"]}]},"first":{"outputPath":"result.x"},"second":{"outputPath":"result.x"}}}"#,
        );
        let feedback = compile(&path, "skill", "overlapping outputs");
        let _ = fs::remove_file(path);
        assert_eq!(feedback["diagnostics"][0]["rule_id"], "SO1000");
        assert_eq!(
            feedback["diagnostics"][0]["location"],
            "state:state.start/group:group.main"
        );
        assert!(
            feedback["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains("first")
        );
        assert_eq!(feedback["counts"]["errors"], 1);
        assert_eq!(feedback["phases"][5]["status"], "blocked");
    }

    #[test]
    fn malformed_json_is_a_parse_failure_and_blocks_dependent_phases() {
        let path = file("{broken");
        let feedback = compile(&path, "agent", "ignored parse message");
        let _ = fs::remove_file(path);
        assert_eq!(feedback["diagnostics"][0]["rule_id"], "LOOM.COMPILE.PARSE");
        assert_eq!(feedback["diagnostics"][0]["phase"], "parse");
        assert_eq!(feedback["phases"][0]["status"], "failed");
        assert_eq!(feedback["phases"][1]["blocked_by"][0], "parse");
    }

    #[test]
    fn reports_versioned_context_description_as_required_catalog_diagnostic() {
        let workflow = file(
            r#"{"contractBinding":{"assetRootPath":"/shared/assets/so-workflow","path":"contract.json"}}"#,
        );
        let message = "Context field catalog '/shared/assets/so-workflow/contract.json' is invalid: context_fields.fields[batch_state_update.evidence].description must be a non-empty string.";
        let feedback = compile(&workflow, "skill", message);
        let _ = fs::remove_file(workflow);
        let diagnostic = &feedback["diagnostics"][0];
        assert_eq!(diagnostic["rule_id"], "SO1000");
        assert_eq!(diagnostic["code"], "SO_CONTEXT_FIELDS.REQUIRED");
        assert_eq!(diagnostic["category"], "contract");
        assert_eq!(diagnostic["phase"], "local_contracts");
        assert_eq!(diagnostic["location"], "contractBinding/context_fields");
        assert!(
            diagnostic["message"]
                .as_str()
                .unwrap()
                .contains("batch_state_update.evidence")
        );
        assert_eq!(feedback["phases"][1]["name"], "local_contracts");
        assert_eq!(feedback["phases"][1]["status"], "failed");
    }
}
