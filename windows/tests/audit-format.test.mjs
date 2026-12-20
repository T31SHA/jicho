import test from "node:test";
import assert from "node:assert/strict";
import { formatAuditJsonl, formatAuditRow } from "../src/settings/audit-format.ts";

test("audit rows use local time and shorten long approval ids", () => {
  const row = formatAuditRow({ atMs: 0, source: "phone", decision: "allow", approvalId: "approval-123456789" });
  assert.equal(row.time, new Date(0).toLocaleString());
  assert.equal(row.approvalId, "approval…789");
  assert.equal(row.source, "phone");
});

test("audit JSONL is empty when there are no rows", () => {
  assert.equal(formatAuditJsonl([]), "");
});

test("audit JSONL contains one complete object per line and a trailing newline", () => {
  const rows = [
    { atMs: 0, source: "phone", decision: "allow", approvalId: "a1" },
    { atMs: 1234, source: "desktop", decision: "deny", approvalId: "a2" },
  ];
  const jsonl = formatAuditJsonl(rows);
  assert.equal(jsonl.endsWith("\n"), true);
  const objects = jsonl.trimEnd().split("\n").map((line) => JSON.parse(line));
  assert.deepEqual(objects, rows.map((row) => ({ ...row, isoTime: new Date(row.atMs).toISOString() })));
});
