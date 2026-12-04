import Foundation

/// What the hook socket answers when a body is larger than the 1 MB cap.
/// An oversized body is not a successful delivery. A fragment that still
/// looks like a permission or question hook is answered `ask`, so the agent
/// shows its own prompt instead of treating the cut-off body as allowed.
enum HookIngress {
    static func oversizeReply(raw: Data) -> String {
        let text = String(data: raw.prefix(8192), encoding: .utf8) ?? ""
        if text.contains("\"PermissionRequest\"")
            || text.contains("\"permissionRequest\"")
            || text.contains("agy_pre_tool")
            || text.contains("cursor_pre_tool")
            || text.contains("ask_user_question") {
            return #"{"permissionDecision":"ask"}"#
        }
        return #"{"ok":false,"error":"payload too large"}"#
    }
}
