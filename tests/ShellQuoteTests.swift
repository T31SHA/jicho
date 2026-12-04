import Foundation

@main
enum ShellQuoteTests {
    static var failures = 0
    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") } else { print("  ✗ \(label)"); failures += 1 }
    }
    static func main() {
        check("spaces", ShellQuote.posixSingleQuoted("/home/a b/x") == "'/home/a b/x'")
        check("dollar and backtick", ShellQuote.posixSingleQuoted("/h/$(id)`x`\"y") == "'/h/$(id)`x`\"y'")
        check("apostrophe", ShellQuote.posixSingleQuoted("/h/it's") == "'/h/it'\\''s'")
        check("empty", ShellQuote.posixSingleQuoted("") == "''")
        check("already quoted path", ShellQuote.posixSingleQuoted("/Applications/JichoBot.app") == "'/Applications/JichoBot.app'")
        let hook = "/bin/sh \(ShellQuote.posixSingleQuoted("/Users/a/Library/Application Support/JichoBot/jichobot-hook"))"
        check("hook command is single quoted", hook == "/bin/sh '/Users/a/Library/Application Support/JichoBot/jichobot-hook'")
        check("no double quotes left to expand", !hook.contains("\""))
        if failures > 0 { print("\(failures) failed"); exit(1) }
        print("ok")
    }
}
