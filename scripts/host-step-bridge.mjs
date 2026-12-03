// Offline host-adaptation source. Not imported by the shipped plugin.
// The proposal generator embeds these exact functions; the controlled fixture
// executes the same bytes with the hash-locked native navigator component.
export function createHostStepBridge(clock) {
  const panes = new Map(), seen = new WeakMap();
  let pending, sequence = 0;
  const validPayload = (p) => p &&
    typeof p.conversationId === "string" && /^[a-zA-Z0-9_-]{1,200}$/.test(p.conversationId) &&
    typeof p.requestId === "string" && /^[a-zA-Z0-9_-]{1,100}$/.test(p.requestId) &&
    Number.isSafeInteger(p.startStepIndex) && p.startStepIndex >= 0;
  function finish(r, result) {
    if (!r || r.finished) return;
    r.finished = true;
    clock.clearTimeout(r.timer);
    clock.cancelAnimationFrame(r.frame);
    if (pending === r) pending = undefined;
    try {
      r.source.postMessage({type: "navigate-conversation-step-result", payload: {
        requestId: r.id, conversationId: r.cid, startStepIndex: r.step, ...result,
      }}, "*");
    } catch { /* A closed sidecar cannot receive a receipt. Never retry navigation. */ }
  }
  function candidates(r) {
    return [...panes.values()].filter(p => p.cid === r.cid && p.ready());
  }
  function valid(ticket) {
    const r = pending;
    if (!r || r.finished || r.ticket !== ticket || panes.get(ticket.owner) !== ticket.pane)
      return false;
    const available = candidates(r);
    return available.length === 1 && available[0] === ticket.pane;
  }
  function poll(r) {
    if (pending !== r || r.finished) return;
    try {
      const available = candidates(r);
      if (available.length > 1) return finish(r, {ok: false, error: "ambiguous-native-panes"});
      if (r.ticket) {
        if (!valid(r.ticket)) finish(r, {ok: false, error: "navigation-target-deactivated"});
      } else if (available.length === 1) {
        const pane = available[0];
        r.ticket = {owner: pane.owner, pane, sequence: ++sequence};
        if (!pane.navigate(r.step, r.ticket))
          finish(r, {ok: false, error: "exact-turn-start-not-found"});
      }
    } catch { finish(r, {ok: false, error: "native-navigation-failed"}); }
    if (pending === r && !r.finished) r.frame = clock.requestAnimationFrame(() => poll(r));
  }
  return {
    request(source, payload, open) {
      if (!source || typeof source.postMessage !== "function" || !validPayload(payload)) return;
      // UOc may be mounted more than once. A validated duplicate must not open
      // twice or supersede itself; each sidecar keeps at most 128 recent IDs.
      let ids = seen.get(source);
      if (!ids) seen.set(source, ids = new Set());
      if (ids.has(payload.requestId)) return;
      ids.add(payload.requestId);
      if (ids.size > 128) ids.delete(ids.values().next().value);
      finish(pending, {ok: false, error: "superseded"});
      const r = {source, cid: payload.conversationId, id: payload.requestId,
        step: payload.startStepIndex, finished: false};
      pending = r;
      r.timer = clock.setTimeout(() => finish(r, {ok: false, error: "native-navigation-timeout"}), 5000);
      try { open(r.cid); }
      catch { finish(r, {ok: false, error: "conversation-switch-failed"}); }
      // Do not dispatch into an old mounted pane before native navigation has
      // committed its foreground state. ready() checks native focus + viewport.
      if (!r.finished) r.frame = clock.requestAnimationFrame(() => poll(r));
    },
    register(owner, cid, ready, navigate) {
      if (panes.has(owner)) throw new Error("Duplicate native pane registration");
      const pane = {owner, cid, ready, navigate};
      panes.set(owner, pane);
      return () => {
        if (panes.get(owner) !== pane) return;
        panes.delete(owner);
        if (pending?.ticket?.pane === pane)
          finish(pending, {ok: false, error: "navigation-pane-unmounted"});
      };
    },
    interrupt(owner) {
      if (pending?.ticket?.owner === owner)
        finish(pending, {ok: false, error: "native-user-navigation"});
    },
    valid,
    complete(ticket, step) {
      if (ticket && valid(ticket) && pending.step === step)
        finish(pending, {ok: true, receipt: "native-scroll-highlight", paneSequence: ticket.sequence});
    },
  };
}

export function navigateToStep(window, conversationId, startStepIndex) {
  if (typeof conversationId !== "string" || !/^[a-zA-Z0-9_-]{1,200}$/.test(conversationId) ||
      !Number.isSafeInteger(startStepIndex) || startStepIndex < 0)
    return Promise.reject(new Error("Invalid original conversation step"));
  const requestId = Date.now().toString(36) + "_" + Math.random().toString(36).slice(2);
  return new Promise((resolve, reject) => {
    let finished = false;
    const finish = (error, result) => {
      if (finished) return;
      finished = true;
      window.clearTimeout(timer);
      window.removeEventListener("message", listener);
      error ? reject(error) : resolve(result);
    };
    const listener = event => {
      if (event.source !== window.parent || event.data?.type !== "navigate-conversation-step-result") return;
      const result = event.data.payload;
      if (result?.requestId !== requestId || result.conversationId !== conversationId ||
          result.startStepIndex !== startStepIndex) return;
      finish(result.ok ? null : new Error(result.error || "Native step navigation failed"), result);
    };
    const timer = window.setTimeout(() => finish(new Error("Host has no responding step-navigation bridge")), 5500);
    window.addEventListener("message", listener);
    try { window.parent.postMessage({type: "navigate-conversation-step", payload: {
      requestId, conversationId, startStepIndex,
    }}, "*"); }
    catch (error) { finish(error); }
  });
}
