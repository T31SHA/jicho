import test from "node:test";
import assert from "node:assert/strict";
import { killSwitchMessage, listedSessions, phaseText, pillsBesideList } from "../src/island/sessions.ts";

test("kill switch message distinguishes stopped runs from an idle system", () => {
  assert.equal(killSwitchMessage(2), "Stopped all agents");
  assert.equal(killSwitchMessage(0), "Nothing was running");
});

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

test("one agent pill stays selectable, and two agents move into the list", () => {
  const claude = { id: "integration_claude", source: "agent" };
  const github = { id: "integration_github", source: "service" };
  const alone = pillsBesideList([claude, github], "integration_github");
  assert.deepEqual(alone.list, []);
  assert.deepEqual(alone.pills.map((t) => t.id), ["integration_claude"]);
  const codex = { id: "agent_codex", source: "agent" };
  const both = pillsBesideList([claude, codex, github], "integration_claude");
  assert.deepEqual(both.list.map((t) => t.id), ["integration_claude", "agent_codex"]);
  assert.deepEqual(both.pills.map((t) => t.id), ["integration_github"]);
});
