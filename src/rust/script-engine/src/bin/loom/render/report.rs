use super::*;
use std::fmt::Write as _;

fn text(value: &Value) -> String {
    match value {
        Value::Null => "Not declared".into(),
        Value::String(s) => s.clone(),
        Value::Array(xs) => xs.iter().map(text).collect::<Vec<_>>().join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k}={}", text(v)))
            .collect::<Vec<_>>()
            .join(", "),
        _ => value.to_string(),
    }
}
fn row(html: &mut String, label: &str, value: &Value) {
    write!(
        html,
        "<dt>{}</dt><dd>{}</dd>",
        html_escape(label),
        html_escape(&text(value))
    )
    .unwrap();
}
fn diagnostic(html: &mut String, v: &Value) {
    for (label, key) in [
        ("Category", "category"),
        ("Blocked by", "blockedBy"),
        ("Info", "message"),
        ("Suggested fix", "suggestedFix"),
        ("Code", "code"),
        ("Field", "field"),
    ] {
        let value = match key {
            "blockedBy" => v.get(key).unwrap_or(&v["blocked_by"]),
            "suggestedFix" => v.get(key).unwrap_or(&v["suggested_fix"]),
            _ => &v[key],
        };
        if !value.is_null() {
            row(html, label, value);
        }
    }
    if let Some(id) = v["gateId"].as_str() {
        row(html, "Owner", &json!(format!("gate={id}")))
    }
    if let Some(span) = v.get("sourceSpan").or(v.get("source_span")) {
        row(
            html,
            "Source span",
            &json!(format!(
                "{}:{}-{}:{}",
                span["startLine"], span["startColumn"], span["endLine"], span["endColumn"]
            )),
        );
    }
    if let Some(expr) = v.get("expressionFeedback").or(v.get("expression_feedback")) {
        diagnostic(html, expr)
    }
    if v["truncated"] == true {
        html.push_str("<dt>Nested expression diagnostics are truncated</dt>");
    }
    for nested in v["diagnostics"].as_array().into_iter().flatten() {
        diagnostic(html, nested)
    }
}
pub(super) fn audit(w: &Value, report: &Value, analysis: &Value) -> String {
    let mut html =
        String::from("<h2>Compile Audit / <span lang=\"zh-CN\">编译审计</span></h2><dl>");
    row(&mut html, "Workflow SHA-256", &report["workflow_hash"]);
    row(&mut html, "Runtime identity", &report["runtime_identity"]);
    row(&mut html, "Runtime version", &report["runtime_version"]);
    row(&mut html, "Case", &w["caseId"]);
    row(&mut html, "Run", &w["runId"]);
    html.push_str("</dl><h3>Diagnostics / <span lang=\"zh-CN\">诊断</span></h3><dl>");
    row(&mut html, "Info", &report["counts"]);
    if report["truncated"] == true {
        html.push_str("<dt>Incomplete diagnostic detail</dt>");
    }
    for item in report["diagnostics"].as_array().into_iter().flatten() {
        diagnostic(&mut html, item);
    }
    html.push_str("</dl><h3>Dataflow evidence</h3><dl>");
    for (label, key) in [
        ("Step-kind counts", "stepKindCounts"),
        ("Requested input fields", "requestedInputFields"),
        ("Published output families", "publishedOutputFamilies"),
        ("Analyzer control-risk flag", "hasTuringCompleteControlRisk"),
        ("Declared ownership", "declaredUserOwnedFields"),
        ("Runtime ownership", "reservedRuntimeOwnedFields"),
        ("Branches", "branches"),
    ] {
        row(&mut html, label, &analysis[key]);
    }
    html.push_str("</dl><h3>Projection and resume contract</h3>");
    for t in analysis["dataflow"]["transitions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        html.push_str("<details><summary>");
        html.push_str(&html_escape(&text(&t["transitionId"])));
        html.push_str("</summary><dl>");
        for (label, key) in [
            ("Input paths", "inputPaths"),
            ("Payload paths", "payloadPaths"),
            ("Produced context paths", "producedContextPaths"),
            ("Published output families", "publishedOutputFamilies"),
            ("Unresolved output families", "unresolvedOutputFamilies"),
            ("Satisfied gates", "satisfiedGateIds"),
            ("Dataflow route names", "routeNames"),
        ] {
            row(&mut html, label, &t[key]);
        }
        if let Some(id) = t["transitionId"].as_str() {
            row(
                &mut html,
                "Terminal routes",
                &w["nodes"][id]["terminalRoutes"],
            );
            row(
                &mut html,
                "Blocked routes",
                &w["nodes"][id]["blockedRoutes"],
            );
        }
        html.push_str("</dl></details>");
    }
    html.push_str("<h3>Gates and routes</h3><dl>");
    for (id, g) in w["validation"]["gates"].as_object().into_iter().flatten() {
        row(&mut html, id, &g["description"]);
        let expr = &g["passExpression"];
        row(&mut html, "Predicate", &expr["source"]);
        row(
            &mut html,
            "Expression contract",
            &json!({"kind":expr["kind"].as_str().unwrap_or("predicate"),"entryPoint":expr["entryPoint"],"resultType":expr["resultType"].as_str().unwrap_or("bool")}),
        );
        for (label, key) in [
            (
                "Human-reviewable outputs",
                "requiredHumanReviewableOutputFamilies",
            ),
            (
                "Machine-readable outputs",
                "requiredMachineReadableOutputFamilies",
            ),
            ("Output families", "requiredOutputFamilies"),
            ("Value semantics", "valueSemantics"),
            ("Binding", "instanceBinding"),
        ] {
            row(&mut html, label, &g[key]);
        }
        let guidance = &g["failureGuidance"];
        row(&mut html, "Next action", &guidance["nextAction"]);
        for reference in guidance["evidenceReferences"]
            .as_array()
            .into_iter()
            .flatten()
        {
            row(
                &mut html,
                "Reference",
                &json!(format!(
                    "{}:{}-{} {}",
                    text(&reference["path"]),
                    reference["startLine"],
                    reference["endLine"],
                    text(&reference["quote"])
                )),
            );
        }
    }
    for (id, route) in w["validation"]["routes"].as_object().into_iter().flatten() {
        row(&mut html, id, &route["description"]);
        row(
            &mut html,
            "Terminal gates",
            &route["requiredTerminalGateIds"],
        );
        row(&mut html, "Blocked gates", &route["requiredBlockedGateIds"]);
    }
    html.push_str("</dl>");
    html
}
