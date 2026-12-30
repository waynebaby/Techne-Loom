use super::*;

/// A complete branch and rework example for both native hosts. The script
/// builder and the JSON demonstration are generated from this same graph.
pub(super) fn build(binding: &str, root: &Path) -> V {
    let mut w = example(binding);
    w["validation"] = json!({"gates":{"gate.final":{"passExpression":{"source":"return (true) == true"}}},"routes":{},"declaredUserOwnedFields":[],"reservedRuntimeOwnedFields":[]});
    let nodes = &mut w["nodes"];
    nodes["state.done"]["workflowPhase"] = json!("10 Complete");
    // Preserve the default, non-interactive smoke run. A designer can
    // enable the full example by editing just this first guard.
    nodes["state.start"]["groups"][0]["transitionIds"] =
        json!(["transition.full_example", "transition.check"]);
    nodes["transition.full_example"] = json!({"$kind":"expr","id":"transition.full_example","name":"Run the interactive example","description":"Change the guard to return (true) == true to enable the interactive review.","targetNodeId":"state.load","stepKind":"conditionBranch","guardExpression":{"source":"return (false) == true"},"passExpression":{"source":"return (true) == true"}});
    for (state, phase, action, kind, target, params) in [
        (
            "load",
            "02 Read",
            "memory_read",
            "memoryRead",
            "prepare",
            json!({"keys":["objective"]}),
        ),
        (
            "prepare",
            "03 Prepare",
            "state_update",
            "stateUpdate",
            "draft",
            json!({"updates":{"prepared":true}}),
        ),
        (
            "draft",
            "04 Draft",
            "model_think",
            "modelThink",
            "save",
            json!({"resumeOutputKey":"draft"}),
        ),
        (
            "save",
            "05 Save",
            "memory_write",
            "memoryWrite",
            "wait",
            json!({"updates":{"reviewed":true}}),
        ),
        (
            "wait",
            "06 Review request",
            "wait_resume",
            "waitResume",
            "review",
            json!({"resumeOutputKey":"approval"}),
        ),
        (
            "review",
            "07 Review",
            "approve",
            "conditionBranch",
            "artifact",
            json!({}),
        ),
        (
            "rework",
            "08 Revision",
            "reset_rework",
            "stateUpdate",
            "draft",
            json!({"updates":{"reviewed":false}}),
        ),
        (
            "artifact",
            "09 Publish",
            "artifact_emit",
            "artifactEmit",
            "done",
            json!({"path":root.join("completion.txt"),"content":"Review complete."}),
        ),
    ] {
        let sid = format!("state.{state}");
        let tid = format!("transition.{action}");
        nodes[&sid] = json!({"$kind":"state","id":sid,"name":phase,"workflowPhase":phase,"groups":[{"id":format!("group.{state}"),"strategy":"firstPass","transitionIds":[tid]}]});
        let mut transition = json!({"$kind":"command","id":tid,"stepKind":kind,"targetNodeId":format!("state.{target}"),"name":action,
            "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"}});
        if kind == "conditionBranch" {
            transition["$kind"] = json!("expr");
        } else {
            transition["command"] = json!({"kind":"tool","name":action,"parameters":params});
        }
        nodes[&tid] = transition;
    }
    nodes["state.review"]["groups"][0] = json!({"id":"group.condition","strategy":"firstPass","transitionIds":["transition.approve","transition.rework"]});
    nodes["transition.rework"] = json!({"$kind":"expr","id":"transition.rework","stepKind":"conditionBranch","targetNodeId":"state.rework","name":"Rework","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"}});
    w
}
pub(super) fn contract() -> V {
    let fields=[("objective","string","caller"),("prepared","boolean","agent"),("reviewed","boolean","agent"),("draft","object","agent"),("approval","object","runtime"),("completion_manifest","string","agent")].map(|(path,ty,owner)|json!({"path":path,"type":ty,"owner":owner,"nullable":true,"description":format!("Demonstration {path} value.")}));
    json!({"name":"workflow-schema-demo","inputs":{},"outputs":{},"default_assumptions":{},"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":fields}})
}
