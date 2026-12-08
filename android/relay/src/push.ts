const enc = new TextEncoder();
const b64 = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes));
const un64 = (s: string) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));
let cached: { token: string; expires: number } | undefined;

export async function sealToken(keyText: string, token: string): Promise<string> {
  const raw = un64(keyText);
  if (raw.length !== 32) throw new Error("bad seal key");
  const nonce = crypto.getRandomValues(new Uint8Array(12));
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt"]);
  const cipher = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv: nonce }, key, enc.encode(token)));
  const out = new Uint8Array(nonce.length + cipher.length); out.set(nonce); out.set(cipher, nonce.length);
  return b64(out);
}
export async function unsealToken(keyText: string, sealed: string): Promise<string> {
  const raw = un64(keyText), bytes = un64(sealed);
  const key = await crypto.subtle.importKey("raw", raw, "AES-GCM", false, ["decrypt"]);
  return new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv: bytes.slice(0, 12) }, key, bytes.slice(12)));
}
function pemBytes(pem: string): Uint8Array { return un64(pem.replace(/-----[^-]+-----/g, "").replace(/\s/g, "")); }
async function fcmAccess(accountText: string): Promise<{ token: string; project: string }> {
  const account = JSON.parse(accountText) as { client_email: string; private_key: string; project_id: string };
  if (cached && cached.expires > Date.now() + 60_000) return { token: cached.token, project: account.project_id };
  const pkcs8 = pemBytes(account.private_key);
  const key = await crypto.subtle.importKey("pkcs8", pkcs8 as BufferSource, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["sign"]);
  const now = Math.floor(Date.now() / 1000), head = b64(enc.encode(JSON.stringify({ alg: "RS256", typ: "JWT" }))).replace(/=/g, "").replace(/\+/g, "-").replace(/\//g, "_");
  const payload = b64(enc.encode(JSON.stringify({ iss: account.client_email, scope: "https://www.googleapis.com/auth/firebase.messaging", aud: "https://oauth2.googleapis.com/token", iat: now, exp: now + 3600 }))).replace(/=/g, "").replace(/\+/g, "-").replace(/\//g, "_");
  const unsigned = `${head}.${payload}`;
  const sig = new Uint8Array(await crypto.subtle.sign("RSASSA-PKCS1-v1_5", key, enc.encode(unsigned)));
  const jwt = `${unsigned}.${b64(sig).replace(/=/g, "").replace(/\+/g, "-").replace(/\//g, "_")}`;
  const response = await fetch("https://oauth2.googleapis.com/token", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: `grant_type=urn%3Aietf%3Aparams%3Aoauth%3Agrant-type%3Ajwt-bearer&assertion=${encodeURIComponent(jwt)}` });
  if (!response.ok) throw new Error("oauth failure");
  const result = await response.json() as { access_token: string; expires_in: number };
  cached = { token: result.access_token, expires: Date.now() + result.expires_in * 1000 };
  return { token: result.access_token, project: account.project_id };
}
export async function sendFcm(account: string, token: string, id: string, ciphertext: string): Promise<"unregistered" | "sent"> {
  const auth = await fcmAccess(account);
  const response = await fetch(`https://fcm.googleapis.com/v1/projects/${encodeURIComponent(auth.project)}/messages:send`, { method: "POST", headers: { authorization: `Bearer ${auth.token}`, "content-type": "application/json" }, body: JSON.stringify({ message: { token, data: { t: "approval.v2", id, c: ciphertext }, android: { priority: "HIGH", ttl: "600s", collapse_key: id } } }) });
  if (response.status === 404 || (response.status === 400 && (await response.clone().text()).includes("UNREGISTERED"))) return "unregistered";
  if (!response.ok) throw new Error("fcm failure");
  return "sent";
}
