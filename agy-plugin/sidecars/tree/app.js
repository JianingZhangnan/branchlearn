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
  let navigationGeneration = 0,
    navigationDestination = "";
  let activeNativeRequest = null;
  let settingsGeneration = 0, settingsPlan = null, settingsSaving = false, settingsTimer;
  let settingsPreviewGeneration = 0;
  let settingsBrowsePending = false;
  let lastSdkConversation = "";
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
        conversationId: conversation || current() || lastSdkConversation,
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
    // Preserve an in-progress title edit when polling receives another revision.
    if (editingNode !== id)
      $("node-name").value = node.title;
    $("detail").dataset.version = node.diagnosticVersion || "";
    $("detail").dataset.stateVersion = activeDiagnostic?.stateVersion || "";
    $("detail").dataset.observationId = activeDiagnostic?.observationId || "";
    paintDiagnostics.capture("title");
  }
  async function openNode(id = selected) {
    if (!id) return;
    const generation = ++navigationGeneration,
      owner = current();
    navigationDestination = "";
    try {
      const target = await api("sourceTarget", { nodeId: id });
      if (generation !== navigationGeneration || current() !== owner) return;
      if (
        typeof target.sourceConversationId !== "string" ||
        !/^[a-zA-Z0-9_-]{1,200}$/.test(target.sourceConversationId || "")
      )
        throw new Error("原消息来源尚未验证，无法定位。");
      if (target.navigation?.nativeHelperAvailable === true) {
        if (target.mappingVerified !== true || !Number.isSafeInteger(target.userStep) || target.userStep < 0)
          throw new Error("原消息来源尚未验证，无法定位。");
        const requestId = Array.from(crypto.getRandomValues(new Uint8Array(16)),
          (b) => b.toString(16).padStart(2, "0")).join("");
        const marker = `BranchLearn navigation ${requestId}`;
        const heading = $("canvas");
        const existingLabel = heading.getAttribute("aria-label");
        const previousLabel = existingLabel?.startsWith("BranchLearn navigation ") ? null : existingLabel;
        if (activeNativeRequest) {
          await api("navigationCancel", activeNativeRequest).catch(() => {});
        }
        activeNativeRequest = { requestId, conversationId: owner };
        heading.setAttribute("aria-label", marker);
        navigationDestination = target.sourceConversationId;
        try {
          const bound = await api("sourceNavigate", {
            nodeId: id, requestId, conversationId: owner,
          });
          if (generation !== navigationGeneration || current() !== owner) {
            await api("navigationCancel", { requestId, conversationId: owner });
            return;
          }
          if (bound.state !== "bound" || bound.requestId !== requestId
            || bound.sourceConversationId !== target.sourceConversationId)
            throw new Error("原消息来源未能确认，请重试。");
          if (owner !== target.sourceConversationId) {
            if (!window.sidecar?.ui?.toggleConversation)
              throw new Error("当前 AGY 无法切换到原会话。");
            // Existing supported switch retains native context/draft and copies
            // this right-side tree tab. The helper waits for actual native CID.
            window.sidecar.ui.toggleConversation(target.sourceConversationId, {
              openSidePanel: true,
            });
          }
          let deadline = Date.now() + 35000;
          const recoveryLimit = Date.now() + 95000;
          while (Date.now() < deadline) {
            if (generation !== navigationGeneration || ![owner, target.sourceConversationId].includes(current())) {
              await api("navigationCancel", { requestId, conversationId: owner });
              return;
            }
            const status = await api("navigationStatus", { requestId, conversationId: owner });
            if (status.phase === "restore-layout-await-foreground"
              && Number.isSafeInteger(status.restoreUntilEpochMs))
              deadline = Math.max(deadline, Math.min(recoveryLimit, status.restoreUntilEpochMs + 5000));
            if (generation !== navigationGeneration || ![owner, target.sourceConversationId].includes(current())) {
              await api("navigationCancel", { requestId, conversationId: owner });
              return;
            }
            if (status.state === "complete") {
              if (status.receipt?.ok !== true || status.receipt.requestId !== requestId
                || status.receipt.receipt !== "native-uia-source-visible"
                || status.receipt.conversationId !== target.sourceConversationId
                || status.receipt.userStep !== target.userStep
                || status.receipt.layoutRestored !== true || status.receipt.layout !== "split")
                throw new Error("原消息定位尚未完成，请重试。");
              $("error").hidden = true;
              return status.receipt;
            }
            if (status.state === "failed") throw new Error(status.error);
            await new Promise((resolve) => setTimeout(resolve, 150));
          }
          throw new Error("原消息定位超时，请重试。");
        } catch (error) {
          await api("navigationCancel", { requestId, conversationId: owner }).catch(() => {});
          throw error;
        } finally {
          if (heading.getAttribute("aria-label") === marker) {
            if (previousLabel === null) heading.removeAttribute("aria-label");
            else heading.setAttribute("aria-label", previousLabel);
          }
          if (activeNativeRequest?.requestId === requestId) activeNativeRequest = null;
        }
      }
      if (typeof window.sidecar?.ui?.navigateToStep === "function") {
        if (
          target.mappingVerified !== true ||
          !Number.isSafeInteger(target.nativeTurnStartStepIndex) ||
          target.nativeTurnStartStepIndex < 0
        )
          throw new Error("原消息来源尚未验证，无法定位。");
        navigationDestination = target.sourceConversationId;
        let timer;
        const receipt = await Promise.race([
          window.sidecar.ui.navigateToStep(
            target.sourceConversationId,
            target.nativeTurnStartStepIndex,
          ),
          new Promise((_, reject) => {
            timer = setTimeout(() => reject(new Error("原消息定位超时。")), 6000);
          }),
        ]).finally(() => clearTimeout(timer));
        if (
          generation !== navigationGeneration ||
          ![owner, target.sourceConversationId].includes(current())
        )
          return;
        if (
          receipt?.ok !== true ||
          receipt.receipt !== "native-scroll-highlight" ||
          receipt.conversationId !== target.sourceConversationId ||
          receipt.startStepIndex !== target.nativeTurnStartStepIndex ||
          typeof receipt.requestId !== "string" ||
          !/^[a-zA-Z0-9_-]{1,100}$/.test(receipt.requestId || "") ||
          !Number.isSafeInteger(receipt.paneSequence) ||
          receipt.paneSequence < 1
        )
          throw new Error("宿主未确认原消息滚动与高亮，定位未完成。");
        $("error").hidden = true;
        return receipt;
      }
      if (!window.sidecar?.ui?.toggleConversation)
        throw new Error("当前 AGY 未提供原会话切换功能。");
      // Shipped hosts lack the proposed step API. A normal conversation switch
      // remains an explicit fallback and never counts as exact navigation.
      navigationDestination = target.sourceConversationId;
      window.sidecar.ui.toggleConversation(target.sourceConversationId, {
        openSidePanel: false,
      });
      error(
        new Error(
          "已打开原会话，当前设备暂时无法定位到这条消息。",
        ),
      );
    } catch (e) {
      if (
        generation === navigationGeneration &&
        [owner, navigationDestination].includes(current())
      )
        error(e);
    } finally {
      if (generation === navigationGeneration) navigationDestination = "";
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
  $("open").addEventListener("click", async () => {
    if (!selected) return;
    try {
      await api("openObsidian", { nodeId: selected });
      $("error").hidden = true;
    } catch (e) { error(e); }
  });
  $("import-history").addEventListener("click", () =>
    mutate("bind", { importExisting: true }),
  );
  const settingsDialog = $("archive-settings");
  function settingsError(e) {
    $("archive-error").textContent = e.message;
    $("archive-error").hidden = false;
  }
  async function previewArchive() {
    clearTimeout(settingsTimer);
    if (!settingsDialog.open || settingsSaving) return;
    const generation = settingsGeneration, preview = ++settingsPreviewGeneration, cid = current();
    const stillCurrent = () => generation === settingsGeneration && preview === settingsPreviewGeneration
      && cid === current() && settingsDialog.open && !settingsSaving;
    settingsPlan = null;
    $("archive-save").disabled = true;
    $("archive-error").hidden = true;
    $("archive-preview").textContent = "正在检查归档位置…";
    try {
      const plan = await api("archivePlan", { archiveRoot: $("archive-root").value.trim() });
      if (!stillCurrent()) return;
      settingsPlan = plan;
      $("archive-save").textContent = plan.needsMigration ? "迁移并保存" : "保存";
      $("archive-preview").textContent = plan.needsMigration
        ? `将迁移 ${plan.sessionsCount} 个会话、${plan.notesCount} 篇笔记（共 ${plan.filesCount} 个文件）至 ${plan.destinationPreview}。原文件保留。`
        : `保存至 ${plan.destinationPreview}。现有归档无需移动。`;
      $("archive-save").disabled = false;
    } catch (e) { if (stillCurrent()) {
      $("archive-preview").textContent = ""; settingsError(e);
      $("archive-save").textContent = "重新预览"; $("archive-save").disabled = false;
    } }
  }
  async function openArchiveSettings() {
    if (settingsDialog.open) return;
    settingsDialog.showModal();
    $("archive-browse").disabled = settingsBrowsePending;
    const generation = ++settingsGeneration;
    $("archive-error").hidden = true;
    $("archive-current").textContent = "正在读取当前归档位置…";
    $("archive-root").value = "";
    $("archive-save").disabled = true;
    $("archive-save").textContent = "保存";
    $("archive-preview").textContent = "";
    settingsPlan = null;
    try {
      const settings = await api("archiveSettings");
      if (generation !== settingsGeneration || !settingsDialog.open) return;
      $("archive-current").textContent = `${settings.configured ? "当前" : "默认"}：${settings.archiveRoot}`;
      $("archive-root").value = settings.archiveRoot;
      $("archive-browse").hidden = !settings.nativePickerAvailable;
      $("archive-platform").hidden = settings.nativePickerAvailable;
      await previewArchive();
    } catch (e) { if (generation === settingsGeneration && settingsDialog.open) settingsError(e); }
  }
  function cancelArchiveSettings() {
    if (settingsSaving) return;
    clearTimeout(settingsTimer); ++settingsGeneration; settingsPlan = null; settingsDialog.close();
  }
  $("settings-bound").addEventListener("click", openArchiveSettings);
  $("settings-empty").addEventListener("click", openArchiveSettings);
  $("archive-cancel").addEventListener("click", cancelArchiveSettings);
  settingsDialog.addEventListener("cancel", (e) => { e.preventDefault(); cancelArchiveSettings(); });
  $("archive-root").addEventListener("input", () => {
    ++settingsGeneration; settingsPlan = null; $("archive-save").disabled = true;
    clearTimeout(settingsTimer); settingsTimer = setTimeout(previewArchive, 350);
  });
  $("archive-browse").addEventListener("click", async () => {
    if (settingsBrowsePending || settingsSaving || !settingsDialog.open) return;
    settingsBrowsePending = true;
    const generation = settingsGeneration, cid = current();
    const initial = $("archive-root").value;
    const stillCurrent = () => generation === settingsGeneration && cid === current()
      && settingsDialog.open && !settingsSaving && $("archive-root").value === initial;
    $("archive-browse").disabled = true;
    try {
      const selected = await api("archiveBrowse");
      if (!selected.cancelled && selected.path && stillCurrent()) {
        ++settingsGeneration;
        $("archive-root").value = selected.path;
        await previewArchive();
      }
    } catch (e) { if (stillCurrent()) settingsError(e); }
    finally {
      settingsBrowsePending = false;
      if (!settingsSaving) $("archive-browse").disabled = false;
    }
  });
  $("archive-settings-form").addEventListener("submit", async (e) => {
    e.preventDefault();
    if (settingsSaving) return;
    if (!settingsPlan) { await previewArchive(); return; }
    if (Date.now() >= settingsPlan.expiresAt) { await previewArchive(); return; }
    settingsSaving = true;
    for (const id of ["archive-save", "archive-cancel", "archive-root", "archive-browse"]) $(id).disabled = true;
    $("archive-preview").textContent = settingsPlan.needsMigration ? "正在备份、校验并迁移，请稍候…" : "正在保存…";
    try {
      await api("archiveApply", { planId: settingsPlan.planId });
      settingsDialog.close(); ++settingsGeneration; settingsPlan = null;
      revision = null; lastBound = null;
      $("error").hidden = true;
    } catch (e) {
      settingsPlan = null; settingsError(e); $("archive-preview").textContent = "请重新预览后再确认。";
      $("archive-save").textContent = "重新预览";
    } finally {
      settingsSaving = false;
      for (const id of ["archive-cancel", "archive-root", "archive-browse"]) $(id).disabled = false;
      $("archive-browse").disabled = settingsBrowsePending;
      if (settingsDialog.open) $("archive-save").disabled = false;
    }
  });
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
      if (now) lastSdkConversation = now;
      if (now !== conversation) {
        if (now !== navigationDestination) ++navigationGeneration;
        conversation = now;
        ++settingsGeneration;
        if (settingsDialog.open && !settingsSaving) previewArchive();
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
        $("empty").hidden = false;
        $("bound").hidden = true;
        return;
      }
      const ticket = conversation,
        result = await api("tree");
      if (ticket !== current()) return;
      $("empty").hidden = result.bound;
      $("bound").hidden = !result.bound;
      if (!result.bound) {
        $("archive-message").textContent = result.migrationRequired
          ? "请先完成旧归档迁移；原文件保持完整。"
          : "开启后会自动使用中央归档目录。";
        $("bind-form").hidden = !!result.migrationRequired;
        lastBound = false;
        return;
      }
      $("topic").textContent = result.topicName || "学习树";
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
    } finally {
      setTimeout(poll, document.hidden ? 1000 : 100);
    }
  }
  poll();
})();
