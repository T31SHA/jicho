import Foundation

@main
enum InstructionArgumentsTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func main() {
        let id = "11111111-2222-3333-4444-555555555555"
        let args = InstructionArguments.claudeArguments(text: "run the tests", sessionId: id)
        check("pins permission mode", args?.first == "--permission-mode" && args?.dropFirst().first == "default")
        check("prompt is one argv", args?.contains("run the tests") == true)
        check("resumes the session", args?.suffix(2).map { $0 } == ["--resume", id])
        check("leading dashes are refused", InstructionArguments.claudeArguments(text: "--dangerously-skip-permissions", sessionId: id) == nil)
        check("a single dash is refused", InstructionArguments.claudeArguments(text: "-p echo hi", sessionId: id) == nil)
        check("whitespace is trimmed before the check", InstructionArguments.claudeArguments(text: "  --flag", sessionId: id) == nil)
        check("empty is refused", InstructionArguments.claudeArguments(text: "   ", sessionId: id) == nil)
        check("a session id that is a flag is refused", InstructionArguments.claudeArguments(text: "hello", sessionId: "--resume") == nil)
        check("a normal sentence is kept whole", InstructionArguments.claudeArguments(text: "please --not a flag", sessionId: id)?.contains("please --not a flag") == true)
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
