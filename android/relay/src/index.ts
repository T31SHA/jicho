// JichoBot link relay: a stateless Cloudflare Worker (docs/RELAY_LINK.md).
//
// It forwards opaque, end-to-end encrypted frames between the two peers of a room, a computer and a phone. It never sees a
// content key, stores nothing (no KV, no R2, no database, no storage API call), logs nothing (observability off) and has
// no accounts. The one secret it holds is the deploy-time ACCESS_KEY, which only lets a request create or join a room.
//
// This file answers the HTTP side and refuses everything that is not a well-formed, authorised room request BEFORE a room
// (a Durable Object) is created or contacted.

import { accessKeyOk, parseJoinProof, parseRoomRequest } from "./protocol";
export { Room } from "./room";

export interface Env {
  ROOM: DurableObjectNamespace;
  /** Set with `wrangler secret put ACCESS_KEY`. Never in git. Unset: every room request is refused (fail closed). */
  ACCESS_KEY?: string;
  /** FCM service account JSON, configured with `wrangler secret put FCM_SERVICE_ACCOUNT`. */
  FCM_SERVICE_ACCOUNT?: string;
  /** Base64 encoded 32-byte AES key, configured with `wrangler secret put PUSH_SEAL_KEY`. */
  PUSH_SEAL_KEY?: string;
  /** Optional Workers Rate Limiting binding: new connections per source address. */
  CONNECT_LIMIT?: { limit(options: { key: string }): Promise<{ success: boolean }> };
}

const empty = (status: number) => new Response(null, { status });

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname === "/") {
      return request.method === "GET" ? new Response("JichoBot link relay", { status: 200, headers: { "content-type": "text/plain" } }) : empty(405);
    }
    if (url.pathname.startsWith("/push/")) return handlePush(request, env, url.pathname);
    const target = request.method === "GET" ? parseRoomRequest(url) : null;
    if (!target) return empty(404); // bad path, bad room id, bad role, wrong method: nothing is created
    const ip = request.headers.get("CF-Connecting-IP") ?? "unknown";
    if (env.CONNECT_LIMIT) {
      if (!(await env.CONNECT_LIMIT.limit({ key: ip })).success) return empty(429);
    } else if (!fallbackJoinAllowed(ip)) return empty(429);
    if (!(await accessKeyOk(env.ACCESS_KEY, request.headers.get("Authorization")))) return empty(401);
    if (!parseJoinProof(request.headers.get("Sec-WebSocket-Protocol"))) return empty(400);
    if (request.headers.get("Upgrade")?.toLowerCase() !== "websocket") return empty(426);
    return env.ROOM.get(env.ROOM.idFromName(target.room)).fetch(request);
  },
};

const fallbackJoins = new Map<string, number[]>();
function fallbackJoinAllowed(ip: string): boolean {
  const now = Date.now();
  const times = (fallbackJoins.get(ip) ?? []).filter((time) => now - time < 60_000);
  if (times.length >= 10) return false;
  times.push(now); fallbackJoins.set(ip, times); return true;
}

async function handlePush(request: Request, env: Env, path: string): Promise<Response> {
  if (request.method !== "POST" || !["/push/register", "/push/unregister", "/push/send"].includes(path)) return empty(404);
  if (!(await accessKeyOk(env.ACCESS_KEY, request.headers.get("Authorization")))) return empty(401);
  const raw = await request.text();
  if (raw.length > 8192) return empty(413);
  let body: Record<string, unknown>;
  try { body = JSON.parse(raw); } catch { return empty(400); }
  if (typeof body.room !== "string" || !/^[A-Za-z0-9_-]{22}$/.test(body.room) || typeof body.device_id !== "string" || !body.device_id || body.device_id.length > 64) return empty(400);
  const id = env.ROOM.idFromName(body.room);
  if (path === "/push/register" && (typeof body.token !== "string" || body.token.length > 4096 || body.platform !== "android")) return empty(400);
  if (path === "/push/send" && (typeof body.id !== "string" || body.id.length > 64 || typeof body.ciphertext !== "string" || body.ciphertext.length > 3000)) return empty(400);
  return env.ROOM.get(id).fetch(new Request(`https://room.invalid${path}`, { method: "POST", headers: { "content-type": "application/json" }, body: raw }));
}
