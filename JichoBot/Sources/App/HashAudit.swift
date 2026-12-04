import CryptoKit
import Foundation

/// Append-only decision log for the Mac. Same chain as Windows `audit.jsonl`:
/// the hash is SHA-256 of the previous hash and the canonical decision.
/// The command is not stored. A failure to write does not stop the decision.
enum HashAudit {
    /// Plan approvals are allows. Rejecting a plan is a deny. Ask is not logged.
    static func loggedDecision(_ decision: String) -> String? {
        switch decision {
        case "allow", "always", "plan_auto", "plan_default": return "allow"
        case "deny", "plan_change": return "deny"
        default: return nil
        }
    }

    static func record(source: String, approvalId: String, decision: String) {
        guard let word = loggedDecision(decision) else { return }
        guard source == "island" || source == "phone", valid(approvalId) else { return }
        let url = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first?
            .appendingPathComponent("JichoBot", isDirectory: true)
            .appendingPathComponent("audit.jsonl")
        guard let url else { return }
        _ = append(source: source, approvalId: approvalId, decision: word, atMs: Int64(Date().timeIntervalSince1970 * 1000), to: url)
    }

    static func append(source: String, approvalId: String, decision: String, atMs: Int64, to url: URL) -> Bool {
        guard source == "island" || source == "phone", decision == "allow" || decision == "deny", valid(approvalId) else { return false }
        let existing = (try? String(contentsOf: url, encoding: .utf8)) ?? ""
        guard existing.utf8.count < 2_000_000 else { return false }
        let prev: Data
        switch tail(of: existing) {
        case .broken:
            NSLog("JichoBot audit: audit.jsonl ends with a line that is not a decision, so the chain is not extended")
            return false
        case .empty:
            prev = Data(repeating: 0, count: 32)
        case .hash(let hash):
            prev = hash
        }
        let canonical = #"{"approval_id":"\#(approvalId)","at_ms":\#(atMs),"decision":"\#(decision)","source":"\#(source)"}"#
        var data = prev
        data.append(contentsOf: canonical.utf8)
        let hash = SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined()
        let prevHex = prev.map { String(format: "%02x", $0) }.joined()
        let line = #"{"approval_id":"\#(approvalId)","at_ms":\#(atMs),"decision":"\#(decision)","hash":"\#(hash)","prev":"\#(prevHex)","source":"\#(source)"}"# + "\n"
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            if FileManager.default.fileExists(atPath: url.path) {
                let handle = try FileHandle(forWritingTo: url)
                defer { try? handle.close() }
                try handle.seekToEnd()
                try handle.write(contentsOf: Data(line.utf8))
            } else {
                try Data(line.utf8).write(to: url)
            }
            return true
        } catch {
            return false
        }
    }

    static func verify(_ text: String) -> Int? {
        var prev = Data(repeating: 0, count: 32)
        var count = 0
        let raw = text.split(separator: "\n", omittingEmptySubsequences: false)
        for (index, line) in raw.enumerated() {
            if line.isEmpty {
                if index + 1 == raw.count { continue }
                return nil
            }
            guard let row = try? JSONDecoder().decode(Row.self, from: Data(line.utf8)),
                  row.decision == "allow" || row.decision == "deny",
                  row.source == "island" || row.source == "phone",
                  valid(row.approval_id),
                  let statedPrev = hex(row.prev), statedPrev == prev,
                  let stated = hex(row.hash) else { return nil }
            let canonical = #"{"approval_id":"\#(row.approval_id)","at_ms":\#(row.at_ms),"decision":"\#(row.decision)","source":"\#(row.source)"}"#
            var data = prev
            data.append(contentsOf: canonical.utf8)
            let hash = Data(SHA256.hash(data: data))
            guard hash == stated else { return nil }
            prev = hash
            count += 1
        }
        return count
    }

    private struct Row: Decodable {
        let approval_id: String
        let at_ms: Int64
        let decision: String
        let hash: String
        let prev: String
        let source: String
    }

    private enum Tail { case empty, hash(Data), broken }

    /// An empty file starts at the zero hash. A last line that is not a decision is a break, not a new chain.
    private static func tail(of text: String) -> Tail {
        let lines = text.split(separator: "\n", omittingEmptySubsequences: true)
        guard let last = lines.last else { return .empty }
        guard let row = try? JSONDecoder().decode(Row.self, from: Data(last.utf8)),
              let hash = hex(row.hash), hash.count == 32 else { return .broken }
        return .hash(hash)
    }

    private static func valid(_ id: String) -> Bool {
        (1...200).contains(id.count) && id.utf8.allSatisfy { byte in
            (byte >= 0x30 && byte <= 0x39) || (byte >= 0x41 && byte <= 0x5A) || (byte >= 0x61 && byte <= 0x7A) || byte == 0x2E || byte == 0x5F || byte == 0x2D
        }
    }

    private static func hex(_ text: String) -> Data? {
        guard text.count == 64, text.count.isMultiple(of: 2) else { return nil }
        var out = Data()
        var index = text.startIndex
        while index < text.endIndex {
            let next = text.index(index, offsetBy: 2)
            guard let byte = UInt8(text[index..<next], radix: 16) else { return nil }
            out.append(byte)
            index = next
        }
        return out
    }
}
