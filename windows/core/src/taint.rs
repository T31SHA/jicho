//! Per-session tracking for content that came from remote or download sources.
use std::collections::HashMap;

/// Detects common credentials in text without retaining or returning the secret.
pub fn detect_secret(payload: &str) -> Option<&'static str> {
    if payload.contains("-----BEGIN ") && payload.contains("PRIVATE KEY-----") {
        return Some("private_key");
    }
    if contains_prefixed(payload, "AKIA", 16, |c| c.is_ascii_uppercase() || c.is_ascii_digit()) {
        return Some("aws_access_key");
    }
    for prefix in ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_"] {
        if contains_prefixed(payload, prefix, 20, is_token_char) { return Some("github_token"); }
    }
    for prefix in ["sk-ant-", "sk-", "AIza"] {
        if contains_prefixed(payload, prefix, 16, is_token_char) { return Some("api_key"); }
    }
    for prefix in ["xoxb-", "xoxp-", "xoxa-", "xoxr-", "xoxs-"] {
        if contains_prefixed(payload, prefix, 12, is_token_char) { return Some("slack_token"); }
    }
    let lower = payload.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut start = 0;
    while let Some(rel) = lower[start..].find("bearer ") {
        let token_start = start + rel + 7;
        let token_end = bytes[token_start..].iter().position(|&b| !is_token_byte(b)).map_or(bytes.len(), |n| token_start + n);
        let token = &bytes[token_start..token_end];
        if token.len() >= 24 && entropy_bits(token) >= 3.5 { return Some("bearer_token"); }
        start = token_end.max(token_start + 1);
        if start >= bytes.len() { break; }
    }
    None
}

fn is_token_char(c: char) -> bool { c.is_ascii_alphanumeric() || c == '_' || c == '-' }
fn is_token_byte(b: u8) -> bool { b.is_ascii_alphanumeric() || b == b'_' || b == b'-' }

fn contains_prefixed(payload: &str, prefix: &str, min_len: usize, valid: impl Fn(char) -> bool) -> bool {
    payload.match_indices(prefix).any(|(i, _)| {
        payload[i + prefix.len()..].chars().take_while(|&c| valid(c)).count() >= min_len
    })
}

fn entropy_bits(token: &[u8]) -> f64 {
    let mut counts = [0usize; 256];
    for &b in token { counts[b as usize] += 1; }
    let len = token.len() as f64;
    counts.iter().filter(|&&n| n > 0).map(|&n| {
        let p = n as f64 / len;
        -p * p.log2()
    }).sum()
}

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

    #[test]
    fn detects_each_secret_family() {
        for (payload, kind) in [
            ("-----BEGIN RSA PRIVATE KEY-----", "private_key"),
            ("AKIA1234567890ABCDEF", "aws_access_key"),
            ("ghp_1234567890abcdefghijklmnopqrst", "github_token"),
            ("gho_1234567890abcdefghijklmnopqrst", "github_token"),
            ("ghu_1234567890abcdefghijklmnopqrst", "github_token"),
            ("ghs_1234567890abcdefghijklmnopqrst", "github_token"),
            ("github_pat_1234567890abcdefghijklmnopqrst", "github_token"),
            ("sk-1234567890abcdef", "api_key"),
            ("sk-ant-1234567890abcdef", "api_key"),
            ("AIza1234567890abcdef", "api_key"),
            ("xoxb-1234567890ab", "slack_token"),
            ("xoxp-1234567890ab", "slack_token"),
            ("xoxa-1234567890ab", "slack_token"),
            ("xoxr-1234567890ab", "slack_token"),
            ("xoxs-1234567890ab", "slack_token"),
            ("Bearer Q7v9K2m4N8p1R5t3W6x0Y2z4", "bearer_token"),
            ("bEaReR Q7v9K2m4N8p1R5t3W6x0Y2z4", "bearer_token"),
        ] { assert_eq!(detect_secret(payload), Some(kind), "{payload}"); }
    }

    #[test]
    fn rejects_non_secrets_and_low_entropy_placeholders() {
        for payload in [
            "ordinary prose about private keys and APIs",
            "git status && git pull origin main",
            "AKIA1234567890ABCDE", // Too short.
            "ghp_1234567890123456789", // Too short.
            "sk-1234567890abcde",
            "xoxb-1234567890a",
            "Bearer aaaaaaaaaaaaaaaaaaaaaaaa",
            "Bearer YOUR_TOKEN_HERE",
            "Bearer abcabcabcabcabcabcabcabc",
        ] { assert_eq!(detect_secret(payload), None, "{payload}"); }
    }
}
