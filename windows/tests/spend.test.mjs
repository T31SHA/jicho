import { test } from "node:test";
import assert from "node:assert/strict";
import { spendDisplay } from "../src/core/spend.ts";

const status = (spentUsd, capUsd, warnAt = 0.8) => ({ month: "2026-12", spentUsd, capUsd, warnAt });

test("spend display formats amounts and has no progress without a cap", () => {
  assert.deepEqual(spendDisplay(status(1.239, null)), {
    spent: "1.24", cap: null, percent: 0, level: "normal",
  });
});

test("spend display warns at warnAt and becomes dangerous at the cap", () => {
  assert.equal(spendDisplay(status(79.99, 100)).level, "normal");
  assert.equal(spendDisplay(status(80, 100)).level, "warning");
  assert.equal(spendDisplay(status(100, 100)).level, "danger");
  assert.equal(spendDisplay(status(150, 100)).percent, 100);
});
