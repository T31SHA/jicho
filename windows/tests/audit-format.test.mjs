import test from "node:test";
import assert from "node:assert/strict";
import { formatAuditRow } from "../src/settings/audit-format.ts";

test("audit rows use local time and shorten long approval ids", () => {
  const row = formatAuditRow({ atMs: 0, source: "phone", decision: "allow", approvalId: "approval-123456789" });
  assert.equal(row.time, new Date(0).toLocaleString());
  assert.equal(row.approvalId, "approval…789");
  assert.equal(row.source, "phone");
});
