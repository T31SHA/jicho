//! Hook lines in, a session phase out.
//!
//! A line without `v`, or with `v: 1`, is the hook payload the island already
//! understands. `v: 2` is the same payload plus the process that sent it.
//! The phase comes from [`crate::reduce`]. This module does not read a socket.

use serde_json::{json, Value};

use crate::events::{reduce, Kind, Phase};

/// What one hook line is. `V1` is passed through unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum Ingest {
    /// Not a hook object.
    Ignore,
    /// The existing payload. `phase` is where that session is after this event.
    Event { payload: Value, phase: Phase, version: u16 },
}

#[derive(Default)]
pub struct Sessions {
    phase: std::collections::HashMap<String, Phase>,
}

impl Sessions {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply one hook line. Unknown events do not move the phase.
    pub fn apply(&mut self, line: &Value) -> Ingest {
        let Some(obj) = line.as_object() else { return Ingest::Ignore };
        let version = match obj.get("v").and_then(Value::as_u64) {
            None => 1,
            Some(1) => 1,
            Some(2) => 2,
            Some(_) => return Ingest::Ignore,
        };
        let name = obj.get("hook_event_name").and_then(Value::as_str).unwrap_or("");
        let session = obj.get("session_id").and_then(Value::as_str).unwrap_or("").to_string();
        let kind = kind_of(name);
        let current = self.phase.get(&session).copied().unwrap_or(Phase::Idle);
        let phase = match kind {
            Some(kind) => {
                let next = reduce(current, kind);
                if !session.is_empty() {
                    self.phase.insert(session, next);
                }
                next
            }
            None => current,
        };
        let mut payload = line.clone();
        if version == 2 {
            // Keep only the source fields the card is allowed to show.
            if let Some(object) = payload.as_object_mut() {
                for key in ["pid", "ppid"] {
                    if !object.get(key).map(Value::is_number).unwrap_or(false) {
                        object.remove(key);
                    }
                }
                if !object.get("exe").map(Value::is_string).unwrap_or(false) {
                    object.remove("exe");
                }
            }
        }
        payload["jicho_phase"] = json!(phase_name(phase));
        Ingest::Event { payload, phase, version }
    }
}

fn kind_of(name: &str) -> Option<Kind> {
    Some(match name {
        "SessionStart" | "sessionStart" | "startup" => Kind::SessionStarted,
        "SessionEnd" | "sessionEnd" | "exit" => Kind::SessionEnded,
        "UserPromptSubmit" | "userPromptSubmitted" | "BeforeAgent" | "PreInvocation" | "beforeSubmitPrompt" => {
            Kind::PromptSubmitted
        }
        "PreToolUse" | "preToolUse" | "BeforeTool" => Kind::ToolStarted,
        "PostToolUse" | "postToolUse" | "AfterTool" | "PostInvocation" => Kind::ToolFinished,
        "PermissionRequest" | "permissionRequest" => Kind::ApprovalRequested,
        "Stop" | "agentStop" | "AfterAgent" => Kind::TurnStopped,
        "StopFailure" => Kind::Failed,
        "Notification" | "notification" => Kind::Notification,
        _ => return None,
    })
}

fn phase_name(phase: Phase) -> &'static str {
    match phase {
        Phase::Idle => "idle",
        Phase::Working => "working",
        Phase::AwaitingApproval => "awaiting_approval",
        Phase::Question => "question",
        Phase::Done => "done",
        Phase::Failed => "failed",
        Phase::Offline => "offline",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_v1_line_keeps_its_fields_and_moves_the_session() {
        let mut sessions = Sessions::new();
        let line = json!({"hook_event_name": "UserPromptSubmit", "session_id": "s1", "prompt": "hi"});
        let Ingest::Event { payload, phase, version } = sessions.apply(&line) else { panic!("event") };
        assert_eq!(version, 1);
        assert_eq!(phase, Phase::Working);
        assert_eq!(payload["prompt"], "hi");
        assert_eq!(payload["jicho_phase"], "working");
        let again = sessions.apply(&json!({"hook_event_name": "PermissionRequest", "session_id": "s1"}));
        let Ingest::Event { phase, .. } = again else { panic!("event") };
        assert_eq!(phase, Phase::AwaitingApproval);
    }

    #[test]
    fn v2_keeps_a_real_source_and_drops_a_bad_one() {
        let mut sessions = Sessions::new();
        let line = json!({
            "v": 2, "hook_event_name": "PreToolUse", "session_id": "s",
            "pid": 42, "ppid": 7, "exe": "/usr/bin/claude", "junk": true
        });
        let Ingest::Event { payload, version, .. } = sessions.apply(&line) else { panic!("event") };
        assert_eq!(version, 2);
        assert_eq!(payload["pid"], 42);
        assert_eq!(payload["exe"], "/usr/bin/claude");
        assert_eq!(payload["junk"], true);
        let bad = sessions.apply(&json!({"v": 2, "hook_event_name": "Stop", "session_id": "s", "pid": "nope", "exe": 1}));
        let Ingest::Event { payload, phase, .. } = bad else { panic!("event") };
        assert!(payload.get("pid").is_none());
        assert!(payload.get("exe").is_none());
        assert_eq!(phase, Phase::Done);
    }

    #[test]
    fn an_unknown_version_is_ignored_and_two_sessions_do_not_share_a_phase() {
        let mut sessions = Sessions::new();
        assert_eq!(sessions.apply(&json!({"v": 9, "hook_event_name": "Stop"})), Ingest::Ignore);
        assert_eq!(sessions.apply(&json!([1, 2])), Ingest::Ignore);
        sessions.apply(&json!({"hook_event_name": "Stop", "session_id": "a"}));
        let Ingest::Event { phase, .. } = sessions.apply(&json!({"hook_event_name": "SessionStart", "session_id": "b"})) else {
            panic!("event")
        };
        assert_eq!(phase, Phase::Working);
    }
}
