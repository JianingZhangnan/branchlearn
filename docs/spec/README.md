# BranchLearn — 技术规格说明书总览（Spec Index）

- **版本**：1.1.0（AGY Hook 方案 + Rust 原生核心 + 前端无关树协议；归档位置设置与无 `D:` 盘默认策略详见 Spec 07）
- **对应需求文档**：[PRD.md](../PRD.md)
- **核心技术栈**：
  - **核心引擎 & CLI / Hook**：**Rust**（Edition 2021，编译为单个零依赖静态二进制 `branchlearn.exe` / `branchlearn`，冷启动到落盘 `< 15ms`）
  - **AGY 侧栏 UI 壳子**：极薄一层 Node.js（适配 AGY 原生 `sidecar_sdk`）+ 零依赖原生 JS/SVG 画布
- **目标平台**：Windows（主）/ macOS / Linux（GitHub Actions 自动打包三平台静态 Release）

---

## 1. 按用途拆分的规格文档目录

为了避免耦合与后期演进（Phase 2 双向对话树 / Phase 3 Obsidian ACP 前端）反复改写同一份大文档，技术规格按**职责边界与演进频率**拆分为 7 份独立文档：

| 文档 | 用途与关注点 | 演进稳定性 |
| :--- | :--- | :--- |
| [01-tree-protocol.md](./01-tree-protocol.md) | **文件系统对话树协议（前端无关）**：节点 ID 文法、统一 LCA/DAG 挂载、改名感知解析、`.md` 双轨模板、媒体附件、`_index.md`、`state.json` 与多对话融合 | **最稳定**（AGY Hook 与未来 ACP 100% 共享） |
| [02-quote-matching-and-anchors.md](./02-quote-matching-and-anchors.md) | **块级引用匹配与公式无损锚点引擎**：顶层 Markdown 块切分、极简 NFKC + 去命令骨架匹配（零庞大符号表、零字符偏移映射）、块尾统一分支行注入、`verify_math_integrity` 断言与扩展插槽 | **核心算法层**（简洁、高鲁棒、公式绝对无损） |
| [03-agy-hook-adapter.md](./03-agy-hook-adapter.md) | **AGY Hook 采集适配层（前端特定）**：`hooks.json`、`Stop` Hook 契约、`transcript_full.jsonl` 无损解析、多 `@[Quote]` / `media` 提取、Phase 2 `ConversationService` 派生接口 | **前端特定**（未来新增 `03b-acp-adapter.md` 并列扩展） |
| [04-runtime-cli-and-testing.md](./04-runtime-cli-and-testing.md) | **运行时运维、配置、CLI、分发与测试规范**：配置优先级与路由、跨平台文件锁与原子写、Rust Cargo 目录结构、CLI 命令、GitHub Actions 零依赖一键安装与测试矩阵 | **工程实现与运维层** |
| [05-agy-ui-sidecar.md](./05-agy-ui-sidecar.md) | **AGY 侧栏树状视图插件规范（Aux Pane Sidecar UI）**：复用 `conversation-tree` 画布原地替换（移除旧 Fork 副模式与正文预览，保证 AGY 内唯一轻量插件），实时渲染引用知识树/DAG、单行改名、中央默认路径一键开启、双击跳回 AGY 原对话及按钮打开 Obsidian 中央笔记 | **AGY 可视化界面层** |
| [06-phase1-ui-and-navigation-revision.md](./06-phase1-ui-and-navigation-revision.md) | **Phase 1 侧栏 UI 紧凑化、竖向主线与双击定位修复规格（含原图与验收表）**：记录全节点定位失败基线、竖向主线+侧向分支布局、去顶部 header、单行标题编辑、“在 Obsidian 中打开”及 `d74ed81` / `b1e0e9f` / `ab63b70`（`1.0.0`）验收结果快照 | **1.0.0 实机验收快照已更新（保留原始需求与 3 张原图）** |
| [07-archive-location-settings.md](./07-archive-location-settings.md) | **全局归档位置设置、安全迁移与跨平台一键安装（1.1）**：会话行 `设置` 入口与紧凑对话框（含原生浏览/非 Windows 输入降级）、任意 `archive_root` 与无 `D:` 盘默认策略、`archive migrate-plan/apply` 安全迁移契约及 1.1 验收矩阵 | **1.1 交付规格（不改变 `v1.0.0`）** |

---

## 2. 系统总体分层架构

```text
┌──────────────────────────────────────────────────────────────────────┐
│                   Adapter Layer (前端特定，可替换/并存)                 │
│  [Phase 1] AgyStopHookAdapter   ── 见 03-agy-hook-adapter.md         │
│  [Phase 1] OfflineImportAdapter ── 见 03-agy-hook-adapter.md         │
│  [Phase 3] ObsidianAcpAdapter   ── 未来并列扩展，零改核心树协议         │
└─────────────────────────────────┬────────────────────────────────────┘
                                  │ 统一内部输入：TurnInput (Rust struct)
                                  ▼
┌──────────────────────────────────────────────────────────────────────┐
│              Core Engine (Rust 单静态二进制 branchlearn)               │
│  1. Block Scanner & Quote Matcher ── 见 02-quote-matching-and-anchors│
│  2. Safe Block Anchor Injector    ── 见 02-quote-matching-and-anchors│
│  3. Tree / DAG & Rename Resolver  ── 见 01-tree-protocol.md          │
│  4. Atomic Storage & Indexer      ── 见 01-tree-protocol.md & 04     │
└─────────────────────────────────┬────────────────────────────────────┘
                                  │ 共享文件系统协议 (state.json + *.md)
                                  ▼
┌──────────────────────────────────────────────────────────────────────┐
│           Visualization & Reading Surfaces (双端实时一致)             │
│  1. AGY Aux Pane 唯一对话树插件    ── 见 05-agy-ui-sidecar.md         │
│  2. 中央归档目录 (<archive_root>/projects/<project>/<session>/，保留 Markdown/Obsidian 笔记协议) │
└──────────────────────────────────────────────────────────────────────┘
```

---

## 3. 核心边界接口：`TurnInput`（Rust）

所有适配层（AGY Hook、离线 Import、未来 ACP）向 Core Engine 投递的唯一标准数据结构：

```rust
#[derive(Debug, Clone)]
pub struct MediaRef {
    pub mime_type: String,
    pub uri: String, // 本地文件路径
}

#[derive(Debug, Clone)]
pub struct QuoteInput {
    pub text: String,
    /// 可选精确提示：AGY Hook 为 None；未来 ACP 前端可直接传入源节点与块号跳过搜索
    pub hint_node_id: Option<String>,
    pub hint_block_index: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct TurnInput {
    pub conversation_id: String,
    pub parent_conversation_id: Option<String>,
    pub user_step: u64,
    pub assistant_step: u64,
    pub created_at: String,
    pub model: String,
    pub question_raw: String,
    pub question_clean: String,
    pub quotes: Vec<QuoteInput>,
    pub media: Vec<MediaRef>,
    pub answer_markdown: String,
}
```
