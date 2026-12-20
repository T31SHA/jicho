import { test } from "node:test";
import assert from "node:assert/strict";
import { countLegacyDevices, isLegacyDevice, needsPairingUpgrade } from "../src/settings/phone-devices.ts";

test("v2-only devices do not need an upgrade", () => {
  const devices = [{ secure: true }, { secure: true }];
  assert.equal(needsPairingUpgrade(devices, 0), false);
  assert.equal(isLegacyDevice(devices[0]), false);
  assert.equal(countLegacyDevices(devices), 0);
});

test("mixed v1 and v2 devices need an upgrade and count only v1", () => {
  const devices = [{ secure: true }, { secure: false }, { secure: false }];
  assert.equal(needsPairingUpgrade(devices, 0), true);
  assert.equal(isLegacyDevice(devices[1]), true);
  assert.equal(countLegacyDevices(devices), 2);
});

test("a connected legacy shared-code phone needs an upgrade when there are no device rows", () => {
  assert.equal(needsPairingUpgrade([], 1), true);
  assert.equal(countLegacyDevices([]), 0);
});

test("empty disconnected and secure-only disconnected states do not need an upgrade", () => {
  assert.equal(needsPairingUpgrade([], 0), false);
  assert.equal(needsPairingUpgrade([{ secure: true }], 0), false);
});
