import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { readFileSync } from "node:fs";
import { describe, it } from "node:test";
import { accessKeyOk, bearer, memoryLimiter, sameSecret } from "../src/guard.ts";
import { handle, resetProviderTokenCache, type Env } from "../src/index.ts";

const KEY = "relay-access-key-test";

function env(overrides: Partial<Env> = {}): Env {
  return {
    APNS_KEY: pem(),
    APNS_KEY_ID: "KEYID12345",
    APNS_TEAM_ID: "TEAMID1234",
    APNS_TOPIC: "org.jichobot.JichoBot.push-type.liveactivity",
    ACCESS_KEY: KEY,
    ...overrides,
  };
}

function pem(): string {
  const { privateKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  return privateKey.export({ type: "pkcs8", format: "pem" }).toString();
}

function state() {
  return {
    pillId: "integration_claude",
    agent: "Claude",
    color: "#C4B5FD",
    state: "working",
    statusText: "working",
    tone: "working",
    stepIndex: 1,
    stepCount: 3,
    others: 0,
  };
}

function post(body: unknown, headers: Record<string, string> = {}): Request {
  return new Request("https://relay.example/v1/live-activity", {
    method: "POST",
    headers: { "content-type": "application/json", authorization: `Bearer ${KEY}`, ...headers },
    body: JSON.stringify(body),
  });
}

describe("access key", () => {
  it("fails closed when the secret is missing, short, or the header is wrong", async () => {
    assert.equal(bearer(null), null);
    assert.equal(bearer("Basic abc"), null);
    assert.equal(bearer("Bearer short"), null);
    assert.equal(bearer(`Bearer ${KEY}`), KEY);
    assert.equal(await accessKeyOk(undefined, `Bearer ${KEY}`), false);
    assert.equal(await accessKeyOk("too-short", `Bearer too-short`), false);
    assert.equal(await accessKeyOk(KEY, null), false);
    assert.equal(await accessKeyOk(KEY, "Bearer wrong-key-value"), false);
    assert.equal(await accessKeyOk(KEY, `Bearer ${KEY}`), true);
    assert.equal(await sameSecret("same-secret-value", "same-secret-value"), true);
    assert.equal(await sameSecret("same-secret-value", "other-secret-val"), false);
  });
});

describe("live activity endpoint", () => {
  it("answers the health check without a key", async () => {
    const response = await handle(new Request("https://relay.example/"), env({ ACCESS_KEY: undefined }));
    assert.equal(response.status, 200);
    assert.equal(await response.text(), "JichoBot relay");
  });

  it("refuses a push when the key is missing or wrong, and does not call Apple", async () => {
    let called = false;
    const fetchImpl: typeof fetch = async () => {
      called = true;
      return new Response("ok", { status: 200 });
    };
    const missing = await handle(post({}), env({ ACCESS_KEY: undefined }), { fetch: fetchImpl });
    const wrong = await handle(post({}, { authorization: "Bearer not-the-real-key" }), env(), { fetch: fetchImpl });
    assert.equal(missing.status, 401);
    assert.equal(wrong.status, 401);
    assert.equal(await wrong.text(), "unauthorized");
    assert.equal(called, false);
  });

  it("rejects a bad body after the key checks out", async () => {
    const response = await handle(post({ token: "nope" }), env());
    assert.equal(response.status, 400);
  });

  it("rejects an oversized body", async () => {
    const response = await handle(post({}), env(), {});
    const huge = new Request("https://relay.example/v1/live-activity", {
      method: "POST",
      headers: { authorization: `Bearer ${KEY}`, "content-length": "99999" },
      body: "{}",
    });
    const response2 = await handle(huge, env());
    assert.equal(response.status, 400);
    assert.equal(response2.status, 413);
  });

  it("forwards a valid push and only the known state fields", async () => {
    resetProviderTokenCache();
    let captured = "";
    let url = "";
    const fetchImpl: typeof fetch = async (input, init) => {
      url = String(input);
      captured = String(init?.body ?? "");
      return new Response("", { status: 200 });
    };
    const token = "ab".repeat(32);
    const response = await handle(post({
      token,
      env: "sandbox-nope",
      event: "start",
      state: { ...state(), secret: "do-not-forward", approval: "ab".repeat(32) },
    }), env(), { fetch: fetchImpl, now: () => 1_700_000_000_000 });
    assert.equal(response.status, 400, "sandbox-nope is not an env");

    const ok = await handle(post({
      token,
      env: "production",
      event: "start",
      urgent: false,
      state: { ...state(), secret: "do-not-forward" },
    }), env(), { fetch: fetchImpl, now: () => 1_700_000_000_000 });
    assert.equal(ok.status, 200);
    assert.equal(url, `https://api.push.apple.com/3/device/${token}`);
    const payload = JSON.parse(captured);
    assert.equal(payload.aps["content-state"].secret, undefined);
    assert.equal(payload.aps["content-state"].agent, "Claude");
    assert.equal(payload.aps.event, "start");
  });

  it("stops answering once the address is over its limit", async () => {
    let now = 1_000_000;
    const limiter = memoryLimiter(2, 60_000, () => now);
    const fetchImpl: typeof fetch = async () => new Response("", { status: 200 });
    const body = { token: "cd".repeat(32), env: "development", event: "update", state: state() };
    const deps = { fetch: fetchImpl, limiter, now: () => now };
    assert.equal((await handle(post(body), env(), deps)).status, 200);
    assert.equal((await handle(post(body), env(), deps)).status, 200);
    const blocked = await handle(post(body), env(), deps);
    assert.equal(blocked.status, 429);
    now += 60_000;
    assert.equal((await handle(post(body), env(), deps)).status, 200);
  });

  it("honours the Cloudflare rate limit binding", async () => {
    let called = false;
    const fetchImpl: typeof fetch = async () => {
      called = true;
      return new Response("", { status: 200 });
    };
    const binding = { async limit() { return { success: false }; } };
    const response = await handle(
      post({ token: "ef".repeat(32), env: "production", event: "end", state: state() }),
      env({ LIVE_ACTIVITY_LIMIT: binding }),
      { fetch: fetchImpl },
    );
    assert.equal(response.status, 429);
    assert.equal(called, false);
  });
});

describe("source guards", () => {
  it("does not log, and the access key is not written into wrangler.toml", () => {
    const source = readFileSync(new URL("../src/index.ts", import.meta.url), "utf8")
      + readFileSync(new URL("../src/guard.ts", import.meta.url), "utf8");
    const code = source.replace(/\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
    assert.equal(code.includes("console."), false);
    const toml = readFileSync(new URL("../wrangler.toml", import.meta.url), "utf8");
    assert.match(toml, /\[observability\]\s*\nenabled = false/);
    assert.match(toml, /\[\[ratelimits\]\]/);
    assert.match(toml, /name = "LIVE_ACTIVITY_LIMIT"/);
    assert.doesNotMatch(toml, /ACCESS_KEY\s*=/);
  });
});
