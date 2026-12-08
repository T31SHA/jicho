#!/usr/bin/env bash
# The four P0 Swift guards: instruction argv, hook quoting, oversized bodies, approval nonces.
set -euo pipefail
cd "$(dirname "$0")/.."
TEST_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jichobot-swift-security.XXXXXX")"
trap 'rm -rf "$TEST_DIR"' EXIT

swiftc JichoBot/Sources/App/PhoneLink/InstructionArguments.swift tests/InstructionArgumentsTests.swift -o "$TEST_DIR/instruction-arguments"
"$TEST_DIR/instruction-arguments"

swiftc JichoBot/Sources/App/ShellQuote.swift tests/ShellQuoteTests.swift -o "$TEST_DIR/shell-quote"
"$TEST_DIR/shell-quote"

swiftc JichoBot/Sources/App/HookIngress.swift tests/HookIngressTests.swift -o "$TEST_DIR/hook-ingress"
"$TEST_DIR/hook-ingress"

swiftc JichoBot/Sources/App/PhoneLink/ApprovalNonce.swift tests/ApprovalNonceTests.swift -o "$TEST_DIR/approval-nonce"
"$TEST_DIR/approval-nonce"

swiftc JichoBot/Sources/JichoBotKit/SignedDecision.swift tests/SignedDecisionTests.swift -o "$TEST_DIR/signed-decision"
"$TEST_DIR/signed-decision"

swiftc JichoBot/Sources/Phone/PhoneSigningKey.swift tests/SecureEnclaveProbeTests.swift -o "$TEST_DIR/secure-enclave"
"$TEST_DIR/secure-enclave"

swiftc JichoBot/Sources/App/HashAudit.swift tests/HashAuditTests.swift -o "$TEST_DIR/hash-audit"
"$TEST_DIR/hash-audit"
