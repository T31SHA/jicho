// Rules that do not need Cloudflare. The Worker and the tests both use this file.
// Erasable TypeScript only, so Node can run it with type stripping.

export const ACCESS_KEY_MIN = 16;
export const ACCESS_KEY_MAX = 128;
/** Live Activity updates are rare. 30 per minute per address stops an open push proxy. */
export const RATE_LIMIT = 30;
export const RATE_PERIOD_MS = 60_000;

const BEARER = /^Bearer ([A-Za-z0-9_-]{16,128})$/;

export function bearer(header: string | null): string | null {
  const match = BEARER.exec(header ?? "");
  return match ? match[1] : null;
}

async function sha256(data: string): Promise<Uint8Array> {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(data)));
}

/** Constant-time equality of the SHA-256 digests, so the lengths are not revealed. */
export async function sameSecret(a: string, b: string): Promise<boolean> {
  const [x, y] = await Promise.all([sha256(a), sha256(b)]);
  let diff = 0;
  for (let i = 0; i < x.length; i++) diff |= x[i] ^ y[i];
  return diff === 0;
}

/**
 * Is this request's access key the configured one?
 * Fails closed when none is configured, or it is too short to be a key.
 */
export async function accessKeyOk(configured: string | undefined, header: string | null): Promise<boolean> {
  const sent = bearer(header);
  if (!configured || configured.length < ACCESS_KEY_MIN || configured.length > ACCESS_KEY_MAX || !sent) return false;
  return sameSecret(sent, configured);
}

export function clientAddress(request: Request): string {
  const ip = request.headers.get("CF-Connecting-IP")?.trim();
  return ip ? ip : "unknown";
}

export interface RateLimitBinding {
  limit(options: { key: string }): Promise<{ success: boolean }>;
}

/** Fixed window. A new window starts `periodMs` after the first hit. */
export function memoryLimiter(limit: number, periodMs: number, now: () => number = Date.now): RateLimitBinding {
  const windows = new Map<string, { start: number; count: number }>();
  return {
    async limit({ key }) {
      const t = now();
      const slot = windows.get(key);
      if (!slot || t - slot.start >= periodMs) {
        windows.set(key, { start: t, count: 1 });
        return { success: true };
      }
      if (slot.count >= limit) return { success: false };
      slot.count += 1;
      return { success: true };
    },
  };
}
