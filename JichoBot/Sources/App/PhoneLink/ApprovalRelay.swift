#if PHONE_LINK
import AppKit
import CloudKit
import Combine
import CryptoKit

// MARK: - iPhone plan, step 7: approve or deny from the iPhone
//
// While Claude Code (or Cursor, Codex) waits for a permission:
//  1. an `ApprovalRequest` record goes to iCloud; the iPhone's query subscription
//     turns it into a notification;
//  2. the Mac looks for a `Decision` record every 2 s — only while a request is
//     pending, so nothing runs at rest;
//  3. a decision is applied only if it is a P-256 signature over the canonical
//     request, the digest matches the command on screen, the nonce matches and
//     has not been used, and the public key is the one pinned on this Mac.
//     A fingerprint alone is not enough. A key that arrives only in iCloud is
//     not pinned. A decision older than the request, or one that arrives after
//     the request has expired (120 s), is ignored. Only "allow" and "deny" exist.
// The request record is deleted as soon as the approval is resolved, on either side.

@MainActor
final class ApprovalRelay {
    static let shared = ApprovalRelay()

    private let container = CKContainer(identifier: "iCloud.org.jichobot.JichoBot")
    private var database: CKDatabase { container.privateCloudDatabase }
    private var zoneID: CKRecordZone.ID { SessionSnapshot.zoneID }

    private var cancellable: AnyCancellable?
    private var current: (fingerprint: String, nonce: String, approvalId: String, command: String, since: Date)?
    private var pollTask: Task<Void, Never>?
    private var changeToken: CKServerChangeToken?
    /// Nonces already applied. A second decision for the same request is ignored.
    private var usedNonces: [String] = []

    /// Identifier of this exact pending request. Includes its one-time nonce.
    nonisolated static func fingerprint(_ approval: ApprovalInfo) -> String {
        ApprovalNonce.fingerprint(pillId: approval.pillId, sessionId: approval.sessionId,
                                  tool: approval.tool, command: approval.command,
                                  inputKey: approval.inputKey, nonce: approval.nonce)
    }

    func start() {
        guard cancellable == nil else { return }
        // @Published sends the new value before the property changes, so the
        // value is passed along rather than read back from AppState.
        cancellable = AppState.shared.$pendingApproval
            .removeDuplicates { $0.map(Self.fingerprint) == $1.map(Self.fingerprint) }
            .sink { [weak self] approval in
                MainActor.assumeIsolated { self?.pendingChanged(to: approval) }
            }
        log("relay on")
    }

    func stop() {
        cancellable = nil
        pendingChanged(to: nil)
    }

    // MARK: Request lifecycle

    private func pendingChanged(to approval: ApprovalInfo?) {
        // Never publish demo approval cards to iCloud
        if approval?.sessionId == "demo_session" { return }
        let fingerprint = approval.map(Self.fingerprint)
        if let old = current, old.fingerprint != fingerprint {
            pollTask?.cancel()
            pollTask = nil
            current = nil
            let id = requestID(old.fingerprint)
            Task { _ = try? await database.modifyRecords(saving: [], deleting: [id]) }
        }
        guard let fingerprint, let approval, current?.fingerprint != fingerprint else { return }
        guard ApprovalNonce.isValid(approval.nonce) else {
            log("refusing to publish an approval without a one-time nonce")
            return
        }
        let nonce = approval.nonce
        current = (fingerprint, nonce, approval.id.uuidString, approval.command, Date())
        Task { await publishRequest(approval, fingerprint: fingerprint) }
        pollTask = Task { [weak self] in
            // The Mac dismisses the request after 115 s anyway.
            for _ in 0..<60 {
                try? await Task.sleep(for: .seconds(2))
                guard !Task.isCancelled, let self else { return }
                if await self.checkDecisions(for: fingerprint) { return }
            }
        }
    }

    private func requestID(_ fingerprint: String) -> CKRecord.ID {
        CKRecord.ID(recordName: "approval-\(fingerprint.prefix(32))", zoneID: zoneID)
    }

    private func publishRequest(_ approval: ApprovalInfo, fingerprint: String) async {
        let record = CKRecord(recordType: "ApprovalRequest", recordID: requestID(fingerprint))
        record["pillId"] = approval.pillId
        record["fingerprint"] = fingerprint
        record["nonce"] = approval.nonce
        record["createdAt"] = Date()
        record.encryptedValues["tool"] = approval.tool
        record.encryptedValues["command"] = approval.command
        do {
            _ = try await database.modifyRecords(saving: [record], deleting: [], savePolicy: .allKeys)
            log("approval request sent to the iPhone (\(approval.tool))")
        } catch {
            log("approval request failed: \(error.localizedDescription)")
        }
    }

    // MARK: Decisions

    /// Returns true once a matching decision was applied.
    private func checkDecisions(for fingerprint: String) async -> Bool {
        guard current?.fingerprint == fingerprint, let since = current?.since else { return true }
        if Date().timeIntervalSince(since) > ApprovalNonce.lifetime {
            log("approval expired before a decision arrived")
            return true
        }
        var found: [(id: CKRecord.ID, fingerprint: String, decision: String, decidedAt: Date, offer: SignedDecision.Offer?)] = []
        do {
            var more = true
            while more {
                let changes = try await database.recordZoneChanges(inZoneWith: zoneID, since: changeToken)
                for (id, result) in changes.modificationResultsByID {
                    guard case .success(let mod) = result, mod.record.recordType == "Decision" else { continue }
                    let record = mod.record
                    let decidedAt = record["decidedAt"] as? Date ?? .distantPast
                    found.append((id, record["fingerprint"] as? String ?? "", record["decision"] as? String ?? "", decidedAt, Self.offer(from: record)))
                }
                changeToken = changes.changeToken
                more = changes.moreComing
            }
        } catch let error as CKError where error.code == .changeTokenExpired {
            changeToken = nil
            return false
        } catch {
            // The request was settled on the Mac meanwhile: its poll is cancelled, not failed.
            if Task.isCancelled || (error as? CKError)?.code == .operationCancelled { return true }
            log("decision check failed: \(error.localizedDescription)")
            return false
        }
        guard !found.isEmpty else { return false }
        guard let since = current?.since, let nonce = current?.nonce,
              let approvalId = current?.approvalId, let command = current?.command else { return false }
        let now = Date()
        guard let match = found.first(where: { record in
            ApprovalNonce.accepts(decisionFingerprint: record.fingerprint, requestFingerprint: fingerprint,
                                  decidedAt: record.decidedAt, requestStarted: since, now: now)
        }) else {
            log("ignored \(found.count) decision(s) for another request")
            return false
        }
        guard let offer = match.offer else {
            log("unsigned decision ignored")
            Task { _ = try? await database.modifyRecords(saving: [], deleting: [match.id]) }
            return false
        }
        if offer.publicKey != PinnedPhoneKey.shared.pinned() {
            PinnedPhoneKey.shared.offer(offer.publicKey)
        }
        switch SignedDecision.check(offer, command: command, expectedNonce: nonce, expectedApprovalId: approvalId,
                                    pinnedKey: PinnedPhoneKey.shared.pinned(), usedNonces: Set(usedNonces)) {
        case .unpinned:
            log("decision is waiting for this iPhone key to be pinned")
            return false
        case .some(let reason):
            log("signed decision refused: \(reason.rawValue)")
            Task { _ = try? await database.modifyRecords(saving: [], deleting: [match.id]) }
            return false
        case nil:
            Task { _ = try? await database.modifyRecords(saving: [], deleting: found.map(\.id)) }
            apply(match.decision, fingerprint: fingerprint, nonce: nonce)
            return true
        }
    }

    private static func offer(from record: CKRecord) -> SignedDecision.Offer? {
        guard let signature = Data(base64Encoded: record["signature"] as? String ?? ""),
              let publicKey = Data(base64Encoded: record["publicKey"] as? String ?? "") else { return nil }
        return SignedDecision.Offer(
            approvalId: record["approvalId"] as? String ?? "",
            decision: record["decision"] as? String ?? "",
            deviceId: record["deviceId"] as? String ?? "",
            inputDigest: record["inputDigest"] as? String ?? "",
            nonce: record["nonce"] as? String ?? "",
            scope: record["scope"] as? String ?? "once",
            signature: signature,
            publicKey: publicKey)
    }

    private func apply(_ decision: String, fingerprint: String, nonce: String) {
        // Check again on the main actor, right before answering the hook.
        guard let pending = AppState.shared.pendingApproval,
              Self.fingerprint(pending) == fingerprint,
              pending.nonce == nonce,
              !usedNonces.contains(nonce) else {
            log("decision arrived after the request was resolved, ignored")
            return
        }
        usedNonces.append(nonce)
        if usedNonces.count > 64 { usedNonces.removeFirst(usedNonces.count - 64) }
        switch decision {
        case "allow":
            log("allowed from the iPhone: \(pending.tool)")
            HookServer.shared.sendApprovalDecision("allow", for: pending.id, source: "phone")
        case "deny":
            log("denied from the iPhone: \(pending.tool)")
            HookServer.shared.sendApprovalDecision("deny", for: pending.id, source: "phone")
        default:
            log("unknown decision '\(decision)', ignored")
        }
    }

    private func log(_ message: String) {
        CloudProbe.shared.log("[approval] \(message)")
    }
}
#endif
