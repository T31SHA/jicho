//! One session's phase, and the pure step from one event to the next.
//!
//! `idle → working → awaiting approval or a question → working → done or failed`.
//! `done` falls back to `idle` after 30 quiet seconds. Anything still open with
//! no event for 10 minutes is `offline`. A missing decision never becomes an allow.

/// Where one session is. The island paints this. It does not decide it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Working,
    AwaitingApproval,
    Question,
    Done,
    Failed,
    Offline,
}

/// The events the reducer understands. Adapters map each agent's hook onto these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    SessionStarted,
    SessionEnded,
    PromptSubmitted,
    Thinking,
    Responding,
    ToolStarted,
    ToolFinished,
    ApprovalRequested,
    ApprovalResolved,
    Question,
    Notification,
    PlanUpdated,
    TurnStopped,
    Failed,
}

pub const ALL_PHASES: [Phase; 7] = [
    Phase::Idle,
    Phase::Working,
    Phase::AwaitingApproval,
    Phase::Question,
    Phase::Done,
    Phase::Failed,
    Phase::Offline,
];

pub const ALL_KINDS: [Kind; 14] = [
    Kind::SessionStarted,
    Kind::SessionEnded,
    Kind::PromptSubmitted,
    Kind::Thinking,
    Kind::Responding,
    Kind::ToolStarted,
    Kind::ToolFinished,
    Kind::ApprovalRequested,
    Kind::ApprovalResolved,
    Kind::Question,
    Kind::Notification,
    Kind::PlanUpdated,
    Kind::TurnStopped,
    Kind::Failed,
];

/// The next phase. Total: every pair has one answer, and it is never an implicit allow.
pub fn reduce(phase: Phase, kind: Kind) -> Phase {
    match kind {
        Kind::SessionEnded => Phase::Idle,
        Kind::Failed => Phase::Failed,
        Kind::ApprovalRequested => Phase::AwaitingApproval,
        Kind::Question => Phase::Question,
        Kind::TurnStopped => Phase::Done,
        Kind::ApprovalResolved => match phase {
            Phase::AwaitingApproval | Phase::Question => Phase::Working,
            other => other,
        },
        Kind::SessionStarted | Kind::PromptSubmitted | Kind::Thinking | Kind::Responding | Kind::ToolStarted
        | Kind::ToolFinished => match phase {
            Phase::Failed | Phase::Offline => Phase::Working,
            Phase::Done => Phase::Working,
            Phase::Idle => Phase::Working,
            Phase::AwaitingApproval | Phase::Question => phase,
            Phase::Working => Phase::Working,
        },
        Kind::Notification | Kind::PlanUpdated => phase,
    }
}

/// `done` becomes `idle` after 30 quiet seconds. A live phase with nothing for
/// 10 minutes becomes `offline`. `quiet_for` is seconds since the last event.
pub fn decay(phase: Phase, quiet_for: i64) -> Phase {
    if phase == Phase::Done && quiet_for >= 30 {
        return Phase::Idle;
    }
    if quiet_for >= 10 * 60 && !matches!(phase, Phase::Idle | Phase::Offline | Phase::Done) {
        return Phase::Offline;
    }
    phase
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_a_session_actually_takes() {
        let mut phase = Phase::Idle;
        phase = reduce(phase, Kind::SessionStarted);
        assert_eq!(phase, Phase::Working);
        phase = reduce(phase, Kind::ToolStarted);
        assert_eq!(phase, Phase::Working);
        phase = reduce(phase, Kind::ApprovalRequested);
        assert_eq!(phase, Phase::AwaitingApproval);
        phase = reduce(phase, Kind::ApprovalResolved);
        assert_eq!(phase, Phase::Working);
        phase = reduce(phase, Kind::Question);
        assert_eq!(phase, Phase::Question);
        phase = reduce(phase, Kind::ApprovalResolved);
        assert_eq!(phase, Phase::Working);
        phase = reduce(phase, Kind::TurnStopped);
        assert_eq!(phase, Phase::Done);
        assert_eq!(decay(phase, 29), Phase::Done);
        assert_eq!(decay(phase, 30), Phase::Idle);
    }

    #[test]
    fn failure_and_silence() {
        assert_eq!(reduce(Phase::Working, Kind::Failed), Phase::Failed);
        assert_eq!(reduce(Phase::Failed, Kind::PromptSubmitted), Phase::Working);
        assert_eq!(reduce(Phase::AwaitingApproval, Kind::SessionEnded), Phase::Idle);
        assert_eq!(decay(Phase::Working, 10 * 60), Phase::Offline);
        assert_eq!(decay(Phase::AwaitingApproval, 10 * 60 - 1), Phase::AwaitingApproval);
        assert_eq!(decay(Phase::Idle, 10_000), Phase::Idle);
    }

    #[test]
    fn every_pair_has_a_phase_and_a_notification_does_not_move_it() {
        for phase in ALL_PHASES {
            for kind in ALL_KINDS {
                let next = reduce(phase, kind);
                assert!(ALL_PHASES.contains(&next));
            }
            assert_eq!(reduce(phase, Kind::Notification), phase);
            assert_eq!(reduce(phase, Kind::PlanUpdated), phase);
            assert_eq!(reduce(phase, Kind::ApprovalRequested), Phase::AwaitingApproval);
            assert_eq!(reduce(phase, Kind::Failed), Phase::Failed);
            assert_eq!(reduce(phase, Kind::TurnStopped), Phase::Done);
        }
    }
}
