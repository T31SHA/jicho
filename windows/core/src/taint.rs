//! Per-session tracking for content that came from remote or download sources.
use std::collections::HashMap;

/// Returns whether a completed tool call introduces untrusted content.
/// `command` is the tool input (used to detect shell downloads).
pub fn classifies_as_untrusted(tool: &str, command: &str) -> bool {
    let lower_tool = tool.to_ascii_lowercase();
    let remote_reader = matches!(tool, "WebFetch" | "WebSearch" | "Fetch" | "read_url")
        || lower_tool.starts_with("browser_")
        || (lower_tool.starts_with("mcp__") && ["fetch", "browser", "search"].iter().any(|s| lower_tool.contains(s)));
    if remote_reader { return true; }
    let lower = command.to_ascii_lowercase();
    ["curl", "wget", "invoke-webrequest", "iwr", "git clone", "git pull"]
        .iter().any(|needle| lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').any(|word| word == *needle)
            || lower.contains(needle))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaintReason {
    pub tool: String,
    pub excerpt: String,
}

#[derive(Default, Debug)]
pub struct TaintTracker {
    sessions: HashMap<String, TaintReason>,
}

impl TaintTracker {
    pub fn new() -> Self { Self::default() }

    /// Record a completed tool call; first taint reason remains stable for the turn.
    pub fn record_completed(&mut self, session_id: &str, tool: &str, command: &str, excerpt: &str) -> bool {
        if !classifies_as_untrusted(tool, command) { return false; }
        self.sessions.entry(session_id.to_string()).or_insert_with(|| TaintReason {
            tool: tool.to_string(), excerpt: short_excerpt(if excerpt.is_empty() { command } else { excerpt }),
        });
        true
    }

    pub fn is_tainted(&self, session_id: &str) -> bool { self.sessions.contains_key(session_id) }
    pub fn reason(&self, session_id: &str) -> Option<&TaintReason> { self.sessions.get(session_id) }
    pub fn clear(&mut self, session_id: &str) { self.sessions.remove(session_id); }
}

fn short_excerpt(value: &str) -> String {
    let clean = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = clean.chars();
    let excerpt: String = chars.by_ref().take(160).collect();
    if chars.next().is_some() { format!("{excerpt}…") } else { excerpt }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifier_table() {
        for (tool, command, expected) in [
            ("WebFetch", "", true), ("WebSearch", "", true), ("Fetch", "", true),
            ("browser_open", "", true), ("mcp__x__fetch_page", "", true),
            ("mcp__x__browser", "", true), ("mcp__x__search", "", true), ("read_url", "", true),
            ("Bash", "curl https://x", true), ("Shell", "wget x", true),
            ("PowerShell", "Invoke-WebRequest https://x", true), ("PowerShell", "iwr https://x", true),
            ("Bash", "git clone https://x", true), ("Bash", "git pull origin", true),
            ("Read", "notes.txt", false), ("Bash", "git status", false), ("mcp__x__write", "", false),
        ] { assert_eq!(classifies_as_untrusted(tool, command), expected, "{tool}: {command}"); }
    }

    #[test]
    fn taint_is_sticky_per_session_and_clearable() {
        let mut tracker = TaintTracker::new();
        tracker.record_completed("a", "WebFetch", "", "remote text");
        assert!(tracker.is_tainted("a"));
        assert!(!tracker.is_tainted("b"));
        assert_eq!(tracker.reason("a").unwrap().tool, "WebFetch");
        tracker.clear("a");
        assert!(!tracker.is_tainted("a"));
    }
}
