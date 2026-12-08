const enc = new TextEncoder();
const b64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes));
const un64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

export async function sealEndpoint(keyText: string, endpoint: string): Promise<string> {
  const raw = un64(keyText);
  if (raw.length !== 32) throw new Error("bad seal key");
  const nonce = crypto.getRandomValues(new Uint8Array(12));
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt"]);
  const cipher = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv: nonce }, key, enc.encode(endpoint)));
  const out = new Uint8Array(nonce.length + cipher.length); out.set(nonce); out.set(cipher, nonce.length);
  return b64(out);
}
export async function unsealEndpoint(keyText: string, sealed: string): Promise<string> {
  const raw = un64(keyText), bytes = un64(sealed);
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["decrypt"]);
  return new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes.slice(0, 12) }, key, bytes.slice(12)));
}

function blockedIp(host: string): boolean {
  const h = host.toLowerCase().replace(/^\[|\]$/g, "");
  if (h.includes(":")) {
    if (h === "::1" || h === "::" || h.startsWith("fc") || h.startsWith("fd") || /^fe[89ab]/.test(h)) return true;
    if (/::ffff:(?:\d+\.\d+\.\d+\.\d+|[0-9a-f]{1,4}:[0-9a-f]{1,4})$/i.test(h)) return true;
    return false;
  }
  const parts = h.split(".");
  if (parts.length !== 4 || parts.some((p) => !/^\d{1,3}$/.test(p) || Number(p) > 255)) return false;
  const [a, b] = parts.map(Number);
  return a === 0 || a === 10 || a === 127 || (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || a >= 224;
}

export function validateEndpoint(value: unknown): value is string {
  if (typeof value !== "string" || value.length === 0 || value.length > 2048) return false;
  try {
    const url = new URL(value);
    if (url.protocol !== "https:" || !url.hostname || url.username || url.password || url.hash) return false;
    const host = url.hostname.toLowerCase().replace(/\.$/, "");
    if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".internal") || host.endsWith(".local") || blockedIp(host)) return false;
    return true;
  } catch { return false; }
}

export async function sendUnifiedPush(endpoint: string, id: string, ciphertext: string): Promise<"unregistered" | "sent"> {
  if (!validateEndpoint(endpoint)) throw new Error("invalid endpoint");
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 10_000);
  try {
    const response = await fetch(endpoint, {
      method: "POST", redirect: "manual", signal: controller.signal,
      headers: { "content-type": "application/octet-stream", TTL: "600" },
      body: JSON.stringify({ t: "approval.v2", id, c: ciphertext }),
    });
    if (response.status === 404 || response.status === 410) return "unregistered";
    if (response.status !== 200 && response.status !== 201) throw new Error("push failure");
    return "sent";
  } finally { clearTimeout(timer); }
}
