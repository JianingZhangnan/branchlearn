# BranchLearn

**BranchLearn** 是一个面向 Antigravity（AGY）与 Obsidian 的引用驱动学习树归档工具。它通过 AGY `Stop` Hook 在后台静默读取对话记录，将线性聊天按 `@[Quote]` 引用位置自动整理为可自由改名、公式无损、支持联合引用（DAG）的 Markdown 笔记库，并在 AGY 侧栏提供唯一的交互式对话树视图。

> **当前版本与核对说明**
> - **开发阶段**：Phase 1 MVP（核心功能与独立验收仍在修复/进行中）。
> - **文档核对基准**：基于 `implementation` 工作区 `branchlearn 0.1.0` 源码、`scripts/` 安装脚本及 CLI `--help` 实测输出（Git 基线提交 `b71681cc1e213149a23213ac46ef3a39814db6a7` 之上的未提交 Phase 1 实现），核对时间：`2026-12-02T13:38-05:00`。
> - **现状边界**：
>   - 仓库尚未发布正式 GitHub Release，一键安装脚本当前无法从远端下载预编译包，请先通过源码构建安装。
>   - 跨平台实测、`Hook < 15ms` 与 `UI < 500ms` 热刷新等指标尚在独立验收中，本文档不作已达标承诺。
>   - Phase 2/3 规划能力（如 `branchlearn fork` 反向开新对话、`\qlink` 公式内链、Obsidian ACP 前端）不属于本轮功能。

---

## 核心特性

- **零模型提示注入**：仅通过 `Stop` Hook 在回答正常结束（`NO_TOOL_CALL`）后静默读取 `transcript_full.jsonl`；stdout 恒输出 `{}`、退出码恒为 `0`，不向模型注入任何系统提示词或改写命令，完整保留原生聊天体裁与多模态体验。
- **默认防误导入作用域**：默认 `activation_mode` 为 `"bound_only"`，仅显式绑定的学习对话才会被归档，普通开发或调试聊天不会污染 Obsidian 笔记库；也支持配置工作区白名单/黑名单。
- **Quote 树与联合引用 DAG**：
  - 直接提问（无 `@[Quote]`）生成顶层主线节点（`1`、`2`、`3`……）。
  - 引用某节点提问（单 `@[Quote]`）挂载为其子节点（如 `1.1`、`1.1.1`）。
  - 同时引用多个节点时，默认按最近公共祖先（`lca`）规则落点，并在所有被引用源节点保留双链，自动维护 `_index.md` 目录树与 Mermaid 拓扑图。
- **公式与媒体无损保留**：
  - 匹配时仅在内存副本做字符归一化，绝不改写原公式源码；分支双链统一外挂在命中块正下方（`> ↳ [[...|id]]`），写盘前校验数学定界符切片字节零变化。
  - 对话上传的图片/手写稿自动按 SHA-256 去重拷贝至 `<session_dir>/assets/`，以 `![[assets/...]]` 嵌入问题区。
- **改名不断链 & 解绑保留数据**：
  - 随时可在 Obsidian、AGY 侧栏或 CLI 将 `1.1.md` 改名为 `1.1 标题.md`，系统按 `node_id` 与 Frontmatter 兜底识别并同步双链与索引。
  - 解绑会话仅移除绑定配置，已生成的笔记、图片与状态目录全部完整保留。

---

## 快速开始

### 1. 从源码构建并安装（Windows / macOS / Linux）

需要已安装 Rust 工具链（`cargo`）。请在包含 `Cargo.toml` 的实现分支或源码目录中执行：

```bash
cargo build --release --locked
```

将编译产物放入用户二进制目录并加入 `PATH`：

- **Windows (PowerShell)**：
  ```powershell
  $binDir = Join-Path $env:USERPROFILE ".branchlearn\bin"
  New-Item -ItemType Directory -Path $binDir -Force | Out-Null
  Copy-Item .\target\release\branchlearn.exe (Join-Path $binDir "branchlearn.exe") -Force
  # 建议将 $binDir 加入用户环境变量 Path，或在当前终端临时加入：
  $env:Path = "$binDir;$env:Path"
  ```
- **macOS / Linux (sh/bash/zsh)**：
  ```sh
  mkdir -p "$HOME/.branchlearn/bin"
  install -m 755 ./target/release/branchlearn "$HOME/.branchlearn/bin/branchlearn"
  export PATH="$HOME/.branchlearn/bin:$PATH"
  ```

安装 AGY `Stop` Hook 与唯一的侧栏对话树插件，并运行自检：

```bash
branchlearn install
branchlearn doctor
```

> 说明：仓库内已提供 `scripts/install.ps1` 与 `scripts/install.sh` 供未来发布 GitHub Release 后一键安装使用；在 Release 正式发布前，请使用上述源码构建流程。

### 2. 配置 Obsidian 笔记库路径

新建或编辑全局配置文件 `~/.branchlearn/config.json`（Windows 为 `%USERPROFILE%\.branchlearn\config.json`）：

```json
{
  "enabled": true,
  "vault_root": "~/Documents/ObsidianVault",
  "default_subdir": "_BranchLearn",
  "activation_mode": "bound_only",
  "multi_quote_policy": "lca",
  "display_anchor_layout": "lines",
  "match_threshold": 0.68,
  "answer_capture_mode": "final_only",
  "copy_media": true
}
```

- 保持 `"activation_mode": "bound_only"` 可确保只有手动绑定的对话才会同步，避免开发聊天混入笔记库。
- 建议**不要**把 Rust `target/` 或任何构建缓存放在 `<vault_root>` 同步盘目录内。

### 3. 启用学习树或导入历史对话

- **方式 A：在 AGY 侧栏一键开启（推荐）**
  打开目标对话的 AGY 侧栏“对话树”面板，填写目标目录（支持相对于 `vault_root` 的路径，如 `_BranchLearn/TopicA`），点击 **“开启并导入已有轮次”**。
- **方式 B：使用 CLI 绑定当前或新对话**
  ```bash
  branchlearn bind <conversation_id> "_BranchLearn/TopicA" --import-existing
  ```
- **方式 C：离线导入任意历史记录**
  ```bash
  branchlearn import /path/to/transcript_full.jsonl --out "<vault_root>/_BranchLearn/TopicA"
  ```

### 4. 开始提问与复盘

1. 在 AGY 中正常聊天提问；需要从某条历史回答继续下钻时，选中对应内容生成 `@[Quote]` 后提问。
2. 每轮完整回答结束后，`Stop` Hook 自动将节点写入 Obsidian 学习目录并更新 `_index.md`。
3. 可直接在 AGY 侧栏“对话树”视图点击节点预览、保存标题改名、双击在 Obsidian 打开，或在 Obsidian 中直接重命名 `<node_id> <标题>.md`。

---

## 常用命令速查

| 命令 | 用途 |
| :--- | :--- |
| `branchlearn install` | 安装 AGY `Stop` Hook（`hooks.json`）并部署唯一对话树插件 |
| `branchlearn doctor` | 检查二进制路径、配置文件、Vault 可写性、Hook、插件唯一性与日志 |
| `branchlearn bind <cid> <dir> [--import-existing]` | 绑定会话到学习目录（可选立即导入已有轮次） |
| `branchlearn unbind <cid>` | 解除会话绑定（**保留所有已生成笔记与附件**） |
| `branchlearn import <transcript> --out <dir>` | 从历史 `transcript_full.jsonl` / `transcript.jsonl` 离线生成学习树 |
| `branchlearn rename <session_dir> <node_id> <title>` | 原子重命名节点、更新同目录双链并重建 `_index.md` |
| `branchlearn sync <session_dir>` | 手动对已登记会话执行增量补同步 |
| `branchlearn rebuild-index <session_dir>` | 外部批量改名后刷新 `_index.md` 与相邻双链 |
| `branchlearn hook` | AGY `Stop` Hook 入口（从 stdin 读 JSON，stdout 恒返回 `{}`） |

---

## 延伸阅读

- [完整用户使用指南](docs/usage.md) — 安装细节、配置优先级与环境变量、作用域规则、Quote 树/DAG、改名、Obsidian 用法与 `doctor` 排错
- [产品需求文档（PRD）](docs/PRD.md) — 背景分析、设计原则与分期路线图
- [技术规格索引](docs/spec/README.md) — 文件系统树协议、块级引用匹配、Hook 契约与 Sidecar UI 规范
