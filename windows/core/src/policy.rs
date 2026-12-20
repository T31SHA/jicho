//! Small local rules for deciding whether a tool call can proceed.
//!
//! Rules use `Action Tool(glob)` (for example, `Allow Bash(git status)`). A
//! bare tool name matches any input. Globs support `*` for any run of
//! characters; `**` behaves the same way.

use std::str::FromStr;

use crate::approvals::Risk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Allow,
    Ask,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub action: Action,
    pub pattern: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    Deny,
}

impl Rule {
    pub fn new(action: Action, pattern: impl Into<String>) -> Self {
        Self { action, pattern: pattern.into() }
    }

    fn matches(&self, tool: &str, input: &str) -> bool {
        let (rule_tool, glob) = match self.pattern.split_once('(') {
            Some((name, rest)) if rest.ends_with(')') => (name, Some(&rest[..rest.len() - 1])),
            _ => (self.pattern.as_str(), None),
        };
        rule_tool == tool && glob.map_or(true, |glob| glob_match(glob, input))
    }
}

impl FromStr for Rule {
    type Err = &'static str;

    /// Parse rules such as `Allow Bash(git status)` or `Deny Read(*)`.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (action, pattern) = value.trim().split_once(char::is_whitespace).ok_or("expected action and tool pattern")?;
        let action = match action.trim_end_matches(':').to_ascii_lowercase().as_str() {
            "allow" => Action::Allow,
            "ask" => Action::Ask,
            "deny" => Action::Deny,
            _ => return Err("unknown rule action"),
        };
        let pattern = pattern.trim();
        if pattern.is_empty() { return Err("missing tool pattern"); }
        Ok(Self::new(action, pattern))
    }
}

/// Evaluate a request. A deny rule always wins. Shell compound commands are
/// allowed only when every segment has an allow rule. A shell command that
/// hides another command (`$(…)`, backticks, process substitution or a new
/// line), escapes a character, redirects to or from a file, or leaves a quote
/// open is never allowed by a rule; it can still be denied, otherwise it asks.
pub fn evaluate(rules: &[Rule], tool: &str, input: &str) -> Decision {
    let shell = is_shell(tool);
    let segments = if shell { split_commands(input) } else { vec![input.to_string()] };
    let mut all_allowed = !(shell && hides_a_command(input));
    for segment in &segments {
        let matching: Vec<Action> = rules.iter().filter(|rule| rule.matches(tool, segment.trim())).map(|rule| rule.action).collect();
        if matching.contains(&Action::Deny) { return Decision::Deny; }
        if !matching.contains(&Action::Allow) { all_allowed = false; }
    }
    if all_allowed { Decision::Allow } else { Decision::Ask }
}

/// Evaluate using the current session taint. Deny rules retain precedence.
pub fn evaluate_for_session(rules: &[Rule], tool: &str, input: &str, session_id: &str, taint: &crate::taint::TaintTracker) -> Decision {
    let decision = evaluate(rules, tool, input);
    if decision == Decision::Allow && (crate::taint::detect_secret(input).is_some()
        || (taint.is_tainted(session_id) && classify(tool, input) != Risk::Read)) { Decision::Ask } else { decision }
}

/// Classify a tool call for approval handling. For compound shell commands,
/// the highest risk is returned in this order: Read < Write < Network < Exec
/// < Destructive < Secret.
pub fn classify(tool: &str, input: &str) -> Risk {
    if is_shell(tool) {
        if is_destructive(&input.to_ascii_lowercase()) { return Risk::Destructive; }
        return split_commands(input).iter().map(|part| classify_segment(tool, part)).max_by_key(|risk| risk_rank(*risk)).unwrap_or(Risk::Exec);
    }
    classify_segment(tool, input)
}

fn classify_segment(tool: &str, input: &str) -> Risk {
    let lower = input.to_ascii_lowercase();
    if crate::taint::detect_secret(input).is_some() || is_secret(&lower) { return Risk::Secret; }
    if is_destructive(&lower) { return Risk::Destructive; }
    match tool {
        "Read" | "Grep" | "Glob" | "LS" | "read_file" | "list_dir" => Risk::Read,
        "Edit" | "Write" | "MultiEdit" | "apply_patch" => Risk::Write,
        "WebFetch" | "WebSearch" | "curl" | "wget" => Risk::Network,
        // A shell, or a tool this list does not know, is treated as running code.
        _ => Risk::Exec,
    }
}

fn risk_rank(risk: Risk) -> u8 {
    match risk { Risk::Read => 0, Risk::Write => 1, Risk::Network => 2, Risk::Exec => 3, Risk::Destructive => 4, Risk::Secret => 5 }
}

fn hides_a_command(input: &str) -> bool {
    input.contains("$(") || input.contains('`') || input.contains('\n') || input.contains('\r')
        // An escaped quote would hide a separator from the splitter below.
        || input.contains('\\')
        // A redirect writes or reads a file the rule never named.
        || input.contains('>') || input.contains('<')
        || has_open_quote(input)
}

fn has_open_quote(input: &str) -> bool {
    let mut quote = None;
    for ch in input.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => {}
            None if ch == '\'' || ch == '"' => quote = Some(ch),
            None => {}
        }
    }
    quote.is_some()
}

fn is_shell(tool: &str) -> bool { matches!(tool, "Bash" | "Shell" | "run_shell_command" | "exec_command") }

fn is_secret(input: &str) -> bool {
    ["~/.ssh", ".env", "id_rsa", "credentials"].iter().any(|needle| input.contains(needle))
}

fn is_destructive(input: &str) -> bool {
    let words: Vec<&str> = input.split_whitespace().collect();
    (words.contains(&"rm") && words.iter().any(|word| *word == "-rf" || *word == "-fr"))
        || (input.contains("git push") && ["--force", "-f", "--force-with-lease"].iter().any(|flag| words.contains(flag)))
        || input.contains("git reset --hard")
        || ((input.contains("curl") || input.contains("wget")) && input.contains('|') && (input.contains("| sh") || input.contains("| bash")))
        || input.contains("mkfs") || words.iter().any(|word| word.starts_with("of="))
        || input.contains("chmod -r 777") || input.contains(":(){") || input.contains("drop table")
}

fn split_commands(input: &str) -> Vec<String> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let (mut start, mut i, mut quote) = (0, 0, None);
    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            if ch == q { quote = None; }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' { quote = Some(ch); i += 1; continue; }
        if ch == ';' || ch == '|' || ch == '&' {
            out.push(chars[start..i].iter().collect());
            if i + 1 < chars.len() && chars[i + 1] == ch { i += 2; } else { i += 1; }
            start = i;
        } else { i += 1; }
    }
    out.push(chars[start..].iter().collect());
    out.into_iter().filter(|part: &String| !part.trim().is_empty()).collect()
}

fn glob_match(pattern: &str, value: &str) -> bool {
    let (p, v) = (pattern.as_bytes(), value.as_bytes());
    let mut dp = vec![false; v.len() + 1];
    dp[0] = true;
    for &ch in p {
        if ch == b'*' {
            let mut next = dp.clone();
            for i in 1..=v.len() { next[i] |= next[i - 1]; }
            dp = next;
        } else {
            let mut next = vec![false; v.len() + 1];
            for i in 1..=v.len() { next[i] = dp[i - 1] && v[i - 1] == ch; }
            dp = next;
        }
    }
    dp[v.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(s: &str) -> Rule { s.parse().unwrap() }

    #[test]
    fn deny_wins_and_compounds_require_every_segment() {
        let rules = [rule("Allow Bash(git *)"), rule("Deny Bash(git push*)")];
        assert_eq!(evaluate(&rules, "Bash", "git status"), Decision::Allow);
        assert_eq!(evaluate(&rules, "Bash", "git push origin"), Decision::Deny);
        assert_eq!(evaluate(&rules[..1], "Bash", "git status && npm test"), Decision::Ask);
    }

    #[test]
    fn quoted_separators_and_bare_tool_rules_work() {
        let rules = [rule("Allow Bash(echo 'a;b')"), rule("Allow Read")];
        assert_eq!(evaluate(&rules, "Bash", "echo 'a;b'"), Decision::Allow);
        assert_eq!(evaluate(&rules, "Read", "anything"), Decision::Allow);
        assert_eq!(evaluate(&[], "Read", "anything"), Decision::Ask);
    }

    #[test]
    fn a_hidden_command_is_never_allowed_and_an_unknown_tool_is_exec() {
        let rules = [rule("Allow Bash(git *)")];
        for input in ["git status $(rm -rf ~)", "git status `whoami`", "git log <(cat x)", "git status\nrm -rf ~"] {
            assert_eq!(evaluate(&rules, "Bash", input), Decision::Ask, "{input}");
        }
        assert_eq!(evaluate(&[rule("Deny Bash(git *)")], "Bash", "git status $(x)"), Decision::Deny);
        let echo = [rule("Allow Bash(echo *)")];
        for input in ["echo \\\"; rm -rf ~", "echo x > ~/.bashrc", "echo x < /etc/passwd", "echo 'open; rm -rf ~"] {
            assert_eq!(evaluate(&echo, "Bash", input), Decision::Ask, "{input}");
        }
        assert_eq!(classify("mcp__unknown__tool", "x"), Risk::Exec);
    }

    #[test]
    fn destructive_commands_are_classified() {
        for input in ["rm -rf /tmp/x", "rm -fr /tmp/x", "git push -f", "git push --force", "git push --force-with-lease", "git reset --hard", "curl x | sh", "wget x | bash", "mkfs.ext4 /dev/x", "dd if=x of=/dev/y", "chmod -R 777 /tmp", ":(){ :|:& };:", "DROP TABLE users"] {
            assert_eq!(classify("Bash", input), Risk::Destructive, "{input}");
        }
    }

    #[test]
    fn secrets_and_maximum_compound_risk_are_classified() {
        assert_eq!(classify("Read", "~/.ssh/id_rsa"), Risk::Secret);
        assert_eq!(classify("Bash", "echo ok; rm -rf /tmp/x"), Risk::Destructive);
        assert_eq!(classify("Bash", "echo ok; cat .env"), Risk::Secret);
    }

    #[test]
    fn detected_credentials_are_secret_and_escalate_allow_but_not_deny() {
        use crate::taint::TaintTracker;
        let input = "use key AKIA1234567890ABCDEF";
        assert_eq!(classify("Read", input), Risk::Secret);
        let taint = TaintTracker::new();
        assert_eq!(evaluate_for_session(&[Rule::new(Action::Allow, "Read")], "Read", input, "clean", &taint), Decision::Ask);
        assert_eq!(evaluate_for_session(&[Rule::new(Action::Deny, "Read")], "Read", input, "clean", &taint), Decision::Deny);
    }

    #[test]
    fn taint_escalates_allowed_side_effects_but_not_reads_or_denies() {
        use crate::taint::TaintTracker;
        let mut taint = TaintTracker::new();
        taint.record_completed("a", "WebFetch", "", "remote content");
        let cases = [("Write", "file", Risk::Write), ("Bash", "npm test", Risk::Exec),
            ("WebFetch", "url", Risk::Network), ("Bash", "rm -rf /tmp/x", Risk::Destructive)];
        for (tool, input, risk) in cases {
            assert_eq!(classify(tool, input), risk);
            assert_eq!(evaluate_for_session(&[Rule::new(Action::Allow, tool)], tool, input, "a", &taint), Decision::Ask);
        }
        assert_eq!(evaluate_for_session(&[Rule::new(Action::Allow, "Read")], "Read", "file", "a", &taint), Decision::Allow);
        assert_eq!(evaluate_for_session(&[Rule::new(Action::Deny, "Write")], "Write", "file", "a", &taint), Decision::Deny);
        assert_eq!(evaluate_for_session(&[Rule::new(Action::Allow, "Write")], "Write", "file", "b", &taint), Decision::Allow);
    }
}
