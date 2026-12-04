# BranchLearn

**BranchLearn** 是一个面向 Antigravity（AGY）的引用驱动学习树归档工具。它通过 AGY `Stop` Hook 在后台静默读取对话记录，将线性聊天按 `@[Quote]` 引用位置自动整理为可自由改名、公式无损、支持联合引用（DAG）的 Markdown 笔记树，集中保存在项目与 FPKS 之外的中央归档目录，并在 AGY 侧栏提供唯一的交互式对话树视图。

> **当前版本与能力说明**
> - **当前版本**：`branchlearn 1.1.0`（在 `v1.0.0` 基础上新增侧栏全局归档位置设置、安全迁移与无可用 `D:` 盘默认回退；`v1.0.0` Tag 保持不变）。
> - **核心能力与已验证范围**：
>   - **无侵入归档与侧栏 UI**：不修改 AGY 本体或 `sidecar_sdk`，提供可配置并支持安全迁移的中央归档目录（Windows 有可用 `D:` 盘时优先 `D:/learn/Branchlearn`、否则回退用户目录 `Branchlearn`，已有显式配置保持不变）、默认 `bound_only` 作用域、无正文预览、无冗余顶部 header、主线 `1..7` 竖排 + 追问横展、单行标题改名，以及按钮 **“在 Obsidian 中打开”** 在独立中央 Vault 真实打开未改名及含中文/空格/`%` 改名笔记。
>   - **`1.0.0` 同会话树双击定位实测历史**：`d74ed81` 已实机验证 **13/13** 真实节点逐一双击定位、四类真实干扰（键盘/点击/滚轮/切走前台不抢焦点等待返回恢复）取消恢复与 `externalPointerMoves=880` / `intervention=none` / `complete` 纯鼠标移动闭环（正常双击无需将鼠标移入主窗口），草稿与原用户数据完整保护；`b1e0e9f78849c6e546dde15c79ba23dfd28f968e`（`5b31d3c`）在真实节点 `6.2` 原 `0x80040201` stale UIA 失败路径两次实机通过；`ab63b70fda88bb6b6f5571e98141c1c315cff591` 仅共享 composer 发现对象并**对最终 draft 实时值作现场重读保护**。
>   - **`1.0.0` 自动化测试与 CI 基准**：`d74ed81` / `d5b0705` 本机通过 `168` 项 Python + `12` 项 Rust，三平台源码 CI（`47162228742` / `47163866846` / `47163866825`）全绿（CI 上跳过须已安装 AGY SDK 的 `22` 项后，`146` 项 Python + `12` 项 Rust 三平台全过）。
> - **已知限制**：
>   - `Stop` Hook `< 15ms` 门禁未达标（历史实测均值约 `15.7ms–17.4ms`）及原 `5` 轮真实 `Stop` 原生时长缺证按已知限制保留；
>   - **跨会话跳转**目前仅受控合成验证；**纯图片无文字提问**暂不支持精确定位；**macOS / Linux** 无 `branchlearn-native`，仅切换回原对话；Phase 2/3 能力（`branchlearn fork`、`\qlink`、Obsidian ACP）不属于当前版本范围。

---

## 核心特性

- **零模型提示注入**：仅通过 `Stop` Hook 在回答正常结束（`NO_TOOL_CALL`）后静默读取 `transcript_full.jsonl`；stdout 恒输出 `{}`、退出码恒为 `0`，不向模型注入任何系统提示词或改写命令，完整保留原生聊天体裁与多模态体验。
- **中央归档 & 默认零误写作用域**：
  - 所有自动归档永久集中放在项目仓库与 FPKS 之外的 `archive_root`（Windows 有可用 `D:` 盘时优先默认 `D:/learn/Branchlearn`，否则回退 `%USERPROFILE%\Branchlearn`；macOS/Linux 默认 `~/.branchlearn/archive`；已有显式配置保持不变），按 `projects/<项目>-<16位哈希>/session-<会话SHA256>/` 分类保存；`workspaces` 仅用于启用判断与项目分组，绑定后切换目录仍稳定写入同一中央路径。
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
  - AGY 侧栏移除冗余顶部 header 与正文预览，按“主线根节点竖排、追问横向展开”展示树/DAG；支持单行内联改名（将 `1.1.md` 改为 `1.1 标题.md`，按 `node_id` 与 Frontmatter 兜底识别同步双链）、点击 **“在 Obsidian 中打开”** 打开中央归档 Markdown 文件，以及双击树节点跳回 AGY 原对话（详见 [Spec 06 快照](docs/spec/06-phase1-ui-and-navigation-revision.md#5-当前验收与证据快照d74ed81--ab63b70)）。
  - `unbind` 会将对话记入 `disabled_conversations` 暂停自动捕获，同时**保留中央目录映射与全部笔记/图片**；再次 `bind` 时自动恢复并复用同一中央归档目录。

---

## 快速开始

### 1. 一键安装（推荐，无需 Rust）

- **前提与平台**：需具备兼容版本的 Antigravity（AGY）及可用的 Node.js Sidecar 运行环境，**终端用户无需安装 Rust 或 Python**。推荐发布包位于 [GitHub Releases (`v1.1.0`)](https://github.com/JianingZhangnan/branchlearn/releases/tag/v1.1.0)（提供 Windows x64、macOS ARM/x64、Linux x64 四平台静态产物与 `SHA256SUMS` 校验；原 `v1.0.0` 亦保持可安装）。
- **Windows (PowerShell 5.1 / 7+)**：
  ```powershell
  irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex
  ```
- **macOS / Linux (`sh`)**：
  ```sh
  curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh
  ```

安装脚本会自动校验 `SHA256SUMS`、将可执行文件安装到 `~/.branchlearn/bin/` 并写入 `PATH`，再自动执行 `branchlearn install` 配置 AGY `Stop` Hook 与唯一对话树插件。安装完成后：
1. 重开或打开 AGY，从**插件 / 侧栏菜单**打开 **“对话树”** 视图；
2. 可选运行 `branchlearn doctor` 确认 Hook 与插件安装状态。

> 若为覆盖升级安装：新版侧栏使用内容版本路径，升级前已打开的旧页签可能显示 `UI view does not exist`，请关闭旧页签后从插件菜单重开；如需重启 Sidecar，可在 AGY 的 **Customizations** → 插件 **More actions** 中执行 **Disable** 再 **Enable**（不会删除插件或笔记），并运行 `branchlearn doctor` 核对 `installedUiVersion` 与 `versionedAssets: true`（详见 [docs/usage.md](docs/usage.md)）。

<details>
<summary>备用方式：从源码构建并安装（仅自编译时需安装 Rust 工具链）</summary>

在包含 `Cargo.toml` 的源码根目录执行：

```bash
cargo build --release --locked
```

将编译产物放入 `~/.branchlearn/bin/` 并加入 `PATH`：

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

然后部署 AGY Hook 与唯一侧栏插件并自检：

```bash
branchlearn install
branchlearn doctor
```

</details>

### 2. 检查或配置中央归档根（`archive_root`）

全局配置位于 `~/.branchlearn/config.json`（Windows 为 `%USERPROFILE%\.branchlearn\config.json`，也可通过 `BRANCHLEARN_CONFIG` 覆盖；**不再读取工作区 `.branchlearn.json`**）：

- **默认中央根**：Windows 有可用 `D:` 盘时优先默认 `D:/learn/Branchlearn`，否则回退 `%USERPROFILE%\Branchlearn`（兜底 `<BRANCHLEARN_HOME>\archive`）；macOS / Linux 默认 `~/.branchlearn/archive`（`<BRANCHLEARN_HOME>/archive`）；已有显式 `archive_root` 保持不变。
- **侧栏“设置”入口（`1.1`）**：
  - 在已绑定会话操作行与未绑定空视图均提供紧凑的 **“设置”** 按钮（打开精简对话框，不新增常驻面板、不恢复大 Header），显示当前全局归档目录，支持手动输入绝对路径（Windows 额外提供原生 **“浏览…”** 文件夹选择；macOS / Linux 使用手动输入）。
  - 所选文件夹直接作为全局 `archive_root`（目录名任意，不强制追加 `_BranchLearn`）；点击 **“取消”** 不改动任何配置。
  - 若已有旧归档会话，保存前会先预览待迁移会话数、笔记数与文件数，点击 **“迁移并保存”** 后完整备份并保留旧原目录不删除，最后切换 `config.json`；空环境直接 **“保存”**。已有显式 `archive_root` 原样保留，无可用 `D:` 盘的 Windows 新环境将自动回退 `%USERPROFILE%\Branchlearn`。
  - 更换为新目录后，在 Obsidian 通过常规“打开本地仓库”将新目录打开为独立 Vault 即可，不影响原有其它 Vault。

如需在全新环境通过命令行自定义或迁移中央根，可执行：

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
3. 在 AGY 侧栏“对话树”视图中，**单击**节点在单行紧凑编辑区查看/修改标题（不触发跳转，无正文预览）；点击底部的 **“在 Obsidian 中打开”** 按钮可直接打开该节点当前实际的中央 Markdown 文件（需已在 Obsidian 将中央 `archive_root` 作为独立 Vault 打开）；**双击**节点则调用独立 `branchlearn-native.exe` 定位 AGY 原对话（Windows 正常双击无需把鼠标移入主窗口，仅需保持目标窗口在前台；仅真实点击/滚轮/键盘/切离窗口会安全取消，切离窗口时不抢焦点并在返回原窗口后恢复布局；macOS / Linux 仅切换回原对话）。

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
