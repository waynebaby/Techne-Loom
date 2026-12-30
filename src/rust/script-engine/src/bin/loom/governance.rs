//! Shared compile and load checks for skill-owned workflows.
use super::{Result, V, field};
use std::path::Path;

const ENHANCEMENT_OUTPUTS: &[&str] = &[
    "shared_review_context",
    "parallel_review_batch_evidence",
    "reenhancement_skill_markdown_gap_review",
    "reenhancement_package_lock_gap_review",
    "reenhancement_workflow_gap_review",
    "reenhancement_template_strategy_review",
    "reenhancement_template_change_strategy",
    "reenhancement_template_change_evidence",
    "aggregated_reenhancement_findings",
    "aggregated_plan_findings",
    "aggregated_review_findings",
    "batch_repair_evidence",
    "parallel_post_fix_validation_evidence",
    "aggregated_post_fix_validation",
    "serial_validation_evidence",
    "review_fix_loop_evidence",
];

pub(super) fn check_directory(owner: &str, path: &Path) -> Result<()> {
    for dir in path.ancestors().skip(1) {
        if let Some(base) = dir.parent()
            && base.ends_with("skills")
            && let Some(hidden) = base.parent()
            && (hidden.ends_with(".claude") || hidden.ends_with(".agents"))
            && dir.file_name().and_then(|n| n.to_str()) != Some(owner)
        {
            return Err(format!(
                "ownerSkillSlug must match skill directory {}",
                dir.display()
            )
            .into());
        }
    }
    Ok(())
}

fn strings<'a>(value: &'a V, key: &str) -> impl Iterator<Item = &'a str> {
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
}

fn identity(w: &V) -> Result<()> {
    let task = field(w, "taskType")?;
    let kind = field(w, "workflowKind")?;
    field(w, "caseId")?;
    field(w, "runId")?;
    match kind {
        "so_self_bootstrap" | "target_skill_enhancement" if task == "skill_enhancement" => return Ok(()),
        "target_skill_business" if task != "skill_enhancement" => {}
        _ => return Err(format!("invalid taskType/workflowKind: {task}/{kind}. Only enhancement workflows use skill_enhancement.").into()),
    }
    for node in w["nodes"]
        .as_object()
        .into_iter()
        .flat_map(|nodes| nodes.values())
    {
        let p = &node["command"]["parameters"];
        for key in ["publishesOutputFamilies", "publishesBlockedOutputFamilies"] {
            for family in strings(node, key).chain(strings(p, key)) {
                if ENHANCEMENT_OUTPUTS.contains(&family) {
                    return Err(format!("Target business workflow must not publish SO enhancement output families: {family}").into());
                }
            }
        }
        if p["subagentRelativePath"]
            .as_str()
            .is_some_and(|s| s.starts_with("assets/agents/loom-skill-enhancement-"))
        {
            return Err("Target business workflow must not invoke SO enhancement subagents".into());
        }
    }
    Ok(())
}

pub(super) fn validate(w: &V) -> Result<()> {
    let nodes = w["nodes"].as_object().ok_or("missing nodes")?;
    // Legacy generic workflows may omit phases altogether. Once a phase is
    // declared, require every state to participate in the same drawing.
    let phases = nodes.values().any(|n| n.get("workflowPhase").is_some());
    for (id, n) in nodes {
        if let Some(bindings) = n["command"]["parameters"]["outputBindings"].as_object() {
            for (target, source) in bindings {
                if source == "$result"
                    && n["outputPath"]
                        .as_str()
                        .is_some_and(|primary| primary != target && covers(primary, target))
                {
                    return Err(format!("SO1000: {id} outputBindings/{target} would create a self-referential result object").into());
                }
            }
        }
        if phases && n["$kind"] == "state" {
            field(n, "workflowPhase")?;
        }
        for (old, new) in [
            ("succeedExpression", "passExpression"),
            ("maxRetry", "maxRetries"),
        ] {
            if n.get(old).is_some() {
                return Err(format!("{id} must migrate {old} to {new}").into());
            }
        }
        if let Some(retries) = n.get("maxRetries")
            && retries.as_u64().is_none()
        {
            return Err(format!("{id} requires nonnegative integer maxRetries").into());
        }
    }
    if w["templateKind"] != "so-governed-target-skill" {
        // Legacy graphs without obligations still have no governance prerequisites.
        if w["validation"]["gates"].is_null()
            && !nodes.values().any(|node| {
                [node, &node["command"]["parameters"]].iter().any(|source| {
                    [
                        "publishesOutputFamilies",
                        "publishesBlockedOutputFamilies",
                        "satisfiesGateIds",
                    ]
                    .iter()
                    .any(|&key| !source[key].is_null())
                })
            })
        {
            return Ok(());
        }
        return analyze(w)?.check();
    }
    identity(w)?;
    for (id, node) in nodes {
        let p = &node["command"]["parameters"];
        if node["stepKind"] == "askUser" {
            if p["ownedInputMode"] != "user"
                || strings(&w["validation"], "declaredUserOwnedFields")
                    .next()
                    .is_none()
            {
                return Err(format!("{id} requires a declared user boundary").into());
            }
            for input in strings(p, "requiredInputs") {
                if strings(&w["validation"], "reservedRuntimeOwnedFields").any(|s| covers(s, input))
                    || !strings(&w["validation"], "declaredUserOwnedFields").any(|s| s == input)
                {
                    return Err(format!("{id} cannot request {input} as user input").into());
                }
            }
        }
        // Older Lua templates turn local steps into host-dispatched waits. Their
        // hostStepKind identifies a local writer, not a user result projection.
        let step = p["hostStepKind"]
            .as_str()
            .or_else(|| node["stepKind"].as_str());
        if !matches!(
            step,
            Some("askUser" | "waitResume" | "modelThink" | "subagentCall" | "mcpCall" | "plan")
        ) {
            continue;
        }
        if (node["outputPath"].is_string() || p["resumeOutputKey"].is_string())
            && p["projectionMode"].is_null()
        {
            if node["outputPath"]
                .as_str()
                .is_some_and(|path| strings(p, "requiredInputs").any(|s| s == path))
                && p["resumeOutputKey"].is_null()
            {
                return Err(format!("SO1000: {id} implicit wrapper projection requires an explicit resumeOutputKey and projectionMode").into());
            }
            return Err(format!("{id} external output requires projectionMode").into());
        }
        if let Some(mode) = p.get("projectionMode")
            && (mode != "canonical" && mode != "legacyNested"
                || mode == "canonical"
                    && node["outputPath"].is_string()
                    && field(p, "resumeOutputKey").is_err())
        {
            return Err(format!(
                "{id} requires a supported projectionMode and explicit resumeOutputKey"
            )
            .into());
        }
        if p["resumeOutputKey"].is_string() && !node["outputPath"].is_string() {
            return Err(format!("{id} resumeOutputKey requires outputPath").into());
        }
    }
    for key in ["gates", "routes"] {
        if w["validation"][key]
            .as_object()
            .is_none_or(|entries| entries.is_empty())
        {
            return Err(format!("governed workflow requires validation.{key}").into());
        }
    }
    let flow = analyze(w)?;
    flow.check()?;
    check_routes(w, &flow)
}

mod dataflow;
pub(super) use dataflow::dataflow_report;
use dataflow::{Flow, analyze};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

fn bound<'a>(node: &'a V, key: &str) -> impl Iterator<Item = &'a str> {
    let declared = &node[key];
    let params = &node["command"]["parameters"];
    if declared.as_array().is_some_and(|a| !a.is_empty()) {
        strings(node, key)
    } else {
        strings(params, key)
    }
}
fn covers(parent: &str, path: &str) -> bool {
    path == parent
        || path
            .strip_prefix(parent)
            .is_some_and(|rest| rest.starts_with('.'))
}

fn non_null(ctx: &V, path: &str) -> bool {
    ctx.get(path)
        .or_else(|| path.split('.').try_fold(ctx, |v, k| v.get(k)))
        .is_some_and(|v| !v.is_null())
}

type Facts<'a> = BTreeSet<&'a str>;
fn updates(node: &V) -> Option<&serde_json::Map<String, V>> {
    let p = &node["command"]["parameters"];
    match node["stepKind"].as_str() {
        Some("stateUpdate" | "memoryWrite") => p["updates"].as_object().or_else(|| p.as_object()),
        _ => None,
    }
}

fn emitter(node: &V) -> &'static str {
    if node["$kind"] == "expr" {
        return "unknown";
    }
    let command = &node["command"];
    let p = &command["parameters"];
    match node["stepKind"].as_str() {
        Some("stateUpdate" | "memoryWrite") => "literalWriter",
        Some("waitResume" | "subagentCall" | "modelThink" | "askUser" | "plan" | "mcpCall") => {
            "externalResult"
        }
        Some("memoryRead") if p.is_object() => "realToolResult",
        Some("artifactEmit") if field(p, "path").is_ok() => "realToolResult",
        Some("memoryRead" | "artifactEmit") => "unknown",

        _ => match command["name"].as_str() {
            Some("noop") => "knownNull",
            Some("echo") if !p["message"].is_null() => "realToolResult",
            Some("write-file") if field(p, "path").is_ok() => "realToolResult",
            Some("workflow.materializeRuntimeCopy") if field(p, "sourceTemplatePath").is_ok() => {
                "realToolResult"
            }
            Some("ls" | "directory.list") => "realToolResult",
            Some(_)
                if matches!(command["kind"].as_str(), Some("commandLine" | "http"))
                    || (p["runtimeCommand"] == "descriptor_owned_mcp_or_cli"
                        && p["mcpFirst"] == true
                        && p["mcpRequired"] != true) =>
            {
                "realToolResult"
            }
            _ => "unknown",
        },
    }
}

fn touched(node: &V) -> impl Iterator<Item = &str> {
    let bindings = node["command"]["parameters"]["outputBindings"].as_object();
    node["outputPath"].as_str().into_iter().chain(
        [updates(node), bindings]
            .into_iter()
            .flatten()
            .flat_map(|m| m.keys().map(String::as_str)),
    )
}

// Known literals must really contain the requested subpath. A runtime
// result can expose a subpath, which is checked again when projected.
fn supplies(node: &V, key: &str, path: &str) -> bool {
    if key == path {
        return true;
    }
    let Some(rest) = path.strip_prefix(key).and_then(|s| s.strip_prefix('.')) else {
        return false;
    };
    if let Some(value) = updates(node).and_then(|m| m.get(key)) {
        return non_null(value, rest);
    }
    let p = &node["command"]["parameters"];
    if let Some(value) = p["outputBindings"].get(key)
        && !value.as_str().is_some_and(|s| s.starts_with('$'))
    {
        return non_null(value, rest);
    }
    if node["command"]["name"] == "echo" && node["outputPath"] == key {
        return non_null(&p["message"], rest);
    }
    true
}

fn writes<'a>(node: &'a V, prior: &Facts<'a>) -> Facts<'a> {
    // Predicate nodes only evaluate a condition. Command metadata cannot turn them into writers.
    if node["$kind"] == "expr" {
        return Facts::new();
    }
    let command = &node["command"];
    let p = &command["parameters"];
    let primary = node["outputPath"]
        .as_str()
        .filter(|path| !path.trim().is_empty());
    let mut output: Facts<'a> = updates(node)
        .into_iter()
        .flatten()
        .filter(|(_, value)| !value.is_null())
        .map(|(k, _)| k.as_str())
        .collect();
    let kind = emitter(node);
    let external = kind == "externalResult";
    let produces = match kind {
        "literalWriter" => {
            primary.is_some_and(|path| output.iter().any(|key| supplies(node, key, path)))
        }
        "realToolResult" | "externalResult" => true,
        _ => false,
    };
    if produces && let Some(path) = primary {
        output.insert(path);
    }
    let payload = |path: &str| {
        external
            && !path.trim().is_empty()
            && strings(p, "requiredInputs")
                .chain(p["resumeOutputKey"].as_str())
                .any(|k| covers(k, path))
    };
    if let Some(bindings) = p["outputBindings"].as_object() {
        // All sources use the same snapshot. Sibling bindings cannot prove one another.
        let own = output.clone();
        for (dest, binding) in bindings {
            let valid = match binding.as_str() {
                None => !binding.is_null(),
                Some("$result") => produces,
                Some(s) if s.starts_with("$payload:") => payload(&s[9..]),
                Some(s) if s.starts_with("$context:") => {
                    let path = &s[9..];
                    !path.trim().is_empty()
                        && (own.iter().any(|key| supplies(node, key, path))
                            || (prior.contains(path)
                                && !primary.is_some_and(|key| covers(key, path))
                                && !updates(node)
                                    .into_iter()
                                    .flatten()
                                    .any(|(k, _)| covers(k, path))))
                }
                Some(s) => !s.trim().is_empty() && !s.starts_with('$'),
            };
            if valid {
                output.insert(dest);
            } else {
                output.remove(dest.as_str());
            }
        }
    }
    output
}

fn families(gate: &V) -> Facts<'_> {
    [
        "requiredOutputFamilies",
        "requiredMachineReadableOutputFamilies",
        "requiredHumanReviewableOutputFamilies",
    ]
    .into_iter()
    .flat_map(|k| strings(gate, k))
    .collect()
}

pub(super) fn gate_families(w: &V) -> BTreeMap<&str, Facts<'_>> {
    w["validation"]["gates"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(id, g)| (id.as_str(), families(g)))
        .collect()
}

#[derive(Default)]
struct Evidence<'a> {
    produced: Facts<'a>,
    available: Facts<'a>,
}

// Only context projections may read entry values. Gate evidence represents
// actual workflow writes and cannot be manufactured by a seeded context.
#[derive(Clone, Default)]
struct Snapshot<'a> {
    writes: Facts<'a>,
    reads: Facts<'a>,
}

impl<'a> Snapshot<'a> {
    fn intersect(&mut self, other: &Self) -> bool {
        let old = self.writes.len() + self.reads.len();
        self.writes.retain(|p| other.writes.contains(p));
        self.reads.retain(|p| other.reads.contains(p));
        old != self.writes.len() + self.reads.len()
    }
    fn apply(&mut self, node: &'a V, produced: &Facts<'a>, read_paths: &Facts<'a>) {
        if node["$kind"] == "expr" {
            return;
        }
        for key in touched(node) {
            let keep = |p: &&str| !covers(key, p) && !covers(p, key);
            self.writes.retain(keep);
            self.reads.retain(keep);
        }
        self.writes.extend(produced);
        self.reads.extend(
            read_paths
                .iter()
                .copied()
                .filter(|path| produced.iter().any(|key| supplies(node, key, path))),
        );
    }
}

// Intersect guarantees at joins and retain the initial edge at the start.
// A back edge must never justify the first pass through a cycle.
fn reachable<'a>(w: &'a V) -> Result<BTreeMap<&'a str, Evidence<'a>>> {
    let nodes = &w["nodes"];
    let start = field(w, "startNodeId")?;
    let graph = nodes.as_object().ok_or("missing nodes")?;
    if !graph.contains_key(start) {
        return Err("missing start state".into());
    }
    // Seed concrete context reads only on entry. Subsequent null writes kill them.
    let read_paths = graph
        .values()
        .flat_map(|n| {
            n["command"]["parameters"]["outputBindings"]
                .as_object()
                .into_iter()
                .flatten()
        })
        .filter_map(|(_, v)| v.as_str()?.strip_prefix("$context:"))
        .collect::<Facts>();
    let initial = Snapshot {
        writes: Facts::new(),
        reads: read_paths
            .iter()
            .copied()
            .filter(|path| non_null(&w["context"], path))
            .collect(),
    };
    let mut pending = VecDeque::from([start]);
    let mut before = BTreeMap::from([(start, initial)]);
    let mut transitions = BTreeMap::new();
    while let Some(id) = pending.pop_front() {
        let incoming = before[id].clone();
        let mut visit = |next: &str, paths: Snapshot<'a>| {
            let Some((target, _)) = nodes.as_object().and_then(|n| n.get_key_value(next)) else {
                return;
            };
            let target = target.as_str();
            if let Some(previous) = before.get_mut(target) {
                if !previous.intersect(&paths) {
                    return;
                }
            } else {
                before.insert(target, paths);
            }
            pending.push_back(target);
        };
        for group in nodes[id]["groups"].as_array().into_iter().flatten() {
            let mut joined = incoming.clone();
            let mut common: Option<Snapshot<'a>> = None;
            // whenAllPass waits for eligible branches only. A guarded writer
            // can be skipped if a sibling has a different guard.
            let mut guards =
                strings(group, "transitionIds").map(|id| &nodes[id]["guardExpression"]);
            let first = guards.next();
            let same_guard = guards.all(|guard| Some(guard) == first);

            for tid in strings(group, "transitionIds") {
                let node = &nodes[tid];
                let produced = writes(node, &incoming.reads);
                let mut available = incoming.clone();
                available.apply(node, &produced, &read_paths);
                if group["strategy"] == "whenAllPass" {
                    if same_guard || node["guardExpression"]["source"] == "return (true) == true" {
                        joined.apply(node, &produced, &read_paths);
                    } else {
                        // Optional writes may invalidate old values but cannot prove new ones.
                        joined.apply(node, &Facts::new(), &read_paths);
                    }
                }
                if group["strategy"] == "whenExpression" {
                    if let Some(shared) = common.as_mut() {
                        shared.intersect(&available);
                    } else {
                        common = Some(available.clone());
                    }
                }
                if group["joinTargetStateId"].is_null()
                    && let Some(target) = node["targetNodeId"].as_str()
                {
                    visit(target, available.clone());
                }
                transitions.insert(
                    tid,
                    Evidence {
                        produced,
                        available: available.writes,
                    },
                );
            }
            if let Some(target) = group["joinTargetStateId"].as_str() {
                visit(target, common.unwrap_or(joined));
            }
            if let Some(target) = group["timeoutTransition"]["targetNodeId"].as_str() {
                visit(target, incoming.clone());
            }
            for key in [
                "errorHandlingTargetStateId",
                "timeoutTargetStateId",
                "noPassTargetStateId",
            ] {
                if let Some(target) = group[key].as_str() {
                    visit(target, incoming.clone());
                }
            }
        }
    }
    Ok(transitions)
}

fn check_routes(w: &V, flow: &Flow<'_>) -> Result<()> {
    let live = &flow.live;
    let validation = &w["validation"];
    let gates = &flow.gates;
    let routes = validation["routes"]
        .as_object()
        .ok_or("missing validation.routes")?;
    for id in live.keys() {
        let node = &w["nodes"][id];
        let blocked = bound(node, "blockedRoutes").next().is_some();
        let terminal = bound(node, "terminalRoutes").next().is_some();
        if blocked
            && node["stepKind"] != "waitResume"
            && node["command"]["parameters"]["ownedInputMode"] != "runtime"
        {
            return Err(format!("{id} blocked route requires a runtime boundary").into());
        }
        if !blocked
            && bound(node, "publishesBlockedOutputFamilies")
                .next()
                .is_some()
        {
            return Err(format!("{id} must declare blockedRoutes for blocked outputs").into());
        }
        if node["targetNodeId"] == w["endNodeId"] && !terminal {
            return Err(format!("{id} Done path requires a terminal route").into());
        }

        for (key, required) in [
            ("terminalRoutes", "requiredTerminalGateIds"),
            ("blockedRoutes", "requiredBlockedGateIds"),
        ] {
            for route in bound(node, key) {
                let profile = routes
                    .get(route)
                    .ok_or_else(|| format!("unknown route {route}"))?;
                if !strings(profile, required)
                    .any(|g| bound(node, "satisfiesGateIds").any(|s| s == g))
                {
                    return Err(format!("{id} route {route} missing {required}").into());
                }
            }
        }
    }
    for (route, profile) in routes {
        if let Some(duplicate) = strings(profile, "requiredBlockedGateIds")
            .find(|id| strings(profile, "requiredTerminalGateIds").any(|terminal| terminal == *id))
        {
            return Err(format!(
                "{route} cannot reuse {duplicate}, declare a dedicated blocked gate"
            )
            .into());
        }
        if strings(profile, "requiredTerminalGateIds").next().is_none() {
            return Err(format!("{route} has no required terminal gates").into());
        }
        for (key, required) in [
            ("terminalRoutes", "requiredTerminalGateIds"),
            ("blockedRoutes", "requiredBlockedGateIds"),
        ] {
            for gate in strings(profile, required) {
                let mut matched = false;
                for tid in live.keys() {
                    let n = &w["nodes"][tid];
                    if !bound(n, "satisfiesGateIds").any(|s| s == gate) {
                        continue;
                    }
                    let applies = bound(n, key).any(|r| r == route);
                    if applies && key == "blockedRoutes" {
                        for family in gates.get(gate).into_iter().flatten() {
                            if !bound(n, "publishesBlockedOutputFamilies").any(|s| s == *family) {
                                return Err(format!(
                                    "SO3000: {tid} missing blocked output {family}"
                                )
                                .into());
                            }
                        }
                    }
                    if applies {
                        matched = true;
                    }
                    if key == "blockedRoutes" && !applies {
                        return Err(format!(
                            "blocked gate {gate} reused on {tid}, declare a dedicated blocked gate"
                        )
                        .into());
                    }
                }
                if !matched {
                    return Err(
                        format!("missing reachable {key} publisher for {route}/{gate}").into(),
                    );
                }
            }
        }
    }

    Ok(())
}

/// Pre-capability graphs selected the host defaults. An explicit declaration
/// narrows those defaults and is checked on every predicate before execution.
pub(super) fn capabilities(binding: &V, source: &str, location: &str) -> Result<()> {
    if let Some(declared) = binding.get("requiredExpressionCapabilities") {
        let list=declared.as_array().filter(|items|items.iter().all(V::is_string))
            .ok_or("LOOM.LUA.CAPABILITY.INVALID: requiredExpressionCapabilities must be a list of strings")?;
        // Older native builders emitted [] as the default for both context
        // accessors. A nonempty allowlist is always authoritative.
        if list.is_empty() {
            return Ok(());
        }
        for needed in techne_loom_script_engine::context_capabilities(source) {
            if !list.iter().any(|v| v == needed) {
                return Err(
                    format!("LOOM.LUA.CAPABILITY.REQUIRED_MISSING: {location}: {needed}").into(),
                );
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod dataflow_tests;
#[cfg(test)]
pub(crate) mod tests;
