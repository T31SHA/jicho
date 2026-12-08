// One room = one Durable Object, named by the room id. At most one live socket per role (pc, phone); frames from one go to
// the other as they are. It never parses, buffers or stores a frame. Hibernation API: an idle room costs nothing.
//
// Everything it remembers lives in the sockets' attachments (hibernation state, not storage): the role, the join verifier
// and the access-key generation the socket was admitted under. When the last socket is gone, nothing is left.

import { DurableObject } from "cloudflare:workers";
import type { Env } from "./index";
import { sealEndpoint, unsealEndpoint, sendUnifiedPush, validateEndpoint } from "./push";
import {
  Bucket, MAX_FRAME, PEER_OFFLINE, PEER_ONLINE, RATE_BURST, RATE_PER_SECOND, SUBPROTOCOL,
  accessGeneration, joinVerifier, otherRole, parseJoinProof, parseRoomRequest,
  type Role,
} from "./protocol";

interface Attachment {
  role: Role;
  verifier: string;
  gen: string;
  replaced?: boolean;
}

const OPEN = 1;

export class Room extends DurableObject<Env> {
  /** One token bucket for the room; a room that hibernated has no flood in progress. */
  private readonly roomBucket = new Bucket(RATE_PER_SECOND, RATE_BURST);
  private readonly overLimit = new Map<WebSocket, number>();
  private readonly pushSends: number[] = [];
  private lastTouchWrite = 0;

  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    // The platform answers this itself, without waking the room: the clients' heartbeat.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    if (url.pathname.startsWith("/push/")) { await this.touch(); return this.push(request, url.pathname); }
    await this.touch();
    const target = parseRoomRequest(new URL(request.url));
    const proof = parseJoinProof(request.headers.get("Sec-WebSocket-Protocol"));
    if (!target || !proof || request.headers.get("Upgrade")?.toLowerCase() !== "websocket") return new Response(null, { status: 400 });

    const verifier = await joinVerifier(proof);
    const gen = await accessGeneration(this.env.ACCESS_KEY);
    const live = this.live();
    const wrongProof = live.length > 0 && attachmentOf(live[0]).verifier !== verifier;

    const pair = new WebSocketPair();
    const [client, server] = [pair[0], pair[1]];
    if (wrongProof) {
      // The room is held by someone else's key. Accept, then say why, so the client can show "room is taken".
      server.accept();
      server.close(1008, "join proof");
      return new Response(null, { status: 101, webSocket: client, headers: { "Sec-WebSocket-Protocol": SUBPROTOCOL } });
    }

    // A new socket for a role replaces the old one of that role.
    for (const old of live) {
      const att = attachmentOf(old);
      if (att.role === target.role) {
        old.serializeAttachment({ ...att, replaced: true });
        old.close(1000, "replaced");
      }
    }

    this.ctx.acceptWebSocket(server, [target.role]);
    server.serializeAttachment({ role: target.role, verifier, gen } satisfies Attachment);
    if (this.peerOf(target.role, server)) {
      server.send(PEER_ONLINE);
      this.peerOf(target.role, server)?.send(PEER_ONLINE);
    }
    return new Response(null, { status: 101, webSocket: client, headers: { "Sec-WebSocket-Protocol": SUBPROTOCOL } });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const att = attachmentOf(ws);
    // The key the socket was admitted under must still be the configured one (rotation closes live sockets here).
    if (!att.gen || att.gen !== (await accessGeneration(this.env.ACCESS_KEY))) {
      ws.close(1008, "access key changed");
      return;
    }
    // "ping" never gets here (the platform answers it). Nothing else may be text.
    if (typeof message === "string") {
      ws.close(1003, "binary only");
      return;
    }
    if (message.byteLength > MAX_FRAME) {
      ws.close(1009, "too big");
      return;
    }
    if (!this.roomBucket.take()) {
      const strikes = (this.overLimit.get(ws) ?? 0) + 1;
      this.overLimit.set(ws, strikes);
      // Drop each excess frame; ten consecutive over-limit frames close the abusive socket once.
      if (strikes >= 10) { this.overLimit.delete(ws); ws.close(1008, "sustained rate"); }
      return;
    }
    this.overLimit.delete(ws);
    await this.touch();
    const peer = this.peerOf(att.role, ws);
    if (!peer) {
      ws.send(PEER_OFFLINE); // nothing is buffered: the frame is dropped
      return;
    }
    peer.send(message);
  }

  async webSocketClose(ws: WebSocket, code: number, _reason: string, _wasClean: boolean): Promise<void> {
    await this.touch();
    this.gone(ws);
    try {
      ws.close(code >= 1000 && code <= 1011 && code !== 1005 && code !== 1006 ? code : 1000, "");
    } catch {
      /* already closed */
    }
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    await this.touch();
    this.gone(ws);
  }

  // ── helpers ────────────────────────────────────────────────────────────────────

  private live(): WebSocket[] {
    return this.ctx.getWebSockets().filter((w) => w.readyState === OPEN && !attachmentOf(w).replaced);
  }

  async alarm(): Promise<void> {
    const last = await this.ctx.storage.get<number>("activity") ?? Date.now();
    if (this.live().length === 0 && Date.now() - last >= 24 * 60 * 60 * 1000) await this.ctx.storage.deleteAll();
    else await this.ctx.storage.setAlarm(Date.now() + 60 * 60 * 1000);
  }

  private async touch(): Promise<void> {
    const now = Date.now();
    if (now - this.lastTouchWrite < 60 * 60 * 1000) return;
    this.lastTouchWrite = now;
    await this.ctx.storage.put("activity", now);
    await this.ctx.storage.setAlarm(now + 60 * 60 * 1000);
  }

  private async push(request: Request, path: string): Promise<Response> {
    let body: Record<string, unknown>;
    try { body = await request.json() as Record<string, unknown>; } catch { return new Response(null, { status: 400 }); }
    if (path === "/push/register") {
      const endpoint = body.endpoint ?? body.token;
      if (body.platform !== "android" || !validateEndpoint(endpoint)) return new Response(null, { status: 400 });
      if (!this.env.PUSH_SEAL_KEY) return new Response(null, { status: 503 });
      await this.ctx.storage.put(`push:${body.device_id as string}`, { platform: "android", endpoint: await sealEndpoint(this.env.PUSH_SEAL_KEY, endpoint) });
      return new Response(null, { status: 204 });
    }
    if (path === "/push/unregister") {
      await this.ctx.storage.delete(`push:${body.device_id as string}`);
      return new Response(null, { status: 204 });
    }
    if (path !== "/push/send" || typeof body.id !== "string" || body.id.length > 64 || typeof body.ciphertext !== "string" || body.ciphertext.length > 3000 || !/^[A-Za-z0-9_-]+$/.test(body.ciphertext)) return new Response(null, { status: 400 });
    if (!this.env.PUSH_SEAL_KEY) return new Response(null, { status: 503 });
    const now = Date.now();
    while (this.pushSends.length && now - this.pushSends[0] >= 60_000) this.pushSends.shift();
    if (this.pushSends.length >= 60) return new Response(null, { status: 429 });
    this.pushSends.push(now);
    const key = `push:${body.device_id as string}`;
    const saved = await this.ctx.storage.get<{ platform: string; endpoint?: string; token?: string }>(key);
    if (!saved) return new Response(null, { status: 404 });
    let endpoint: string;
    // A destination sealed under an older PUSH_SEAL_KEY cannot be opened: forget it; the phone registers again.
    try { endpoint = await unsealEndpoint(this.env.PUSH_SEAL_KEY, saved.endpoint ?? saved.token ?? ""); }
    catch { await this.ctx.storage.delete(key); return new Response(null, { status: 404 }); }
    if (!validateEndpoint(endpoint)) { await this.ctx.storage.delete(key); return new Response(null, { status: 404 }); }
    let sent: "unregistered" | "sent";
    try { sent = await sendUnifiedPush(endpoint, body.id, body.ciphertext); }
    catch { return new Response(null, { status: 503 }); }
    if (sent === "unregistered") { await this.ctx.storage.delete(key); return new Response(null, { status: 404 }); }
    return new Response(null, { status: 202 });
  }

  private peerOf(role: Role, except: WebSocket): WebSocket | undefined {
    return this.ctx.getWebSockets(otherRole(role)).find((w) => w !== except && w.readyState === OPEN && !attachmentOf(w).replaced);
  }

  /** A socket left: forget its bucket, and tell the other side unless the same role is still here (a replacement). */
  private gone(ws: WebSocket): void {
    const att = attachmentOf(ws);
    if (att.replaced) return;
    const sameRoleStillHere = this.ctx.getWebSockets(att.role).some((w) => w !== ws && w.readyState === OPEN && !attachmentOf(w).replaced);
    if (sameRoleStillHere) return;
    this.peerOf(att.role, ws)?.send(PEER_OFFLINE);
  }
}

function attachmentOf(ws: WebSocket): Attachment {
  return (ws.deserializeAttachment() ?? { role: "pc", verifier: "", gen: "" }) as Attachment;
}
