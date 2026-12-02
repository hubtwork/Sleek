//! Decode only the public Codex hook envelope; never retain its payload.
use serde::Deserialize;
use std::io::Read;

const MAX_CALLBACK_BYTES: u64 = 512 * 1024;

#[derive(Deserialize)]
struct Hook<'a> {
    hook_event_name: &'a str,
    tool_name: &'a str,
}

/// This is a classification of an input envelope, not authentication of its origin.
pub fn is_bash_completion(reader: impl Read) -> bool {
    let mut bounded = Vec::new();
    if reader
        .take(MAX_CALLBACK_BYTES + 1)
        .read_to_end(&mut bounded)
        .is_err()
        || bounded.len() as u64 > MAX_CALLBACK_BYTES
    {
        return false;
    }
    serde_json::from_slice::<Hook<'_>>(&bounded)
        .is_ok_and(|hook| hook.hook_event_name == "PostToolUse" && hook.tool_name == "Bash")
}
