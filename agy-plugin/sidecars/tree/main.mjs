// SDK contract verified against the installed AGY SidecarApp and preload.js.
import { SidecarApp, Response } from "sidecar_sdk";
import { fileURLToPath } from "node:url";
import { dirname } from "node:path";
import { BranchTreeService } from "./branch_service.mjs";
import { loadUIBundle, noCacheHeaders } from "./ui_version.mjs";

if (!process.env.ANTIGRAVITY_SIDECAR_UI_TOKEN?.trim()) {
  throw new Error("ANTIGRAVITY_SIDECAR_UI_TOKEN is required");
}
const root = dirname(fileURLToPath(import.meta.url));
const app = new SidecarApp();
const bundle = loadUIBundle(root);
const service = new BranchTreeService({ uiVersion: bundle.version });
const prefix = `/ui/${bundle.version}/`;
const headers = {
  ...noCacheHeaders,
  "X-BranchLearn-UI-Version": bundle.version,
};
const browserFiles = {
  "app.js": "application/javascript",
  "graph.js": "application/javascript",
  "layout.js": "application/javascript",
  "diagnostics.js": "application/javascript",
  "styles.css": "text/css",
  "graph.css": "text/css",
};
let html = bundle.files
  .get("index.html")
  .toString("utf8")
  .replaceAll("__BRANCHLEARN_UI_VERSION__", bundle.version)
  .replaceAll("__BRANCHLEARN_UI_SHORT_VERSION__", bundle.version.slice(0, 8));
for (const file of Object.keys(browserFiles)) {
  html = html.replaceAll(`"/${file}"`, `"${prefix}${file}"`);
}
const page = () =>
  new Response(html, { contentType: "text/html; charset=utf-8", headers });
app.page("/", page);
app.page(prefix, page);
app.page(prefix.slice(0, -1), page);
for (const [file, contentType] of Object.entries(browserFiles)) {
  const resource = () =>
    new Response(bundle.files.get(file), { contentType, headers });
  app.api(`/${file}`, resource, "GET");
  app.api(`${prefix}${file}`, resource, "GET");
}
// Note data never appears on unauthenticated GET routes. SidecarApp validates POST tokens.
for (const operation of [
  "tree",

  "rename",
  "bind",
  "unbind",
  "sourceTarget",
  "openObsidian",
  "sourceNavigate",
  "navigationStatus",
  "navigationCancel",
  "diagnostics",
  "archiveSettings", "archiveBrowse", "archivePlan", "archiveApply",
]) {
  app.api(
    `/api/branch/${operation}`,
    async (data) => {
      try {
        const result = await service[operation](data);
        return new Response(
          JSON.stringify({ ...result, uiVersion: bundle.version }),
          {
            contentType: "application/json",
            headers,
          },
        );
      } catch (error) {
        return new Response(
          JSON.stringify({ error: error.message, uiVersion: bundle.version }),
          {
            contentType: "application/json",
            status: error.status || 400,
            headers,
          },
        );
      }
    },
    "POST",
  );
}
const server = await app.run();
console.log(`[branchlearn] UI ${bundle.version} at ${prefix}`);
let closing = false;
async function close() {
  if (closing) return;
  closing = true;
  await service.close();
  await app.close();
}
for (const signal of ["SIGINT", "SIGTERM"])
  process.once(signal, () => close().then(() => process.exit(0)));
server.on("close", () => service.close());
