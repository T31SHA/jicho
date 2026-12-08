import test from "node:test";
import assert from "node:assert/strict";
import { approvalBadge, isApproveShortcut, pendingApprovals, riskOf, sourceLabel } from "../src/island/approvals-list.ts";
import { State } from "../src/core/state.ts";

const a = (requestId, questions) => ({ requestId, sessionId: "s", pillId: "p", tool: "Bash", command: "echo hi", ...(questions ? { questions: [] } : {}) });

test("pending approvals preserve front then queue and exclude questions", () => {
  assert.deepEqual(pendingApprovals({ pendingApproval: a("1"), approvalQueue: [a("2"), a("q", true), a("3")] }).map(x => x.requestId), ["1", "2", "3"]);
  assert.deepEqual(pendingApprovals({ pendingApproval: a("q", true), approvalQueue: [] }), []);
});

test("approval badge caps at nine", () => {
  assert.equal(approvalBadge(0), ""); assert.equal(approvalBadge(1), "1"); assert.equal(approvalBadge(9), "9"); assert.equal(approvalBadge(10), "9+");
});

test("risk classes, compounds and quoted separators", () => {
  for (const [tool, cmd, want] of [["Read","x","read"],["Edit","x","write"],["WebFetch","url","network"],["Bash","echo ok","exec"],["Bash","rm -rf x","destructive"],["Bash","cat ~/.ssh/id_rsa","secret"],["unknown","x","exec"],["Bash","cat x && rm -rf y","destructive"],["Bash",'echo "a && b"',"exec"],["Bash","echo x | curl url","exec"]]) assert.equal(riskOf(tool, cmd), want, `${tool}: ${cmd}`);
});

test("approve shortcut honors platform modifiers", () => {
  const e = (x={}) => ({ key:"Enter", ctrlKey:false, metaKey:false, shiftKey:false, altKey:false, ...x });
  assert.equal(isApproveShortcut(e({ctrlKey:true}), false), true);
  assert.equal(isApproveShortcut(e({metaKey:true}), false), false);
  assert.equal(isApproveShortcut(e({metaKey:true}), true), true);
  assert.equal(isApproveShortcut(e({ctrlKey:true}), true), false);
  assert.equal(isApproveShortcut(e({ctrlKey:true, shiftKey:true}), false), false);
  assert.equal(isApproveShortcut(e({ctrlKey:true, altKey:true}), false), false);
});

test("source labels use only exe basename", () => {
  assert.equal(sourceLabel({pid:1234, exe:"C:\\Users\\me\\claude.exe"}), "claude.exe (pid 1234)");
  assert.equal(sourceLabel({exe:"claude.exe"}), ""); assert.equal(sourceLabel({pid:7}), "pid 7"); assert.equal(sourceLabel(null), "");
});

test("State swaps a selected queued request and retains queue order", () => {
  State.pendingApproval = a("front"); State.approvalQueue = [a("one"), a("two"), a("three")];
  assert.equal(State.swapApproval("two"), true);
  assert.equal(State.pendingApproval.requestId, "two");
  assert.deepEqual(State.approvalQueue.map(x => x.requestId), ["one", "front", "three"]);
  assert.equal(State.swapApproval("missing"), false);
  State.pendingApproval = null; State.approvalQueue = [];
});
