(() => {
  function stamp(value) {
    let hash = 2166136261;
    for (let i = 0; i < value.length; i++)
      hash = Math.imul(hash ^ value.charCodeAt(i), 16777619);
    return `${value.length}:${(hash >>> 0).toString(16).padStart(8, "0")}`;
  }
  const $ = (id) => document.getElementById(id);
  function visible(
    el,
    clip = document.documentElement.getBoundingClientRect(),
  ) {
    if (!el?.isConnected || el.closest("[hidden]")) return false;
    if (document.fullscreenElement && !document.fullscreenElement.contains(el))
      return false;
    const r = el.getBoundingClientRect(),
      style = getComputedStyle(el);
    return (
      style.display !== "none" &&
      style.visibility === "visible" &&
      r.width > 0 &&
      r.height > 0 &&
      Math.min(r.right, clip.right, innerWidth) >
        Math.max(r.left, clip.left, 0) &&
      Math.min(r.bottom, clip.bottom, innerHeight) >
        Math.max(r.top, clip.top, 0)
    );
  }
  class PaintDiagnostics {
    constructor(send, current, uiVersion) {
      this.send = send;
      this.current = current;
      this.uiVersion = uiVersion;
      this.rendererId = null;
    }
    sample(observation) {
      const canvas = $("canvas"),
        detail = $("detail");
      const card = [...canvas.querySelectorAll(".tree-node")].find(
        (n) => n.dataset.id === observation.watchNodeId,
      );
      const title = card?.querySelector(".node-title");
      return {
        visibility: document.visibilityState,
        graphVersion: canvas.dataset.treeVersion || "",
        card: card
          ? {
              id: card.dataset.id,
              version: card.dataset.version || "",
              titleStamp: stamp(title?.textContent || ""),
              visible: visible(title, canvas.getBoundingClientRect()),
            }
          : null,
        detail: {
          id: $("node-id").textContent,
          version: detail.dataset.version || "",
          stateVersion: detail.dataset.stateVersion || "",
          observationId: detail.dataset.observationId || "",
          titleStamp: stamp($("node-title").textContent),
          visible: visible($("node-title")),
        },
      };
    }
    capture(phase) {
      const observation = this.current();
      if (!observation || Date.now() >= observation.expiresEpochMs) return;
      this.rendererId ||= `${Date.now().toString(36)}_${Math.random().toString(36).slice(2)}`;
      const domUpdatedEpochMs = Date.now();
      // Both callbacks run in the actual hosting renderer. The second follows
      // a rendering opportunity after DOM mutation; no screenshot/HTTP clock is used.
      requestAnimationFrame((raf1Time) => {
        const first = this.sample(observation),
          raf1EpochMs = Date.now();
        requestAnimationFrame((raf2Time) => {
          const second = this.sample(observation),
            raf2EpochMs = Date.now(),
            performanceEpochMs = performance.timeOrigin + performance.now();
          const frame = {
            phase,
            rendererId: this.rendererId,
            uiVersion: this.uiVersion,
            protocol: location.protocol,
            path: location.pathname,
            visibility: document.visibilityState,
            hasFocus: document.hasFocus(),
            currentObservationId: this.current()?.observationId || "",
            domUpdatedEpochMs,
            raf1EpochMs,
            raf2EpochMs,
            performanceEpochMs,
            timeOrigin: performance.timeOrigin,
            raf1Time,
            raf2Time,
            first,
            second,
          };
          this.send({
            action: "report",
            runId: observation.runId,
            observationId: observation.observationId,
            frame,
          }).catch(() => {}); // Expiry/navigation never affects the product flow.
        });
      });
    }
  }
  window.BranchLearnPaintDiagnostics = PaintDiagnostics;
})();
