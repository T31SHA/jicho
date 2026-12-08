import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { PROVIDERS, SUBSCRIPTION_ONLY } from "../src/core/providers.ts";

const registry = JSON.parse(await readFile(new URL("../core/providers/registry.json", import.meta.url), "utf8"));

test("the checked-in provider view round-trips through the shared manifest", () => {
  const byId = new Map(registry.map((p) => [p.id, p]));
  assert.equal(byId.size, registry.length, "registry ids must be unique");
  assert.equal(PROVIDERS.length, registry.length);
  for (const view of PROVIDERS) {
    const p = byId.get(view.id);
    assert.ok(p, `missing ${view.id}`);
    assert.deepEqual({
      id: p.id, name: p.name, accent: p.accent,
      key: p.credential_name ?? null, urlField: p.quirks?.url_field ?? null,
      defaultModel: p.models.default, prefer: p.models.prefer ?? null,
    }, view);
  }
  const subscriptionOnly = registry.filter((p) => p.auth.length === 1 && p.auth[0] === "local_cli_subscription").map((p) => p.id);
  assert.deepEqual(subscriptionOnly, [...SUBSCRIPTION_ONLY]);
});

test("the manifest-only OpenAI-compatible providers appear in the provider view", () => {
  const ids = new Set(PROVIDERS.map((provider) => provider.id));
  for (const id of ["deepseek", "qwen", "moonshot", "mistral", "xai"]) assert.ok(ids.has(id), id);
});
