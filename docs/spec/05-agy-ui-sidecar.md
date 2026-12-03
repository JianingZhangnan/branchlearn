# Spec 05 — AGY 侧栏树状视图插件规范（Aux Pane Sidecar UI）

- **定位**：在 Antigravity（AGY 2.0）侧栏（Aux Pane）中实时展示交互式“引用知识树（Quote Tree / DAG）”的**唯一** UI 插件规范。
- **复用基础**：复用原有 `~/.gemini/config/plugins/conversation-tree` 的 `sidecar_sdk` 外壳与零依赖原生 JS/SVG 画布组件（`layout.js` / `graph.js`），**完全移除旧插件的 `ForkConversation` 会话分叉副模式及相关 RPC 逻辑**，同时移除节点正文预览与双击打开 Obsidian，聚焦轻量化树览、标题改名与原对话回跳。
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
| `/api/branch/sourceTarget` | `{ conversationId, nodeId }` | 调用 `branchlearn source-target <session_dir> <nodeId>`，校验 `NodeMeta` 与完整记录一致，返回 `{ sourceConversationId, userStep, assistantStep, nativeTurnStartStepIndex, mappingVerified, timelineMappings, navigation }`（其中 `navigation.nativeHelperAvailable` 指示当前平台/环境 `branchlearn-native.exe` 是否可用） |
| `/api/branch/sourceNavigate` | `{ conversationId, nodeId, requestId }` | 启动独立 Windows UIA 辅助进程 `branchlearn-native.exe run`（由服务端私有重解析源目录与记录，不接受客户端传入窗口句柄或序号），返回 `{ state: "bound", requestId, sourceConversationId }` |
| `/api/branch/navigationStatus` | `{ conversationId, requestId }` | 轮询当前原生定位任务状态与回执（完成时校验 `receipt === "native-uia-source-visible"` 与 `layoutRestored === true`） |
| `/api/branch/navigationCancel` | `{ conversationId, requestId }` | 协作式取消正在进行的定位任务，等待子进程恢复右侧面板布局 |

> 说明：旧版 `/api/branch/node`（正文预览）与 `/api/branch/open`（Obsidian / 资源管理器打开）已移除。另仅供开发/QA 自动化测试使用的 `/api/branch/diagnostics` 默认关闭，不属于常规产品界面能力。

---

## 4. 画布布局与 DAG 渲染（复用升级 `layout.js` & `graph.js`）

复用原插件零依赖 SVG + CSS Transform 交互画布（平移、滚轮缩放、键盘方向键、`⊡` 适配整树、`◎` 定位最新节点、`⛶` 全屏树视图），定向扩展以下能力：

### 4.1 树布局 + DAG 联合引用虚线边
- **节点排布**：按 `mount_parent` 计算确定性自顶向下树坐标（无交叉、每棵子树独占水平跨度）；根级节点（`1`, `2`, `3`…）按数值序排列。
- **两类连线**：
  1. **树归属边（`edge.kind === "tree"`）**：`mount_parent → node`，实线三次贝塞尔曲线；
  2. **联合引用跨分支边（`edge.kind === "merge"`）**：对 `parent_ids` 中每个 `p !== mount_parent`，绘制**虚线三次贝塞尔曲线（`stroke-dasharray: 5 4`）**并附轻量标签 `联合引用`；悬停或选中汇合节点时高亮全部来源父节点与入边。

### 4.2 节点卡片信息密度
每个节点卡片展示：
- 顶部左侧：编号徽章（如 `1.1.1`），联合引用节点附带 `⑃ 合` 标记；
- 顶部右侧：状态标签（`最新` / `正在查看`）；
- 中部标题：优先显示用户改名后的标题（如 `中心扩张为什么必要`），未改名时显示 `question_summary`；
- 底部元信息：`N 个追问分支` / `引用自 1.1` / 匹配置信度轻提示（仅 `fallback` 时提示 `⚠ 兜底挂载`）。

### 4.3 交互、原对话回跳与热刷新
- **单击节点**：下方精简区仅展示节点编号、当前标题、标题编辑框（`保存标题`）与 `↗ 打开 AGY 原会话` 按钮，**不触发定位跳转**；**不展示问题/引用/回答正文预览**。
- **双击节点或点击 `↗ 打开 AGY 原会话`（发起定位）**：
  - **目标交互**：跳回 AGY 原对话对应位置（复用 AGY 原生左侧时间线圆点定位机制），且**不修改 AGY 本体或 `sidecar_sdk`**（不重启宿主，早先宿主静态补丁方案未获批准并已被本方案替代）。
  - **Windows 原生 UIA 导航（`nativeHelperAvailable === true`）**：前端调用 `/api/branch/sourceNavigate` 启动 `branchlearn-native.exe`（跨会话时经 `toggleConversation(targetCid, { openSidePanel: true })` 切至源会话），随后轮询 `/api/branch/navigationStatus` 等待 `native-uia-source-visible`、`layoutRestored === true` 与 `layout === "split"` 回执。定位期间需**保持目标 AGY 窗口在前台**（前台丢失或用户操作即安全取消，不修改草稿/输入框或左侧栏）；
    - **布局规则**：成功后若原本为最大化树视图则保留为左右分栏（保留“对话树”页签并校验原提问消息可见），普通分栏保持分栏；仅在失败或取消时尝试恢复原有右侧面板布局（如原最大化状态）。
    - **位置核对与边界**：在没有收到原生实时位置通知时，禁止仅凭当前 ordinal 判定成功，分两条路径校验：对于**完整原提问在完整 transcript 中唯一的长问题**，须同时核对真实完整用户正文可见与精确目标 `Turn` 当前选中状态；对于**短追问或重复问题**，仍须同时核对精确完整用户提问气泡、消息处于原生视口起始位置以及目标 `Turn` 当前选中状态。无文字的纯图片问题目前缺少独立位置证明，暂不支持精确定位；Windows 同会话真实树双击已在 `7779b00`（UI `192c6b40c5e3d2c9`）验收交付，跨会话尚仅受控验证。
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
