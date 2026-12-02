import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

// Shared with the native installer: hash the manifest bytes, then every named
// file in manifest order. The sidecar serves this immutable startup snapshot.
export function loadUIBundle(root) {
  const manifestBytes = readFileSync(join(root, "ui_assets.json"));
  const manifest = JSON.parse(manifestBytes.toString("utf8"));
  if (manifest.format !== 1 || !Array.isArray(manifest.files)) {
    throw new Error("Invalid UI asset manifest");
  }
  const files = new Map();
  const hash = createHash("sha256");
  hash.update("branchlearn-ui-v1\0");
  hash.update(manifestBytes);
  hash.update("\0");
  for (const name of manifest.files) {
    if (
      typeof name !== "string" ||
      !/^[a-zA-Z0-9_.-]+$/.test(name) ||
      [".", ".."].includes(name) ||
      files.has(name)
    ) {
      throw new Error("Invalid UI asset name");
    }
    const bytes = readFileSync(join(root, name));
    files.set(name, bytes);
    hash.update(name);
    hash.update("\0");
    hash.update(bytes);
    hash.update("\0");
  }
  return { version: hash.digest("hex").slice(0, 16), files };
}

export const noCacheHeaders = {
  "Cache-Control": "no-store, no-cache, max-age=0, must-revalidate",
  Pragma: "no-cache",
  Expires: "0",
};
