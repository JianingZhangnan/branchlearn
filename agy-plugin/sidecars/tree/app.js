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
    busy = false,
    lastBound = null;
  let activeDiagnostic = null,
    treeNodes = [];
  let editingNode = "";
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
  function select(id) {
    selected = id;
    graph.select(id);
    const node = treeNodes.find((n) => n.id === id);
    if (!node) return;
    $("detail").hidden = false;
    $("node-id").textContent = id;
    $("node-title").textContent = node.title;
    // Preserve an in-progress title edit when polling receives another revision.
    if (editingNode !== id)
      $("node-name").value = node.title === id ? "" : node.title;
    $("detail").dataset.version = node.diagnosticVersion || "";
    $("detail").dataset.stateVersion = activeDiagnostic?.stateVersion || "";
    $("detail").dataset.observationId = activeDiagnostic?.observationId || "";
    paintDiagnostics.capture("title");
  }
  async function openNode(id = selected) {
    if (!id) return;
    try {
      const target = await api("sourceTarget", { nodeId: id });
      if (!window.sidecar?.ui?.toggleConversation)
        throw new Error("当前 AGY 未提供原会话切换功能。");
      // Verified installed bridge: conversation switching only. Do not invent
      // a step parameter; installed host ignores it. Preserve the normal host
      // conversation/draft lifecycle and do not create messages/workspaces.
      window.sidecar.ui.toggleConversation(target.sourceConversationId, {
        openSidePanel: false,
      });
      if (!target.navigation.exactPosition)
        error(
          new Error(
            "已请求打开 AGY 原会话。当前宿主尚未向插件开放原轮次定位，无法自动跳到该条消息。",
          ),
        );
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
      importExisting: true,
    });
  });
  $("rename-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    await mutate("rename", {
      nodeId: selected,
      title: $("node-name").value.trim(),
    });
    editingNode = "";
    if (selected) select(selected);
  });
  $("unbind").addEventListener("click", () => mutate("unbind", {}));
  $("open").addEventListener("click", () => openNode());
  $("import-history").addEventListener("click", () =>
    mutate("bind", { importExisting: true }),
  );
  $("node-name").addEventListener("input", () => {
    editingNode = selected;
  });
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
        editingNode = "";
        treeNodes = [];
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
        $("status").textContent = result.migrationRequired
          ? "旧归档等待迁移到中央目录"
          : "当前会话已暂停归档";
        $("archive-message").textContent = result.migrationRequired
          ? "请先完成旧归档迁移；原文件保持完整。"
          : "开启后会自动使用中央归档目录。";
        $("bind-form").hidden = !!result.migrationRequired;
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
        treeNodes = result.nodes;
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
