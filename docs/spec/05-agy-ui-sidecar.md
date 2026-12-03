# Spec 05 — AGY 侧栏树状视图插件规范（Aux Pane Sidecar UI）

- **定位**：在 Antigravity（AGY 2.0）侧栏（Aux Pane）中实时展示交互式“引用知识树（Quote Tree / DAG）”的**唯一** UI 插件规范。
- **复用基础**：复用原有 `~/.gemini/config/plugins/conversation-tree` 的 `sidecar_sdk` 外壳与零依赖原生 JS/SVG 画布组件（`layout.js` / `graph.js`），**完全移除旧插件的 `ForkConversation` 会话分叉副模式及相关 RPC 逻辑**，同时移除节点正文预览与双击打开 Obsidian（双击改为定位 AGY 原对话，底部改为显式按钮“在 Obsidian 中打开”该节点中央 Markdown 文件），聚焦轻量化树览、单行改名与原对话回跳。最新 UI 紧凑化与定位修复要求详见 [06-phase1-ui-and-navigation-revision.md](./06-phase1-ui-and-navigation-revision.md)。
- **源码归属**：统一纳入仓库内 `agy-plugin/` 目录进行版本管理，通过 `branchlearn install` 原地替换部署至 `~/.gemini/config/plugins/`。

---

## 1. 单一插件原则（One-Plugin Invariant）

> **硬性约束**：AGY 中最终**严格只保留一个**对话树插件，且仅提供**引用知识树（Quote Tree / DAG）**单一视图。

- 部署时原地替换 `~/.gemini/config/plugins/conversation-tree/`（或移除旧目录后安装唯一插件目录），确保 AGY Aux Pane 中只有一个“对话树”入口，无冗余模式切换、无历史 `ForkConversation` RPC 代码负担。

---

## 2. Sidecar 架构与数据流

```text
┌────────────────────────────────────────────────────────────────────┐
│                AGY Aux Pane WebView (app.js + graph.js)            │
│  window.sidecar.conversationId                                     │
│  单一视图：实时引用知识树（Quote Tree / DAG）                         │
└───────────────────────────────┬────────────────────────────────────┘
                                │ window.sidecar.fetch (POST + UI Token)
                                ▼
┌────────────────────────────────────────────────────────────────────┐
│               Thin Node.js Sidecar Server (main.mjs)               │
│  └─ BranchTreeService (branch_service.mjs)                         │
│       ├─ 读取全局 config.json 只读解析当前 conversationId 中央路径    │
│       ├─ 读取 <session_dir>/.branchlearn/state.json + *.md 前 8KiB 头│
│       ├─ fs.watch 监听 state.json 与目录文件变化（防抖 150ms）      │
│       └─ 调用原生 branchlearn 完成重命名/绑定/导入/源位置校验       │
└───────────────────────────────┬────────────────────────────────────┘
                                │ 共享同一份文件系统树协议
                                ▼
┌────────────────────────────────────────────────────────────────────┐
│  <archive_root>/projects/<project>/<session>/ (state.json, *.md)   │
│        ▲                                                           │
│        └── 由 AGY Stop Hook (Rust 原生 branchlearn 二进制) 静默写入 │
└────────────────────────────────────────────────────────────────────┘
```

**关键解耦优势**：
- **写入端**（Rust 原生 `branchlearn hook`）与 **展示端**（极薄 Node.js Sidecar UI）通过**同一份文件系统树协议**（[01-tree-protocol.md](./01-tree-protocol.md)）解耦通信；
- 重命名、绑定导入等写操作全部委托毫秒级 `branchlearn` 原生二进制，Sidecar 仅负责展示、监听与转发，代码体量极小。

---

## 3. Sidecar 清单与 API 契约

### 3.1 `plugin.json` 与 `sidecar.json`

沿用已验证的 AGY Sidecar 规范：
- `sidecar.json`：
  - `"command": "node"`, `"args": ["main.mjs"]`
  - `"restart_policy": "always"`
  - `"has_web_ui": true`
  - `"ui_config.views": [{ "path": "/ui/<uiVersion>/", "entrypoint": "SIDECAR_UI_ENTRYPOINT_AUX_PANE", "title": "对话树" }]`（由 `branchlearn install` 根据 UI 资源哈希写入内容版本路径）
- **鉴权要求**：启动时强制校验 `process.env.ANTIGRAVITY_SIDECAR_UI_TOKEN`；所有涉及树状态读取、重命名、绑定与原对话定位的路由一律走经 `sidecar_sdk` 鉴权的 `POST /api/branch/...` 接口。

### 3.2 API 契约（全部为鉴权 `POST`）

| 路由 | 请求体 | 返回与行为 |
| :--- | :--- | :--- |
| `/api/branch/tree` | `{ conversationId, workspacePaths? }` | 只读调用 `branchlearn resolve`（不偷偷创建绑定）；未绑定返回 `{ bound: false, migrationRequired, disabled }`；已绑定返回 `{ bound: true, sessionDir, topicName, revision, nodes, edges }`（常规列表仅读取节点文件前 8KiB 头部解析 `node_id`，不读取或返回正文预览） |
| `/api/branch/rename` | `{ conversationId, nodeId, title }` | 调用 `branchlearn rename`，校验标题合法性（禁止非法字符），原子重命名并同步邻接双链与 `_index.md` |
| `/api/branch/bind` | `{ conversationId, importExisting? }` | 不接受任意 `targetDir` 参数；使用 `resolve` 计算的中央目录调用 `branchlearn bind`（若 `migrationRequired` 则拒绝并提示先完成迁移）；默认 `importExisting: true` |
| `/api/branch/unbind` | `{ conversationId }` | 调用 `branchlearn unbind` 暂停当前会话自动捕获，同时保留中央绑定身份与已有笔记 |
| `/api/branch/open` | `{ conversationId, nodeId }` | 由服务端按 `conversationId` + `nodeId` 解析当前中央目录中该节点的实际 Markdown 路径（改名后取最新文件名，不接受前端传入任意路径），对 UTF-8、空格、`%` 等字符正确编码后通过 Obsidian 打开；仅注册包含中央 `archive_root` 的独立 Vault 时可直接渲染目标笔记，否则返回提示指引在 Obsidian 打开中央根为独立 Vault |
| `/api/branch/sourceTarget` | `{ conversationId, nodeId }` | 调用 `branchlearn source-target <session_dir> <nodeId>`，校验 `NodeMeta` 与完整记录一致，返回 `{ sourceConversationId, userStep, assistantStep, nativeTurnStartStepIndex, mappingVerified, timelineMappings, navigation }`（其中 `navigation.nativeHelperAvailable` 指示当前平台/环境 `branchlearn-native.exe` 是否可用） |
| `/api/branch/sourceNavigate` | `{ conversationId, nodeId, requestId }` | 启动独立 Windows UIA 辅助进程 `branchlearn-native.exe run`（由服务端私有重解析源目录与记录，不接受客户端传入窗口句柄或序号），返回 `{ state: "bound", requestId, sourceConversationId }` |
| `/api/branch/navigationStatus` | `{ conversationId, requestId }` | 轮询当前原生定位任务状态与回执（完成时校验 `receipt === "native-uia-source-visible"` 与 `layoutRestored === true`） |
| `/api/branch/navigationCancel` | `{ conversationId, requestId }` | 协作式取消正在进行的定位任务，等待子进程恢复右侧面板布局 |

> 说明：旧版 `/api/branch/node`（正文预览）继续保持移除；`/api/branch/open` 仅作用于受服务端解析的已绑定中央节点 `.md` 文件（不支持任意未绑定/外部路径）。另仅供开发/QA 自动化测试使用的 `/api/branch/diagnostics` 默认关闭，不属于常规产品界面能力。

---

## 4. 画布布局与 DAG 渲染（复用升级 `layout.js` & `graph.js`）

复用原插件零依赖 SVG + CSS Transform 交互画布（平移、滚轮缩放、键盘方向键、`⊡` 适配整树、`◎` 定位最新节点、`⛶` 全屏树视图），定向扩展以下能力：

### 4.1 树布局 + DAG 联合引用虚线边
- **节点排布**：按 Spec 06 修订为“**主线同一列竖排 + 追问 branches 向右侧展开**”的确定性坐标：
  - 顶层根节点（`1`, `2`, `3`…）按数值序在**左侧同一主列从上到下**依次排列，禁止继续沿 X 轴水平排成一排；
  - 追问子分支（`mount_parent` 子节点）向**右侧横向展开**，各子树独占垂直跨度确保节点卡片互不遮挡、连线不穿越节点文字且可辨识（允许树边汇合与联合引用线正常交叉）；
  - 所有卡片保持水平正向文字；不添加横/竖排方向切换按钮；既有平移、滚轮缩放、方向键、`⊡`/`◎`/`⛶` 均保持可用。
- **两类连线**：
  1. **树归属边（`edge.kind === "tree"`）**：`mount_parent → node`，实线三次贝塞尔曲线；
  2. **联合引用跨分支边（`edge.kind === "merge"`）**：对 `parent_ids` 中每个 `p !== mount_parent`，绘制**虚线三次贝塞尔曲线（`stroke-dasharray: 5 4`）**并附轻量标签 `联合引用`；悬停或选中汇合节点时高亮全部来源父节点与入边，且**不改变**树归属。

### 4.2 节点卡片信息密度
每个节点卡片展示：
- 顶部左侧：编号徽章（如 `1.1.1`），联合引用节点附带 `⑃ 合` 标记；
- 顶部右侧：状态标签（`最新` / `正在查看`）；
- 中部标题：优先显示用户改名后的标题（如 `中心扩张为什么必要`），未改名时显示 `question_summary`；
- 底部元信息：`N 个追问分支` / `引用自 1.1` / 匹配置信度轻提示（仅 `fallback` 时提示 `⚠ 兜底挂载`）。

### 4.3 顶部紧凑化、交互、Obsidian 打开与原对话回跳
- **顶部去 Header（对应 Spec 06 §3.5）**：删除整块顶部 header（`BRANCHLEARN` / `UI <8位哈希>`、`对话树` `<h1>`、`N 个节点` pill、`已绑定 · 自动同步当前对话` 状态行），不留空白高度，也不新增替代标题栏或状态面板；直接保留紧邻其下的既有会话操作行（主题名称、`导入已有轮次`、`解除绑定`），并确保删除 `<h1>` 后渲染、无障碍标签、`doctor` 与原生 UIA 绑定零崩溃。
- **单击节点**：下方压缩为**单行紧凑标题栏**（节点编号 pill + 唯一标题输入框 + `保存标题` 按钮，移除上方重复只读标题行）与底部 **`在 Obsidian 中打开`** 按钮，**不触发 AGY 跳转**，也**不展示正文预览**；侧栏不再放置“打开 AGY 原会话”按钮。
- **点击 `在 Obsidian 中打开`**：调用 `/api/branch/open` 在 Obsidian 中打开该节点**当前实际**的中央归档 `.md` 文件（改名后同步取最新文件名；正确编码 UTF-8/空格/`%`）。双击节点不改回 Obsidian。首次可由实现/QA 按 Obsidian 正常打开文件夹流程将中央 `archive_root`（Windows 默认 `D:/learn/Branchlearn`）打开/注册为独立 Vault 并完成实机验证（保留其他 Vault，禁止移回 FPKS）；对尚未注册的普通使用场景，应提示打开中央目录为独立 Vault，禁止谎称任意未注册路径自动可开。
- **双击节点（发起 AGY 原消息定位）**：
  - **目标交互**：跳回 AGY 原对话对应位置（复用 AGY 原生左侧时间线机制），且**不修改 AGY 本体或 `sidecar_sdk`**（不重启宿主，早先宿主静态补丁方案未获批准并已被替代）。
  - **当前状态（`1.0.0` 已通过 13/13、纯鼠标移动与 `b1e0e9f` / `ab63b70` stale UIA 修复）**：用户此前实机使用 `7779b00` 时曾全节点失败报错（原始证据与 `AC-1` 基线保留于 [Spec 06](./06-phase1-ui-and-navigation-revision.md)）。在 `d74ed81f51f6077295278f438a4d761642c6f6fe`（测试 `d5b0705d65660936ced5194349e0cfdc8067824f`，UI `a93007cf17fa9ba2`）中，已通过新增输入分类与正 31 位自身 tag，实机通过 **13/13 真实树节点逐一双击**、四类真实干扰取消恢复（键盘/点击/滚轮/切离前台）及 `externalPointerMoves=880` / `intervention=none` / `complete`（正常双击不要求移入主窗口）；针对真实用户 `0x80040201` stale UIA 问题的修复 `b1e0e9f78849c6e546dde15c79ba23dfd28f968e`（测试 `5b31d3c`）改为单个采样内共享一次 fresh snapshot、样本间仍完全重抓（保持 `3s / 3 次 / 240ms / 4px` 稳定标准），已在真实节点 `6.2` 原失败路径两次实机通过；最终源 `ab63b70fda88bb6b6f5571e98141c1c315cff591` 在此基础上仅共享 composer 发现对象并**对最终 draft 实时值现场重读保护**。
  - **Windows 原生 UIA 导航（`nativeHelperAvailable === true`）**：前端调用 `/api/branch/sourceNavigate` 启动 `branchlearn-native.exe`（跨会话时切至源会话），随后轮询 `/api/branch/navigationStatus` 等待 `native-uia-source-visible`、`layoutRestored === true` 与 `layout === "split"` 回执。**取消与恢复边界**：正常双击无需把鼠标移入主窗口；通过输入分类与同宽 tag 区分自身合成动作与真实外部干预，正常鼠标指针移动不会误取消定位，仅真实点击、滚轮、键盘按键或 AGY 窗口失焦时安全取消。切离前台窗口时**不向其它应用输入、也不主动抢回焦点**，仅等待同一原窗口返回前台并在静默间隔后恢复自身面板布局；全过程保留草稿与用户改名数据。
    - **布局规则**：成功后若原本为最大化树视图则保留为左右分栏（保留“对话树”页签并校验原提问消息可见），普通分栏保持分栏；仅在失败或取消时尝试恢复原有右侧面板布局。
    - **位置核对与边界**：在没有收到原生实时位置通知时，禁止仅凭当前 ordinal 判定成功，需按唯一完整长提问与短/重复提问分别做真实可见与 `Turn` 选中校验。无文字的纯图片问题缺少独立位置证明，跨会话跳转如未实机覆盖则仍标为受控验证。
  - **macOS / Linux 及无 helper 回退**：非 Windows 平台无 `branchlearn-native` UIA 辅助程序（`nativeHelperAvailable === false`）；若运行宿主未提供 `sidecar.ui.navigateToStep`，前端仅调用 `window.sidecar.ui.toggleConversation(sourceConversationId, { openSidePanel: false })` 切换回原对话，并显式提示“已打开原会话，当前设备暂时无法定位到这条消息。”
- **自动热刷新**：Sidecar 后端基于 `fs.watch`（防抖 150ms）维护递增 `revision` 号；前端轻量轮询 `revision`，当 `Stop` Hook 写完新节点或外部改名文件时，AGY 侧栏树在 **`< 500ms`** 内自动刷新。
- **未绑定 / 迁移提示引导**：
  - 未绑定时仅展示极简中央归档说明与 `[开启并导入已有轮次]` 按钮，**不要求输入任意目标目录**；
  - 若检测到旧版项目内绑定需要迁移（`migrationRequired: true`），隐藏新建绑定表单并提示先通过 CLI `archive migrate-plan` / `migrate-apply` 完成安全迁移。

---

## 5. 节点重命名双链同步约束

- 在 AGY 侧栏树中改名 → 直接调用 Rust 核心引擎 `branchlearn rename <session_dir> <node_id> "<new_title>"`：加锁 → 原子重命名 → 安全更新同目录相邻节点双链（经 `verify_math_integrity` 校验）→ 重建 `_index.md`。
- 在外部（如文件管理器或编辑器）直接改名 → BranchLearn 改名感知解析器（Spec 01）自动识别最新文件名，Sidecar 监听文件变动后触发 `rebuild-index` 自动刷新树视图、同目录双链与 `_index.md`。

---

## 6. 部署与插件唯一性校验

内置命令 `branchlearn install`（由一键安装脚本自动触发）：
1. 将 `agy-plugin/` 原地替换安装至 `~/.gemini/config/plugins/conversation-tree/`；
2. 部署前校验 `~/.gemini/config/plugins/` 下不存在其他冲突的 BranchLearn/对话树插件目录；
3. `branchlearn doctor` 同步校验插件目录唯一性、Sidecar 文件完整性与 `hooks.json` 配置状态。
