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
