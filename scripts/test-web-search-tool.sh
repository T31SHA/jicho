#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
TEST_DIR="$(mktemp -d "${TMPDIR:-/tmp}/jichobot-web-search.XXXXXX")"
trap 'rm -rf "$TEST_DIR"' EXIT
swiftc JichoBot/Sources/App/WebSearchTool.swift tests/WebSearchToolTests.swift -o "$TEST_DIR/web-search-tool"
"$TEST_DIR/web-search-tool"
