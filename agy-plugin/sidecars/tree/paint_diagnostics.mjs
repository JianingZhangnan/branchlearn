import { createHash, randomUUID } from "node:crypto";

const SHA = /^[0-9a-f]{64}$/;
const ID = /^[1-9]\d*(?:\.[1-9]\d*)*$/;
export const digest = (bytes) =>
  createHash("sha256").update(bytes).digest("hex");
export function textStamp(value) {
  let hash = 2166136261;
  for (let i = 0; i < value.length; i++)
    hash = Math.imul(hash ^ value.charCodeAt(i), 16777619);
  return `${value.length}:${(hash >>> 0).toString(16).padStart(8, "0")}`;
}
const shortTitle = (s) =>
  Array.from(s).length > 19 ? Array.from(s).slice(0, 19).join("") + "…" : s;

// In-memory, bounded, opt-in diagnostics. No collector data or UI flow by default.
export class PaintDiagnostics {
  constructor(uiVersion) {
    this.uiVersion = uiVersion;
    this.run = null;
  }
  get enabled() {
    return !!this.run && Date.now() < this.run.expiresEpochMs;
  }
  active(cid) {
    return this.enabled && cid === this.run.conversationId;
  }
  noteError(code) {
    if (!this.run) return;
    if (this.run.errors.length >= 16) this.run.errors.shift();
    this.run.errors.push({ code, epochMs: Date.now() });
  }
  observeTree(cid, stateVersion, nodes, revision) {
    if (!this.active(cid)) return undefined;
    const r = this.run;
    const treeVersion = digest(
      JSON.stringify([
        stateVersion,
        nodes.map((n) => [n.id, n.filename, n.diagnosticVersion]),
      ]),
    );
    r.baselineTreeVersion ||= treeVersion;
    let o = [...r.observations.values()].find(
      (o) => o.treeVersion === treeVersion,
    );
    if (!o) {
      const target = nodes.find((n) => n.id === r.nodeId);
      o = {
        observationId: randomUUID(),
        treeVersion,
        stateVersion,
        revision,
        observedEpochMs: Date.now(),
        nodeId: r.nodeId,
        nodeVersion: target?.diagnosticVersion || null,
        cardTitleStamp: target ? textStamp(shortTitle(target.title)) : null,
        detail: null,
      };
      if (r.observations.size >= 128) {
        r.observations.delete(r.observations.keys().next().value);
        r.droppedObservations++;
      }
      r.observations.set(o.observationId, o);
    }
    return {
      runId: r.runId,
      observationId: o.observationId,
      watchNodeId: r.nodeId,
      treeVersion,
      stateVersion,
      observedEpochMs: o.observedEpochMs,
      expiresEpochMs: r.expiresEpochMs,
    };
  }
  observeNode(cid, observationId, nodeId, title, version, stateVersion) {
    if (!this.active(cid)) return undefined;
    const o = this.run.observations.get(observationId);
    if (!o || nodeId !== o.nodeId) return undefined;
    o.detail = { nodeId, version, stateVersion, titleStamp: textStamp(title) };
    return { observationId, version, stateVersion };
  }
  recordCommit(commit) {
    if (!this.enabled) return;
    if (
      !commit ||
      !SHA.test(commit.commitId) ||
      !SHA.test(commit.stateVersion) ||
      !Number.isFinite(commit.completedEpochMs) ||
      !commit.nodeVersions ||
      Object.entries(commit.nodeVersions).length > 4096 ||
      Object.entries(commit.nodeVersions).some(
        ([id, version]) => !ID.test(id) || !SHA.test(version),
      )
    )
      throw new Error("Invalid diagnostic commit");
    const r = this.run;
    if (
      commit.completedEpochMs < r.startedEpochMs ||
      commit.completedEpochMs > Date.now() + 5
    )
      throw new Error("Commit is outside diagnostic run");
    if (r.commits.some((c) => c.commitId === commit.commitId)) return;
    if (r.commits.length >= 128) {
      r.commits.shift();
      r.droppedCommits++;
    }
    r.commits.push({
      commitId: commit.commitId,
      stateVersion: commit.stateVersion,
      nodeVersions: { ...commit.nodeVersions },
      completedEpochMs: commit.completedEpochMs,
      processId: commit.processId,
    });
  }
  evaluate(record) {
    const r = this.run,
      f = record.frame,
      o = record.observation,
      reasons = [];
    const commit = [...r.commits]
      .reverse()
      .find(
        (c) =>
          c.stateVersion === o.stateVersion &&
          c.nodeVersions[o.nodeId] === o.nodeVersion,
      );
    if (o.treeVersion === r.baselineTreeVersion) reasons.push("baseline-frame");
    if (
      f.uiVersion !== this.uiVersion ||
      f.path !== `/ui/${this.uiVersion}/` ||
      f.protocol !== "plugin:"
    )
      reasons.push("host-or-bundle-mismatch");
    if (f.visibility !== "visible") reasons.push("document-hidden");
    if (f.currentObservationId !== o.observationId)
      reasons.push("superseded-observation");
    for (const snapshot of [f.first, f.second]) {
      if (snapshot?.visibility !== "visible") reasons.push("document-hidden");
      if (snapshot?.graphVersion !== o.treeVersion)
        reasons.push("graph-version-mismatch");
      if (
        !snapshot?.card?.visible ||
        snapshot.card.id !== o.nodeId ||
        snapshot.card.version !== o.nodeVersion ||
        snapshot.card.titleStamp !== o.cardTitleStamp
      )
        reasons.push("card-mismatch");
      if (
        !o.detail ||
        !snapshot?.detail?.visible ||
        snapshot.detail.id !== o.nodeId ||
        snapshot.detail.version !== o.nodeVersion ||
        o.detail.version !== o.nodeVersion ||
        snapshot.detail.stateVersion !== o.stateVersion ||
        snapshot.detail.observationId !== o.observationId ||
        o.detail.stateVersion !== o.stateVersion ||
        snapshot.detail.titleStamp !== o.detail.titleStamp
      )
        reasons.push("detail-mismatch");
    }
    if (
      f.raf2EpochMs < f.raf1EpochMs ||
      f.raf1EpochMs < f.domUpdatedEpochMs ||
      f.raf2EpochMs > record.receivedEpochMs + 5 ||
      f.raf2Time <= f.raf1Time
    )
      reasons.push("time-order");
    const clockDifferenceMs = Math.abs(f.raf2EpochMs - f.performanceEpochMs);
    if (clockDifferenceMs > 5) reasons.push("epoch-clock-disagreement");
    if (!commit) reasons.push("awaiting-commit");
    const elapsedMs = commit
      ? Math.max(f.raf2EpochMs, f.performanceEpochMs) - commit.completedEpochMs
      : null;
    if (elapsedMs !== null && elapsedMs < 0)
      reasons.push("frame-precedes-commit");
    const eligible = reasons.length === 0;
    return {
      eligible,
      reasons: [...new Set(reasons)],
      commitId: commit?.commitId || null,
      elapsedMs,
      upperBoundMs: elapsedMs === null ? null : elapsedMs + 1,
      clockDifferenceMs,
      within500ms: eligible && elapsedMs + 1 < 500,
    };
  }
  control(data) {
    if (data.action === "start") {
      if (
        !ID.test(data.nodeId) ||
        (data.durationMs !== undefined &&
          (!Number.isInteger(data.durationMs) ||
            data.durationMs < 1000 ||
            data.durationMs > 300000))
      )
        throw new Error("Invalid diagnostic start");
      const now = Date.now();
      this.run = {
        runId: randomUUID(),
        conversationId: data.conversationId,
        nodeId: data.nodeId,
        startedEpochMs: now,
        expiresEpochMs: now + (data.durationMs || 60000),
        observations: new Map(),
        commits: [],
        records: [],
        errors: [],
        droppedObservations: 0,
        droppedCommits: 0,
        droppedRecords: 0,
      };
    }
    const r = this.run;
    if (!r) {
      if (!["read", "stop"].includes(data.action))
        throw new Error("Diagnostics disabled");
      return { enabled: false, records: [], commits: [] };
    }
    if (r.conversationId !== data.conversationId)
      throw new Error("Diagnostic conversation mismatch");
    if (data.action === "stop") r.expiresEpochMs = Date.now();
    else if (data.action === "commit") {
      if (!this.enabled) throw new Error("Diagnostics disabled");
      this.recordCommit(data.commit);
      return { recorded: true };
    } else if (data.action === "report") {
      if (!this.enabled || data.runId !== r.runId)
        throw new Error("Diagnostics disabled or stale run");
      const o = r.observations.get(data.observationId),
        f = data.frame;
      if (
        !o ||
        !f ||
        JSON.stringify(f).length > 8192 ||
        typeof f.rendererId !== "string" ||
        !/^[a-zA-Z0-9_-]{1,80}$/.test(f.rendererId) ||
        [
          "domUpdatedEpochMs",
          "raf1EpochMs",
          "raf2EpochMs",
          "performanceEpochMs",
          "timeOrigin",
          "raf1Time",
          "raf2Time",
        ].some((k) => !Number.isFinite(f[k]))
      )
        throw new Error("Invalid renderer report");
      const frame = {};
      for (const key of [
        "rendererId",
        "uiVersion",
        "path",
        "protocol",
        "visibility",
        "hasFocus",
        "currentObservationId",
        "phase",
        "domUpdatedEpochMs",
        "raf1EpochMs",
        "raf2EpochMs",
        "performanceEpochMs",
        "timeOrigin",
        "raf1Time",
        "raf2Time",
        "first",
        "second",
      ])
        frame[key] = f[key];
      if (r.records.length >= 128) {
        r.records.shift();
        r.droppedRecords++;
      }
      r.records.push({
        sequence: (r.sequence = (r.sequence || 0) + 1),
        receivedEpochMs: Date.now(),
        frame,
        observation: { ...o, detail: o.detail ? { ...o.detail } : null },
      });
      return { recorded: true, sequence: r.sequence };
    } else if (!["start", "read"].includes(data.action))
      throw new Error("Invalid diagnostic action");
    return {
      enabled: this.enabled,
      runId: r.runId,
      nodeId: r.nodeId,
      startedEpochMs: r.startedEpochMs,
      expiresEpochMs: r.expiresEpochMs,
      serverEpochMs: Date.now(),
      baselineTreeVersion: r.baselineTreeVersion || null,
      uiVersion: this.uiVersion,
      droppedRecords: r.droppedRecords,
      droppedObservations: r.droppedObservations,
      droppedCommits: r.droppedCommits,
      errors: r.errors,
      commits: r.commits,
      records: r.records.map((record) => ({
        ...record,
        evaluation: this.evaluate(record),
      })),
    };
  }
}
