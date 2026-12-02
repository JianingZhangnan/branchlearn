(() => {
  const TreeGraph = window.BranchLearnGraph;
  const $ = (id) => document.getElementById(id);
  window.addEventListener("error", (e) => {
    if ($("error"))
      error(new Error(e.message || "侧栏初始化失败，请重新打开对话树。"));
  });
  window.addEventListener("unhandledrejection", (e) =>
    error(e.reason instanceof Error ? e.reason : new Error(String(e.reason))),
  );
  const uiVersion = document.querySelector(
    'meta[name="branchlearn-ui-version"]',
  )?.content;
  if (!/^[a-f0-9]{16}$/.test(uiVersion || "")) {
    throw new Error("界面资源版本未初始化，请重新打开对话树。");
  }
  let conversation = "",
    workspaces = [],
    revision = null,
    selected = "",
    latest = "",
    generation = 0,
    busy = false,
    lastBound = null;
  let activeDiagnostic = null;
  const paintDiagnostics = new window.BranchLearnPaintDiagnostics(
    (data) => api("diagnostics", data),
    () => activeDiagnostic,
    uiVersion,
  );
  const graph = new TreeGraph($("canvas"), select, openNode);
  const current = () =>
    window.sidecar?.conversationId ||
    new URLSearchParams(location.search).get("conversationId") ||
    "";
  async function api(action, data = {}) {
    if (!window.sidecar?.fetch)
      throw new Error("请在 AGY 对话侧栏中打开对话树。");
    const res = await window.sidecar.fetch(`/api/branch/${action}`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        conversationId: conversation,
        workspacePaths: workspaces,
        ...data,
      }),
    });
    const result = await res.json();
    if (
      /^[a-f0-9]{16}$/.test(result.uiVersion || "") &&
      result.uiVersion !== uiVersion
    ) {
      const target = new URL(location.href);
      target.pathname = `/ui/${result.uiVersion}/`;
      location.replace(target.href);
      throw new Error("界面已更新，正在重新加载…");
    }
    if (!res.ok || result.error)
      throw new Error(result.error || `请求失败 (${res.status})`);
    return result;
  }
  function error(e) {
    $("error").textContent = e.message;
    $("error").hidden = false;
  }
  async function select(id) {
    selected = id;
    graph.select(id);
    const ticket = ++generation;
    try {
      const n = await api("node", {
        nodeId: id,
        diagnosticObservationId: activeDiagnostic?.observationId,
      });
      if (ticket !== generation) return;
      $("detail").hidden = false;
      $("node-id").textContent = n.nodeId;
      $("node-title").textContent = n.title;
      $("node-name").value = n.title === n.nodeId ? "" : n.title;
      $("question").textContent = n.question;
      $("answer").textContent = n.answerPreview;
      $("detail").dataset.version = n.diagnosticNode?.version || "";
      $("detail").dataset.stateVersion = n.diagnosticNode?.stateVersion || "";
      $("detail").dataset.observationId = n.diagnosticNode?.observationId || "";
      paintDiagnostics.capture("detail");
    } catch (e) {
      if (ticket === generation) error(e);
    }
  }
  async function openNode(id = selected, mode = "obsidian") {
    if (!id) return;
    try {
      await api("open", { nodeId: id, mode });
    } catch (e) {
      error(e);
    }
  }
  async function mutate(action, data) {
    if (busy) return;
    busy = true;
    for (const b of document.querySelectorAll("form button")) b.disabled = true;
    try {
      await api(action, data);
      revision = null;
      $("error").hidden = true;
    } catch (e) {
      error(e);
    } finally {
      busy = false;
      for (const b of document.querySelectorAll("form button"))
        b.disabled = false;
    }
  }
  $("bind-form").addEventListener("submit", (e) => {
    e.preventDefault();
    mutate("bind", {
      targetDir: $("target").value.trim(),
      importExisting: true,
    });
  });
  $("rename-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    await mutate("rename", {
      nodeId: selected,
      title: $("node-name").value.trim(),
    });
    if (selected) select(selected);
  });
  $("unbind").addEventListener("click", () => mutate("unbind", {}));
  $("open").addEventListener("click", () => openNode());
  $("reveal").addEventListener("click", () => openNode(selected, "reveal"));
  $("fit").addEventListener("click", () => graph.fit());
  $("latest").addEventListener("click", () => graph.focus(latest));
  $("zoom-in").addEventListener("click", () => graph.zoom(1.25));
  $("zoom-out").addEventListener("click", () => graph.zoom(0.8));
  $("fullscreen").addEventListener("click", () => {
    const p = document.fullscreenElement
      ? document.exitFullscreen()
      : $("canvas-shell").requestFullscreen();
    p?.catch(error);
  });
  window.sidecar?.onWorkspaceChange?.((uris) => {
    workspaces = uris;
    revision = null;
  });
  window.sidecar
    ?.getWorkspaceUris?.()
    .then((uris) => {
      workspaces = uris;
      revision = null;
    })
    .catch(() => {});
  async function poll() {
    try {
      const now = current();
      if (now !== conversation) {
        conversation = now;
        revision = null;
        selected = "";
        generation++;
        graph.reset();
        $("detail").hidden = true;
        $("error").hidden = true;
        lastBound = null;
        activeDiagnostic = null;
      }
      if (!conversation) {
        $("status").textContent = "打开一个对话，开始记录学习分支。";
        $("empty").hidden = true;
        $("bound").hidden = true;
        return;
      }
      const ticket = conversation,
        result = await api("tree");
      if (ticket !== current()) return;
      $("empty").hidden = result.bound;
      $("bound").hidden = !result.bound;
      if (!result.bound) {
        if (lastBound !== false) $("target").value = result.suggestedDir || "";
        $("status").textContent = "当前对话尚未绑定学习目录";
        lastBound = false;
        return;
      }
      $("topic").textContent = result.topicName || "学习树";
      $("status").textContent = result.warning || "已绑定 · 自动同步当前对话";
      $("count").textContent = `${result.nodes.length} 个节点`;
      const diagnosticChanged =
        result.diagnostics?.observationId !== activeDiagnostic?.observationId;
      activeDiagnostic = result.diagnostics || null;
      if (
        result.revision !== revision ||
        lastBound !== true ||
        diagnosticChanged
      ) {
        revision = result.revision;
        const ordered = [...result.nodes].sort(
          (a, b) =>
            (a.created_at || "").localeCompare(b.created_at || "") ||
            a.assistant_step - b.assistant_step,
        );
        latest = ordered.at(-1)?.id || "";
        graph.render(result.nodes, result.edges, latest);
        $("canvas").dataset.treeVersion = activeDiagnostic?.treeVersion || "";
        $("no-nodes").hidden = result.nodes.length > 0;
        if (selected && result.nodes.some((n) => n.id === selected))
          select(selected);
        else if (selected) {
          selected = "";
          $("detail").hidden = true;
        }
        paintDiagnostics.capture("graph");
      }
      lastBound = true;
    } catch (e) {
      error(e);
      $("status").textContent = "等待连接 · 正在重试";
    } finally {
      setTimeout(poll, document.hidden ? 1000 : 100);
    }
  }
  poll();
})();
