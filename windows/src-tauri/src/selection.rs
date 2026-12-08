//! Small, testable pieces of highlight-to-ask capture.
//!
//! Selection text is transient and is never written to disk. Platform capture
//! and chat hand-off are intentionally kept separate from the pure helpers.

use std::time::Duration;

pub const MAX_SELECTION_CHARS: usize = 20_000;
pub const WAYLAND_CAPTURE_TIMEOUT: Duration = Duration::from_millis(300);

#[allow(dead_code)]
fn localized_messages() -> [&'static str; 2] {
    use crate::i18n::n_;
    [
        n_("Select text, then copy it"),
        n_("Selection capture is disabled for this app"),
    ]
}

const PASSWORD_MANAGER_NAMES: &[&str] = &[
    "1password",
    "bitwarden",
    "keepassxc",
    "keepass",
    "lastpass",
    "dashlane",
    "enpass",
    "proton pass",
];

pub fn default_denylist() -> Vec<String> {
    PASSWORD_MANAGER_NAMES
        .iter()
        .map(|name| (*name).to_string())
        .collect()
}

/// A user-maintained addition to the built-in password-manager denylist.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Denylist {
    extra: Vec<String>,
}

impl Denylist {
    pub fn new(extra: Vec<String>) -> Self {
        Self { extra }
    }

    /// Match either the executable/process name or the window class/name,
    /// without case sensitivity. Empty entries do not match anything.
    pub fn denies(&self, process_or_app: &str, window_class: &str) -> bool {
        let process = process_or_app.to_lowercase();
        let class = window_class.to_lowercase();
        PASSWORD_MANAGER_NAMES
            .iter()
            .any(|name| process.contains(name) || class.contains(name))
            || self
                .extra
                .iter()
                .map(|entry| entry.trim().to_lowercase())
                .filter(|entry| !entry.is_empty())
                .any(|entry| process.contains(&entry) || class.contains(&entry))
    }
}

pub fn cap_selection(text: &str) -> String {
    text.chars().take(MAX_SELECTION_CHARS).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WaylandSelection {
    Selected(String),
    Hint,
}

pub fn wayland_state(text: &str) -> WaylandSelection {
    if text.is_empty() {
        WaylandSelection::Hint
    } else {
        WaylandSelection::Selected(cap_selection(text))
    }
}

/// Clipboard operations needed for a transactional copy/read/restore. The
/// concrete Windows adapter can preserve native clipboard formats; tests use a
/// fake to verify restoration even if reading the copied selection fails.
pub trait ClipboardSnapshot {
    type Snapshot;
    type Error;

    fn snapshot(&mut self) -> Result<Self::Snapshot, Self::Error>;
    fn copy_selection(&mut self) -> Result<(), Self::Error>;
    fn read_text(&mut self) -> Result<String, Self::Error>;
    fn restore(&mut self, snapshot: Self::Snapshot) -> Result<(), Self::Error>;
}

pub fn clipboard_round_trip<C: ClipboardSnapshot>(clipboard: &mut C) -> Result<String, C::Error> {
    let snapshot = clipboard.snapshot()?;
    let result = clipboard
        .copy_selection()
        .and_then(|()| clipboard.read_text());
    let restored = clipboard.restore(snapshot);
    match (result, restored) {
        (Ok(text), Ok(())) => Ok(cap_selection(&text)),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

/// Wayland's primary selection fallback. No shell is involved; a hung helper
/// is killed after 300 ms and yields the same hint as an empty selection.
#[cfg(target_os = "linux")]
pub fn capture_wayland_primary() -> Result<WaylandSelection, String> {
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;

    if std::process::Command::new("wl-paste")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        return Ok(WaylandSelection::Hint);
    }
    let mut child = Command::new("wl-paste")
        .args(["--primary", "--no-newline"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    let deadline = Instant::now() + WAYLAND_CAPTURE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let output = child.wait_with_output().map_err(|err| err.to_string())?;
                let text = String::from_utf8_lossy(&output.stdout);
                return Ok(wayland_state(&text));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(WaylandSelection::Hint);
            }
            Err(err) => return Err(err.to_string()),
        }
    }
}

/// Read the X11 PRIMARY selection with xclip. The helper is bounded so a
/// missing or wedged clipboard manager cannot stall the shortcut.
#[cfg(target_os = "linux")]
pub fn capture_x11_primary() -> WaylandSelection {
    use std::process::{Command, Stdio};
    use std::thread;
    use std::time::Instant;
    let Ok(mut child) = Command::new("xclip")
        .args(["-selection", "primary", "-o"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return WaylandSelection::Hint;
    };
    let deadline = Instant::now() + WAYLAND_CAPTURE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                let Ok(output) = child.wait_with_output() else {
                    return WaylandSelection::Hint;
                };
                return wayland_state(&String::from_utf8_lossy(&output.stdout));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return WaylandSelection::Hint;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn denylist_matches_builtin_and_user_entries_case_insensitively_by_process_or_class() {
        let denylist = Denylist::new(vec!["MyBank".into()]);
        assert!(denylist.denies("KeePassXC.exe", "MainWindow"));
        assert!(denylist.denies("browser", "BITWARDEN_POPUP"));
        assert!(denylist.denies("mybank", "MainWindow"));
        assert!(!denylist.denies("browser", "ordinary-window"));
    }

    #[test]
    fn selection_cap_counts_unicode_scalar_values() {
        let text = "é".repeat(MAX_SELECTION_CHARS + 9);
        assert_eq!(cap_selection(&text).chars().count(), MAX_SELECTION_CHARS);
    }

    #[test]
    fn empty_wayland_selection_produces_hint_state() {
        assert_eq!(wayland_state(""), WaylandSelection::Hint);
        assert_eq!(wayland_state("selected"), WaylandSelection::Selected("selected".into()));
    }

    struct FakeClipboard {
        saved: &'static str,
        current: &'static str,
        selection: &'static str,
    }

    impl ClipboardSnapshot for FakeClipboard {
        type Snapshot = &'static str;
        type Error = &'static str;
        fn snapshot(&mut self) -> Result<Self::Snapshot, Self::Error> {
            Ok(self.current)
        }
        fn copy_selection(&mut self) -> Result<(), Self::Error> {
            self.current = self.selection;
            Ok(())
        }
        fn read_text(&mut self) -> Result<String, Self::Error> {
            Ok(self.current.into())
        }
        fn restore(&mut self, snapshot: Self::Snapshot) -> Result<(), Self::Error> {
            self.current = snapshot;
            self.saved = snapshot;
            Ok(())
        }
    }

    #[test]
    fn clipboard_round_trip_restores_snapshot() {
        let mut clipboard = FakeClipboard {
            saved: "",
            current: "rich formats",
            selection: "selected text",
        };
        assert_eq!(
            clipboard_round_trip(&mut clipboard).unwrap(),
            "selected text"
        );
        assert_eq!(clipboard.current, "rich formats");
        assert_eq!(clipboard.saved, "rich formats");
    }
}
