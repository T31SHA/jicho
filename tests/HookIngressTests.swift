import Foundation

@main
enum HookIngressTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func main() {
        let permission = Data(#"{"hook_event_name":"PermissionRequest","tool_name":"Bash"}"#.utf8)
        let ask = HookIngress.oversizeReply(raw: permission)
        check("permission is ask", ask == #"{"permissionDecision":"ask"}"#)
        check("permission is not ok", !ask.contains("\"ok\":true"))
        let plain = Data(#"{"hook_event_name":"PostToolUse","tool_name":"Read"}"#.utf8)
        let rejected = HookIngress.oversizeReply(raw: plain)
        check("other events are rejected", rejected == #"{"ok":false,"error":"payload too large"}"#)
        check("other events are not ok", !rejected.contains("\"ok\":true"))
        let agy = Data(#"{"jichobot_kind":"agy_pre_tool"}"#.utf8)
        check("antigravity gate is ask", HookIngress.oversizeReply(raw: agy).contains("\"ask\""))
        let cursor = Data(#"{"jichobot_kind":"cursor_pre_tool"}"#.utf8)
        check("cursor gate is ask", HookIngress.oversizeReply(raw: cursor).contains("\"ask\""))
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
