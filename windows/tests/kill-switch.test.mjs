import { test } from "node:test";
import assert from "node:assert/strict";
import { createTripleEscapeDetector, TRIPLE_ESC_WINDOW_MS } from "../src/core/kill-switch.ts";

test("three presses within 1000ms fire on the third press", () => {
  const detect = createTripleEscapeDetector();
  assert.equal(detect(0), false);
  assert.equal(detect(500), false);
  assert.equal(detect(1000), true);
});

test("two presses do not fire", () => {
  const detect = createTripleEscapeDetector();
  assert.equal(detect(0), false);
  assert.equal(detect(TRIPLE_ESC_WINDOW_MS), false);
});

test("old presses expire and a fourth press can complete a new window", () => {
  const detect = createTripleEscapeDetector();
  assert.equal(detect(0), false);
  assert.equal(detect(500), false);
  assert.equal(detect(1001), false);
  assert.equal(detect(1200), true);
});

test("key repeats do not count", () => {
  const detect = createTripleEscapeDetector();
  assert.equal(detect(0), false);
  assert.equal(detect(100, true), false);
  assert.equal(detect(200), false);
  assert.equal(detect(300), true);
});

test("the window resets after firing", () => {
  const detect = createTripleEscapeDetector();
  assert.equal(detect(0), false);
  assert.equal(detect(100), false);
  assert.equal(detect(200), true);
  assert.equal(detect(201), false);
});
