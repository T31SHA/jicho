import { env, exports } from "cloudflare:workers";
import { evictDurableObject, listDurableObjectIds, runDurableObjectAlarm, runInDurableObject } from "cloudflare:test";
import { afterEach, describe, expect, it, vi } from "vitest";
import worker from "../src/index.ts";
import { sealEndpoint } from "../src/push.ts";
import { ACCESS, behaviour, offer, open, proofOf, randomRoom, type Conn, type Harness, type Msg, type Options } from "./behaviour.ts";

type Anything = Record<string, unknown>;
const mutableEnv = env as unknown as Anything;
const roomStub = (room: string) => env.ROOM.get(env.ROOM.idFromName(room));
const pushRequest = (path: string, body: Record<string, unknown>, key: string | null = ACCESS) => exports.default.fetch(`https://relay.test${path}`, {
  method: "POST", headers: { "content-type": "application/json", ...(key === null ? {} : { Authorization: `Bearer ${key}` }) }, body: JSON.stringify(body),
});
const pushBody = (room: string, extra: Record<string, unknown>) => ({ room, device_id: "phone-1", ...extra });

afterEach(() => vi.unstubAllGlobals());

function wrap(ws: WebSocket): Conn {
  ws.binaryType = "arraybuffer"; // workerd's default is a Blob
  const queue: Msg[] = [];
  let wake: (() => void) | undefined;
  const push = (m: Msg) => {
    queue.push(m);
    wake?.();
  };
  ws.addEventListener("message", (e) => {
    const d = e.data as string | ArrayBuffer;
    push(typeof d === "string" ? { kind: "text", data: d } : { kind: "binary", data: new Uint8Array(d) });
  });
  ws.addEventListener("close", (e) => push({ kind: "close", code: e.code, reason: e.reason }));
  const next = async (timeoutMs = 1500): Promise<Msg> => {
    const until = Date.now() + timeoutMs;
    while (queue.length === 0) {
      if (Date.now() > until) throw new Error("timed out waiting for a message");
      await new Promise<void>((r) => {
        wake = r;
        setTimeout(r, 25);
      });
    }
    return queue.shift()!;
  };
  return {
    next,
    quiet: async (ms = 200) => {
      const until = Date.now() + ms;
      while (Date.now() < until) {
        if (queue.length > 0) return false;
        await new Promise((r) => setTimeout(r, 15));
      }
      return queue.length === 0;
    },
    send: (d) => ws.send(d),
    close: (code, reason) => ws.close(code ?? 1000, reason ?? ""),
  };
}

async function upgrade(room: string, role: string, o: Options = {}): Promise<Response> {
  const headers: Record<string, string> = { Upgrade: "websocket" };
  if (o.key !== null) headers.Authorization = `Bearer ${o.key ?? ACCESS}`;
  const protocols = o.protocols ?? offer(o.proof ?? proofOf(1));
  if (protocols) headers["Sec-WebSocket-Protocol"] = protocols;
  return exports.default.fetch(`https://relay.test/v1/room/${room}?role=${role}`, { headers });
}

const harness = async (): Promise<Harness> => ({
  async http(path, method = "GET") {
    const r = await exports.default.fetch(`https://relay.test${path}`, { method });
    return { status: r.status, text: await r.text() };
  },
  async connect(room, role, o = {}) {
    const res = await upgrade(room, role, o);
    if (res.status !== 101) return { refused: res.status };
    const ws = res.webSocket!;
    ws.accept();
    return wrap(ws);
  },
  async setAccessKey(key) {
    mutableEnv.ACCESS_KEY = key; // the Worker and every Room read the configured key from env
  },
  roomsCreated: async () => (await listDurableObjectIds(env.ROOM)).length,
  stop: async () => {},
});

behaviour("Worker (workerd)", harness);

describe("Worker only", () => {
  it("push endpoints authenticate, enforce configured secrets, and leave room joins available", async () => {
    const room = randomRoom();
    const args = pushBody(room, { platform: "android", endpoint: "https://push.example.test/e" });
    expect((await pushRequest("/push/register", args, "wrong-access-key-value-0000000000")).status).toBe(401);
    expect((await pushRequest("/push/register", args, null)).status).toBe(401);
    mutableEnv.PUSH_SEAL_KEY = undefined;
    expect((await pushRequest("/push/register", args)).status).toBe(503);
    expect((await pushRequest("/push/send", pushBody(room, { id: "a", ciphertext: "Y2lwaGVydGV4dA" }))).status).toBe(503);
    mutableEnv.PUSH_SEAL_KEY = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32))));
    expect((await pushRequest("/push/send", pushBody(room, { id: "a", ciphertext: "Y2lwaGVydGV4dA" }))).status).toBe(404);
    const socket = await open(await harness(), room, "pc");
    socket.close();
  });

  it("registers, seals the endpoint, sends the sealed payload, and unregisters through the Worker", async () => {
    const room = randomRoom(), endpoint = "https://push.example.test/secret-endpoint", ciphertext = "opaque-ciphertext-value";
    const seal = crypto.getRandomValues(new Uint8Array(32));
    mutableEnv.PUSH_SEAL_KEY = btoa(String.fromCharCode(...seal));
    const calls: Array<{ url: string; init?: RequestInit }> = [];
    vi.stubGlobal("fetch", async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input); calls.push({ url, init });
      return new Response(null, { status: 201 });
    });
    const log = vi.spyOn(console, "log"), error = vi.spyOn(console, "error");
    expect((await pushRequest("/push/register", pushBody(room, { platform: "android", endpoint }))).status).toBe(204);
    const stored = await runInDurableObject(roomStub(room), async (_instance, state) => state.storage.get<{ endpoint: string }>("push:phone-1"));
    expect(stored?.endpoint).not.toContain(endpoint);
    expect((await pushRequest("/push/send", pushBody(room, { id: "approval-1", ciphertext }))).status).toBe(202);
    expect(calls.map(c => c.url)).toEqual([endpoint]);
    expect(calls[0].init?.headers).toMatchObject({ "content-type": "application/octet-stream", TTL: "600" });
    expect(calls[0].init?.redirect).toBe("manual");
    expect(calls[0].init?.signal).toBeInstanceOf(AbortSignal);
    expect(JSON.parse(String(calls[0].init?.body))).toEqual({ t: "approval.v2", id: "approval-1", c: ciphertext });
    for (const spy of [log, error]) for (const args of spy.mock.calls.flat()) expect(String(args)).not.toContain(endpoint), expect(String(args)).not.toContain(ciphertext);
    expect((await pushRequest("/push/unregister", pushBody(room, {}))).status).toBe(204);
    expect((await pushRequest("/push/send", pushBody(room, { id: "approval-2", ciphertext }))).status).toBe(404);
    const limitedRoom = randomRoom();
    expect((await pushRequest("/push/register", pushBody(limitedRoom, { platform: "android", endpoint }))).status).toBe(204);
    for (let i = 0; i < 60; i++) expect((await pushRequest("/push/send", pushBody(limitedRoom, { id: `limit-${i}`, ciphertext }))).status).toBe(202);
    expect((await pushRequest("/push/send", pushBody(limitedRoom, { id: "limit-61", ciphertext }))).status).toBe(429);
  });

  it("returns push errors and removes endpoints reported gone", async () => {
    const room = randomRoom(), seal = crypto.getRandomValues(new Uint8Array(32));
    mutableEnv.PUSH_SEAL_KEY = btoa(String.fromCharCode(...seal));
    expect((await pushRequest("/push/send", pushBody(room, { id: "a", ciphertext: "Y2lwaGVydGV4dA" }))).status).toBe(404);
    const tooLarge = await exports.default.fetch("https://relay.test/push/register", { method: "POST", headers: { Authorization: `Bearer ${ACCESS}` }, body: "x".repeat(8193) });
    expect([400, 413]).toContain(tooLarge.status);
    // Seed via the endpoint, then model a distributor endpoint that has expired.
    expect((await pushRequest("/push/register", pushBody(room, { platform: "android", endpoint: "https://push.example.test/gone" }))).status).toBe(204);
    vi.stubGlobal("fetch", async () => new Response(null, { status: 410 }));
    expect((await pushRequest("/push/send", pushBody(room, { id: "gone", ciphertext: "Y2lwaGVydGV4dA" }))).status).toBe(404);
    expect(await runInDurableObject(roomStub(room), async (_instance, state) => state.storage.get("push:phone-1"))).toBeUndefined();
  });

  it("rejects unsafe endpoints at registration and send, and aborts sends after ten seconds", async () => {
    const room = randomRoom();
    mutableEnv.PUSH_SEAL_KEY = btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32))));
    for (const endpoint of ["http://push.example.test/e", "file:///tmp/x", "https://user:pass@push.example.test/e", "https://@push.example.test/e", "https://push.example.test/e#frag", "https://push.example.test/e#", "https://127.0.0.1/e", "https://2130706433/e", "https://0x7f.1/e", "https://10.1.2.3/e", "https://100.64.0.1/e", "https://[::1]/e", "https://[::7f00:1]/e", "https://[::ffff:127.0.0.1]/e", "https://[::ffff:0808:0808]/e", "https://[fc00::7]/e", "https://[fe80::1]/e", "https://printer.local/e", "https://x.internal/e", "https://localhost./e", `https://push.example.test/${"x".repeat(2050)}`]) {
      expect((await pushRequest("/push/register", pushBody(room, { platform: "android", endpoint }))).status, endpoint).toBe(400);
    }
    const storedEndpoint = await sealEndpoint(mutableEnv.PUSH_SEAL_KEY as string, "http://127.0.0.1/private");
    await runInDurableObject(roomStub(room), async (_instance, state) => state.storage.put("push:phone-1", { platform: "android", endpoint: storedEndpoint }));
    expect((await pushRequest("/push/send", pushBody(room, { id: "unsafe", ciphertext: "Y2lwaGVydGV4dA" }))).status).toBe(404);
    expect(await runInDurableObject(roomStub(room), async (_instance, state) => state.storage.get("push:phone-1"))).toBeUndefined();

    const timeoutRoom = randomRoom();
    expect((await pushRequest("/push/register", pushBody(timeoutRoom, { platform: "android", endpoint: "https://push.example.test/slow" }))).status).toBe(204);
    vi.stubGlobal("fetch", (_input: RequestInfo | URL, init?: RequestInit) => new Promise((_resolve, reject) => {
      init?.signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")));
    }));
    const pending = pushRequest("/push/send", pushBody(timeoutRoom, { id: "slow", ciphertext: "Y2lwaGVydGV4dA" }));
    expect((await pending).status).toBe(503);
    vi.unstubAllGlobals();
  }, 15_000);

  it("cleans an idle room alarm and re-arms while activity is recent", async () => {
    const room = randomRoom(); await pushRequest("/push/unregister", pushBody(room, {}));
    const stub = roomStub(room);
    await runInDurableObject(stub, async (_instance, state) => { await state.storage.put("push:cleanup", { endpoint: "sealed" }); await state.storage.put("activity", Date.now() - 25 * 60 * 60 * 1000); await state.storage.setAlarm(Date.now() + 60_000); });
    expect(await runDurableObjectAlarm(stub)).toBe(true);
    expect(await runInDurableObject(stub, async (_instance, state) => [...(await state.storage.list()).keys()])).toEqual([]);
    await pushRequest("/push/unregister", pushBody(room, {}));
    await runInDurableObject(stub, async (_instance, state) => { await state.storage.put("push:keep", { endpoint: "sealed" }); await state.storage.put("activity", Date.now()); await state.storage.setAlarm(Date.now() + 60_000); });
    expect(await runDurableObjectAlarm(stub)).toBe(true);
    expect(await runInDurableObject(stub, async (_instance, state) => [...(await state.storage.list()).keys()])).toContain("push:keep");
    expect(await runInDurableObject(stub, async (_instance, state) => state.storage.getAlarm())).toBeGreaterThan(Date.now());
  });

  it("never contacts a room for a request it refuses (a stand-in room namespace records every call)", async () => {
    const calls: string[] = [];
    const fake = {
      idFromName: (n: string) => (calls.push(`id:${n}`), n),
      get: (id: string) => (calls.push(`get:${id}`), { fetch: async () => new Response(null, { status: 200 }) }),
    };
    const base = { ROOM: fake, ACCESS_KEY: ACCESS } as never;
    const room = randomRoom();
    const ws = { Upgrade: "websocket", "Sec-WebSocket-Protocol": offer(proofOf(1)) };
    const refused = [
      new Request("https://r.test/v1/room/bad?role=pc", { headers: { ...ws, Authorization: `Bearer ${ACCESS}` } }),
      new Request(`https://r.test/v1/room/${room}?role=x`, { headers: { ...ws, Authorization: `Bearer ${ACCESS}` } }),
      new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: ws }),
      new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: { ...ws, Authorization: "Bearer nope-nope-nope-nope-nope" } }),
      new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: { Upgrade: "websocket", Authorization: `Bearer ${ACCESS}` } }),
      new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: { "Sec-WebSocket-Protocol": offer(proofOf(1)), Authorization: `Bearer ${ACCESS}` } }),
      new Request(`https://r.test/v1/room/${room}?role=pc`, { method: "POST", headers: { ...ws, Authorization: `Bearer ${ACCESS}` } }),
    ];
    const statuses = [];
    for (const r of refused) statuses.push((await worker.fetch(r, base)).status);
    expect(statuses).toEqual([404, 404, 401, 401, 400, 426, 404]);
    expect(calls).toEqual([]);
    // And the same request, well-formed, reaches exactly one room, the one named by the id.
    const ok = await worker.fetch(new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: { ...ws, Authorization: `Bearer ${ACCESS}` } }), base);
    expect(ok.status).toBe(200);
    expect(calls).toEqual([`id:${room}`, `get:${room}`]);
  });

  it("asks the rate limiter first: a limited address gets 429 before the key is even compared", async () => {
    const keys: string[] = [];
    const limited = { limit: async ({ key }: { key: string }) => (keys.push(key), { success: false }) };
    const base = { ROOM: {}, ACCESS_KEY: ACCESS, CONNECT_LIMIT: limited } as never;
    const room = randomRoom();
    const r = await worker.fetch(new Request(`https://r.test/v1/room/${room}?role=pc`, { headers: { "CF-Connecting-IP": "203.0.113.9", Authorization: "Bearer wrong-wrong-wrong-wrong" } }), base);
    expect(r.status).toBe(429);
    expect(keys).toEqual(["203.0.113.9"]);
    // A path that is not a room request costs the limiter nothing.
    keys.length = 0;
    expect((await worker.fetch(new Request("https://r.test/nope"), base)).status).toBe(404);
    expect(keys).toEqual([]);
  });

  it("stores only an idle timestamp for room expiry through a conversation", async () => {
    const room = randomRoom();
    const pc = await open(await harness(), room, "pc");
    const phone = await open(await harness(), room, "phone");
    await pc.next();
    await phone.next();
    for (let i = 0; i < 20; i++) {
      pc.send(new Uint8Array([i]));
      await phone.next();
    }
    const stub = env.ROOM.get(env.ROOM.idFromName(room));
    const keys = await runInDurableObject(stub, async (_instance, state) => [...(await state.storage.list()).keys()]);
    expect(keys).toEqual(["activity"]);
  });

  it("survives hibernation: the roles, the join proof and the access generation live in the sockets", async () => {
    const h = await harness();
    const room = randomRoom();
    const pc = await open(h, room, "pc");
    const phone = await open(h, room, "phone");
    await pc.next();
    await phone.next();
    await evictDurableObject(env.ROOM.get(env.ROOM.idFromName(room)), { webSockets: "hibernate" });
    phone.send(new Uint8Array([42]));
    expect(await pc.next(5000)).toEqual({ kind: "binary", data: new Uint8Array([42]) });
    // The join proof is still enforced after the room woke up again.
    const intruder = await open(h, room, "pc", { proof: proofOf(2) });
    expect(await intruder.next()).toEqual({ kind: "close", code: 1008, reason: "join proof" });
  });

  it("a room with no socket left remembers nothing: the next pair may use another join proof", async () => {
    const h = await harness();
    const room = randomRoom();
    const a = await open(h, room, "pc", { proof: proofOf(1) });
    a.close(1000, "bye");
    await new Promise((r) => setTimeout(r, 100));
    const b = await open(h, room, "pc", { proof: proofOf(2) });
    b.send(new Uint8Array([1])); // accepted: a different proof is fine for an empty room
    expect(await b.next()).toEqual({ kind: "text", data: '{"peer":"offline"}' });
  });
});
