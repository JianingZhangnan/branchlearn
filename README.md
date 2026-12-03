# BranchLearn

**BranchLearn** 是一个面向 Antigravity（AGY）的引用驱动学习树归档工具。它通过 AGY `Stop` Hook 在后台静默读取对话记录，将线性聊天按 `@[Quote]` 引用位置自动整理为可自由改名、公式无损、支持联合引用（DAG）的 Markdown 笔记树，集中保存在项目与 FPKS 之外的中央归档目录，并在 AGY 侧栏提供唯一的交互式对话树视图。

> **当前版本与状态说明**
> - **适用版本**：`branchlearn 0.1.0`（Phase 1，文档核对基线对应功能 PR #3 head `d74ed81f51f6077295278f438a4d761642c6f6fe`、测试 head `d5b0705d65660936ced5194349e0cfdc8067824f`、已部署 UI `a93007cf17fa9ba2` 与 [Spec 06](docs/spec/06-phase1-ui-and-navigation-revision.md#5-当前验收与证据快照d74ed81--d5b0705)；核对时间：`2026-12-03T12:45-05:00`）。
> - **实测状态与能力边界**：
>   - **Spec 06 UI 修订与导航状态（核心实机已验，仅待“纯鼠标移动”单项实机核验）**：完全不修改 AGY 本体或 `sidecar_sdk`（不重启宿主、不使用早先未获批准的宿主补丁方案），Windows 下通过独立 `branchlearn-native.exe` 驱动原生时间线。最新 `d74ed81`（UI `a93007cf17fa9ba2`）已通过独立实机验证：**13/13** 真实节点逐个双击定位成功（覆盖全部原 transcript 节点与正文/含图/公式/分支/合流），键盘/鼠标点击/滚轮/切走前台四类真实干扰均可取消并恢复布局（切走前台不向其它应用输入也不抢焦点，等待原窗口返回后再恢复），最大化起态下成功保持左右分栏、取消恢复原最大化；顶部 header 整块删除且零空白占位、主线根节点 `1..7` 同列竖排+追问向右展开、单行 `编号 + 输入框 + 保存标题`（含中文/空格/`%` 改名）、底部 **“在 Obsidian 中打开”** 在独立中央 Vault 中真实打开未改名及改名后中央 `.md` 文件均通过；草稿、原用户改名、中央数据与 AGY/SDK 8 个文件哈希完整保护，诊断开关关闭。**唯 `AC-2` 中“真正正常纯鼠标指针移动不误取消”尚待用户实机配合核验**（受控分类器测试已独立通过，但不充当物理纯移动实机证明；[Spec 06](docs/spec/06-phase1-ui-and-navigation-revision.md) 仍保留早先 `7779b00` 用户全节点失败记录作为基线）。
>   - **第 1 项既有限制边界**：**跨会话跳转**目前仅受控合成验证（未实机覆盖）；**纯图片无文字提问**缺少独立位置证明、暂不支持精确定位；**macOS / Linux** 无该辅助程序，仅切换回原对话并提示“已打开原会话，当前设备暂时无法定位到这条消息。”
>   - **第 2/3 项与当前测试/CI 基准**：本机独立验证（启用已安装 AGY SDK）`168` 项 Python（`0` skip）+ `12` 项 Rust 全过、独立 Release 构建通过；功能（`47162228742`）、测试（`47163866846`）与独立三平台源码 CI（`47163866825`）均全绿 `SUCCESS`（CI 上跳过须已安装 AGY SDK 的 `22` 项，其余 `146` 项 Python + `12` 项 Rust 适用三平台全过）。第 2/3 项移除正文预览、中央归档（`13` 节点哈希核验、保留 `bound_only`、旧树 `17` 文件已可逆转存私有备份且 FPKS 旧根不存在）已实际通过；历史 UI `fbf62eebaa08c733` 实际刷新上界 `106.621ms`（`< 500ms`，当前 `a93007cf17fa9ba2` 未重测刷新延迟）。
>   - **Hook 性能限制与发布边界**：`< 15ms` 门禁继续保留（不放宽要求）——历史 `8c12cca` 在完整持久化落盘下 30 次均值 `C/C: 17.404ms`、`C 源 / D 输出: 15.747ms`（此前 `bdae835` 为 `16.25ms` / `15.47ms`）均未达标，且原 `5` 轮真实 `Stop` 时长缺证继续开放；仓库尚未发布正式 GitHub Release，**不宣称全部 Spec 06 或全部 Phase 1 已通过**；请从源码构建安装。Phase 2/3 能力（如 `branchlearn fork`、`\qlink`、Obsidian ACP）不属于当前版本范围。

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
  - AGY 侧栏移除冗余顶部 header 与正文预览，按“主线根节点竖排、追问横向展开”展示树/DAG；支持单行内联改名（将 `1.1.md` 改为 `1.1 标题.md`，按 `node_id` 与 Frontmatter 兜底识别同步双链）、点击 **“在 Obsidian 中打开”** 打开中央归档 Markdown 文件，以及双击树节点跳回 AGY 原对话（详见 [Spec 06 快照](docs/spec/06-phase1-ui-and-navigation-revision.md#5-当前验收与证据快照d74ed81--d5b0705)）。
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
3. 在 AGY 侧栏“对话树”视图中，**单击**节点在单行紧凑编辑区查看/修改标题（不触发跳转，无正文预览）；点击底部的 **“在 Obsidian 中打开”** 按钮可直接打开该节点当前实际的中央 Markdown 文件（需已在 Obsidian 将中央 `archive_root` 作为独立 Vault 打开）；**双击**节点则调用独立 `branchlearn-native.exe` 定位 AGY 原对话（Windows 需保持目标窗口在前台；仅真实点击/滚轮/键盘/切离窗口会安全取消，切离窗口时不抢焦点并在返回原窗口后恢复布局，正常纯鼠标移动耐受待最后实机核验；macOS / Linux 仅切换回原对话）。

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
