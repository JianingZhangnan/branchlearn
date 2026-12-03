# BranchLearn

**BranchLearn** 是一个面向 Antigravity（AGY）的引用驱动学习树归档工具。它通过 AGY `Stop` Hook 在后台静默读取对话记录，将线性聊天按 `@[Quote]` 引用位置自动整理为可自由改名、公式无损、支持联合引用（DAG）的 Markdown 笔记树，集中保存在项目与 FPKS 之外的中央归档目录，并在 AGY 侧栏提供唯一的交互式对话树视图。

> **当前版本与状态说明**
> - **适用版本**：`branchlearn 0.1.0`（Phase 1，文档核对基线对应 PR #3 head `7779b00511f90f9db93c3af09ef87d2577d404b4`、UI `192c6b40c5e3d2c9` 与 [Spec 06](docs/spec/06-phase1-ui-and-navigation-revision.md) 修订规格；核对时间：`2026-12-03T10:28-05:00`）。
> - **实测状态与能力边界**：
>   - **第 1 项与侧栏 UI 修订状态（未完成 / 待按 Spec 06 实现与全量复验）**：完全不修改 AGY 本体或 `sidecar_sdk`（不重启宿主、不使用早先未获批准的宿主补丁方案），Windows 下通过独立辅助程序 `branchlearn-native.exe` 驱动原生时间线。此前 `7779b00`（UI `192c6b40c5e3d2c9`）仅在少数抽样节点通过自动化测试；用户在 `2026-12-03` 实机使用中亲自反馈**全树所有节点双击均失败**并报错“未能定位到原消息，请保持 AGY 窗口在前台后重试。”（节点 `4` 与 `3.1` 失败原图已纳入 [Spec 06](docs/spec/06-phase1-ui-and-navigation-revision.md)）。因此**当前 AGY 原对话定位整体按未完成记录**，须依据真实 `job` / `phase` 排查根因并完成 [Spec 06](docs/spec/06-phase1-ui-and-navigation-revision.md) 的 UI 修订（顶部去 header、主线竖排+追问横展、单行标题改名、底栏“在 Obsidian 中打开”中央笔记、移动鼠标耐受与真实操作取消恢复）后，对**当前全部 13 个节点逐一真实树双击复验**。
>   - **第 1 项既有限制边界**：**跨会话跳转**目前仅受控合成验证（未实机覆盖）；**纯图片无文字提问**缺少独立位置证明、暂不支持精确定位；**macOS / Linux** 无该辅助程序，仅切换回原对话并提示“已打开原会话，当前设备暂时无法定位到这条消息。”
>   - **第 2/3 项实际验收与此前基准**：P1 合法 `archive_root` 目录别名已于 `036ea07` 修复；此前 `a8fa2de` / `8e4a594` 独立测试 `126` 项 Python + `5` 项 Rust 全过、三平台独立 CI（`47090997320`）全绿。第 2/3 项（移除正文预览、中央归档迁移 `13` 节点哈希核验通过并保留 `bound_only`、`17` 个旧文件完整可逆转存至私有备份且 FPKS 旧 `_BranchLearn` 根已不存在、普通笔记保留）已实际通过；历史已采用无预览界面 `fbf62eebaa08c733` 的实际刷新保守上界为 `106.621ms`（`< 500ms`，新 `192c6b40c5e3d2c9` UI bundle 未重测刷新延迟）。
>   - **Hook 性能限制、CI 与发布边界**：`< 15ms` 门禁继续保留（不放宽要求）——历史 `8c12cca` 在完整持久化落盘下 30 次均值 `C/C: 17.404ms`、`C 源 / D 输出: 15.747ms`（此前 `bdae835` 为 `16.25ms` / `15.47ms`）均未达标，且原 `5` 轮真实 `Stop` 计时缺证；`7779b00511f90f9db93c3af09ef87d2577d404b4` 三平台源码 CI（`47132168908` / `47132149509` 两组 Windows/Ubuntu/macOS 检查）已全绿通过（核对时间 `2026-12-03T10:09-05:00`）；仓库尚未发布正式 GitHub Release，**不宣称全部 Phase 1 已通过或整体发布**；请从源码构建安装。Phase 2/3 能力（如 `branchlearn fork`、`\qlink`、Obsidian ACP）不属于当前版本范围。

---

## 核心特性

- **零模型提示注入**：仅通过 `Stop` Hook 在回答正常结束（`NO_TOOL_CALL`）后静默读取 `transcript_full.jsonl`；stdout 恒输出 `{}`、退出码恒为 `0`，不向模型注入任何系统提示词或改写命令，完整保留原生聊天体裁与多模态体验。
- **中央归档 & 默认零误写作用域**：
  - 所有自动归档永久集中放在项目仓库与 FPKS 之外的 `archive_root`（Windows 默认 `D:/learn/Branchlearn`，macOS/Linux 默认 `~/.branchlearn/archive`），按 `projects/<项目>-<16位哈希>/session-<会话SHA256>/` 分类保存；`workspaces` 仅用于启用判断与项目分组，绑定后切换目录仍稳定写入同一中央路径。
  - 这属于**工作区外存储隔离**（避免污染工程目录、Git 历史与同步盘笔记规范），而非 OS 级访问控制沙箱，不宣称模型绝对无法读取同机其他路径的文件。
  - 默认 `activation_mode` 为 `"bound_only"`：未开启/未绑定会话**零写入**，只读查询也不会偷偷绑定。
- **Quote 树与联合引用 DAG**：
  - 直接提问（无 `@[Quote]`）生成顶层主线节点（`1`、`2`、`3`……）。
  - 引用某节点提问（单 `@[Quote]`）挂载为其子节点（如 `1.1`、`1.1.1`）。
  - 同时引用多个节点时，默认按最近公共祖先（`lca`）规则落点，并在所有被引用源节点保留双链，自动维护 `_index.md` 目录树与 Mermaid 拓扑图。
- **公式与媒体无损保留**：
  - 匹配时仅在内存副本做字符归一化，绝不改写原公式源码；分支双链统一外挂在命中块正下方（`> ↳ [[...|id]]`），写盘前校验数学定界符切片字节零变化。
  - 对话上传的图片/手写稿自动按 SHA-256 去重拷贝至 `<session_dir>/assets/`，以 `![[assets/...]]` 嵌入问题区。
- **精简侧栏、改名不断链 & 解绑保留身份**：
  - AGY 侧栏移除冗余顶部 header 与正文预览，按“主线根节点竖排、追问横向展开”展示树/DAG；支持单行内联改名（将 `1.1.md` 改为 `1.1 标题.md`，按 `node_id` 与 Frontmatter 兜底识别同步双链）、点击 **“在 Obsidian 中打开”** 打开中央归档 Markdown 文件，以及双击树节点跳回 AGY 原对话（Spec 06 修订待完成）。
  - `unbind` 会将对话记入 `disabled_conversations` 暂停自动捕获，同时**保留中央目录映射与全部笔记/图片**；再次 `bind` 时自动恢复并复用同一中央归档目录。

---

## 快速开始

### 1. 从源码构建并安装（Windows / macOS / Linux）

需要已安装 Rust 工具链（`cargo`）。请在包含 `Cargo.toml` 的源码根目录中执行：

```bash
cargo build --release --locked
```

将编译产物放入用户二进制目录并加入 `PATH`：

- **Windows (PowerShell)**：
  ```powershell
  $binDir = Join-Path $env:USERPROFILE ".branchlearn\bin"
  New-Item -ItemType Directory -Path $binDir -Force | Out-Null
  Copy-Item .\target\release\branchlearn.exe (Join-Path $binDir "branchlearn.exe") -Force
  Copy-Item .\target\release\branchlearn-native.exe (Join-Path $binDir "branchlearn-native.exe") -Force
  $env:Path = "$binDir;$env:Path"
  ```
  > Windows 发布包（`branchlearn-x86_64-pc-windows-msvc.zip`）与源码构建均包含 `branchlearn.exe` 与 `branchlearn-native.exe` 两个可执行文件，请一并放入 `~/.branchlearn/bin/`。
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
> 若为覆盖升级安装：新版侧栏使用内容版本路径，升级前已打开的旧页签可能显示 `UI view does not exist`，请关闭旧页签后从插件菜单重开；如需重启 Sidecar，可在 AGY 的 **Customizations** → 插件 **More actions** 中执行 **Disable** 再 **Enable**（不会删除插件或笔记），并执行 `branchlearn doctor` 核对 `installedUiVersion` 与 `versionedAssets: true`（详见 [docs/usage.md](docs/usage.md)）。

### 2. 检查或配置中央归档根（`archive_root`）

全局配置位于 `~/.branchlearn/config.json`（Windows 为 `%USERPROFILE%\.branchlearn\config.json`，也可通过 `BRANCHLEARN_CONFIG` 覆盖；**不再读取工作区 `.branchlearn.json`**）：

- **Windows 默认中央根**：`D:/learn/Branchlearn`
- **macOS / Linux 默认中央根**：`~/.branchlearn/archive`（`<BRANCHLEARN_HOME>/archive`）

如需在全新环境自定义中央根，可执行：

```bash
branchlearn archive configure /path/to/central-archive
```

若此前存在项目内或旧版 `vault_root` 下的绑定，请使用 `archive migrate-plan` / `archive migrate-apply` 安全迁移（详见 [docs/usage.md](docs/usage.md) 第 5 节）。

### 3. 开启会话归档或离线导入

- **方式 A：在 AGY 侧栏一键开启（推荐）**
  打开目标对话的 AGY 侧栏“对话树”面板，无需输入目录，直接点击 **“开启并导入已有轮次”**，自动归档到中央目录下对应的项目/会话子目录。
- **方式 B：使用 CLI 绑定当前或新对话**
  ```bash
  # 使用中央默认项目/会话目录并立即导入已有轮次
  branchlearn bind <conversation_id> --import-existing
  ```
  > 若省略 `--import-existing`，`bind` 只写入绑定关系并延迟导入历史；下一次正常触发 `Stop` Hook 时仍会回放并归档该对话此前未处理的历史轮次。若指定可选目标目录，该目录必须位于 `archive_root` 之内。
- **方式 C：离线导入任意历史记录**
  ```bash
  branchlearn import /path/to/transcript_full.jsonl --out "<archive_root>/topics/HistoryTopic"
  ```

### 4. 开始提问、改名与原对话切换

1. 在 AGY 中正常聊天提问；需要从某条历史回答继续下钻时，选中对应内容生成 `@[Quote]` 后提问。
2. 每轮完整回答结束后，`Stop` Hook 自动将节点写入中央归档目录并更新 `_index.md`。
3. 在 AGY 侧栏“对话树”视图中，**单击**节点在单行紧凑编辑区查看/修改标题（不触发跳转，无正文预览）；点击底部的 **“在 Obsidian 中打开”** 按钮可直接打开该节点当前实际的中央 Markdown 文件（需已在 Obsidian 将中央 `archive_root` 作为独立 Vault 打开）；**双击**节点则调用独立 `branchlearn-native.exe` 定位 AGY 原对话（Windows 需保持目标窗口在前台，正常移动鼠标不取消定位，当前待 Spec 06 修复并全量验收；macOS / Linux 仅切换回原对话）。

---

## 常用命令速查

| 命令 | 用途 |
| :--- | :--- |
| `branchlearn install` | 安装 AGY `Stop` Hook（`hooks.json`）并部署唯一对话树插件 |
| `branchlearn doctor` | 检查二进制路径、配置、`archiveRoot` / `archiveWritable` / `migrationRequired`、Hook、插件唯一性与 UI 版本 |
| `branchlearn bind <cid> [dir] [--import-existing]` | 开启/复用中央归档（`dir` 可选且须在 `archive_root` 内；`--import-existing` 立即导入已有轮次，否则下次 Hook 回放未处理历史） |
| `branchlearn unbind <cid>` | 暂停当前会话自动捕获并**保留中央归档身份与全部笔记/附件**；再次 `bind` 可复用原目录 |
| `branchlearn import <transcript> [--out <dir>]` | 从历史 `transcript_full.jsonl` / `transcript.jsonl` 离线生成学习树（`--out` 须在 `archive_root` 内） |
| `branchlearn rename <session_dir> <node_id> <title>` | 原子重命名节点、更新同目录双链并重建 `_index.md` |
| `branchlearn sync <session_dir>` | 手动对已登记会话执行增量补同步 |
| `branchlearn rebuild-index <session_dir>` | 外部批量改名后刷新 `_index.md` 与相邻双链 |
| `branchlearn archive configure <root>` | 配置全局中央 `archive_root`（已有绑定时提示改用迁移命令） |
| `branchlearn archive migrate-plan / migrate-apply` | 为旧版外部绑定生成迁移计划并在全量备份后复制迁移至中央根（保留原归档） |
| `branchlearn hook` | AGY `Stop` Hook 入口（从 stdin 读 JSON，stdout 恒返回 `{}`） |

---

## 延伸阅读

- [完整用户使用指南](docs/usage.md) — 安装与升级步骤、全局配置与环境变量、作用域规则、Quote 树/DAG、安全迁移、改名、CLI 参考与 `doctor` 排错
- [产品需求文档（PRD）](docs/PRD.md) — 背景分析、设计原则与分期路线图
- [技术规格索引](docs/spec/README.md) — 文件系统树协议、块级引用匹配、Hook 契约与 Sidecar UI 规范
