# Spec 05 — AGY 侧栏树状视图插件规范（Aux Pane Sidecar UI）

- **定位**：在 Antigravity（AGY 2.0）侧栏（Aux Pane）中实时展示交互式“引用知识树（Quote Tree / DAG）”的**唯一** UI 插件规范。
- **复用基础**：复用本机原有 `C:\Users\zhang\.gemini\config\plugins\conversation-tree` 的 `sidecar_sdk` 外壳与零依赖原生 JS/SVG 画布组件（`layout.js` / `graph.js`），**完全移除旧插件的 `ForkConversation` 会话分叉副模式及相关 RPC 逻辑**，聚焦轻量化与低维护成本。
- **源码归属**：统一纳入 `D:\cs\branchleaner\agy-plugin\` 版本管理，通过 `branchlearn install` 原地替换部署至 `~/.gemini/config/plugins/`。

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
│       ├─ 读取 ~/.branchlearn/config.json 路由当前 conversationId    │
│       ├─ 读取 <session_dir>/.branchlearn/state.json + 实时 *.md     │
│       ├─ fs.watch 监听 state.json 与目录文件变化（防抖 150ms）      │
│       └─ 调用原生 branchlearn 二进制完成重命名/绑定/导入/打开文件    │
└───────────────────────────────┬────────────────────────────────────┘
                                │ 共享同一份文件系统树协议
                                ▼
┌────────────────────────────────────────────────────────────────────┐
│        <session_dir>/ (.branchlearn/state.json, 1.md, _index.md)   │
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
  - `"ui_config.views": [{ "path": "/", "entrypoint": "SIDECAR_UI_ENTRYPOINT_AUX_PANE", "title": "对话树" }]`
- **鉴权要求**：启动时强制校验 `process.env.ANTIGRAVITY_SIDECAR_UI_TOKEN`；所有涉及笔记读取、重命名与绑定的路由一律走经 `sidecar_sdk` 鉴权的 `POST /api/branch/...` 接口。

### 3.2 API 契约（全部为鉴权 `POST`）

| 路由 | 请求体 | 返回与行为 |
| :--- | :--- | :--- |
| `/api/branch/tree` | `{ conversationId, workspacePaths? }` | 查找当前会话绑定的 `session_dir`；未绑定返回 `{ bound: false, suggestedDir }`；已绑定返回 `{ bound: true, sessionDir, topicName, revision, nodes, edges }` |
| `/api/branch/node` | `{ conversationId, nodeId }` | 读取磁盘实时 `.md` 文件，返回 `{ nodeId, filename, title, parents, children, question, quotes, answerPreview, obsidianUri, filePath, userStep, assistantStep }` |
| `/api/branch/rename` | `{ conversationId, nodeId, title }` | 调用 `branchlearn rename`，校验标题合法性（禁止 Windows 非法字符 `\/:*?"<>|`），原子重命名并同步邻接双链与 `_index.md` |
| `/api/branch/bind` | `{ conversationId, targetDir, importExisting? }` | 调用 `branchlearn bind`，写入绑定关系；若 `importExisting: true`（默认），立即补导入当前对话已有轮次 |
| `/api/branch/unbind` | `{ conversationId }` | 调用 `branchlearn unbind` 解除绑定（保留已生成的 Obsidian 笔记） |
| `/api/branch/open` | `{ conversationId, nodeId, mode: "obsidian" \| "reveal" }` | 在本机呼起 `obsidian://open?vault=<vault>&file=<rel_path>` 或资源管理器定位文件 |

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

### 4.3 交互与热刷新
- **单击节点**：下方详情区展示完整问题、引用摘录与回答预览，提供两个快捷按钮：`✎ 改名`、`↗ 在 Obsidian 打开`。
- **双击节点**：直接通过 `obsidian://open` 在 Obsidian 中打开对应 `.md` 文件。
- **自动热刷新**：Sidecar 后端基于 `fs.watch`（防抖 150ms）维护递增 `revision` 号；前端轻量轮询 `revision`，当 `Stop` Hook 写完新节点或用户在 Obsidian 中改名文件时，AGY 侧栏树在 **`< 500ms`** 内自动刷新。
- **未绑定空态引导**：打开未绑定学习树的对话时，展示极简引导卡片（目标目录输入 + `[一键开启并导入已有轮次]` 按钮）。

---

## 5. 节点重命名双链同步约束

- 在 AGY 侧栏树中改名 → 直接调用 Rust 核心引擎 `branchlearn rename <session_dir> <node_id> "<new_title>"`：加锁 → 原子重命名 → 安全更新同目录相邻节点双链（经 `verify_math_integrity` 校验）→ 重建 `_index.md`。
- 在 Obsidian 中直接改名 → Obsidian 自动维护已有双链，BranchLearn 改名感知解析器（Spec 01）自动识别最新文件名，Sidecar 监听文件变动后自动刷新树视图与 `_index.md`。

---

## 6. 部署与插件唯一性校验

内置命令 `branchlearn install`（由一键安装脚本自动触发）：
1. 将 `agy-plugin/` 原地替换安装至 `~/.gemini/config/plugins/conversation-tree/`；
2. 部署前校验 `~/.gemini/config/plugins/` 下不存在其他冲突的 BranchLearn/对话树插件目录；
3. `branchlearn doctor` 同步校验插件目录唯一性、Sidecar 文件完整性与 `hooks.json` 配置状态。
