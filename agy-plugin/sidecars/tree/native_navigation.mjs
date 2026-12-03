import { spawn } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import path from "node:path";
import { createInterface } from "node:readline";

const REQUEST = /^[a-f0-9]{32}$/;
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const publicFailure = (reason = "") => {
  if (reason.includes("image-only")) return "这条提问只有图片、没有可核对的文字，暂时无法精确定位。";
  if (reason.includes("input-policy")) return "请更新 BranchLearn 定位组件后重试。";
  if (reason.includes("foreground")) return "定位已取消：AGY 已离开前台。";
  if (/mouse button|mouse wheel|keyboard|navigation cancelled/.test(reason)) return "定位已取消，原消息和草稿保持不变。";
  return "未能定位到原消息，请重试。";
};

// Per-sidecar, one UI owner at a time. The child re-resolves the node from the
// archive/transcript; HTTP never supplies HWND, native ordinal, step, or text.
export class NativeNavigation {
  constructor({ binary, env, platform = process.platform, spawnChild = spawn }) {
    this.binary = binary;
    this.env = env;
    this.spawnChild = spawnChild;
    this.available = platform === "win32" && existsSync(binary);
    this.jobs = new Map();
    this.active = null;
    this.starting = false;
    this.closed = false;
    this.diagnosticPause = null;
  }
  configureDiagnosticPause(data) {
    if (!Number.isInteger(data.durationMs) || data.durationMs < 0 || data.durationMs > 10000)
      throw new Error("Invalid native diagnostic pause");
    if (data.durationMs === 0) {
      this.clearDiagnosticPause(data.conversationId);
      return { enabled: false, once: true };
    }
    this.diagnosticPause = {
      conversationId: data.conversationId, nodeId: data.nodeId,
      durationMs: data.durationMs, expiresEpochMs: Date.now() + 60000,
    };
    return { enabled: !!this.diagnosticPause, once: true, ...(this.diagnosticPause || {}) };
  }
  clearDiagnosticPause(cid) {
    if (this.diagnosticPause?.conversationId === cid) this.diagnosticPause = null;
  }
  job(data) {
    if (!REQUEST.test(data.requestId || "")) throw new Error("Invalid navigation request");
    const job = this.jobs.get(data.requestId);
    if (!job || ![job.owner, job.destination].includes(data.conversationId))
      throw new Error("Unknown navigation request");
    return job;
  }
  cancelJob(job) {
    if (job.exited || job.state === "complete") return;
    job.cancelled = true;
    if (!job.child.stdin.destroyed) job.child.stdin.end('{"cancel":true}\n');
  }
  async begin(data, context, target) {
    if (!this.available) throw new Error("请先更新 BranchLearn，再定位原消息。");
    if (this.closed || this.starting) throw new Error("上一次定位正在收尾，请稍后重试。");
    if (!REQUEST.test(data.requestId || "") || this.jobs.has(data.requestId))
      throw new Error("Invalid or reused navigation request");
    for (const key of ["hwnd", "pid", "ordinal", "total", "sourceConversationId", "userStep", "assistantStep"])
      if (data[key] !== undefined) throw new Error("Navigation targets are resolved from the archive");
    this.starting = true;
    try {
      if (this.active) {
        this.cancelJob(this.active);
        await Promise.race([this.active.finished, delay(6000)]);
        if (this.active) throw new Error("上一次定位尚未恢复右侧面板，请稍后重试。");
      }
      for (const [key, old] of this.jobs)
        if (Date.now() - old.started > 120000) this.jobs.delete(key);
      if (this.jobs.size > 64) throw new Error("Too many navigation requests");
      const helperSha256 = createHash("sha256").update(readFileSync(this.binary)).digest("hex");
      const armed = this.diagnosticPause;
      const pauseMs = armed && armed.expiresEpochMs > Date.now()
        && armed.conversationId === data.conversationId && armed.nodeId === data.nodeId ? armed.durationMs : 0;
      if (pauseMs || armed?.expiresEpochMs <= Date.now()) this.diagnosticPause = null;
      const child = this.spawnChild(this.binary, [
        "run", context.sessionDir, data.nodeId,
        "--owner", data.conversationId, "--request", data.requestId,
      ], { cwd: context.cwd, env: { ...this.env(), BRANCHLEARN_NATIVE_DIAGNOSTIC_PAUSE_MS: String(pauseMs) }, windowsHide: true, stdio: ["pipe", "pipe", "pipe"] });
      const job = {
        child, owner: data.conversationId, destination: target.sourceConversationId,
        requestId: data.requestId, started: Date.now(), state: "starting", cancelled: false,
      };
      job.helperSha256 = helperSha256;
      if (pauseMs) job.diagnosticPause = { enabled: true, durationMs: pauseMs, once: true };
      this.jobs.set(data.requestId, job);
      this.active = job;
      let accept, reject, finish;
      const bound = new Promise((resolve, fail) => { accept = resolve; reject = fail; });
      job.finished = new Promise((resolve) => { finish = resolve; });
      let bytes = 0, stderr = "";
      const lines = createInterface({ input: child.stdout });
      child.stdin.on("error", () => {}); // EOF/EPIPE must not crash the sidecar.
      const failed = (reason) => {
        if (job.state === "complete") return;
        job.state = "failed";
        job.reason = reason;
        reject(new Error(publicFailure(reason)));
      };
      lines.on("line", (line) => {
        bytes += Buffer.byteLength(line);
        if (bytes > 65536) { failed("helper-output-limit"); this.cancelJob(job); return; }
        try {
          const event = JSON.parse(line);
          if (event.requestId !== job.requestId) throw new Error("helper-request-mismatch");
          if (event.state === "progress") {
            if (job.state !== "bound" || !["source-conversation", "expose-timeline", "native-turn", "verify-position", "restore-layout", "verify-final-position", "diagnostic-pause", "restore-layout-await-foreground"].includes(event.phase))
              throw new Error("helper-progress-invalid");
            if (event.phase === "restore-layout-await-foreground") {
              if (!Number.isSafeInteger(event.restoreUntilEpochMs)
                || event.restoreUntilEpochMs < job.started
                || event.restoreUntilEpochMs > Date.now() + 61000
                || (job.restoreUntilEpochMs && job.restoreUntilEpochMs !== event.restoreUntilEpochMs))
                throw new Error("helper-restoration-deadline-invalid");
              job.restoreUntilEpochMs = event.restoreUntilEpochMs;
            }
            if (event.phase === "diagnostic-pause") {
              if (!pauseMs || event.durationMs !== pauseMs || !Number.isSafeInteger(event.untilEpochMs))
                throw new Error("helper-diagnostic-pause-invalid");
              job.diagnosticPause.untilEpochMs = event.untilEpochMs;
            }
            job.phase = event.phase;
          } else if (event.state === "bound") {
            if (event.conversationId !== job.destination || !Number.isSafeInteger(event.hwnd) || event.hwnd < 1
              || !Number.isSafeInteger(event.pid) || event.pid < 1 || !/^\d+$/.test(String(event.processCreated)))
              throw new Error("helper-window-target-mismatch");
            job.boundWindow = { hwnd: event.hwnd, pid: event.pid, processCreated: String(event.processCreated),
              ownerConversationId: event.ownerConversationId, destination: job.destination,
              inputPolicy: event.inputPolicy, helperSha256: job.helperSha256 };
            if (event.inputPolicy !== "pointer-motion-allowed-v1" || event.ownerConversationId !== job.owner)
              throw new Error("helper-input-policy-mismatch");
            if (job.cancelled) { this.cancelJob(job); return; }
            job.state = "bound";
            accept({ state: "bound", requestId: job.requestId, sourceConversationId: job.destination });
          } else if (event.state === "complete") {
            if (job.state !== "bound" || job.cancelled || event.ok !== true
              || event.receipt !== "native-uia-source-visible" || event.conversationId !== job.destination
              || event.userStep !== target.userStep || event.layoutRestored !== true || event.layout !== "split")
              throw new Error("helper-position-receipt-mismatch");
            job.state = "complete";
            job.receipt = event;
          } else if (event.state === "failed") {
            failed(event.error || "native-navigation-failed");
            job.layoutRestored = event.layoutRestored === true;
            job.restoreError = event.restoreError;
            job.phase = event.failedPhase || job.phase;
          } else throw new Error("helper-event-invalid");
          if (["failed", "complete"].includes(event.state)) job.inputObservation = event.inputObservation;
        } catch (error) { failed(error.message); this.cancelJob(job); }
      });
      child.stderr.on("data", (chunk) => { stderr = (stderr + chunk).slice(0, 1000); });
      child.once("error", (error) => { failed(error.code || "helper-spawn-failed"); });
      child.once("close", () => {
        job.exited = true;
        lines.close();
        clearTimeout(job.deadline);
        if (!["complete", "failed"].includes(job.state)) failed(stderr.trim() || "helper-exited-without-receipt");
        if (this.active === job) this.active = null;
        finish();
      });
      // Cooperative cancellation, not kill: the child owns layout restoration.
      job.deadline = setTimeout(() => this.cancelJob(job), 30000);
      job.deadline.unref?.();
      let timer;
      try {
        return await Promise.race([bound, new Promise((_, fail) => {
          timer = setTimeout(() => fail(new Error("原消息定位未能开始，请重试。")), 8000);
        })]);
      } catch (error) { this.cancelJob(job); throw error; }
      finally { clearTimeout(timer); }
    } finally { this.starting = false; }
  }
  status(data) {
    // Also allow the same authenticated conversation to observe its latest
    // operation after a legitimate cross-CID switch recreates the iframe.
    const job = data.requestId === undefined
      ? [...this.jobs.values()].reverse().find((job) =>
        [job.owner, job.destination].includes(data.conversationId))
      : this.job(data);
    if (!job) return { state: "idle" };
    return {
      requestId: job.requestId, state: job.state, phase: job.phase, helperSha256: job.helperSha256,
      ...(job.boundWindow ? { boundWindow: job.boundWindow } : {}),
      ...(job.inputObservation ? { inputObservation: job.inputObservation } : {}),
      ...(job.diagnosticPause ? { diagnosticPause: job.diagnosticPause } : {}),
      ...(job.restoreUntilEpochMs ? { restoreUntilEpochMs: job.restoreUntilEpochMs } : {}),
      ...(job.receipt ? { receipt: job.receipt } : {}),
      ...(job.state === "failed" ? {
        reason: job.reason, layoutRestored: job.layoutRestored === true,
        error: job.layoutRestored === false
          ? "定位已停止，右侧面板未能自动恢复。"
          : publicFailure(job.reason),
      } : {}),
    };
  }
  cancel(data) { const job = this.job(data); this.cancelJob(job); return { requestId: job.requestId, cancelling: true }; }
  async close() {
    this.closed = true;
    this.diagnosticPause = null;
    if (this.active) { const job = this.active; this.cancelJob(job); await Promise.race([job.finished, delay(6000)]); }
  }
}

export function nativeBinary(cliBinary) {
  return process.env.BRANCHLEARN_NATIVE_BINARY || path.join(path.dirname(cliBinary), "branchlearn-native.exe");
}
