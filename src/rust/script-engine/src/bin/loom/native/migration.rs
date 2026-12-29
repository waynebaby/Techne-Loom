//! Explicit authoring only. Translate checked predicates or apply an exact review.
//! Never evaluate foreign source or change the binding of a live instance.
use super::*;
use std::collections::BTreeSet;

fn supported_predicate_path(path: &[String], graph: &V) -> bool {
    match path {
        [root, node_id, expression] if root == "nodes" => {
            graph["nodes"][node_id]["$kind"] != "state"
                && matches!(expression.as_str(), "guardExpression" | "passExpression")
        }
        [root, node_id, groups, _, expression]
            if root == "nodes" && groups == "groups" && expression == "passExpression" =>
        {
            graph["nodes"][node_id]["$kind"] == "state"
        }
        [validation, gates, _, expression]
            if validation == "validation" && gates == "gates" && expression == "passExpression" =>
        {
            true
        }
        _ => false,
    }
}

fn expression_definition_like(value: &V) -> bool {
    value.as_object().is_some_and(|object| {
        object.get("source").is_some_and(V::is_string)
            && ["kind", "resultType", "entryPoint"]
                .iter()
                .any(|key| object.contains_key(*key))
    })
}

fn predicate_slot_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower == "predicate" || lower.ends_with("expression")
}

fn reject_untranslated_predicate_slots(graph: &V) -> Result<()> {
    fn visit(graph: &V, value: &V, path: &mut Vec<String>) -> Result<()> {
        if let Some(array) = value.as_array() {
            for (i, child) in array.iter().enumerate() {
                path.push(i.to_string());
                visit(graph, child, path)?;
                path.pop();
            }
            return Ok(());
        }
        let Some(object) = value.as_object() else {
            return Ok(());
        };
        for (key, child) in object {
            // These subtrees are opaque user data and may contain arbitrary keys
            // such as `guardExpression` without being executable workflow code.
            if (path.is_empty() && key == "context")
                || (key == "parameters" && path.last().is_some_and(|k| k == "command"))
            {
                continue;
            }
            path.push(key.clone());
            let is_id = matches!(path.as_slice(), [root,_] if root=="nodes")
                || matches!(path.as_slice(),[v,g,_] if v=="validation" && g=="gates");
            let predicate_slot =
                !is_id && (predicate_slot_name(key) || expression_definition_like(child));
            if predicate_slot && !child.is_null() && !supported_predicate_path(path, graph) {
                let location = path.join("/");
                path.pop();
                return Err(format!(
                    "{location}: executable predicate slot is outside the migrated set; migration stopped"
                )
                .into());
            }
            visit(graph, child, path)?;
            path.pop();
        }
        Ok(())
    }
    visit(graph, graph, &mut Vec::new())
}

fn migrate(graph: &mut V, binding: &str, review: Option<&V>) -> Result<V> {
    let (translator, reviewer, replacements) = if let Some(r) = review {
        (
            field(r, "translator")?,
            field(r, "reviewer")?,
            Some(
                r["expressions"]
                    .as_object()
                    .ok_or("missing reviewed expressions")?,
            ),
        )
    } else {
        (
            "loom.csharp-to-lua.v1",
            "loom.catalog-predicate-checks.v1",
            None,
        )
    };
    let source_binding = if binding == "rust-so" {
        "dotnet-so"
    } else {
        "dotnet-ao"
    };
    let lang = &graph["expressionBinding"];
    if graph["runtimeBinding"] != source_binding
        || lang["language"] != "csharp"
        || lang["languageVersion"] != "12"
        || lang["contractId"] != "loom.expression.csharp"
        || lang["contractVersion"] != "1"
    {
        return Err("expected a .NET C# 12 workflow for this module".into());
    }
    let version = field(graph, "runtimeVersion")?.to_owned();
    if graph["status"] != "readyToStart"
        || graph["version"] != 0
        || graph["currentNodeId"] != graph["startNodeId"]
        || ["activeWaitGroups", "history", "fanoutCancellationSignals"]
            .iter()
            .any(|k| {
                graph
                    .get(k)
                    .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            })
        || [
            "lastError",
            "lastGateEvaluation",
            "pendingWait",
            "pendingWaits",
        ]
        .iter()
        .any(|k| !graph[k].is_null())
    {
        return Err(
            "migration requires an unstarted source workflow without execution state".into(),
        );
    }
    reject_untranslated_predicate_slots(graph)?;
    // Accept declarations used by the supported template corpus. The parser
    // still checks every operation and never runs arbitrary C# source.
    if review.is_none()
        && lang.get("requiredExpressionCapabilities").is_some_and(|v| {
            v.as_array().is_none_or(|a| {
                a.iter().any(|cap| {
                    !matches!(
                        cap.as_str(),
                        Some(
                            "loom.expression.context.get"
                                | "loom.expression.context.has"
                                | "loom.expression.context.indexer"
                                | "loom.expression.string.ordinal"
                                | "loom.expression.collections.bounded"
                                | "loom.expression.regex"
                                | "loom.expression.timespan"
                        )
                    )
                })
            })
        })
    {
        return Err("custom capabilities require --bindings-file".into());
    }
    let catalog = if graph.get("contractBinding").is_some() {
        let path = workflow::contract_path(graph)?;
        let doc = serde_json::from_reader(fs::File::open(&path)?)?;
        workflow::load_context_catalog(&doc, &path)?
    } else {
        ContextCatalog::default()
    };
    let mut used = BTreeSet::new();
    let mut evidence = vec![];
    let mut capabilities = BTreeSet::new();
    let mut replace_predicate = |predicate: &mut V, location: String| -> Result<()> {
        let original = field(predicate, "source")
            .map_err(|e| format!("{location}: {e}"))?
            .to_string();
        if predicate
            .get("kind")
            .is_some_and(|kind| kind != "predicate")
            || predicate
                .get("resultType")
                .is_some_and(|result_type| result_type != "bool")
            || (!predicate["entryPoint"].is_null() && predicate["entryPoint"] != "Evaluate")
            || [
                "expressionBinding",
                "language",
                "languageVersion",
                "runtimeBinding",
                "contractId",
                "contractVersion",
            ]
            .iter()
            .any(|k| predicate.get(k).is_some())
        {
            return Err(format!(
                "{location}: incompatible predicate metadata; kind must be predicate, resultType bool, and entryPoint absent or Evaluate"
            )
            .into());
        }
        let lua = if let Some(map) = replacements {
            map.get(&original)
                .and_then(V::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("missing reviewed Lua translation for {location}"))?
                .to_owned()
        } else {
            predicate::translate(&original, &catalog).map_err(|e| {
                format!("{location}: {e}. Use --bindings-file for an exact reviewed translation.")
            })?
        };
        predicate["kind"] = json!("predicate");
        predicate["resultType"] = json!("bool");
        if let Some(p) = predicate.as_object_mut() {
            p.remove("entryPoint");
        }
        techne_loom_script_engine::compile_decision(lua.as_bytes(), &catalog)
            .map_err(|e| format!("{location}: {e}"))?;
        capabilities.extend(techne_loom_script_engine::context_capabilities(&lua));
        evidence.push(
            json!({"location":location,"original":original,"translated":lua,"compile":"succeeded"}),
        );
        used.insert(original);
        predicate["source"] = json!(lua);
        Ok(())
    };
    for (id, node) in graph["nodes"].as_object_mut().ok_or("missing nodes")? {
        if node["$kind"] == "state" {
            if let Some(groups) = node.get_mut("groups").and_then(V::as_array_mut) {
                for (index, group) in groups.iter_mut().enumerate() {
                    if let Some(value) = group.get_mut("passExpression").filter(|p| !p.is_null()) {
                        replace_predicate(
                            value,
                            format!("nodes[{id}].groups[{index}].passExpression"),
                        )?;
                    }
                }
            }
            continue;
        }
        for key in ["guardExpression", "passExpression"] {
            replace_predicate(&mut node[key], format!("nodes[{id}].{key}"))?;
        }
    }
    if let Some(gates) = graph.pointer_mut("/validation/gates") {
        for (id, gate) in gates.as_object_mut().ok_or("invalid validation gates")? {
            if let Some(predicate) = gate.get_mut("passExpression").filter(|p| !p.is_null()) {
                replace_predicate(predicate, format!("validation.gates[{id}].passExpression"))?;
            }
        }
    }
    if replacements.is_some_and(|map| map.len() != used.len()) {
        return Err("review contains unused expressions; review this exact workflow".into());
    }
    graph["runtimeBinding"] = json!(binding);
    graph["runtimeVersion"] = json!(VERSION);
    graph["expressionBinding"] = json!({"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua",
        "contractVersion":"1","requiredExpressionCapabilities":capabilities,"compileFeedbackContract":"detailedCompileFeedbackV1"});
    workflow::validate(graph, binding)?;
    Ok(
        json!({"source_binding":source_binding,"source_version":version,"runtime_binding":binding,"runtime_version":VERSION,
        "translator":translator,"reviewer":reviewer,"review_mode":if review.is_some() {"bindings"} else {"automatic"},"expressions":evidence,"status":"succeeded"}),
    )
}

pub(super) fn apply(o: &Options, binding: &str) -> Result<V> {
    let original = fs::read(o.get("--input-file")?)?;
    let mut graph: V = serde_json::from_slice(&original)?;
    let review = match (o.opt("--auto"), o.opt("--bindings-file")) {
        (Some(_), None) => None,
        (None, Some(file)) => Some(read(file)?),
        _ => return Err("select exactly one of --auto or --bindings-file".into()),
    };
    let path = std::path::absolute(o.get("--output-file")?)?;
    outside(&path)?;
    let hash = ask::sha256(&original);
    if review
        .as_ref()
        .and_then(|r| r.get("source_sha256"))
        .is_some_and(|v| v != &hash)
    {
        return Err("review source_sha256 does not match the original workflow".into());
    }
    let mut receipt = migrate(&mut graph, binding, review.as_ref())?;
    workflow::validate_file(&graph, &path)?;
    receipt["source_sha256"] = json!(hash);
    receipt["output_file"] = json!(path);
    save(&path, &graph, true)?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source_graph() -> V {
        let mut w = author::example("dotnet-ao");
        w["expressionBinding"] = json!({"language":"csharp","languageVersion":"12","contractId":"loom.expression.csharp","contractVersion":"1"});
        for key in ["guardExpression", "passExpression"] {
            w["nodes"]["transition.check"][key]["source"] = json!("true");
        }
        w
    }
    #[test]
    fn reviewed_maps_require_the_same_decision_and_catalog_checks_as_automatic_conversion() {
        for invalid in [
            "return true",
            "return (true) == 'true'",
            "return (ctx:bool('unknown')) == true",
            "return true, false",
            "return ((function() return true end)()) == true",
            "return (ctx:has('un' .. 'known')) == true",
            "return (ctx:has('unknown') and ctx:bool('unknown')) == false",
        ] {
            let mut graph = source_graph();
            let review =
                json!({"translator":"fixture","reviewer":"test","expressions":{"true":invalid}});
            let error = migrate(&mut graph, "rust-ao", Some(&review))
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("transition.check") && error.contains("guardExpression"),
                "{error}"
            );
        }
    }

    #[test]
    fn checked_in_csharp_skill_predicates_translate_to_strict_lua() {
        let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.agents/skills");
        for name in ["loom-plan-execution", "loom-skill-enhancement"] {
            let dir = skills.join(name).join("assets/so-workflow");
            // The enhancement skill's Lua contract omits four legacy file paths
            // which are not context fields. Compile against each actual target.
            let target = dir.join(format!("{name}--so-template.lua.json"));
            let lua_graph: V = serde_json::from_reader(fs::File::open(target).unwrap()).unwrap();
            let contract = skills
                .join(name)
                .join(lua_graph["contractBinding"]["path"].as_str().unwrap());
            let doc: V = serde_json::from_reader(fs::File::open(&contract).unwrap()).unwrap();
            let catalog = workflow::load_context_catalog(&doc, &contract).unwrap();
            let file = dir.join(format!("{name}--so-template.json"));
            let graph: V = serde_json::from_reader(fs::File::open(file).unwrap()).unwrap();
            let mut count = 0;
            let mut check = |id: &str, definition: &V| {
                let source = definition["source"].as_str().unwrap();
                let lua = predicate::translate(source, &catalog)
                    .unwrap_or_else(|e| panic!("{name} {id}: {e}"));
                techne_loom_script_engine::compile_decision(lua.as_bytes(), &catalog)
                    .unwrap_or_else(|e| panic!("{name} {id}: {e}"));
                assert!(!lua.contains("function("), "{name} {id}");
                count += 1;
            };
            for (id, node) in graph["nodes"].as_object().unwrap() {
                for key in ["guardExpression", "passExpression"] {
                    if !node[key].is_null() {
                        check(id, &node[key]);
                    }
                }
                if let Some(groups) = node["groups"].as_array() {
                    for group in groups {
                        if !group["passExpression"].is_null() {
                            check(id, &group["passExpression"]);
                        }
                    }
                }
            }
            for (id, gate) in graph["validation"]["gates"].as_object().unwrap() {
                if !gate["passExpression"].is_null() {
                    check(id, &gate["passExpression"]);
                }
            }
            assert!(count > 0, "{name}");
        }
    }

    #[test]
    fn reviewed_gate_keys_are_byte_exact_even_when_the_other_predicates_match() {
        let mut graph = source_graph();
        let source = "true\r\n";
        graph["validation"] = json!({"gates":{"finish":{"passExpression":{"source":source}}}});
        let mut review = json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return (true) == true"}});
        for near in ["true\n", " true\r\n", "True\r\n"] {
            let mut changed = review.clone();
            changed["expressions"][near] = json!("return (true) == true");
            let error = migrate(&mut graph.clone(), "rust-ao", Some(&changed)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("validation.gates[finish].passExpression"),
                "{error}"
            );
        }
        review["expressions"][source] = json!("return (true) == true");
        let receipt = migrate(&mut graph, "rust-ao", Some(&review)).unwrap();
        assert_eq!(receipt["expressions"][2]["original"], source);
    }

    #[test]
    fn reviewed_gate_must_return_a_single_checked_boolean_even_after_valid_nodes() {
        let mut graph = source_graph();
        graph["validation"] = json!({"gates":{"finish":{"passExpression":{"source":"false"}}}});
        for replacement in [
            "return (false) == 'false'",
            "return (false) == true, false",
            "return (false or 'false') == true",
            "return (false) == false; return true",
        ] {
            let review = json!({"translator":"fixture","reviewer":"test","expressions":{
                "true":"return (true) == true","false":replacement
            }});
            let error = migrate(&mut graph.clone(), "rust-ao", Some(&review)).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("validation.gates[finish].passExpression"),
                "{replacement}: {error}"
            );
        }
    }

    #[test]
    fn requires_an_exact_review_including_gate_predicates() {
        let mut w = source_graph();
        w["validation"] = json!({"gates":{"g":{"passExpression":{"source":"false"}}}});
        let mut r = json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return (true) == true"}});
        assert!(migrate(&mut w.clone(), "rust-ao", Some(&r)).is_err());
        r["expressions"]["false"] = json!("syntax !");
        assert!(migrate(&mut w.clone(), "rust-ao", Some(&r)).is_err());
        r["expressions"]["false"] = json!("return (false) == true");
        let receipt = migrate(&mut w, "rust-ao", Some(&r)).unwrap();
        assert_eq!(receipt["expressions"].as_array().unwrap().len(), 3);
        assert_eq!(
            w["validation"]["gates"]["g"]["passExpression"]["source"],
            "return (false) == true"
        );
        assert_eq!(w["runtimeBinding"], "rust-ao");
    }
    #[test]
    fn refuses_live_wrong_module_or_stale_reviews() {
        let mut w = source_graph();
        let r = json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return (true) == true"}});
        assert!(migrate(&mut w.clone(), "rust-so", Some(&r)).is_err());
        let mut stale = r.clone();
        stale["expressions"]["false"] = json!("return (false) == true");
        assert!(migrate(&mut w.clone(), "rust-ao", Some(&stale)).is_err());
        w["history"] = json!([{"id":1}]);
        assert!(migrate(&mut w, "rust-ao", Some(&r)).is_err());
    }
    #[test]
    fn automatic_review_is_explicit_and_covers_groups_and_gates() {
        let mut w = source_graph();
        let tr = &mut w["nodes"]["transition.check"];
        tr["$kind"] = json!("command");
        tr["stepKind"] = json!("waitResume");
        tr["command"] = json!({"kind":"nativeCode","name":"wait"});
        tr["outputPath"] = json!("answer");
        let group = &mut w["nodes"]["state.start"]["groups"][0];
        group["strategy"] = json!("whenExpression");
        group["joinTargetStateId"] = json!("state.done");
        group["passExpression"] = json!({"source":"false"});
        w["validation"] = json!({"gates":{"final":{"passExpression":{"source":"true"}}}});
        let receipt = migrate(&mut w, "rust-ao", None).unwrap();
        assert_eq!(receipt["review_mode"], "automatic");
        assert_eq!(receipt["expressions"].as_array().unwrap().len(), 4);
        assert_eq!(
            w["nodes"]["state.start"]["groups"][0]["passExpression"]["source"],
            "return (false) == true"
        );
        assert_eq!(
            w["validation"]["gates"]["final"]["passExpression"]["source"],
            "return (true) == true"
        );
    }

    #[test]
    fn automatic_review_never_accepts_live_or_foreign_definitions() {
        let mut w = source_graph();
        assert!(migrate(&mut w.clone(), "rust-ao", Some(&V::Null)).is_err());
        w["version"] = json!(1);
        assert!(migrate(&mut w, "rust-ao", None).is_err());
        let mut w = source_graph();
        w["expressionBinding"]["requiredExpressionCapabilities"] = json!(["unknown"]);
        assert!(migrate(&mut w, "rust-ao", None).is_err());
        let mut w = source_graph();
        w["nodes"]["transition.check"]["guardExpression"]["kind"] = json!("method");
        assert!(migrate(&mut w, "rust-ao", None).is_err());
    }

    #[test]
    fn rejects_additional_predicates_but_preserves_opaque_user_data() {
        let review = json!({
            "translator":"fixture",
            "reviewer":"test",
            "expressions":{"true":"return (true) == true"}
        });
        for review_mode in [None, Some(&review)] {
            let mut state_failure = source_graph();
            state_failure["nodes"]["state.start"]["stateFailedExpression"] = json!({"kind":"predicate","source":"context.Get<bool>(\"enabled\")","resultType":"bool"});
            let original = state_failure.clone();
            let error = migrate(&mut state_failure, "rust-ao", review_mode).unwrap_err();
            assert!(error.to_string().contains("stateFailedExpression"));
            assert_eq!(state_failure, original, "preflight rejection mutated graph");

            let mut timeout = source_graph();
            timeout["nodes"]["state.start"]["groups"][0]["timeoutTransition"] = json!({
                "$kind":"command", "id":"timeout", "targetNodeId":"state.done",
                "guardExpression":{"source":"true"}, "passExpression":{"source":"true"}
            });
            let error = migrate(&mut timeout, "rust-ao", review_mode).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("timeoutTransition/guardExpression")
            );
        }

        let mut opaque = source_graph();
        let arbitrary =
            json!({"kind":"method","source":"context.Get<bool>(\"raw\")","resultType":"bool"});
        opaque["context"]["guardExpression"] = arbitrary.clone();
        opaque["nodes"]["transition.check"]["command"]["parameters"]["futureExpression"] =
            arbitrary.clone();
        let receipt = migrate(&mut opaque, "rust-ao", Some(&review)).unwrap();
        assert_eq!(receipt["review_mode"], "bindings");
        assert_eq!(opaque["context"]["guardExpression"], arbitrary);
        assert_eq!(
            opaque["nodes"]["transition.check"]["command"]["parameters"]["futureExpression"],
            arbitrary
        );
    }

    #[test]
    fn accepts_and_removes_the_standard_csharp_evaluate_entry_point() {
        let review = json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return (true) == true"}});
        for mode in [None, Some(&review)] {
            let mut graph = source_graph();
            graph["nodes"]["transition.check"]["guardExpression"]["entryPoint"] = json!("Evaluate");
            migrate(&mut graph, "rust-ao", mode).unwrap();
            let definition = &graph["nodes"]["transition.check"]["guardExpression"];
            assert!(definition.get("entryPoint").is_none());
            assert_eq!(definition["source"], "return (true) == true");
        }
    }

    #[test]
    fn translation_rejects_incompatible_expression_metadata() {
        let review = json!({
            "translator":"fixture",
            "reviewer":"test",
            "expressions":{"true":"return (true) == true"}
        });
        for (key, value) in [
            ("kind", json!("method")),
            ("resultType", json!("string")),
            ("entryPoint", json!("Invoke")),
            ("entryPoint", json!("evaluate")),
            ("entryPoint", json!("Evaluate ")),
            ("entryPoint", json!(true)),
        ] {
            let mut workflow = source_graph();
            workflow["nodes"]["transition.check"]["guardExpression"][key] = value;
            for mode in [None, Some(&review)] {
                let error = migrate(&mut workflow, "rust-ao", mode).unwrap_err();
                assert!(
                    error
                        .to_string()
                        .contains("incompatible predicate metadata")
                );
            }
        }
    }

    #[test]
    fn cli_error_does_not_rewrite_source_or_create_migration_output() {
        use std::time::{SystemTime, UNIX_EPOCH};

        let root = std::env::temp_dir().join(format!(
            "loom-migration-reject-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("source.json");
        let review_path = root.join("review.json");
        let output = root.join("translated.json");
        let mut workflow = source_graph();
        workflow["nodes"]["state.start"]["stateFailedExpression"] = json!({"source":"true"});
        let source_bytes = serde_json::to_vec_pretty(&workflow).unwrap();
        fs::write(&source, &source_bytes).unwrap();
        fs::write(
            &review_path,
            json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return (true) == true"}})
                .to_string(),
        )
        .unwrap();

        for binding_file in [None, Some(review_path.to_str().unwrap())] {
            let mut values = BTreeMap::from([
                ("--input-file", source.to_str().unwrap()),
                ("--output-file", output.to_str().unwrap()),
            ]);
            if let Some(path) = binding_file {
                values.insert("--bindings-file", path);
            } else {
                values.insert("--auto", "true");
            }
            assert!(apply(&Options(values), "rust-ao").is_err());
            assert_eq!(fs::read(&source).unwrap(), source_bytes);
            assert!(!output.exists());
        }
        // Exercise the real --bindings-file path with an exact source map.
        // A reviewed replacement must still have the declared field's type.
        let mut graph = source_graph();
        graph["contractBinding"] =
            json!({"assetRootPath":root,"path":"contract.json","format":"json"});
        fs::write(
            root.join("contract.json"),
            json!({"context_fields":{"fields":[
                {"path":"request","type":"string","nullable":false}
            ]}})
            .to_string(),
        )
        .unwrap();
        let bytes = serde_json::to_vec_pretty(&graph).unwrap();
        fs::write(&source, &bytes).unwrap();
        let options = Options(BTreeMap::from([
            ("--input-file", source.to_str().unwrap()),
            ("--output-file", output.to_str().unwrap()),
            ("--bindings-file", review_path.to_str().unwrap()),
        ]));
        for invalid in [
            "return (ctx:get('request') == true) == true",
            "return (ctx:has('request') and ctx:bool('request')) == false",
            "return (ctx:get('request')) == true",
            "return (ctx:has('re' .. 'quest')) == true",
        ] {
            let review = json!({"translator":"fixture","reviewer":"test","source_sha256":ask::sha256(&bytes),"expressions":{"true":invalid}});
            fs::write(&review_path, review.to_string()).unwrap();
            let error = apply(&options, "rust-ao").unwrap_err().to_string();
            assert!(
                error.contains("nodes[transition.check].guardExpression"),
                "{invalid}: {error}"
            );
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert!(!output.exists());
        }
        // Even a whitespace-only source change invalidates the byte pin.
        let pin = ask::sha256(&bytes);
        for bad_pin in [
            V::Null,
            json!(7),
            json!(ask::sha256(&[bytes.as_slice(), b"\n"].concat())),
        ] {
            assert_ne!(bad_pin, pin);
            let review = json!({"translator":"fixture","reviewer":"test","source_sha256":bad_pin,
                "expressions":{"true":"return (true) == true"}
            });
            fs::write(&review_path, review.to_string()).unwrap();
            let error = apply(&options, "rust-ao").unwrap_err();
            assert!(error.to_string().contains("source_sha256"), "{error}");
            assert_eq!(fs::read(&source).unwrap(), bytes);
            assert!(!output.exists());
        }
        let _ = fs::remove_dir_all(root);
    }
}
