import test from "node:test";
import assert from "node:assert/strict";
import { listedSessions, phaseText } from "../src/island/sessions.ts";

test("the session list is the agent pills, and a v2 phase replaces the pill state", () => {
  const tasks = [
    { id: "integration_claude", source: "agent", state: "working", corePhase: "tool" },
    { id: "agent_codex", source: "agent", state: "thinking" },
    { id: "integration_github", source: "service", state: "idle" },
  ];
  assert.deepEqual(listedSessions(tasks).map((t) => t.id), ["integration_claude", "agent_codex"]);
  assert.equal(phaseText(tasks[0]), "tool");
  assert.equal(phaseText(tasks[1]), "thinking");
  assert.equal(phaseText({ state: "idle", corePhase: "  " }), "idle");
});
