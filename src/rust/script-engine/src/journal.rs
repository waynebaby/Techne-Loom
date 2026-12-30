//! Persistence decisions operate on facts only. The ledger and IO remain host-specific.
use serde_json::{Value, json};
pub const MAX_ID_BYTES: usize = 128;
const ALPHABET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-";

pub fn valid_operation(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_BYTES
        && id.bytes().all(|b| ALPHABET.as_bytes().contains(&b))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Replay {
    Conflict,
    InDoubt,
    Invalid,
    Reuse,
}

pub fn replay(matches: bool, started: bool, completed: bool, has_result: bool) -> Replay {
    if !matches {
        Replay::Conflict
    } else if started {
        Replay::InDoubt
    } else if completed && has_result {
        Replay::Reuse
    } else {
        Replay::Invalid
    }
}

pub fn catalog_v1() -> Value {
    json!({"maxIdBytes":MAX_ID_BYTES,"alphabet":ALPHABET,
        "replay": (0..16).map(|m|format!("{:?}",replay(m&1!=0,m&2!=0,m&4!=0,m&8!=0))).collect::<Vec<_>>()})
}

#[test]
fn operation_id_and_replay_never_repeat_uncertain_writes() {
    assert!(valid_operation(&"0".repeat(128)));
    assert!(valid_operation("update_42.T-9"));
    for invalid in ["", "a/b", "工", "1\n", &"a".repeat(129)] {
        assert!(!valid_operation(invalid));
    }
    assert_eq!(replay(false, false, true, true), Replay::Conflict);
    assert_eq!(replay(true, true, false, false), Replay::InDoubt);
    assert_eq!(replay(true, false, true, false), Replay::Invalid);
    assert_eq!(replay(true, false, true, true), Replay::Reuse);
}

// Compare the request envelope structurally. Only omission of optional protocol
// members is equivalent to null. Explicit null inside caller data remains data.
pub fn same_request(a: &Value, b: &Value) -> bool {
    fn fields(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
        v.as_object().into_iter().flatten().filter(|(key, value)| {
            !value.is_null()
                || !matches!(
                    key.as_str(),
                    "context" | "askId" | "offline" | "result" | "correlationKey"
                )
        })
    }
    a.is_object() && b.is_object() && fields(a).eq(fields(b))
}

#[test]
fn request_object_order_is_irrelevant_but_array_order_is_significant() {
    let first = json!({"z":{"b":2,"a":1},"items":["first",2]});
    assert!(same_request(
        &first,
        &json!({"items":["first",2],"z":{"a":1,"b":2}})
    ));
    assert!(!same_request(
        &first,
        &json!({"items":[2,"first"],"z":{"a":1,"b":2}})
    ));
}

#[test]
fn optional_null_members_do_not_change_operation_identity() {
    for key in ["correlationKey", "context", "askId", "offline", "result"] {
        let original = json!({"transitionId":"plan"});
        let mut request = original.clone();
        request[key] = Value::Null;
        assert!(same_request(&original, &request) && same_request(&request, &original));
    }
}

#[test]
fn empty_containers_and_explicit_context_nulls_have_distinct_identities() {
    let requests = [
        json!({}),
        json!({"context":{}}),
        json!({"context":[]}),
        json!({"context":{"key":null}}),
        json!({"context":[null]}),
    ];
    for (i, a) in requests.iter().enumerate() {
        for (j, b) in requests.iter().enumerate() {
            assert_eq!(same_request(a, b), i == j);
        }
    }
}

#[test]
fn malformed_or_unrecognized_envelope_fields_are_not_replay_aliases() {
    for value in [json!({"extra":null}), json!(false), Value::Null, json!([])] {
        assert!(!same_request(&json!({}), &value));
    }
}
