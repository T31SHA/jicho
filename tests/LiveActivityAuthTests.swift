import Foundation

@main
enum LiveActivityAuthTests {
    static var failures = 0

    static func check(_ label: String, _ got: Bool) {
        if got { print("  ✓ \(label)") }
        else { print("  ✗ \(label)"); failures += 1 }
    }

    static func main() {
        let key = "relay-access-key-1"
        check("a real key", LiveActivityAuth.isAccessKey(key))
        check("underscores and dashes", LiveActivityAuth.isAccessKey(String(repeating: "A-_", count: 8)))
        check("too short", !LiveActivityAuth.isAccessKey("short-key"))
        check("too long", !LiveActivityAuth.isAccessKey(String(repeating: "a", count: 129)))
        check("spaces", !LiveActivityAuth.isAccessKey("relay access key!!"))
        check("empty", !LiveActivityAuth.isAccessKey(""))
        check("header", LiveActivityAuth.authorizationValue(key) == "Bearer \(key)")
        check("missing key", LiveActivityAuth.authorizationValue(nil) == nil)
        check("bad key has no header", LiveActivityAuth.authorizationValue("nope") == nil)
        check("account name is stable", LiveActivityAuth.keychainAccount == "phone-live-relay-key")
        if failures > 0 {
            print("\(failures) failed")
            exit(1)
        }
        print("ok")
    }
}
