use super::*;

type Phases = BTreeMap<String, V>;
#[derive(Default)]
struct Changes {
    phases: BTreeSet<String>,
    reasons: BTreeMap<(String, String, String), V>,
    full: bool,
}
impl Changes {
    fn mark(&mut self, phase: &str, code: &str, message: &str, path: Option<&str>) {
        let mut reason = json!({"code":format!("LOOM.PHASE.IMPACT.{code}"),"message":message});
        if phase.is_empty() {
            self.full = true
        } else {
            reason["phaseId"] = json!(phase);
            self.phases.insert(phase.to_owned());
        }
        if let Some(path) = path {
            reason["contextPath"] = json!(path)
        }
        self.reasons.insert(
            (phase.into(), code.into(), path.unwrap_or_default().into()),
            reason,
        );
    }
    fn index(
        &mut self,
        w: &V,
        s: &V,
        ps: &Phases,
        results: Vec<V>,
        previous: Option<&Phases>,
    ) -> Phases {
        let mut index = Phases::new();
        let mut seen = BTreeSet::new();
        for r in results {
            let Ok(id) = st(&r, "phaseId") else {
                self.mark("", "RESULT_INVALID", "A result has no phase ID.", None);
                continue;
            };
            if !ps.contains_key(id) {
                if previous.is_none_or(|old| !old.contains_key(id)) {
                    self.mark(
                        "",
                        "RESULT_PHASE_UNKNOWN",
                        &format!("Unknown result phase {id}."),
                        None,
                    );
                }
                continue;
            }
            if !seen.insert(id.to_owned()) {
                self.mark(
                    id,
                    "RESULT_DUPLICATE",
                    "Multiple results supplied for this phase.",
                    None,
                );
                index.remove(id);
                continue;
            }
            if !passing(&r, s) || result(w, s, &r["fragment"], id)["status"] != "passed" {
                self.mark(
                    id,
                    "RESULT_INCOMPATIBLE",
                    "Result failed static revalidation.",
                    None,
                );
                continue;
            }
            index.insert(id.to_owned(), r);
        }
        index
    }
}

fn field_map(w: &V) -> BTreeMap<&str, &V> {
    interfaces::fields(w)
        .filter_map(|f| Some((f["path"].as_str()?, f)))
        .collect()
}
fn same_definition(a: &V, b: &V) -> bool {
    let mut normalized = b.clone();
    normalized["terminalRoutes"] = a["terminalRoutes"].clone();
    let routes = |v: &V| {
        arr(v, "terminalRoutes")
            .unwrap_or_default()
            .into_iter()
            .collect::<BTreeSet<_>>()
    };
    a == &normalized && routes(a) == routes(b)
}
fn edge_set(s: &V) -> BTreeSet<(&'static str, String, String, String, String)> {
    let mut pairs = BTreeSet::new();
    for key in ["routes", "backedges"] {
        for e in s[key].as_array().into_iter().flatten() {
            if let Ok((a, b, c, d)) = edge(e) {
                pairs.insert((key, a, b, c, d));
            }
        }
    }
    pairs
}
pub(super) fn analyze(
    (pw, ps, prior): (&V, &V, Vec<V>),
    (cw, cs, candidates): (&V, &V, Vec<V>),
    changed: Vec<String>,
) -> Result<V> {
    let a = phases(ps)?;
    let b = phases(cs)?;
    let mut impact = Changes::default();
    for (different, code) in [
        (ps["workflowId"] != cs["workflowId"], "WORKFLOW_CHANGED"),
        (
            pw["context_fields"]["schemaVersion"] != cw["context_fields"]["schemaVersion"],
            "CATALOG_VERSION_CHANGED",
        ),
        (
            pw["expressionBinding"] != cw["expressionBinding"],
            "EXPRESSION_BINDING_CHANGED",
        ),
        (
            pw["validation"] != cw["validation"],
            "VALIDATION_CONTRACT_CHANGED",
        ),
        (
            check(ps, pw).iter().any(|x| x["severity"] == "error"),
            "PREVIOUS_SKELETON_INVALID",
        ),
        (
            check(cs, cw).iter().any(|x| x["severity"] == "error"),
            "CANDIDATE_SKELETON_INVALID",
        ),
    ] {
        if different {
            impact.mark(
                "",
                code,
                "Cannot establish compatibility across snapshots.",
                None,
            )
        }
    }
    let old = impact.index(pw, ps, &a, prior, None);
    let new = impact.index(cw, cs, &b, candidates, Some(&a));
    let before = field_map(pw);
    let after = field_map(cw);
    let delta = before
        .keys()
        .chain(after.keys())
        .copied()
        .filter(|k| before.get(k) != after.get(k))
        .collect::<BTreeSet<_>>();
    for (id, p) in &b {
        match a.get(id) {
            None => impact.mark(id, "PHASE_ADDED", "New phase.", None),
            Some(q) if !same_definition(q, p) => impact.mark(
                id,
                "PHASE_DEFINITION_CHANGED",
                "Frozen phase definition changed.",
                None,
            ),
            _ => (),
        }
        for phase in a.get(id).into_iter().chain([p]) {
            let ports = arr(phase, "imports")
                .unwrap_or_default()
                .into_iter()
                .chain(arr(phase, "exports").unwrap_or_default())
                .collect::<Vec<_>>();
            for path in &delta {
                if ports.iter().any(|key| interfaces::overlap(path, key)) {
                    impact.mark(
                        id,
                        "CONTEXT_FIELD_CHANGED",
                        "Phase interface intersects changed catalog field.",
                        Some(path),
                    );
                }
            }
        }
        let Some(prev) = old.get(id) else {
            impact.mark(id, "PRIOR_RESULT_MISSING", "No passing prior result.", None);
            continue;
        };
        if result(cw, cs, &prev["fragment"], id)["status"] != "passed" {
            impact.mark(
                id,
                "PREVIOUS_RESULT_INCOMPATIBLE",
                "Prior result is incompatible with candidate.",
                None,
            );
        }
        if let Some(next) = new.get(id)
            && prev["fragment"] != next["fragment"]
        {
            impact.mark(id, "FRAGMENT_CHANGED", "Structured fragment changed.", None)
        }
        if !delta.is_empty() {
            let gates = arr(&a[id], "gateIds").unwrap_or_default();
            let nodes = prev["fragment"]["nodes"]
                .as_object()
                .into_iter()
                .flat_map(Map::values);
            for node in nodes.chain(gates.iter().map(|key| &pw["validation"]["gates"][key])) {
                let usage = interfaces::usage(node);
                for path in usage.reads.union(&usage.writes) {
                    if delta.iter().any(|key| interfaces::overlap(key, path)) {
                        impact.mark(
                            id,
                            "CONTEXT_FIELD_USED",
                            "Prior fragment accesses a changed context field.",
                            Some(path),
                        );
                    }
                }
            }
        }
    }
    for (_, from, _, to, _) in edge_set(ps).symmetric_difference(&edge_set(cs)) {
        for endpoint in [from, to] {
            if b.contains_key(endpoint) {
                impact.mark(
                    endpoint,
                    "ROUTE_CHANGED",
                    "Incident phase edge changed.",
                    None,
                )
            }
        }
    }
    for id in &changed {
        if b.contains_key(id) {
            impact.mark(
                id,
                "AUTHORED_PHASE_CHANGED",
                "Phase was explicitly edited.",
                None,
            )
        } else if !a.contains_key(id) {
            impact.mark("", "CHANGED_PHASE_UNKNOWN", "Unknown edited phase.", None)
        }
    }
    if new.is_empty() && changed.is_empty() && impact.phases.is_empty() && !impact.full {
        impact.mark(
            "",
            "CANDIDATE_EVIDENCE_MISSING",
            "No candidate results or changed phases were supplied.",
            None,
        )
    }
    if impact.full {
        impact.phases.extend(b.keys().cloned())
    }
    loop {
        let count = impact.phases.len();
        for (id, p) in &b {
            if !impact.phases.contains(id)
                && arr(p, "dependencies")
                    .unwrap_or_default()
                    .iter()
                    .any(|dep| impact.phases.contains(dep))
            {
                impact.mark(
                    id,
                    "DEPENDENT_INVALIDATED",
                    "A dependency needs revalidation.",
                    None,
                )
            }
        }
        if impact.phases.len() == count {
            break;
        }
    }
    let full = impact.phases.len() == b.len();
    let reuse: Vec<_> = b.keys().filter(|x| !impact.phases.contains(*x)).collect();
    let removed: Vec<_> = a.keys().filter(|x| !b.contains_key(*x)).collect();
    Ok(
        json!({"schemaVersion":"loom.workflow-impact.v1","workflowId":cs["workflowId"],"status":if full{"fullRevalidation"}else{"targeted"},"fullWorkflowCompileRequired":true,"fullRevalidationRequired":full,"revalidatePhaseIds":impact.phases,"reusablePhaseIds":reuse,"removedPhaseIds":removed,"reasons":impact.reasons.into_values().collect::<Vec<_>>()}),
    )
}
