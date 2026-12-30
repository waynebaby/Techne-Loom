//! Pure decisions. Both hosts supply facts and apply the selected action to their own model.
//! Build the finite .NET dispatch tables by evaluating the same functions as the Rust host.
use serde_json::{Value, json};
use std::cmp::Ordering;

pub fn gate_fact(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(true) => "true",
        Value::Bool(false) => "false",
        Value::Number(_) => "number",
        Value::String(s) if !s.trim().is_empty() => "string",
        Value::Array(a) if !a.is_empty() => "array",
        Value::Object(o) if !o.is_empty() => "object",
        _ => "empty",
    }
}

fn accepts(fact: &str, rule: &str) -> bool {
    match rule.trim() {
        "present" => fact != "null",
        "booleanTrue" => fact == "true",
        "nonEmptyString" => fact == "string",
        "nonEmptyArray" => fact == "array",
        "nonEmptyObject" => fact == "object",
        _ => !matches!(fact, "null" | "empty"),
    }
}

pub fn meaningful(value: &Value, semantics: Option<&str>) -> bool {
    accepts(gate_fact(value), semantics.unwrap_or_default())
}

pub fn tick(status: &str, terminal: bool, pending: bool) -> &'static str {
    match status {
        "readyToStart" => "start",
        "failed" | "succeeded" | "drafting" => "stop",
        "waitingExternal" if pending => "wait",
        "running" | "waitingExternal" if terminal => "finish",
        "running" | "waitingExternal" => "select",
        _ => "stop",
    }
}

pub fn retry(previous: u64, limit: u64) -> bool {
    retry_order(previous.cmp(&limit))
}
fn retry_order(order: Ordering) -> bool {
    order == Ordering::Less
}
pub fn expired(now: u64, deadline: u64) -> bool {
    expiration_order(now.cmp(&deadline))
}
fn expiration_order(order: Ordering) -> bool {
    order != Ordering::Less
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Outcome {
    Wait,
    Winner,
    Join,
    NoPass,
    Error,
    Evaluate,
}

/// A failed attempt must not win a response race. An earlier error doesn't prevent
/// a later passing branch winning an any-pass group.
pub fn join(
    strategy: &str,
    complete: bool,
    passed: bool,
    all_passed: bool,
    error: bool,
    current_error: bool,
) -> Outcome {
    use Outcome::*;
    match strategy {
        "whenAnyResponse" if !current_error => Winner,
        "whenAnyPass" if !current_error && passed => Winner,
        _ if error || current_error => {
            if complete {
                Error
            } else {
                Wait
            }
        }
        "whenExpression" => Evaluate,
        _ if !complete => Wait,
        "whenAllPass" if all_passed => Join,
        "whenAllPass" | "whenAnyPass" => NoPass,
        _ => Error,
    }
}

pub fn expression(complete: bool, result: Option<bool>) -> Outcome {
    match result {
        Some(true) => Outcome::Join,
        _ if !complete => Outcome::Wait,
        None => Outcome::Error,
        Some(false) => Outcome::NoPass,
    }
}

pub fn catalog_v1() -> Value {
    let mut gates = json!({});
    for rule in [
        "default",
        "present",
        "booleanTrue",
        "nonEmptyString",
        "nonEmptyArray",
        "nonEmptyObject",
    ] {
        for fact in [
            "null", "true", "false", "number", "string", "array", "object", "empty",
        ] {
            gates[rule][fact] = json!(accepts(fact, rule));
        }
    }
    let mut ticks = json!({});
    for state in [
        "readyToStart",
        "drafting",
        "running",
        "waitingExternal",
        "failed",
        "succeeded",
    ] {
        ticks[state] = json!(
            (0..4)
                .map(|m| tick(state, m & 1 != 0, m & 2 != 0))
                .collect::<Vec<_>>()
        );
    }
    let mut fanout = json!({});
    for s in [
        "whenAnyResponse",
        "whenAnyPass",
        "whenAllPass",
        "whenExpression",
    ] {
        fanout[s] = json!(
            (0..32)
                .map(|m| format!(
                    "{:?}",
                    join(
                        s,
                        m & 1 != 0,
                        m & 2 != 0,
                        m & 4 != 0,
                        m & 8 != 0,
                        m & 16 != 0
                    )
                ))
                .collect::<Vec<_>>()
        );
    }
    let order = [Ordering::Less, Ordering::Equal, Ordering::Greater];
    json!({"gates":gates,"ticks":ticks,"fanout":fanout,
        "retry":order.map(retry_order),"expired":order.map(expiration_order),
        "expression":([false,true].map(|all|[None,Some(false),Some(true)].map(|result|format!("{:?}",expression(all,result)))))})
}

#[cfg(test)]
mod tests {
    use super::*;
    use Outcome::*;
    #[test]
    fn typed_gate_rules_preserve_false_and_reject_coercion() {
        for v in [json!(false), json!(0), json!("true"), json!({}), json!([])] {
            assert!(meaningful(&v, Some("present")));
            assert!(!meaningful(&v, Some("booleanTrue")));
        }
        assert!(meaningful(&json!(false), None));
        assert!(meaningful(&json!(true), Some("booleanTrue")));
        assert!(!meaningful(&json!({"key":1}), Some("nonEmptyArray")));
        assert!(!meaningful(&json!(" "), None));
        assert!(!meaningful(&Value::Null, Some("present")));
    }
    #[test]
    fn stops_before_dispatch_or_expiration_and_respects_retry_limit() {
        assert_eq!(tick("waitingExternal", true, true), "wait");
        assert_eq!(tick("failed", true, false), "stop");
        assert_eq!(tick("readyToStart", false, false), "start");
        assert_eq!(tick("running", true, false), "finish");
        assert!(!expired(99, 100));
        assert!(expired(100, 100));
        assert!(retry(1, 2));
        assert!(!retry(2, 2));
        assert!(!retry(0, 0));
    }
    #[test]
    fn fanout_includes_partial_failure_late_pass_and_failed_expression() {
        assert_eq!(
            join("whenAnyResponse", false, false, false, false, false),
            Winner
        );
        assert_eq!(
            join("whenAnyResponse", false, false, false, true, true),
            Wait
        );
        assert_eq!(join("whenAnyPass", true, true, false, true, false), Winner);
        assert_eq!(join("whenAllPass", false, true, false, false, false), Wait);
        assert_eq!(join("whenAllPass", true, true, false, false, false), NoPass);
        assert_eq!(join("whenAllPass", true, true, true, false, false), Join);
        assert_eq!(
            join("whenExpression", true, true, false, true, false),
            Error
        );
        assert_eq!(expression(false, None), Wait);
        assert_eq!(expression(true, None), Error);
        assert_eq!(expression(false, Some(true)), Join);
    }
}
