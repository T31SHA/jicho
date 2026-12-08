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
    // URL.hostname canonicalizes IPv6 but retains brackets. Expand the groups so mapped
    // IPv4 addresses cannot evade the IPv4 range checks with hexadecimal notation.
    let address = h;
    if (address.includes(".")) {
      const last = address.slice(address.lastIndexOf(":") + 1).split(".").map(Number);
      if (last.length !== 4 || last.some((n) => !Number.isInteger(n) || n < 0 || n > 255)) return false;
      address = address.slice(0, address.lastIndexOf(":") + 1) + ((last[0] << 8) | last[1]).toString(16) + ":" + ((last[2] << 8) | last[3]).toString(16);
    }
    const halves = address.split("::");
    if (halves.length > 2) return false;
    const left = halves[0] ? halves[0].split(":") : [];
    const right = halves.length === 2 && halves[1] ? halves[1].split(":") : [];
    if (left.concat(right).some((g) => !/^[0-9a-f]{1,4}$/.test(g))) return false;
    const fill = 8 - left.length - right.length;
    if ((halves.length === 1 && fill !== 0) || (halves.length === 2 && fill < 1)) return false;
    const groups = left.concat(Array(fill).fill("0"), right).map((g) => parseInt(g, 16));
    if (groups.length !== 8) return false;
    if (groups.every((g) => g === 0) || groups.slice(0, 7).every((g) => g === 0) && groups[7] === 1) return true;
    if ((groups[0] & 0xfe00) === 0xfc00 || (groups[0] & 0xffc0) === 0xfe80) return true;
    if (groups.slice(0, 5).every((g) => g === 0) && groups[5] === 0xffff) {
      return true; // reject every IPv4-mapped IPv6 literal, public or private
    }
    if (groups.slice(0, 6).every((g) => g === 0)) {
      const a = groups[6] >> 8, b = groups[6] & 255, c = groups[7] >> 8, d = groups[7] & 255;
      return blockedIp(`${a}.${b}.${c}.${d}`); // also cover deprecated IPv4-compatible forms
    }
    return false;
  }
  const parts = h.split(".");
  if (parts.length !== 4 || parts.some((p) => !/^\d{1,3}$/.test(p) || Number(p) > 255)) return false;
  const [a, b] = parts.map(Number);
  return a === 0 || a === 10 || a === 127 || (a === 100 && b >= 64 && b <= 127) || (a === 169 && b === 254) || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || a >= 224;
}

export function validateEndpoint(value: unknown): value is string {
  if (typeof value !== "string" || value.length === 0 || value.length > 2048 || value.includes("#") || !/^https:\/\//i.test(value)) return false;
  const authority = value.slice(8).split(/[/?#]/, 1)[0];
  if (authority.includes("@")) return false;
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
