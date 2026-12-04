#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
TEST_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jichobot-live-activity-auth.XXXXXX")"
trap 'rm -rf "$TEST_DIR"' EXIT
swiftc JichoBot/Sources/App/PhoneLink/LiveActivityAuth.swift tests/LiveActivityAuthTests.swift -o "$TEST_DIR/live-activity-auth-tests"
"$TEST_DIR/live-activity-auth-tests"
