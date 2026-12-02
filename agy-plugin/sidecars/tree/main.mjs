// SDK contract verified against the installed AGY SidecarApp and preload.js.
import { SidecarApp, Response } from "sidecar_sdk";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { BranchTreeService } from "./branch_service.mjs";

if (!process.env.ANTIGRAVITY_SIDECAR_UI_TOKEN?.trim()) {
  throw new Error("ANTIGRAVITY_SIDECAR_UI_TOKEN is required");
}
const root = dirname(fileURLToPath(import.meta.url));
const app = new SidecarApp();
const service = new BranchTreeService();
app.page("/", () => readFileSync(join(root, "index.html"), "utf8"));
for (const [file, contentType] of Object.entries({
  "app.js": "application/javascript",
  "graph.js": "application/javascript",
  "layout.js": "application/javascript",
  "styles.css": "text/css",
  "graph.css": "text/css",
})) {
  app.api(
    `/${file}`,
    () => new Response(readFileSync(join(root, file), "utf8"), { contentType }),
    "GET",
  );
}
// Note data never appears on unauthenticated GET routes. SidecarApp validates POST tokens.
for (const operation of ["tree", "node", "rename", "bind", "unbind", "open"]) {
  app.api(
    `/api/branch/${operation}`,
    async (data) => {
      try {
        return await service[operation](data);
      } catch (error) {
        return new Response(JSON.stringify({ error: error.message }), {
          contentType: "application/json",
          status: error.status || 400,
        });
      }
    },
    "POST",
  );
}
const server = await app.run();
let closing = false;
async function close() {
  if (closing) return;
  closing = true;
  service.close();
  await app.close();
}
for (const signal of ["SIGINT", "SIGTERM"])
  process.once(signal, () => close().then(() => process.exit(0)));
server.on("close", () => service.close());
