use std::fs;
use std::path::Path;

use jicho_core::events::Phase;
use jicho_core::ingest::{Ingest, Sessions};
use serde_json::Value;

const FIXTURES: &[(&str, &str)] = &[
    ("claude_code", "v1"),
    ("codex", "v1"),
    ("grok_build", "v1"),
    ("cursor", "v1"),
    ("gemini", "v1"),
];

#[test]
fn agent_sessions_match_golden_phases() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    for (agent, version) in FIXTURES {
        check_fixture(&root, agent, version);
    }
}

fn check_fixture(root: &Path, agent: &str, version: &str) {
    let dir = root.join(agent).join(version);
    let input_path = dir.join("session.jsonl");
    let expected_path = dir.join("expected.json");
    let input = fs::read_to_string(&input_path)
        .unwrap_or_else(|error| panic!("{}: {error}", input_path.display()));
    let expected: Vec<String> = serde_json::from_str(
        &fs::read_to_string(&expected_path)
            .unwrap_or_else(|error| panic!("{}: {error}", expected_path.display())),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", expected_path.display()));
    let lines: Vec<_> = input.lines().collect();
    assert_eq!(
        lines.len(),
        expected.len(),
        "{agent}/{version}: {} input lines but {} expected phases",
        lines.len(),
        expected.len()
    );

    let mut sessions = Sessions::new();
    let actual: Vec<_> = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let value: Value = serde_json::from_str(line).unwrap_or_else(|error| {
                panic!("{agent}/{version} line {} is invalid JSON: {error}", index + 1)
            });
            match sessions.apply(&value) {
                Ingest::Event { phase, .. } => phase_name(phase),
                Ingest::Ignore => panic!("{agent}/{version} line {} was ignored", index + 1),
            }
        })
        .collect();

    for (index, (got, want)) in actual.iter().zip(&expected).enumerate() {
        assert_eq!(
            got,
            want,
            "{agent}/{version} phase mismatch at line {}\n  input: {}\n  expected: {want}\n  actual:   {got}",
            index + 1,
            lines[index]
        );
    }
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
