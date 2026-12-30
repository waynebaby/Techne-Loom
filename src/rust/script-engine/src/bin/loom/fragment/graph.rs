//! Typed fragment identities remain stable across reordering. Record both
//! sides of a topology edit so consumers of deleted edges are not lost.
use super::*;
#[derive(Default)]
pub(super) struct Graph {
    pub(super) locations: BTreeMap<String, String>,
    consumers: BTreeMap<String, BTreeSet<String>>,
    incomplete: bool,
}
fn escape(k: &str) -> String {
    k.replace('~', "~0").replace('/', "~1")
}
fn strings(v: &V) -> impl Iterator<Item = &str> {
    v.as_str()
        .into_iter()
        .chain(v.as_array().into_iter().flatten().filter_map(V::as_str))
}
impl Graph {
    fn depends(&mut self, id: &str, dep: &str) {
        self.consumers
            .entry(dep.to_owned())
            .or_default()
            .insert(id.to_owned());
    }
    fn tied(&mut self, id: &str, dep: &str) {
        self.depends(id, dep);
        self.depends(dep, id);
    }
    fn transition(&mut self, id: &str, t: &V) {
        if let Some(target) = t["targetNodeId"].as_str() {
            self.depends(id, &format!("state|{target}|"));
        }
        for (kind, key) in [
            ("gate", "satisfiesGateIds"),
            ("route", "terminalRoutes"),
            ("route", "blockedRoutes"),
        ] {
            let source = if strings(&t[key]).next().is_some() {
                &t[key]
            } else {
                &t["command"]["parameters"][key]
            };
            for name in strings(source) {
                self.tied(id, &format!("{kind}|{name}|"));
            }
        }
    }
    pub(super) fn index(w: &V) -> Self {
        let mut graph = Self::default();
        for (key, node) in w["nodes"].as_object().into_iter().flatten() {
            let path = format!("/nodes/{}", escape(key));
            if node["$kind"] != "state" {
                let id = format!("transition|{key}|");
                graph.transition(&id, node);
                graph.locations.insert(id, path);
                continue;
            }
            let id = format!("state|{key}|");
            graph.locations.insert(id.clone(), path.clone());
            for (i, g) in node["groups"].as_array().into_iter().flatten().enumerate() {
                let Some(slot) = g["id"].as_str() else {
                    graph.incomplete = true;
                    continue;
                };
                let group = format!("group|{key}|{slot}");
                if graph
                    .locations
                    .insert(group.clone(), format!("{path}/groups/{i}"))
                    .is_some()
                {
                    graph.incomplete = true
                }
                graph.depends(&group, &id);
                for member in strings(&g["transitionIds"]) {
                    graph.tied(&group, &format!("transition|{member}|"));
                }
                for key in [
                    "joinTargetStateId",
                    "noPassTargetStateId",
                    "errorHandlingTargetStateId",
                    "timeoutTargetStateId",
                ] {
                    if let Some(target) = g[key].as_str() {
                        graph.depends(&group, &format!("state|{target}|"));
                    }
                }
                graph.transition(&group, &g["timeoutTransition"]);
            }
        }
        for kind in ["gate", "route"] {
            let map = format!("{kind}s");
            for (name, value) in w["validation"][&map].as_object().into_iter().flatten() {
                let id = format!("{kind}|{name}|");
                graph
                    .locations
                    .insert(id.clone(), format!("/validation/{map}/{}", escape(name)));
                if kind == "route" {
                    for key in ["requiredTerminalGateIds", "requiredBlockedGateIds"] {
                        for gate in strings(&value[key]) {
                            graph.depends(&id, &format!("gate|{gate}|"));
                        }
                    }
                }
            }
        }
        graph.incomplete |= graph
            .consumers
            .keys()
            .any(|k| !graph.locations.contains_key(k));
        graph
    }
    pub(super) fn impact(
        &self,
        next: &Self,
        mut changed: BTreeSet<String>,
        global: bool,
    ) -> BTreeSet<String> {
        if global
            || self.incomplete
            || next.incomplete
            || changed
                .iter()
                .any(|k| !self.locations.contains_key(k) && !next.locations.contains_key(k))
        {
            changed.extend(self.locations.keys().chain(next.locations.keys()).cloned());
            return changed;
        }
        let mut pending = changed.iter().cloned().collect::<Vec<_>>();
        while let Some(id) = pending.pop() {
            for graph in [self, next] {
                for consumer in graph.consumers.get(&id).into_iter().flatten() {
                    if changed.insert(consumer.clone()) {
                        pending.push(consumer.clone());
                    }
                }
            }
        }
        changed
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn draft() -> V {
        json!({"nodes":{"start":{"$kind":"state","groups":[{"id":"first","transitionIds":["transition"]},{"id":"second","transitionIds":[]}]},"end":{"$kind":"state","groups":[]},"transition":{"$kind":"expr","targetNodeId":"end"}}})
    }
    #[test]
    fn removed_transition_and_reordered_group_retain_previous_consumers() {
        let mut w = draft();
        let graph = Graph::index(&w);
        let first = "group|start|first";
        assert_eq!(graph.locations[first], "/nodes/start/groups/0");
        w["nodes"]["start"]["groups"]
            .as_array_mut()
            .unwrap()
            .reverse();
        w["nodes"]["start"]["groups"][1]["transitionIds"] = json!([]);
        w["nodes"].as_object_mut().unwrap().remove("transition");
        let next = Graph::index(&w);
        assert_eq!(next.locations[first], "/nodes/start/groups/1");
        let ids = graph.impact(
            &next,
            BTreeSet::from(["transition|transition|".into()]),
            false,
        );
        assert!(ids.contains(first));
        assert!(!ids.contains("group|start|second"));
    }
    #[test]
    fn global_and_unindexed_dependencies_invalidate_all() {
        let w = draft();
        let graph = Graph::index(&w);
        let all = graph.locations.keys().cloned().collect::<BTreeSet<_>>();
        assert_eq!(graph.impact(&graph, BTreeSet::new(), true), all);
        for key in [
            "transitionIds",
            "joinTargetStateId",
            "noPassTargetStateId",
            "timeoutTargetStateId",
            "errorHandlingTargetStateId",
        ] {
            let mut changed = w.clone();
            changed["nodes"]["start"]["groups"][0][key] = if key == "transitionIds" {
                json!(["transition", "unknown"])
            } else {
                json!("unknown")
            };
            assert_eq!(
                graph.impact(
                    &Graph::index(&changed),
                    BTreeSet::from(["transition|transition|".into()]),
                    false
                ),
                all
            );
        }
    }
    #[test]
    fn route_invalidates_terminal_transition_and_gate_but_not_siblings() {
        for key in ["terminalRoutes", "blockedRoutes"] {
            for nested in [true, false] {
                let mut w = draft();
                w["validation"] = json!({"gates":{"final":{}},"routes":{"success":{"requiredTerminalGateIds":["final"]}}});
                let t = &mut w["nodes"]["transition"];
                t["$kind"] = json!("command");
                let params = if nested {
                    &mut t["command"]["parameters"]
                } else {
                    t
                };
                params[key] = json!(["success"]);
                params["satisfiesGateIds"] = json!(["final"]);
                let graph = Graph::index(&w);
                let ids = graph.impact(&graph, BTreeSet::from(["route|success|".into()]), false);
                assert!(ids.contains("transition|transition|"));
                assert!(ids.contains("gate|final|"));
                assert!(!ids.contains("group|start|second"));
            }
        }
    }
}
