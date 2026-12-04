import Foundation

/// One single-quoted POSIX shell word. `'` becomes `'\''`. Nothing else is
/// special inside single quotes, so `$` and backticks in a path are literal.
/// The same rule as `sh_quote` in `windows/src-tauri/src/agents.rs`.
enum ShellQuote {
    static func posixSingleQuoted(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
