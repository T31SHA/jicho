import Foundation

/// Arguments for the `claude` process that runs an instruction typed on the iPhone.
///
/// The prompt is one argv after `-p`, which is how this runner already calls Claude.
/// A prompt that starts with `-` is refused: some parsers treat every argv that
/// looks like a flag as a flag, so `--dangerously-skip-permissions` must never
/// be an argument. `--` is not placed in front of the prompt because `-p` would
/// then take `--` as the prompt text.
/// `--permission-mode default` is pinned so the instruction cannot select a
/// looser mode. The session id is the one JichoBot already recorded, and it
/// must not itself look like a flag.
enum InstructionArguments {
    static func claudeArguments(text: String, sessionId: String) -> [String]? {
        let text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty, text.count <= 8000 else { return nil }
        guard !text.hasPrefix("-") else { return nil }
        guard isSessionId(sessionId) else { return nil }
        return ["--permission-mode", "default", "-p", text, "--resume", sessionId]
    }

    static func isSessionId(_ sessionId: String) -> Bool {
        let bytes = Array(sessionId.utf8)
        guard (1...200).contains(bytes.count), !sessionId.hasPrefix("-") else { return false }
        return bytes.allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A)
                || (byte >= 0x61 && byte <= 0x7A) || byte == 0x2D || byte == 0x5F || byte == 0x2E
        }
    }
}
