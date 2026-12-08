import { describe, expect, it } from "vitest";
import { readFileSync, readdirSync } from "node:fs";

// Read as text from the repository (the Workers runtime has no host files, so these run with the Node tests).
describe("source guards", () => {
  const dir = new URL("../src/", import.meta.url);
  const sources = readdirSync(dir).filter((f) => f.endsWith(".ts")).map((f) => [f, readFileSync(new URL(f, dir), "utf8")] as const);

  it("the relay never logs, stores or calls out", () => {
    for (const [file, text] of sources) {
      const code = text.replace(/^\s*\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
      for (const forbidden of ["console.", ".sql", "KVNamespace", "R2Bucket", "D1Database", "Queue", "waitUntil"]) {
        expect(code.includes(forbidden), `${file} uses ${forbidden}`).toBe(false);
      }
      if (file === "push.ts") {
        expect(code).toContain("oauth2.googleapis.com/token");
        expect(code).toContain('https://fcm.googleapis.com/v1/projects/');
      } else expect(code).not.toMatch(/fetch\([`"']https?:/);
      if (file === "room.ts") expect(code).toMatch(/storage\.(put|delete|setAlarm)/);
      else expect(code).not.toMatch(/storage\.(put|delete|setAlarm)/);
    }
  });

  it("the config logs nothing and holds no secret", () => {
    const toml = readFileSync(new URL("../wrangler.toml", import.meta.url), "utf8");
    expect(toml).toMatch(/\[observability\]\s*\nenabled = false/);
    expect(toml).not.toMatch(/ACCESS_KEY\s*=/); // the key is a secret, set with `wrangler secret put`
    expect(toml).not.toMatch(/\[vars\]/);
    expect(toml).toMatch(/new_sqlite_classes = \["Room"\]/);
  });
});
