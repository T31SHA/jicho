import Foundation

@main
enum HashAuditTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func main() {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("jicho-audit-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: url) }
        check("an allow is chained", HashAudit.append(source: "island", approvalId: "req-1", decision: "allow", atMs: 1_000, to: url))
        check("always is stored as allow", HashAudit.append(source: "phone", approvalId: "req-2", decision: "always", atMs: 2_000, to: url))
        let text = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        check("the chain checks out", HashAudit.verify(text) == 2)
        check("the command is not stored", !text.contains("npm") && !text.contains("always"))
        check("a changed line fails", HashAudit.verify(text.replacingOccurrences(of: "allow", with: "deny")) == nil)
        check("a blank id is not written", !HashAudit.append(source: "island", approvalId: "", decision: "allow", atMs: 3, to: url))
        check("approving a plan is an allow", HashAudit.loggedDecision("plan_auto") == "allow")
        check("the other plan mode is an allow", HashAudit.loggedDecision("plan_default") == "allow")
        check("rejecting a plan is a deny", HashAudit.loggedDecision("plan_change") == "deny")
        check("ask is not logged", HashAudit.loggedDecision("ask") == nil)
        let broken = FileManager.default.temporaryDirectory.appendingPathComponent("jicho-audit-broken-\(UUID().uuidString).jsonl")
        defer { try? FileManager.default.removeItem(at: broken) }
        check("the bad file could be written", (try? "not-a-decision\n".write(to: broken, atomically: true, encoding: .utf8)) != nil)
        check("a bad last line is not followed by a new chain", !HashAudit.append(source: "island", approvalId: "req-3", decision: "allow", atMs: 4, to: broken))
        check("the bad file is left as it was", (try? String(contentsOf: broken, encoding: .utf8)) == "not-a-decision\n")
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
