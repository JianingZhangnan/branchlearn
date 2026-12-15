# BranchLearn 用户使用指南（Phase 1）

> **文档版本与能力说明**
> - **适用版本**：`branchlearn 1.1.0`（在 `v1.0.0` 基础上新增 [Spec 07](spec/07-archive-location-settings.md) 全局归档位置设置、安全迁移与 Windows 无可用 `D:` 盘默认回退；`v1.0.0` 历史实测基准见 `ab63b70fda88bb6b6f5571e98141c1c315cff591` / `d74ed81f51f6077295278f438a4d761642c6f6fe` / `d5b0705d65660936ced5194349e0cfdc8067824f`、UI `a93007cf17fa9ba2`、安装脚本及 CLI `--help`）。
> - **已验证范围**：
>   - **归档与侧栏 UI**：不修改 AGY 与 `sidecar_sdk`，提供可配置并支持安全迁移的中央归档目录（Windows 有可用 `D:` 盘时优先默认 `D:/learn/Branchlearn`，否则回退 `%USERPROFILE%\Branchlearn`，已有显式配置保持不变）、`bound_only` 作用域、无正文预览、顶部去 header、主线 `1..7` 竖排 + 追问横展、单行标题改名，以及 **“在 Obsidian 中打开”** 在独立中央 Vault 中真实打开未改名与含中文/空格/`%` 改名笔记。
>   - **`1.0.0` 同会话树双击定位实测历史**：`d74ed81` 已实机验证 **13/13** 真实节点逐一双击定位、四类真实干扰取消（切离前台不抢焦点等待原窗口返回再恢复）及 `externalPointerMoves=880` / `intervention=none` / `complete` 纯鼠标移动闭环（正常双击无需将鼠标移入主窗口），草稿与原用户数据完整保护；`b1e0e9f78849c6e546dde15c79ba23dfd28f968e`（`5b31d3c`）在真实节点 `6.2` 原 `0x80040201` stale UIA 失败路径两次实机通过；`ab63b70fda88bb6b6f5571e98141c1c315cff591` 仅共享 composer 发现对象并**对最终草稿值现场重读保护**。
>   - **`1.0.0` 测试与 CI 基准**：`d74ed81` / `d5b0705` 本机通过 `168` 项 Python + `12` 项 Rust，三平台源码 CI（`47162228742` / `47163866846` / `47163866825`）全部 `SUCCESS`（CI 上跳过须已安装 AGY SDK 的 `22` 项后，`146` 项 Python + `12` 项 Rust 三平台全过）。
> - **已知限制**：
>   - `Stop` Hook `< 15ms` 门禁未达标（历史实测均值约 `15.7ms–17.4ms`）及原 `5` 轮真实 `Stop` 原生时长缺证按已知限制保留；
>   - **跨会话跳转**仅受控合成验证；**纯图片无文字提问**暂不支持精确定位；**macOS / Linux** 无 `branchlearn-native`，仅切换回原对话；Phase 2/3 的 `branchlearn fork`、`\qlink` 宏与 Obsidian ACP 前端不在当前版本范围内。

---

## 1. 安装、升级与部署

### 1.1 前置说明

- **日常一键安装（无需 Rust / Python）**：需具备兼容版本的 Antigravity（AGY）及可用的 Node.js Sidecar 运行环境，即可通过下方一条命令自动拉取 [GitHub Releases (`v1.1.0`)](https://github.com/JianingZhangnan/branchlearn/releases/tag/v1.1.0) 四平台发布包并完成配置（原 `v1.0.0` 亦保持可安装）。
- **AGY 侧栏插件运行**：`agy-plugin` 作为 AGY Sidecar 运行时依赖可用的 Node.js 环境（`sidecar.json` 中配置为 `"command": "node"`）。
- **备用源码构建**：仅在需要自行编译源码时才需要 Rust 工具链（`cargo`，Edition 2021）。编译时会通过 `build.rs` 将 `agy-plugin/` 前端资源直接内嵌进 `branchlearn` 单文件二进制中。
- **目录清洁约束**：请勿在中央归档根（`archive_root`）或同步盘目录下放置源码仓库、`target/` 或 `node_modules/` 等构建缓存目录。

### 1.2 一键安装正式发布包（推荐，无需 Rust）

仓库中的 `scripts/install.ps1` 与 `scripts/install.sh` 会从 [GitHub Releases (`v1.1.0`)](https://github.com/JianingZhangnan/branchlearn/releases/tag/v1.1.0) 拉取对应平台发布包（Windows x64、macOS ARM/x64、Linux x64）与 `SHA256SUMS` 校验、解压到 `~/.branchlearn/bin/`、更新用户 `PATH` 并自动调用 `branchlearn install`：

- **Windows (PowerShell 5.1 / 7+)**：
  ```powershell
  irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex
  ```
- **macOS / Linux (`sh`)**：
  ```sh
  curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh
  ```

> 提示：可通过环境变量 `BRANCHLEARN_VERSION=v1.1.0` 指定安装版本 Tag（也支持 `BRANCHLEARN_VERSION=v1.0.0` 安装既有 `v1.0.0`）；Windows 发布包同时包含 `branchlearn.exe` 与 `branchlearn-native.exe`。安装完成后，请在 AGY 中从**插件 / 侧栏菜单**开启 **“对话树”** 视图（也可运行 `branchlearn doctor` 自检）。

`branchlearn install` 会自动执行以下配置：
1. 检查 `~/.gemini/config/plugins/` 下是否已有其它名称或 `displayName` 包含 `conversation-tree`、`quote-tree`、`branchlearn` 或 `对话树` 的冲突目录；若发现重复插件会拒绝安装（确保 AGY 内仅存在唯一的对话树插件）。
2. 为侧栏资源计算内容版本 `uiVersion`（16 位哈希），将其写入 `sidecars/tree/sidecar.json` 的内容版本路径 `/ui/<uiVersion>/`，并原子替换部署至 `~/.gemini/config/plugins/conversation-tree/`（亦可通过 `--plugin-source <PATH>` 指定本地插件目录）。
3. 读取或创建 `~/.gemini/config/hooks.json`，写入 `branchlearn` 的 `Stop` Hook 配置。当 `~/.branchlearn/bin/branchlearn`（Windows 为 `~/.branchlearn/bin/branchlearn.exe`）存在时，`command` 会自动写入该路径（如 `"~/.branchlearn/bin/branchlearn hook"`），否则写入 `"branchlearn hook"`；同时会确保持久化全局配置中的 `archive_root`。
   ```json
   {
     "branchlearn": {
       "enabled": true,
       "Stop": [
         {
           "type": "command",
           "command": "~/.branchlearn/bin/branchlearn hook",
           "timeout": 10
         }
       ]
     }
   }
   ```
   若回退写入 `"branchlearn hook"`，请确保 `branchlearn` 所在目录位于系统/用户 `PATH` 中。

如需在测试或隔离环境中安装到指定位置，可使用可选参数：

```bash
branchlearn install --plugin-dir /path/to/plugin --hooks-file /path/to/hooks.json [--plugin-source /path/to/agy-plugin]
```

### 1.3 从源码构建并安装（备用）

若不直接使用 Release 预编译包，可在包含 `Cargo.toml` 的源码根目录执行发布构建：

```bash
cargo build --release --locked
```

将二进制复制到用户可执行目录 `~/.branchlearn/bin/` 并加入 `PATH`：

- **Windows (PowerShell)**：
  ```powershell
  $binDir = Join-Path $env:USERPROFILE ".branchlearn\bin"
  New-Item -ItemType Directory -Path $binDir -Force | Out-Null
  Copy-Item .\target\release\branchlearn.exe (Join-Path $binDir "branchlearn.exe") -Force
  Copy-Item .\target\release\branchlearn-native.exe (Join-Path $binDir "branchlearn-native.exe") -Force
  # 写入用户级 PATH（重新打开终端后生效）
  $userPath = [string][Environment]::GetEnvironmentVariable("Path", "User")
  if ($binDir -notin ($userPath -split ";")) {
      [Environment]::SetEnvironmentVariable("Path", (($userPath.TrimEnd(";") + ";" + $binDir).TrimStart(";")), "User")
  }
  $env:Path = "$binDir;$env:Path"
  ```
  > Windows 发布包（`branchlearn-x86_64-pc-windows-msvc.zip`）与源码编译产物均包含 `branchlearn.exe` 与 `branchlearn-native.exe` 两个文件（后者用于 Windows 原生时间线定位，与 Hook 进程解耦），需一并复制到 `%USERPROFILE%\.branchlearn\bin\`。
- **macOS / Linux (sh / bash / zsh)**：
  ```sh
  mkdir -p "$HOME/.branchlearn/bin"
  install -m 755 ./target/release/branchlearn "$HOME/.branchlearn/bin/branchlearn"
  export PATH="$HOME/.branchlearn/bin:$PATH"
  ```

随后执行 `branchlearn install` 与 `branchlearn doctor` 完成部署和自检。

### 1.4 升级插件与重启 Sidecar

覆盖更新二进制并重新执行 `branchlearn install` 后，由于新版侧栏采用内容版本路径（`/ui/<uiVersion>/`），请按以下步骤刷新 AGY 侧栏界面：

1. **关闭旧页签并重开**：如果升级前已经打开了旧版“对话树”页签，升级后该旧路径页签可能显示 **`UI view does not exist`**。请直接关闭旧的“对话树”页签，再从唯一的“对话树”插件菜单重新打开。
2. **重启 Sidecar（如界面未刷新）**：在 AGY 中打开 **Customizations** → 找到唯一的对话树插件 → 打开 **More actions**，依次点击 **Disable** 再点击 **Enable** 以重启 Sidecar（此操作仅重启插件进程，保留已安装的插件文件、配置与全部笔记）。
3. **核对版本一致**：运行 `branchlearn doctor`，确认 `installedUiVersion` 非空且 `versionedAssets` 为 `true`（按 [Spec 06](spec/06-phase1-ui-and-navigation-revision.md) 删除顶部冗余 header 后，界面顶部不再展示 `UI <8位哈希>` 徽标，版本绑定改通过 `doctor` 与内置元素元数据核验）。

---

## 2. 配置路径优先级、中央归档根与环境变量

### 2.1 配置文件查找优先级（高 → 低）

1. **CLI 全局参数**：`branchlearn --config <PATH> ...`（会在当前进程内设置 `BRANCHLEARN_CONFIG`）。
2. **环境变量**：`BRANCHLEARN_CONFIG` 指定的 JSON 文件路径。
3. **用户全局配置**：`<BRANCHLEARN_HOME>/config.json`（默认 `~/.branchlearn/config.json`；Windows 下为 `%USERPROFILE%\.branchlearn\config.json`）。

> **重要变更**：工作区根目录下的 `.branchlearn.json` **不再参与加载**。所有路由与绑定统一由全局（或显式指定的）可信配置文件管理，防止项目工作区配置把归档写回代码仓或 FPKS 目录。

### 2.2 环境变量清单

| 环境变量 | 作用说明 |
| :--- | :--- |
| `BRANCHLEARN_CONFIG` | 指定配置文件路径，优先级高于全局 `config.json` |
| `BRANCHLEARN_HOME` | 覆盖 `~/.branchlearn` 主目录（影响默认 `config.json`、非 Windows 默认 `archive_root`、进程级 `hook.log` 及 Sidecar 查找本地二进制路径） |
| `BRANCHLEARN_AGY_HOME` | 覆盖 `~/.gemini/antigravity` 目录（影响 `bind --import-existing` 与 `source-target` 查找默认记录的路径） |
| `BRANCHLEARN_BINARY` | 在 AGY Sidecar 中显式指定 `branchlearn` 可执行文件路径（未设置时优先找 `<BRANCHLEARN_HOME>/bin/branchlearn[.exe]`，否则回退 `PATH`） |
| `BRANCHLEARN_NATIVE_BINARY` | 在 Windows AGY Sidecar 中显式指定 `branchlearn-native.exe` 路径（未设置时默认查找 `branchlearn.exe` 同目录下的 `branchlearn-native.exe`） |
| `BRANCHLEARN_TRACE_TIMING` | 设任意非空值时，将解析与写盘各阶段耗时写入 `<BRANCHLEARN_HOME>/hook.log` |
| `BRANCHLEARN_VERSION` | 仅安装脚本使用：指定要安装的 Release Tag（如 `v1.1.0` 或 `v1.0.0`） |
| `USERPROFILE` / `HOME` | 用于确定用户主目录（Windows 优先读取 `USERPROFILE`，否则回退 `HOME`） |

### 2.3 配置项、中央归档根与默认值说明

源码 `Config::default()` 的实际默认配置如下（以 Windows 为例，`archive_root` 默认为 `"D:/learn/Branchlearn"`；macOS / Linux 默认为 `<BRANCHLEARN_HOME>/archive`）：

```json
{
  "archive_root": "D:/learn/Branchlearn",
  "disabled_conversations": [],
  "enabled": true,
  "activation_mode": "bound_only",
  "workspace_allowlist": [],
  "workspace_denylist": [],
  "conversation_bindings": {},
  "allowed_termination_reasons": ["NO_TOOL_CALL"],
  "multi_quote_policy": "lca",
  "display_anchor_layout": "lines",
  "match_threshold": 0.68,
  "answer_capture_mode": "final_only",
  "copy_media": true
}
```

关键字段说明：
- `archive_root`：**必须为非空绝对路径**。Windows 有可用 `D:` 盘时优先默认 `"D:/learn/Branchlearn"`，否则回退 `%USERPROFILE%\Branchlearn`（不可写时兜底 `<BRANCHLEARN_HOME>\archive`）；macOS / Linux 默认 `<BRANCHLEARN_HOME>/archive`（`~/.branchlearn/archive`）；已有显式配置保持不变。路径支持 `~`、`${VAR}`、`%VAR%`、`$VAR` 展开；所有新绑定、自动激活与导入均强制校验目标目录必须位于 `archive_root` 之下（含现有祖先目录符号链接/junction 检查）。
- `disabled_conversations`：记录通过 `unbind` 暂停自动捕获的会话 ID；原中央绑定路径保留在 `conversation_bindings` 中，以便重新开启时复用同一目录。
- `conversation_bindings`：由 `bind`、自动激活或迁移命令维护，写入中央会话目录。如配置文件中存在旧版 `vault_root` / `default_subdir` 字段，仅在迁移规划时用于解析旧归档源路径，不会再被当作自动归档目标。
- `multi_quote_policy`：多引用联合落点策略，可选 `"lca"`（默认）、`"first_quote"`、`"last_quote"`。
- `display_anchor_layout`：父节点分支锚点排布方式，可选 `"lines"`（默认，每条分支独立一行 `> ↳ ...`）或 `"inline"`（同一块已有锚点行时在行末追加 ` · [[...|id]]`）。
- `match_threshold`：块级字符 3-gram 模糊匹配阈值，范围 `0.0..=1.0`，默认 `0.68`。
- `answer_capture_mode`：回答提取模式，可选 `"final_only"`（默认，优先取本轮最后一条无工具调用且内容非空的回答）或 `"concat_visible"`（拼接本轮所有非空可见回答）。
- `copy_media`：是否将提问附带图片去重拷贝到 `<session_dir>/assets/`，默认 `true`。

---

## 3. 对话作用域、中央隔离与零模型提示注入

### 3.1 启用作用域与防普通开发聊天误导入

`Hook` 触发时会按以下顺序进行路由决策（不命中则静默跳过，不做任何写入）：

1. 检查 `enabled`、`conversationId` 非空与 `disabled_conversations`：若 `enabled == false` 或当前会话在 `disabled_conversations` 中，直接跳过。
2. 检查 `allowed_termination_reasons`：默认仅允许 `["NO_TOOL_CALL"]`，自动过滤用户取消（`USER_CANCELED`）、异常终止或工具未完结轮次。
3. 检查 `conversation_bindings`：
   - 若已绑定路径位于 `archive_root` 之内，直接写入该中央目录；
   - 若已绑定路径位于 `archive_root` 之外（旧版项目内或历史任意目录绑定），路由返回跳过并标记 `migrationRequired: true`，**绝不继续向旧项目目录写入**。
4. 检查 `activation_mode`：
   - **`"bound_only"`（默认）**：未绑定会话一律**零写入**；侧栏只读查询（`resolve`）也不会偷偷写入绑定，必须由用户点击开启或执行 `branchlearn bind` 后才开始自动归档。
   - **`"workspace_allowlist"`**：`workspace_allowlist` 与 `workspace_denylist` **仅用于控制是否启用**（Windows 下大小写不敏感、统一正斜杠）；启用后的写入落点**始终**位于中央 `archive_root` 下的项目/会话目录：
     `<archive_root>/projects/<safe_project>-<16位SHA256>/session-<完整CID_SHA256>/`
     并在首次归档时将该绝对路径固定写入 `conversation_bindings`；此后即使切换工作区或 `cwd`，同一对话仍稳定落回该中央目录。

> **关于工作区外隔离与 OS 访问控制的区别**：将归档统一置于项目仓库与 FPKS 之外的 `archive_root`，提供的是**工作区外存储隔离**（避免污染工程目录、Git 仓库与 FPKS 笔记规范，也避免与同步盘缓存冲突），并非操作系统级的访问控制沙箱；本工具不宣称模型在 OS 权限层面绝对无法读取同机其他文件。

### 3.2 零模型提示注入与 Fail-Open 机制

- `branchlearn hook` 仅在每轮回答**结束之后**由 AGY `Stop` Hook 调用，读取 `transcript_full.jsonl`（若不存在则回退读取 `transcript.jsonl`，但会忽略已标记 `truncated_fields` 包含 `content` 或 `status != "DONE"` 的未完成回答，防止写入截断内容）。
- CLI 处理 Hook 请求时，**不向模型发送任何请求、不注入任何系统提示词或 `systemMessage`、不输出 `"decision": "continue"`**。
- 无论归档成功、跳过未启用会话还是遇到锁超时/解析错误，stdout **恒定只输出 `{}`** 且进程退出码恒为 `0`，错误与警告仅写入日志，不会打断 AGY 正常对话。

---

## 4. 日常工作流：开启、Quote 树/DAG、回跳原对话与暂停

### 4.1 开启会话归档

**在 AGY 侧栏插件中开启（推荐）**：
1. 打开一个 AGY 对话，打开侧栏“对话树”视图（Aux Pane）。
2. 未开启状态下，界面提示归档统一保存在中央学习目录，**无需输入任意目标路径**；直接点击 **“开启并导入已有轮次”**。
3. 若检测到该对话存在旧版项目内绑定，面板会提示 **“旧归档等待迁移到中央目录”** 并隐藏新建按钮，请先按第 5 节执行安全迁移。

**使用 CLI 绑定 / 重新启用**：
```bash
# 使用中央默认项目/会话目录，延迟至下次正常 Hook 再导入未处理历史
branchlearn bind <conversation_id>

# 使用中央默认目录并立即导入该会话已有的历史轮次
branchlearn bind <conversation_id> --import-existing

# 可选：显式指定位于 archive_root 内的子目录或绝对路径，或手动指定 transcript
branchlearn bind <conversation_id> "topics/Algebra" --import-existing --transcript /path/to/transcript_full.jsonl
```

> **注意**：不带 `--import-existing` 的裸 `bind` **不会**排除或跳过已有历史轮次，它只是把历史导入推迟到下一次正常触发 `Stop` Hook 时执行；届时 Hook 会按顺序回放并归档该对话中所有尚未记录到 `processed_user_steps` 的已完成轮次。若希望立即落盘已有轮次，请加上 `--import-existing`。如手动传入目标目录，该目录必须位于 `archive_root` 之下，否则会被拒绝。

### 4.2 Quote 树与 DAG 规则

BranchLearn 根据用户提问中的 `@[Quote]` 文本块自动构建树状/DAG 结构：

- **无 `@[Quote]` 的直接提问**：挂载到根节点下，分配下一个顶层主线编号（`1.md`、`2.md`、`3.md`……）。
- **单 `@[Quote]` 追问**：在历史节点 `## Answer` 正文中定位命中块，挂为该父节点的下一个子节点（如 `1.1.md`、`1.2.md`、`1.1.1.md`）。
- **多个 `@[Quote]` 联合引用（DAG 汇合）**：
  - 默认策略 `lca`：取所有去重源节点的最近公共祖先作为文件树 `mount_parent`。例如同时引用 `1.1.1` 与 `2`，LCA 为根，新节点落为 `3.md`；同时引用 `1.1.1` 与 `1.2`，LCA 为 `1`，新节点落为 `1.3.md`。
  - 可选策略 `first_quote` / `last_quote`：按第一个或最后一个命中引用节点作为 `mount_parent`。
  - **全边保留**：无论落点在何处，新节点的 YAML Frontmatter（`parent_ids`、`parents`）、节点导航块以及**每一个**源节点的命中位置都会写入双链，并在 `_index.md` 的 Mermaid `flowchart TD` 中以实线 `-->` 表示树归属、虚线 `-.->` 表示跨分支联合引用。
- **未命中兜底**：当引用片段过短（如纯符号或骨架不足 4 字符且无唯一原文命中）或低于 `match_threshold` 时，降级挂载到最近活跃节点末尾的 `## Branches` 列表下（并在日志记录 warning，侧栏节点卡片显示兜底提示），避免丢节点。

**AGY 侧栏“对话树”视图交互说明（含 [Spec 06](spec/06-phase1-ui-and-navigation-revision.md) 修订目标）**：
- **顶部极简布局**：已删除旧版顶部 header 区块（`BRANCHLEARN`、`UI <hash>`、`对话树` 大标题、节点总数 pill 与自动同步状态行），不留空白高度也不新增替代标题栏；直接保留紧贴顶部的会话操作行（主题名、**“导入已有轮次”** 与 **“解除绑定”**）。
- **主线竖排与画布工具**：顶层主线节点（`1`、`2`、`3`……）在左侧同一列**从上到下竖向排列**，追问分支向右横向展开；卡片文字全部正向、节点互不遮挡、连线不穿越节点文字且可辨识（允许正常汇合与联合引用交叉）；画布工具栏保留平移、滚轮缩放、`⊡` 适配整树、`◎` 定位最新节点、`＋` / `−` 缩放、`⛶` 全屏树视图，**不添加**方向切换按钮。
- **单击节点（单行选中改名与打开 Obsidian）**：在下方仅展示**单行紧凑标题控件**（编号 pill + 唯一标题输入框 + **保存标题** 按钮，无上方重复只读标题，也**不展示正文预览**）与底部 **“在 Obsidian 中打开”** 按钮，**不会发起 AGY 跳转**。
  - 点击 **“在 Obsidian 中打开”** 会按节点最新文件名打开其实际的中央归档 Markdown 文件（正确编码 UTF-8/空格/`%`）；
  - 因本机现有 Obsidian Vault（如 FPKS）不含 `D:/learn/Branchlearn`，可在 Obsidian 中按正常流程把中央 `archive_root` 作为独立 Vault 打开/注册，**不要将笔记复制回 FPKS 或移动中央归档**，未注册中央 Vault 时请先按指引打开中央仓库。
- **双击节点（发起 AGY 原消息定位）**：
  - **Windows 原生时间线定位（不修改 AGY / SDK）**：
    - 侧栏调用独立辅助程序 `branchlearn-native.exe` 驱动 AGY 原生时间线（不改动 AGY 本体、不重装或重启宿主）；`d74ed81`（UI `a93007cf17fa9ba2`）已实机验证 `13/13` 真实节点逐一双击、四类真实干扰取消恢复及正常纯鼠标移动耐受（`externalPointerMoves=880` 无误干预完成），`b1e0e9f78849c6e546dde15c79ba23dfd28f968e`（`5b31d3c`）在单次稳定采样内共享一次 fresh snapshot 并在真实节点 `6.2` 原 `0x80040201` stale UIA 路径两次实机通过；最终源 `ab63b70fda88bb6b6f5571e98141c1c315cff591` 仅共享 composer 发现对象并对最终 draft 实时值现场重读保护。
    - **使用条件、取消规则与面板布局**：正常操作**仅需在树节点上双击（不要求将鼠标移入主窗口）**，定位期间保持目标 AGY 窗口在前台且不修改草稿或左侧边栏；真实鼠标点击、滚轮、键盘按键或窗口失焦会安全取消。若因切换离开 AGY 窗口取消，系统不会向其它应用发送输入或抢占焦点，仅等待原窗口切回前台后再恢复面板布局：
      - **定位成功时**：目标原提问在左侧会话中可见；若原本处于**最大化树视图**，成功后会保持为**左右分栏**并保留右侧“对话树”页签；若原本即为**普通分栏**，则保持分栏；
      - **定位失败或取消时**：在回到原 AGY 窗口后尝试**恢复原有的右侧面板布局**（例如原本最大化则尝试恢复最大化）。
    - **既有边界**：无文字的纯图片提问缺少独立位置证明、暂不支持精确定位；跨会话定位如尚未经实际跨会话树实测，仍标为仅受控验证。
  - **macOS / Linux 支持范围**：
    - `branchlearn-native` 仅支持 Windows（非 Windows 平台无该辅助程序，发布包仅含 `branchlearn`）。
    - 因此在 macOS / Linux 上，双击节点仅切换回对应的 AGY 原对话，并显式提示精确轮次定位暂不可用。

### 4.3 暂停捕获（`unbind`）与恢复复用

当你希望暂时停止某个对话的自动归档时，可以随时解绑：

- **AGY 侧栏**：点击主题栏右侧 **“解除绑定”**。
- **CLI**：
  ```bash
  branchlearn unbind <conversation_id>
  ```

**实际行为说明**：
- `unbind` 会将 `conversation_id` 加入 `disabled_conversations`，立即停止后续自动捕获（即使配置了 `workspace_allowlist` 也会因在禁用列表中而停止写入）；
- 同时会在 `conversation_bindings` 中**保留该会话原有的中央目录映射**，学习目录内的全部 `.md` 笔记、`assets/` 图片、`_index.md` 与 `.branchlearn/state.json` 全部完整保留；
- 日后再次点击侧栏“开启并导入已有轮次”或执行 `branchlearn bind <conversation_id>` 时，会清除禁用标记并**自动回到同一中央归档目录**继续追加。

### 4.4 在侧栏设置全局归档位置（`1.1`）

- **入口位置**：在已绑定会话行右侧与未绑定空视图均提供小型 **“设置”** 按钮（不新增常驻面板，也不恢复顶部大 Header），用于打开紧凑的 **“归档位置”** 设置对话框。
- **目录选择与规则**：
  - 对话框展示当前（或默认）全局 `archive_root`，支持手动编辑或粘贴绝对路径；Windows 额外提供原生 **“浏览…”** 选目录按钮，macOS / Linux 使用手动输入绝对路径。
  - 用户所选或输入的文件夹直接作为全局 `archive_root`（目录名任意，不强制追加 `_BranchLearn` 等后缀）。
  - 已有显式 `archive_root`（如老用户的 `D:/learn/Branchlearn`）原样保留；Windows 有可用 `D:` 盘时优先默认 `D:/learn/Branchlearn`，无可用 `D:` 盘的新机将默认回退到 `%USERPROFILE%\Branchlearn`（兜底 `<BRANCHLEARN_HOME>\archive`；macOS / Linux 默认 `~/.branchlearn/archive`）。
- **预览、迁移与取消**：
  - 无须移动现有归档时，按钮显示 **“保存”**，仅在验证可写后更新全局配置；
  - 若已有归档需要迁移，保存前会展示待迁移的**会话数、笔记数与文件数**以及目标路径，点击 **“迁移并保存”** 后先完成全量备份并保留原目录与原文件不删除，最后更新 `config.json`（仍保持 `bound_only`、暂停状态及原笔记/改名/公式/图片完整）；
  - 点击 **“取消”** 直接关闭窗口，不改变配置与磁盘文件。
- **Obsidian Vault 说明**：切换到新归档目录后，只需在 Obsidian 中通过“打开本地仓库”将该新目录作为独立 Vault 注册打开即可，不会自动改动其它已有 Vault，也不会把文件复制回 FPKS。

---

## 5. 中央归档配置、旧绑定安全迁移与离线导入

### 5.1 配置全局中央根（`archive configure`）

```bash
branchlearn archive configure <ROOT>
```

- `<ROOT>` 会被规范化为绝对路径并写入全局配置 `archive_root`。
- 如果配置文件中**已经存在** `conversation_bindings`，`archive configure` 会拒绝直接更换根路径，提示改用下方迁移命令。

### 5.2 安全迁移旧版外部绑定（`archive migrate-plan` / `migrate-apply`）

若你此前使用旧版本将学习树保存在项目目录或其它位置（`branchlearn doctor` 中 `migrationRequired: true`），请按以下两步安全迁入中央 `archive_root`：

1. **生成并检查迁移计划（只读规划，不修改原文件）**：
   ```bash
   branchlearn archive migrate-plan --out /path/to/migration-plan.json [--archive-root <ROOT>]
   ```
   - 扫描配置中所有位于目标 `archive_root` 之外的旧绑定，校验无待恢复 `transaction.json`、无路径重叠/符号链接逃逸，并为每个受管文件（`state.json`、节点 `.md`、`_index.md`、文中引用的 `assets/*`）计算字节数与 SHA-256，固定 `plan_id` 与 `config_sha256`。
   - 迁移目标目录按原父目录标识组织为 `<archive_root>/projects/legacy-<父目录名>-<16位哈希>/session-<源路径SHA256>/`。

2. **执行校验备份并迁入中央目录**：
   ```bash
   branchlearn archive migrate-apply /path/to/migration-plan.json --backup-dir /path/to/migration-backup
   ```
   - 在配置锁与源目录锁保护下重新核对全部源文件哈希；
   - 在 `<backup_dir>/<plan_id>/` 下写入完整备份（`config.before.json`、各 `session-*/` 源文件字节及 `plan.json`）；
   - 复制并逐文件核验 SHA-256 后发布到中央目录（写入 `.branchlearn/migration.json` 标记，支持中断后按同一计划重试）；
   - 最后原子更新全局 `config.json` 中的 `archive_root` 与 `conversation_bindings`；
   - **保留原副本**：原始归档目录、普通非受管笔记以及对话 transcript **均原封不动保留在原位置，不会自动删除**。如需清理旧目录，请用户在核对中央归档无误后自行确认处理。

### 5.3 离线导入历史对话（`import`）与增量补同步（`sync`）

```bash
# 按全局路由规则落入中央目录（要求该会话已绑定或匹配自动激活规则）
branchlearn import /path/to/transcript_full.jsonl

# 显式指定位于 archive_root 之内的输出目录
branchlearn import /path/to/transcript_full.jsonl --out "<archive_root>/topics/HistoryTopic"
```

常用参数：
- `--out <OUT>`：可选；若指定，路径必须位于 `archive_root` 之下；若省略，按当前配置路由决定中央目录。
- `--policy <lca|first_quote|last_quote>`：临时覆盖本轮导入的多引用挂载策略。
- `--no-media`：本次导入不拷贝媒体图片到 `assets/`。
- `--conversation-id <CONVERSATION_ID>`：显式指定会话 ID（未提供时优先从标准 AGY 路径 `brain/<conversation_id>/.system_generated/logs/` 推断，否则回退为文件名）。

> 若传入的是 compact 版 `transcript.jsonl`，程序会自动优先查找同目录下的 `transcript_full.jsonl` 以获取未截断的完整回答。

如需对已有中央会话目录执行手动补同步：

```bash
branchlearn sync "<session_dir>"
```

同步具有强幂等性：已记录在 `processed_user_steps` 中的 `(conversation_id, user_step)` 会自动跳过，不会产生重复节点或重复锚点。

---

## 6. 节点改名、Markdown 协议与公式/媒体保留

### 6.1 改名方式与索引重建

节点默认文件名为 `<node_id>.md`（如 `1.1.md`）。你可以随时为其添加或修改标题（格式 `<node_id> <标题>.md`）：

1. **在 AGY 侧栏“对话树”中改名**：选中节点后在输入框填写标题并点击 **“保存标题”**。
2. **在外部编辑器/文件管理器中改名**：直接重命名文件（如 `1.1 中心扩张为什么必要.md`）。BranchLearn 按文件名前缀编号及 Frontmatter 的 `node_id` 兜底识别，Sidecar 监听变动或后续执行 `rebuild-index` / `sync` 时会自动更新相关双链与 `_index.md`。
3. **使用 CLI 改名**：
   ```bash
   branchlearn rename "<session_dir>" 1.1 "中心扩张为什么必要"
   ```
   若将 `<new_title>` 设为空字符串 `""`，可恢复为纯编号文件名 `1.1.md`。

**标题合法性规则**（由 `validate_title` 强制校验）：
- 禁止控制字符及 `\ / : * ? " < > | [ ] # ^`；
- 不能以 `.` 或空格结尾；
- 字节长度上限为 `180`。

外部批量重命名多个文件后，可手动重建索引：

```bash
branchlearn rebuild-index "<session_dir>"
```

### 6.2 笔记结构与双轨 Frontmatter

BranchLearn 完整保留前端无关的 Markdown + LaTeX 树协议：
- **YAML Frontmatter**：同时写入纯 ID 字段（`node_id`、`mount_parent`、`parent_ids`、`children`）与双链列表（`parents: ["[[...]]"]`），既保证拓扑计算稳定，也兼容外部 Markdown/Obsidian 知识库工具阅读。
- **导航 Callout**：`> [!info] 节点导航` 链接回 `[[_index|总览]]` 与来源节点。
- **`## Question`**：按原顺序展示引用摘录（`> [!quote] 引用自 [[...]]`）、持久化图片嵌入（`![[assets/...]]`）与清洗后的问题正文。
- **`## Answer`**：原样保留 AI 输出的 Markdown 与 LaTeX；当后续提问命中其中某块时，仅在该块正下方追加一行（或行内追加）：
  ```markdown
  > ↳ [[1.1 中心扩张为什么必要|1.1]] — *这个等号怎么来的*
  ```

### 6.3 媒体附件与公式无损保障

- **媒体持久化**：当 `copy_media` 为 `true` 时，读取提问 `media` 列表中的本地文件，计算内容 SHA-256 前 10 位生成 `assets/media_<hash10><ext>`（不同内容发生前 10 位碰撞时自动回退为完整 SHA-256），存在相同文件则跳过拷贝，避免重复占用空间。
- **公式零破坏**：
  - 块切分器识别 8 类 Markdown 块（`heading`、`paragraph`、`display_math`、`list`、`blockquote`、`table`、`fenced_code`、`branch_anchor`）。
  - 匹配时保留 `∘`、`×`、`⋅` 和常见函数名，兼容 KaTeX 复制公式时的上下标顺序。例如 `C^1_{\mathrm{norm}}` 可以匹配 `Cnorm1` 和 `C1norm`。归一化只在内存中进行，跨块引用的链接插在最后一个匹配块下方。多处内容相同时，优先选择最近的同级匹配。
  - 在写入新锚点或改名重写双链前，均执行 `verify_math_integrity`，逐个比对 `$ ... $`、`$$ ... $$`、`\[ ... \]`、`\( ... \)` 原始切片字节（同时跳过围栏代码块与行内反引号代码）；一旦发现任何字节变动即中止该处插入并降级至 `## Branches`。

---

## 7. CLI 命令完整参考

全局选项（适用于所有子命令）：
- `--config <CONFIG>`：显式指定配置文件路径。
- `-h, --help`：查看帮助；`-V, --version`：查看版本号。

用户常用子命令（非 `hook` 命令均向 stdout 输出结构化 JSON，失败时向 stderr 输出错误并以退出码 `1` 退出）：

| 命令与参数 | 说明 |
| :--- | :--- |
| `branchlearn import <TRANSCRIPT_PATH> [--out <OUT>] [--policy <lca\|first_quote\|last_quote>] [--no-media] [--conversation-id <CONVERSATION_ID>]` | 离线回放对话记录生成学习树（`--out` 须位于 `archive_root` 内） |
| `branchlearn bind <CONVERSATION_ID> [TARGET_DIR] [--import-existing] [--transcript <TRANSCRIPT>]` | 开启或恢复中央归档绑定（`TARGET_DIR` 可选且须位于 `archive_root` 内；加 `--import-existing` 立即导入，否则下次 Hook 回放未处理历史） |
| `branchlearn unbind <CONVERSATION_ID>` | 暂停自动捕获（加入 `disabled_conversations` 并保留中央绑定路径与笔记文件） |
| `branchlearn rename <SESSION_DIR> <NODE_ID> <NEW_TITLE>` | 重命名节点标题并同步双链与索引 |
| `branchlearn sync <SESSION_DIR>` | 对已绑定会话增量补同步 |
| `branchlearn rebuild-index <SESSION_DIR>` | 重建 `_index.md` 与跨文件双链 |
| `branchlearn install [--plugin-dir <PLUGIN_DIR>] [--hooks-file <HOOKS_FILE>] [--plugin-source <PLUGIN_SOURCE>]` | 安装 Hook 与唯一 AGY 对话树插件 |
| `branchlearn doctor [--plugin-dir <PLUGIN_DIR>] [--hooks-file <HOOKS_FILE>]` | 运行环境、中央根、迁移状态、插件与日志自检 |
| `branchlearn archive configure <ROOT>` | 配置全局中央 `archive_root`（已有绑定时提示先迁移） |
| `branchlearn archive migrate-plan --out <OUT> [--archive-root <ARCHIVE_ROOT>]` | 生成旧版外部绑定的只读迁移计划 |
| `branchlearn archive migrate-apply <PLAN> --backup-dir <BACKUP_DIR>` | 备份并安全迁入中央 `archive_root`（保留原归档） |
| `branchlearn hook` | AGY `Stop` Hook 入口；即使传入 `--help` 也会走 fail-open 路径并输出 `{}` |

---

## 8. `branchlearn doctor` 排错指引

运行自检：

```bash
branchlearn doctor
```

返回 JSON 示例结构及各字段解读：

```json
{
  "ok": true,
  "binary": "...",
  "config": "~/.branchlearn/config.json",
  "configExists": true,
  "archiveRoot": "D:/learn/Branchlearn",
  "archiveWritable": true,
  "migrationRequired": false,
  "hookConfigured": true,
  "pluginComplete": true,
  "treePlugins": ["~/.gemini/config/plugins/conversation-tree"],
  "recentLog": "",
  "installedUiVersion": "0123456789abcdef",
  "uiViewPath": "/ui/0123456789abcdef/",
  "versionedAssets": true
}
```

### 常见异常排查表

| 现象 / 字段 | 原因判断 | 处理建议 |
| :--- | :--- | :--- |
| 升级后侧栏显示 `UI view does not exist` | 旧页签仍停留在升级前的版本路径，或旧 Sidecar 进程未重启 | 1. 关闭旧的“对话树”页签，再从唯一插件菜单重新打开；<br>2. 若仍提示错误，在 **Customizations** → 插件 **More actions** 中先 **Disable** 再 **Enable** 重启 Sidecar，并运行 `branchlearn doctor` 核对 `installedUiVersion` 与 `versionedAssets: true` |
| `versionedAssets: false` | `branchlearn doctor` 输出的 `uiViewPath`（对应 `sidecars/tree/sidecar.json` 中的 `ui_config.views[0].path`）与当前插件资源哈希 `installedUiVersion` 不匹配 | 重新执行 `branchlearn install`，然后按 1.4 节关闭旧页签并重启 Sidecar |
| `migrationRequired: true` | 配置中存在位于当前 `archive_root` 之外的旧版项目/任意目录绑定 | 按第 5.2 节依次执行 `branchlearn archive migrate-plan` 与 `archive migrate-apply` 完成安全迁移 |
| `archiveWritable: false` | `archiveRoot` 指向的中央路径被非目录文件占用或无写权限 | 确认路径父目录权限正常且未被普通文件占用 |
| `ok: false` 且 `treePlugins` 数量 `> 1` 或为空 | `~/.gemini/config/plugins/` 下存在重复对话树插件或未安装 | 移除冲突的旧版对话树插件目录，重新执行 `branchlearn install` |
| `pluginComplete: false` | 插件目录缺少必要文件 | 重新执行 `branchlearn install` 覆盖修复 |
| `hookConfigured: false` | `~/.gemini/config/hooks.json` 缺少 `branchlearn.Stop` 项或 `enabled` 为 `false` | 检查 `hooks.json` 格式是否合法 JSON，再执行 `branchlearn install` |
| `configExists: false` | 尚未创建全局配置文件，当前使用内置默认值 | 执行 `branchlearn install` 或 `branchlearn bind` 会自动生成全局配置 |
| AGY 回答结束后未生成节点 | 1. 当前会话未开启且 `activation_mode` 为 `"bound_only"`，或曾 `unbind` 暂停；<br>2. 存在未迁移的旧绑定（`migrationRequired: true`）；<br>3. `~/.branchlearn/bin` 缺失或 `branchlearn` 不在 `PATH` 中；<br>4. 本轮未正常结束（非 `NO_TOOL_CALL`） | 1. 在侧栏点击开启或执行 `branchlearn bind`；<br>2. 如 `migrationRequired: true` 先执行迁移；<br>3. 确认 `branchlearn doctor` 的 `hookConfigured` 为 `true`；<br>4. 查看日志文件 |
| 双击节点后未定位到原消息，或只切回原对话 | 1. **Windows**：未安装 `branchlearn-native.exe`、窗口失焦（切走后等待返回原窗口才会恢复布局）、触发真实点击/滚轮/按键取消，或属于纯图片无文字提问；<br>2. **macOS / Linux**：当前 `branchlearn-native` 仅支持 Windows，系统回退为只切换原对话 | 1. **Windows**：确认 `branchlearn-native.exe` 与 `branchlearn.exe` 同在 `~/.branchlearn/bin/`（或已设 `BRANCHLEARN_NATIVE_BINARY`），保持 AGY 窗口在前台且勿点击/滚动/按键；如为切走后等待恢复，切回原 AGY 窗口即可；<br>2. **macOS / Linux**：属当前平台支持范围限制（仅提供切换到原对话） |
| 点击 **“在 Obsidian 中打开”** 未正常显示中央笔记 | 中央 `archive_root`（如 `D:/learn/Branchlearn`）尚未在 Obsidian 中作为独立 Vault 打开/注册，或尚未同步该节点文件 | 在 Obsidian 通过“打开本地仓库”将中央 `archive_root` 作为独立 Vault 打开，再重点击按钮；**切勿把文件复制回 FPKS** |
| 日志位置与耗时追踪 | 需要排查运行时警告或锁冲突 | 检查全局日志 `<BRANCHLEARN_HOME>/hook.log` 与学习目录日志 `<session_dir>/.branchlearn/hook.log`（超过 1MB 自动轮转为 `hook.log.1`） |
