import { promises as fs, watch, existsSync, statSync } from "node:fs";
import path from "node:path";
import os from "node:os";
import { fileURLToPath } from "node:url";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { PaintDiagnostics, digest } from "./paint_diagnostics.mjs";

const execute = promisify(execFile);
const ID = /^[1-9]\d*(?:\.[1-9]\d*)*$/;
const CID = /^[a-zA-Z0-9_-]{1,200}$/;
const HOME =
  process.env.BRANCHLEARN_HOME || path.join(os.homedir(), ".branchlearn");
const numeric = (a, b) => a.localeCompare(b, "en", { numeric: true });
const safeText = (s, max = 200) =>
  typeof s === "string" && s.length <= max && !/[\0\r\n]/.test(s);
function validate(data, node = false) {
  if (!data || !safeText(data.conversationId) || !CID.test(data.conversationId))
    throw new Error("Invalid conversationId");
  if (node && (!safeText(data.nodeId) || !ID.test(data.nodeId)))
    throw new Error("Invalid nodeId");
}
function workspacePaths(data) {
  if (data.workspacePaths === undefined) return [];
  if (!Array.isArray(data.workspacePaths) || data.workspacePaths.length > 20)
    throw new Error("Invalid workspacePaths");
  return data.workspacePaths.map((p) => {
    if (!safeText(p, 32768)) throw new Error("Invalid workspace path");
    return p.startsWith("file:") ? fileURLToPath(p) : p;
  });
}
function runtimeEnv() {
  const env = { ...process.env };
  if (!env.BRANCHLEARN_AGY_HOME && env.ANTIGRAVITY_EXECUTABLE_DATA_DIR) {
    for (
      let d = env.ANTIGRAVITY_EXECUTABLE_DATA_DIR;
      d !== path.dirname(d);
      d = path.dirname(d)
    ) {
      if (path.basename(d) === "sidecar_data") {
        env.BRANCHLEARN_AGY_HOME = path.dirname(d);
        break;
      }
    }
  }
  return env;
}
export class BranchTreeService {
  constructor({ binary, run, uiVersion = "" } = {}) {
    this.paintDiagnostics = new PaintDiagnostics(uiVersion);
    const local = path.join(
      HOME,
      "bin",
      process.platform === "win32" ? "branchlearn.exe" : "branchlearn",
    );
    this.binary =
      binary ||
      process.env.BRANCHLEARN_BINARY ||
      (existsSync(local) ? local : "branchlearn");
    this.run =
      run ||
      (async (args, cwd) => {
        try {
          const { stdout } = await execute(this.binary, args, {
            cwd,
            env: {
              ...runtimeEnv(),
              BRANCHLEARN_DIAGNOSTICS: this.paintDiagnostics.enabled
                ? "1"
                : "0",
            },
            windowsHide: true,
            timeout: 15000,
            maxBuffer: 4 * 1024 * 1024,
          });
          const result = JSON.parse(stdout);
          if (result.diagnosticCommit) {
            try {
              this.paintDiagnostics.recordCommit(result.diagnosticCommit);
            } catch {
              this.paintDiagnostics.noteError("native-commit-rejected");
            }
          }
          return result;
        } catch (error) {
          // Return CLI diagnostics, never process environment or authentication tokens.
          throw new Error(
            error.stderr?.trim().slice(0, 1000) || "BranchLearn command failed",
          );
        }
      });
    this.sessions = new Map();
  }
  async context(data) {
    validate(data);
    const workspaces = workspacePaths(data);
    const cwd =
      workspaces.find(
        (p) => path.isAbsolute(p) && existsSync(p) && statSync(p).isDirectory(),
      ) || process.cwd();
    const args = ["resolve", data.conversationId];
    for (const p of workspaces) args.push("--workspace", p);
    const resolved = await this.run(args, cwd);
    return { ...resolved, cwd, conversationId: data.conversationId };
  }
  async files(dir) {
    const result = new Map();
    for (const entry of await fs.readdir(dir, { withFileTypes: true })) {
      if (
        !entry.isFile() ||
        !entry.name.endsWith(".md") ||
        /^[._]/.test(entry.name)
      )
        continue;
      const stem = entry.name.slice(0, -3);
      const bytes = await fs.readFile(path.join(dir, entry.name));
      const text = bytes.toString("utf8");
      const header = text.match(/^---\r?\n([\s\S]*?)\r?\n---(?:\r?\n|$)/)?.[1];
      const id =
        header?.match(
          /^node_id:\s*["']?([1-9]\d*(?:\.[1-9]\d*)*)["']?\s*$/m,
        )?.[1] || stem.match(/^([1-9]\d*(?:\.[1-9]\d*)*)(?:\s+.*)?$/)?.[1];
      if (!id) continue;
      if (result.has(id)) throw new Error(`Duplicate node ID ${id}`);
      result.set(id, {
        filename: entry.name,
        stem,
        filePath: path.join(dir, entry.name),
        ...(this.paintDiagnostics.enabled
          ? { diagnosticVersion: digest(bytes) }
          : {}),
      });
    }
    return result;
  }
  session(dir, cwd) {
    let s = this.sessions.get(dir);
    if (s) {
      s.cwd = cwd;
      return s;
    }
    // Bound the watcher set when switching through many conversations.
    if (this.sessions.size >= 16) {
      const [key, stale] = this.sessions.entries().next().value;
      this.dispose(stale);
      this.sessions.delete(key);
    }
    s = {
      revision: 1,
      fingerprint: "",
      snapshot: null,
      watchers: [],
      cwd,
      timer: null,
      rebuilding: false,
    };
    const changed = (_event, name) => {
      if (name?.toString().startsWith(".tmp.")) return;
      clearTimeout(s.timer);
      s.timer = setTimeout(() => {
        s.revision++;
      }, 150);
      s.timer.unref?.();
    };
    for (const folder of [dir, path.join(dir, ".branchlearn")]) {
      try {
        const w = watch(folder, changed);
        w.on("error", changed);
        s.watchers.push(w);
      } catch {
        /* Empty, newly bound tree. */
      }
    }
    this.sessions.set(dir, s);
    return s;
  }
  async tree(data) {
    const ctx = await this.context(data);
    if (!ctx.bound) return { bound: false, suggestedDir: ctx.suggestedDir };
    const s = this.session(ctx.sessionDir, ctx.cwd);
    const statePath = path.join(ctx.sessionDir, ".branchlearn", "state.json");
    if (!existsSync(statePath))
      return {
        bound: true,
        sessionDir: ctx.sessionDir,
        topicName: path.basename(ctx.sessionDir),
        revision: s.revision,
        nodes: [],
        edges: [],
      };
    if (
      existsSync(
        path.join(ctx.sessionDir, ".branchlearn", "transaction.json"),
      ) &&
      s.snapshot
    ) {
      // Turning collection off also suppresses diagnostic metadata in the
      // cached snapshot served while another writer is publishing.
      if (
        !this.paintDiagnostics.active(data.conversationId) &&
        s.snapshot.diagnostics
      ) {
        const { diagnostics, ...snapshot } = s.snapshot;
        return {
          ...snapshot,
          nodes: snapshot.nodes.map(({ diagnosticVersion, ...node }) => node),
        };
      }
      return s.snapshot;
    }
    const [raw, files] = await Promise.all([
      fs.readFile(statePath, "utf8"),
      this.files(ctx.sessionDir),
    ]);
    const state = JSON.parse(raw);
    if (state.schema_version !== 1) throw new Error("Unsupported tree schema");
    const fingerprint = raw + JSON.stringify([...files.entries()]);
    if (fingerprint !== s.fingerprint) {
      s.fingerprint = fingerprint;
      s.revision++;
    }
    const nodes = Object.values(state.nodes || {})
      .filter((n) => files.has(n.node_id))
      .sort((a, b) => numeric(a.node_id, b.node_id))
      .map((n) => {
        const file = files.get(n.node_id);
        return {
          ...n,
          ...file,
          id: n.node_id,
          title: file.stem.startsWith(n.node_id + " ")
            ? file.stem.slice(n.node_id.length + 1)
            : file.stem === n.node_id
              ? n.question_summary
              : file.stem,
        };
      });
    const ids = new Set(nodes.map((n) => n.id));
    const edges = [];
    for (const n of nodes) {
      if (ids.has(n.mount_parent))
        edges.push({ source: n.mount_parent, target: n.id, kind: "tree" });
      for (const p of n.parent_ids || [])
        if (p !== n.mount_parent && ids.has(p))
          edges.push({ source: p, target: n.id, kind: "merge" });
    }
    // External Obsidian rename: delegate retarget/index updates to the locked Rust writer.
    const renamed = nodes.some(
      (n) =>
        state.filenames?.[n.id] !== undefined &&
        state.filenames[n.id] !== files.get(n.id).stem,
    );
    if (renamed && !s.rebuilding) {
      s.rebuilding = true;
      this.run(["rebuild-index", ctx.sessionDir], ctx.cwd)
        .then(() => {
          s.revision++;
        })
        .catch((e) => {
          s.lastError = e.message;
        })
        .finally(() => {
          s.rebuilding = false;
        });
    }
    s.snapshot = {
      bound: true,
      sessionDir: ctx.sessionDir,
      topicName: state.topic_name,
      revision: s.revision,
      nodes,
      edges,
      warning: s.lastError || "",
      ...(this.paintDiagnostics.active(data.conversationId)
        ? {
            diagnostics: this.paintDiagnostics.observeTree(
              data.conversationId,
              digest(raw),
              nodes,
              s.revision,
            ),
          }
        : {}),
    };
    return s.snapshot;
  }
  async node(data) {
    validate(data, true);
    const ctx = await this.context(data);
    if (!ctx.bound) throw new Error("Conversation is not bound");
    const files = await this.files(ctx.sessionDir),
      file = files.get(data.nodeId);
    if (!file) throw new Error("Node file not found");
    const [text, raw] = await Promise.all([
      fs.readFile(file.filePath, "utf8"),
      fs.readFile(path.join(ctx.sessionDir, ".branchlearn/state.json"), "utf8"),
    ]);
    const n = JSON.parse(raw).nodes?.[data.nodeId];
    if (!n) throw new Error("Node metadata not found");
    const questionAt =
      text.indexOf("\n## Question\n") >= 0
        ? text.indexOf("\n## Question\n") + 13
        : text.indexOf("\n## Question\r\n") + 14;
    const answerMatch = /^## Answer\r?$/m.exec(text);
    const answerAt = answerMatch?.index ?? text.length;
    const question = text.slice(Math.max(0, questionAt), answerAt).trim();
    const quotes = [
      ...question.matchAll(/^> \[!quote\][^\n]*\n((?:>[^\n]*(?:\n|$))*)/gm),
    ].map((m) => m[1].replace(/^> ?/gm, "").trim());
    const vault = ctx.vaultRoot
      ? this.expandVault(ctx.vaultRoot)
      : ctx.sessionDir;
    let relative = path.relative(vault, file.filePath);
    const root = relative.startsWith("..") ? ctx.sessionDir : vault;
    relative = path.relative(root, file.filePath).split(path.sep).join("/");
    const params = new URLSearchParams({
      vault: path.basename(root),
      file: relative,
    });
    const result = {
      nodeId: data.nodeId,
      ...file,
      title: file.stem.startsWith(data.nodeId + " ")
        ? file.stem.slice(data.nodeId.length + 1)
        : file.stem,
      parents: n.parent_ids,
      children: n.children,
      question,
      quotes,
      answerPreview: answerMatch
        ? text
            .slice(answerAt + answerMatch[0].length)
            .trim()
            .slice(0, 100000)
        : "",
      obsidianUri: `obsidian://open?${params.toString().replace(/\+/g, "%20")}`,
      userStep: n.user_step,
      assistantStep: n.assistant_step,
    };
    if (this.paintDiagnostics.active(data.conversationId)) {
      const diagnosticNode = this.paintDiagnostics.observeNode(
        data.conversationId,
        data.diagnosticObservationId,
        data.nodeId,
        result.title,
        digest(text),
        digest(raw),
      );
      if (diagnosticNode) result.diagnosticNode = diagnosticNode;
    }
    return result;
  }
  async diagnostics(data) {
    validate(data);
    const result = this.paintDiagnostics.control(data);
    if (data.action === "start") {
      try {
        // Pin the pre-mutation version before acknowledging activation. An
        // unchanged/no-op write can never qualify as an observed UI refresh.
        const baseline = await this.tree(data);
        if (
          !baseline.bound ||
          !baseline.nodes?.some((n) => n.id === data.nodeId) ||
          baseline.diagnostics?.runId !== result.runId
        )
          throw new Error("Diagnostic target is not ready");
        return this.paintDiagnostics.control({ ...data, action: "read" });
      } catch (error) {
        this.paintDiagnostics.control({ ...data, action: "stop" });
        throw error;
      }
    }
    return result;
  }
  expandVault(p) {
    let s = p.replace(/^~(?=[/\\]|$)/, os.homedir());
    s = s.replace(
      /\$\{(\w+)\}|%(\w+)%|\$(\w+)/g,
      (m, a, b, c) => process.env[a || b || c] ?? m,
    );
    return path.resolve(s);
  }
  async rename(data) {
    validate(data, true);
    if (
      typeof data.title !== "string" ||
      data.title.length > 180 ||
      /[\\/:*?"<>|\[\]#^\x00-\x1f]/.test(data.title) ||
      /[. ]$/.test(data.title)
    )
      throw new Error("Invalid title");
    const ctx = await this.context(data);
    if (!ctx.bound) throw new Error("Conversation is not bound");
    return this.run(
      ["rename", ctx.sessionDir, data.nodeId, data.title],
      ctx.cwd,
    );
  }
  async bind(data) {
    validate(data);
    if (!safeText(data.targetDir, 32768) || !data.targetDir.trim())
      throw new Error("Target directory is required");
    if (
      data.importExisting !== undefined &&
      typeof data.importExisting !== "boolean"
    )
      throw new Error("Invalid importExisting");
    const ctx = await this.context(data);
    const args = ["bind", data.conversationId, data.targetDir];
    if (data.importExisting !== false) args.push("--import-existing");
    return this.run(args, ctx.cwd);
  }
  async unbind(data) {
    const ctx = await this.context(data);
    return this.run(["unbind", data.conversationId], ctx.cwd);
  }
  async open(data) {
    validate(data, true);
    if (!["obsidian", "reveal"].includes(data.mode || "obsidian"))
      throw new Error("Invalid open mode");
    const ctx = await this.context(data);
    if (!ctx.bound) throw new Error("Conversation is not bound");
    return this.run(
      ["open", ctx.sessionDir, data.nodeId, "--mode", data.mode || "obsidian"],
      ctx.cwd,
    );
  }
  dispose(s) {
    clearTimeout(s.timer);
    for (const w of s.watchers) w.close();
  }
  close() {
    for (const s of this.sessions.values()) this.dispose(s);
    this.sessions.clear();
  }
}
