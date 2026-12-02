# Spec 05 — AGY 侧栏树状视图插件规范（Aux Pane Sidecar UI）

- **定位**：在 Antigravity（AGY 2.0）侧栏（Aux Pane）中实时展示交互式“引用知识树（Quote Tree / DAG）”的 UI 插件规范，同时严格满足“**AGY 中最终只能保留唯一一个对话树插件**”约束。
- **现有基础**：本机已安装自定义 UI 插件 `C:\Users\zhang\.gemini\config\plugins\conversation-tree`（Node.js `sidecar_sdk` + 零依赖原生 JS/SVG 画布 `ConversationGraph` + `layoutTree`）。
- **源码归属**：统一纳入 `D:\cs\branchleaner\agy-plugin\` 版本管理，通过安装/同步脚本部署至 `~/.gemini/config/plugins/`。

---

## 1. 单一插件整合策略（One-Plugin Invariant）

> **硬性约束**：AGY 中绝不并存两个对话树插件。

采取 **“单插件双模式融合（原地升级替代 `conversation-tree`）”** 策略：
- **插件标识**：保留单一插件目录（可直接升级替换 `conversation-tree`，或在部署 `branchlearn` 时由安装脚本自动移除/停用旧 `conversation-tree`，保证 `~/.gemini/config/plugins/` 下仅有唯一一个树状插件，Aux Pane 只有一个“对话树”入口）。
- **默认主模式 — `知识树（Quote Tree）`**：展示当前会话绑定的 BranchLearn 文件系统对话树（节点即问答文件 `1`、`1.1`、`1.1.1`、`2`、`3`，实线为树边，虚线为联合引用 DAG 边）。
- **兼容副模式 — `会话分支（Forks）`**：完整保留原有 `conversation-tree` 的 `ForkConversation` 会话级分叉树视图与历史回复分叉能力，通过顶部轻量 Segmented Toggle 切换，零功能倒退。
- **两种模式协同打通**：在 `知识树` 选中任意节点时，除预览问答与跳转 Obsidian 外，也可直接点击 `⑂ 从此轮分叉独立会话`（读取该节点的 `conversation_id` + `assistant_step`，复用原有 `TreeService.fork()` 逻辑发起原生 `ForkConversation`！）。

---

## 2. Sidecar 架构与数据流

```text
┌────────────────────────────────────────────────────────────────────┐
│                AGY Aux Pane WebView (app.js + graph.js)            │
│  window.sidecar.conversationId   window.sidecar.ui.toggleConversation│
│  [模式切换: 知识树(Quote Tree) | 会话分支(Forks)]                    │
└───────────────────────────────┬────────────────────────────────────┘
                                │ window.sidecar.fetch (POST + UI Token)
                                ▼
┌────────────────────────────────────────────────────────────────────┐
│               Sidecar Node.js Server (main.mjs)                    │
│  ├─ ForkService (保留原有 rpc.mjs + service.mjs + store.mjs)       │
│  └─ BranchTreeService (新增 branch_service.mjs)                    │
│       ├─ 读取 ~/.branchlearn/config.json 路由当前 conversationId    │
│       ├─ 读取 <session_dir>/.branchlearn/state.json + 实时 *.md     │
│       ├─ fs.watch 监听 state.json 与目录文件变化（防抖 150ms）      │
│       └─ 执行安全重命名 / 绑定会话 / 触发 rebuild-index / 打开文件  │
└───────────────────────────────┬────────────────────────────────────┘
                                │ 读写同一份文件系统协议
                                ▼
┌────────────────────────────────────────────────────────────────────┐
│        <session_dir>/ (.branchlearn/state.json, 1.md, _index.md)   │
│        ▲                                                           │
│        └── 由 AGY Stop Hook (Rust 原生 branchlearn 二进制) 静默写入 │
└────────────────────────────────────────────────────────────────────┘
```

**关键解耦优势**：
- **写入端**（Rust 原生 `branchlearn hook`）与 **展示端**（极薄 Node.js Sidecar UI）通过**同一份文件系统树协议**（[01-tree-protocol.md](./01-tree-protocol.md)）解耦通信；
- 重命名、绑定导入等写操作直接调用毫秒级 `branchlearn` 原生二进制，所有核心逻辑唯一收口在 Rust，零双份实现。

---

## 3. Sidecar 清单与安全约束

### 3.1 `plugin.json` 与 `sidecar.json`

沿用 `conversation-tree` 已验证的 AGY Sidecar 规范：
- `sidecar.json`：
  - `"command": "node"`, `"args": ["main.mjs"]`
  - `"restart_policy": "always"`
  - `"has_web_ui": true`
  - `"ui_config.views": [{ "path": "/", "entrypoint": "SIDECAR_UI_ENTRYPOINT_AUX_PANE", "title": "对话树" }]`
- **鉴权要求**：启动时强制校验 `process.env.ANTIGRAVITY_SIDECAR_UI_TOKEN`；所有涉及会话内容、笔记读写、重命名与绑定的路由一律走经 `sidecar_sdk` 鉴权的 `POST /api/...` 接口。

### 3.2 新增与保留 API 契约（全部为鉴权 `POST`）

| 路由 | 来源 | 请求体 | 返回与行为 |
| :--- | :--- | :--- | :--- |
| `/api/branch/tree` | 新增 | `{ conversationId, workspacePaths? }` | 查找当前会话绑定的 `session_dir`；若未绑定返回 `{ bound: false, suggestedDir }`；已绑定则返回 `{ bound: true, sessionDir, topicName, revision, nodes, edges }` |
| `/api/branch/node` | 新增 | `{ conversationId, nodeId }` | 读取磁盘实时 `.md` 文件，返回 `{ nodeId, filename, title, parents, children, question, quotes, answerPreview, obsidianUri, filePath, userStep, assistantStep }` |
| `/api/branch/rename` | 新增 | `{ conversationId, nodeId, title }` | 校验标题合法性（禁止 Windows 非法字符 `\/:*?"<>|`），将 `<node_id>*.md` 原子重命名为 `<node_id> <title>.md`（空标题则恢复 `<node_id>.md`），并同步更新同目录内受影响的双链或触发 `rebuild-index` |
| `/api/branch/bind` | 新增 | `{ conversationId, targetDir, importExisting? }` | 将 `conversationId -> targetDir` 写入 `~/.branchlearn/config.json`；若 `importExisting: true`（默认），立即调用 `branchlearn import` 把当前对话已有轮次补建成树 |
| `/api/branch/unbind` | 新增 | `{ conversationId }` | 取消当前对话绑定（不删除已生成的 Obsidian 笔记） |
| `/api/branch/open` | 新增 | `{ conversationId, nodeId, mode: "obsidian" \| "reveal" }` | 在本机呼起 `obsidian://open?vault=<vault>&file=<rel_path>` 或资源管理器定位文件 |
| `/api/tree`, `/api/history`, `/api/fork`, `/api/rename` | 保留 | 同原有 `conversation-tree` | 完整保留原生 `ForkConversation` 会话分叉能力 |

---

## 4. 画布布局与 DAG 渲染升级（`layout.js` & `graph.js`）

复用现有 `conversation-tree` 的轻量零依赖 SVG + CSS Transform 引擎（平移、滚轮缩放、键盘方向键、`⊡` 适配整树、`◎` 定位当前节点、`⛶` 全屏树视图），针对 BranchLearn 做四项定向增强：

### 4.1 树布局 + DAG 跨分支虚线边
- **节点排布**：沿用 `layoutTree` 按 `mount_parent` 计算确定性自顶向下树坐标（无交叉、每棵子树独占水平跨度）；
  - 根级节点（`1`, `2`, `3`…）按数值序从左到右排列（或支持切换纵向主干排列模式，确保 `1 → 2 → 3` 阅读直觉清晰）。
- **两类连线**：
  1. **树归属边（`edge.kind === "tree"`）**：`mount_parent → node`，实线三次贝塞尔曲线；
  2. **联合引用跨分支边（`edge.kind === "merge"`）**：对 `parent_ids` 中每个 `p !== mount_parent`，绘制**虚线三次贝塞尔曲线（`stroke-dasharray: 5 4`）**并带轻量标签 `联合引用`；悬停或选中汇合节点时同时高亮所有来源父节点与全部入边。

### 4.2 知识树节点卡片信息密度
每个节点卡片（复用原有精致卡片风）展示：
- 顶部左侧：编号徽章（如 `1.1.1`），联合引用节点附带 `⑃ 合` 标记；
- 顶部右侧：状态标签（`最新` / `正在查看`）；
- 中部标题：优先显示用户改名后的标题（如 `中心扩张为什么必要`），未改名时显示 `question_summary`；
- 底部元信息：`N 个追问分支` / `引用自 1.1` / 匹配置信度提示（仅 `fallback` 时轻提示 `⚠ 兜底挂载`）。

### 4.3 交互与热刷新
- **单击节点**：下方详情区展示完整问题、引用摘录、回答预览，并提供三个快捷按钮：`✎ 改名`、`↗ 在 Obsidian 打开`、`⑂ 从此轮分叉新会话`。
- **双击节点**：直接触发 `obsidian://open` 在 Obsidian 中打开该节点 `.md` 文件。
- **自动热刷新**：Sidecar 后端基于 `fs.watch`（防抖 150ms）维护递增 `revision` 号；前端轻量轮询 `revision`（或 SSE `/api/branch/events`），当 `Stop` Hook 写完新节点或用户在 Obsidian 中改名文件时，AGY 侧栏树在 **< 500ms 内自动刷新**，无需手动点刷新按钮。
- **未绑定空态引导**：打开一个未绑定学习树的对话时，面板在 `知识树` 标签下展示轻量引导卡片：“当前对话未启用 BranchLearn 学习树 — `[一键开启并导入已有轮次]` + 目标目录输入框”，点击即刻生效。

---

## 5. 节点重命名双链同步约束

当用户在 AGY 侧栏树中调用 `/api/branch/rename` 改名 `<node_id>` 时，Obsidian 可能尚未打开或未拦截外部重命名：
- 因此 Sidecar 的改名操作直接调用 Rust 原生核心引擎 `branchlearn rename <session_dir> <node_id> "<new_title>"`（复用同一套原子写与锁逻辑）：
  1. 获取 `.branchlearn/lock`；
  2. 将旧文件原子重命名为 `<node_id> <new_title>.md`；
  3. 扫描同目录内引用旧 `[[old_stem...]]` 的相邻节点（`parents` 与 `children`），安全更新链接目标为 `[[new_stem...]]`（同样经 `verify_math_integrity` 校验）；
  4. 原子重建 `_index.md`。
- 反之，若用户在 Obsidian 内直接改名，Obsidian 自动更新已有双链，BranchLearn 的改名感知解析器（Spec 01）自动识别新文件名，Sidecar 监听到文件重命名事件后自动刷新视图与 `_index.md`。

---

## 6. 部署与插件唯一性校验

内置命令 `branchlearn install`（由一键安装脚本自动触发）：
1. 将 `agy-plugin/` 原地升级安装至 `~/.gemini/config/plugins/conversation-tree/`（保留原插件槽位与用户原有 `sidecar_data/conversation-tree/` 历史分叉数据）；
2. 部署前校验 `~/.gemini/config/plugins/` 下不存在其他冲突的 BranchLearn/对话树插件目录；
3. `branchlearn doctor` 同步校验插件目录唯一性、Sidecar 文件完整性与 `hooks.json` 配置状态。
