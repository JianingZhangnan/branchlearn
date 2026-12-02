# BranchLearn 用户使用指南（Phase 1）

> **文档版本与状态说明**
> - **适用版本**：`branchlearn 0.1.0`（Phase 1，核对基线对应 PR #3 提交 `8c12cca7585f91fb4b806f14fa50942ebf8c051c`、安装脚本及 CLI `--help` 实测输出），核对时间：`2026-12-02T16:43-05:00`。
> - **当前状态与约束**：
>   - 仓库尚未发布正式 GitHub Release，在线一键安装脚本当前无法拉取预编译包，请先通过源码构建安装；暂未声称 Phase 1 已全部通过或完成跨平台实测。
>   - 实测状态：AGY 真实界面绑定、预览、改名、合流与 Obsidian 打开已通过，真实刷新保守耗时 `128.19ms`（`< 500ms`）；在保留完整持久化落盘下，Hook 尚未达到 `< 15ms` 目标（此前于 `bdae835` 采样：跨盘源/笔记布局独立 30 次均值 `15.47ms`，系统 `TEMP` 为 `16.25ms`，非 `8c12cca` 重测）。
>   - Phase 2/3 的 `branchlearn fork`、`\qlink` 宏与 Obsidian ACP 前端不在本轮文档与 Phase 1 使用范围内。

---

## 1. 安装与部署

### 1.1 前置说明

- **源码构建**：需要 Rust 工具链（`cargo`，Edition 2021）。编译时会通过 `build.rs` 将 `agy-plugin/` 前端资源直接内嵌进 `branchlearn` 单文件二进制中。
- **AGY 侧栏插件运行**：`agy-plugin` 作为 AGY Sidecar 运行时依赖 Node.js（`sidecar.json` 中配置为 `"command": "node"`）。
- **同步盘目录约束**：若你的 Obsidian Vault 位于同步盘中，请勿在 `<vault_root>` 下放置源码仓库、`target/` 或 `node_modules/` 等构建缓存目录。

### 1.2 从源码构建并安装（当前推荐方式）

在包含 `Cargo.toml` 的源码目录执行发布构建：

```bash
cargo build --release --locked
```

将二进制复制到用户可执行目录 `~/.branchlearn/bin/` 并加入 `PATH`：

- **Windows (PowerShell)**：
  ```powershell
  $binDir = Join-Path $env:USERPROFILE ".branchlearn\bin"
  New-Item -ItemType Directory -Path $binDir -Force | Out-Null
  Copy-Item .\target\release\branchlearn.exe (Join-Path $binDir "branchlearn.exe") -Force
  # 写入用户级 PATH（重新打开终端后生效）
  $userPath = [string][Environment]::GetEnvironmentVariable("Path", "User")
  if ($binDir -notin ($userPath -split ";")) {
      [Environment]::SetEnvironmentVariable("Path", (($userPath.TrimEnd(";") + ";" + $binDir).TrimStart(";")), "User")
  }
  $env:Path = "$binDir;$env:Path"
  ```
- **macOS / Linux (sh / bash / zsh)**：
  ```sh
  mkdir -p "$HOME/.branchlearn/bin"
  install -m 755 ./target/release/branchlearn "$HOME/.branchlearn/bin/branchlearn"
  export PATH="$HOME/.branchlearn/bin:$PATH"
  ```

随后执行安装命令，自动部署 AGY `Stop` Hook 与侧栏对话树插件：

```bash
branchlearn install
```

`branchlearn install` 会执行以下操作：
1. 检查 `~/.gemini/config/plugins/` 下是否已有其它名称或 `displayName` 包含 `conversation-tree`、`quote-tree`、`branchlearn` 或 `对话树` 的冲突目录；若发现重复插件会拒绝安装（确保 AGY 内仅存在唯一的对话树插件）。
2. 为侧栏资源计算内容版本 `uiVersion`（16 位哈希），将其写入 `sidecars/tree/sidecar.json` 的内容版本路径 `/ui/<uiVersion>/`，并原子替换部署至 `~/.gemini/config/plugins/conversation-tree/`（亦可通过 `--plugin-source <PATH>` 指定本地插件目录）。
3. 读取或创建 `~/.gemini/config/hooks.json`，写入 `branchlearn` 的 `Stop` Hook 配置。当 `~/.branchlearn/bin/branchlearn`（Windows 为 `~/.branchlearn/bin/branchlearn.exe`）存在时，`command` 会自动写入该路径（如 `"~/.branchlearn/bin/branchlearn hook"`），否则写入 `"branchlearn hook"`：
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

### 1.3 一键安装脚本（Release 发布后可用）

仓库中已包含 `scripts/install.ps1` 与 `scripts/install.sh`，会在未来发布 GitHub Release 后自动从 Releases 拉取对应平台的归档与 `SHA256SUMS` 校验、解压到 `~/.branchlearn/bin/`、更新 `PATH` 并调用 `branchlearn install`：

- Windows：
  ```powershell
  irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex
  ```
- macOS / Linux：
  ```sh
  curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh
  ```

> 注意：当前尚未发布正式 GitHub Release，直接执行上述在线脚本会因缺少 Release 资产而失败；可通过环境变量 `BRANCHLEARN_VERSION`（如 `v0.1.0`）指定未来发布的版本 Tag。

### 1.4 升级插件与重启 Sidecar

覆盖更新二进制并重新执行 `branchlearn install` 后，由于新版侧栏采用内容版本路径（`/ui/<uiVersion>/`），请按以下步骤刷新 AGY 侧栏界面：

1. **关闭旧页签并重开**：如果升级前已经打开了旧版“对话树”页签，升级后该旧路径页签可能显示 **`UI view does not exist`**。请直接关闭旧的“对话树”页签，再从唯一的“对话树”插件菜单重新打开。
2. **重启 Sidecar（如界面未刷新）**：在 AGY 中打开 **Customizations** → 找到唯一的对话树插件 → 打开 **More actions**，依次点击 **Disable** 再点击 **Enable** 以重启 Sidecar（此操作仅重启插件进程，保留已安装的插件文件、配置与全部 Obsidian 笔记）。
3. **核对版本一致**：查看侧栏面板左上角显示的 `UI <8位哈希>`，确认其与 `branchlearn doctor` 输出的 `installedUiVersion` 前 8 位一致，且 `versionedAssets` 为 `true`。

---

## 2. 配置路径优先级与环境变量

### 2.1 配置文件查找优先级（高 → 低）

1. **CLI 全局参数**：`branchlearn --config <PATH> ...`（会在当前进程内设置 `BRANCHLEARN_CONFIG`）。
2. **环境变量**：`BRANCHLEARN_CONFIG` 指定的 JSON 文件路径。
3. **工作区局部配置**：当前工作目录 `<cwd>/.branchlearn.json`（仅当该文件存在时生效）。
4. **用户全局配置**：`<BRANCHLEARN_HOME>/config.json`（默认 `~/.branchlearn/config.json`；Windows 下为 `%USERPROFILE%\.branchlearn\config.json`）。

> 提示：执行 `branchlearn bind` 或 `branchlearn unbind` 时，会按上述优先级定位配置文件并加锁写入 `conversation_bindings`。若配置文件尚不存在，将按默认配置创建该文件。

### 2.2 环境变量清单

| 环境变量 | 作用说明 |
| :--- | :--- |
| `BRANCHLEARN_CONFIG` | 指定配置文件路径，优先级高于 `.branchlearn.json` 与全局 `config.json` |
| `BRANCHLEARN_HOME` | 覆盖 `~/.branchlearn` 主目录（影响默认 `config.json`、进程级 `hook.log` 及 Sidecar 查找本地二进制路径） |
| `BRANCHLEARN_AGY_HOME` | 覆盖 `~/.gemini/antigravity` 目录（影响 `bind --import-existing` 查找默认 `transcript_full.jsonl` 的路径） |
| `BRANCHLEARN_BINARY` | 在 AGY Sidecar 中显式指定 `branchlearn` 可执行文件路径（未设置时优先找 `<BRANCHLEARN_HOME>/bin/branchlearn[.exe]`，否则回退 `PATH`） |
| `BRANCHLEARN_TRACE_TIMING` | 设任意非空值时，将解析与写盘各阶段耗时写入 `<BRANCHLEARN_HOME>/hook.log` |
| `BRANCHLEARN_VERSION` | 仅安装脚本使用：指定要安装的 Release Tag（如 `v0.1.0`） |
| `USERPROFILE` / `HOME` | 用于确定用户主目录（Windows 优先读取 `USERPROFILE`，否则回退 `HOME`） |

### 2.3 配置项与默认值说明

源码 `Config::default()` 的实际默认配置如下：

```json
{
  "enabled": true,
  "vault_root": "",
  "default_subdir": "_BranchLearn",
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
- `vault_root`、`workspace_allowlist`、`workspace_denylist`、`conversation_bindings` 均支持 `~` 主目录展开以及 `${VAR}`、`%VAR%`、`$VAR` 环境变量展开。
- `conversation_bindings` 推荐使用**相对于 `vault_root` 的路径**（如 `"_BranchLearn/MathNotes"`），也可写绝对路径；当 `vault_root` 非空且目标为相对路径时，自动拼接为 `<vault_root>/<target>`。
- `multi_quote_policy`：多引用联合落点策略，可选 `"lca"`（默认）、`"first_quote"`、`"last_quote"`。
- `display_anchor_layout`：父节点分支锚点排布方式，可选 `"lines"`（默认，每条分支独立一行 `> ↳ ...`）或 `"inline"`（同一块已有锚点行时在行末追加 ` · [[...|id]]`）。
- `match_threshold`：块级字符 3-gram 模糊匹配阈值，范围 `0.0..=1.0`，默认 `0.68`。
- `answer_capture_mode`：回答提取模式，可选 `"final_only"`（默认，优先取本轮最后一条无工具调用且内容非空的回答）或 `"concat_visible"`（拼接本轮所有非空可见回答）。
- `copy_media`：是否将提问附带图片去重拷贝到 `<session_dir>/assets/`，默认 `true`。

---

## 3. 对话作用域与零模型提示注入

### 3.1 如何防止普通开发聊天误导入

`Hook` 触发时会按以下顺序进行路由决策（全部不命中则静默跳过，不做任何写入）：

1. 检查 `enabled`：若为 `false`，直接跳过。
2. 检查 `allowed_termination_reasons`：默认仅允许 `["NO_TOOL_CALL"]`，自动过滤用户取消（`USER_CANCELED`）、异常终止或工具未完结轮次。
3. 检查 `conversation_bindings`：若当前 `conversationId` 已显式绑定，直接写入对应学习目录（不受后续白名单限制）。
4. 检查 `activation_mode`：
   - **`"bound_only"`（源码默认值）**：仅同步已绑定的会话，未绑定会话一律跳过。**日常只做学习树归档时，保持此模式即可实现零误导入。**
   - **`"workspace_allowlist"`**：仅当 `vault_root` 非空，且当前 `cwd` 或 AGY 传入的 `workspacePaths` 中至少有一个路径位于 `workspace_allowlist` 内（且没有任何路径命中 `workspace_denylist`）时，才自动创建/归档到 `<vault_root>/<default_subdir>/<YYYY-MM-DD>_<cid前8位>/`。路径匹配在 Windows 下大小写不敏感，并统一斜杠与符号链接规范路径。

**防止开发聊天污染的推荐配置**：
- 方案 1（最稳妥）：保持 `"activation_mode": "bound_only"`，仅在需要归档的学习对话中手动执行 `branchlearn bind` 或在 AGY 侧栏点击开启。
- 方案 2（按目录自动开启）：若希望只在 Obsidian Vault 工作区聊天时自动建树，将 `activation_mode` 设为 `"workspace_allowlist"`，把 `workspace_allowlist` 设为 `["<vault_root>"]`，并把代码仓库根目录（或 `<vault_root>` 下的工具目录）放入 `workspace_denylist`：
  ```json
  {
    "vault_root": "~/Documents/ObsidianVault",
    "activation_mode": "workspace_allowlist",
    "workspace_allowlist": ["~/Documents/ObsidianVault"],
    "workspace_denylist": ["~/Documents/Projects"]
  }
  ```

### 3.2 零模型提示注入与 Fail-Open 机制

- `branchlearn hook` 仅在每轮回答**结束之后**由 AGY `Stop` Hook 调用，读取 `transcript_full.jsonl`（若不存在则回退读取 `transcript.jsonl`，但会忽略已标记 `truncated_fields` 包含 `content` 或 `status != "DONE"` 的未完成回答，防止写入截断内容）。
- CLI 处理 Hook 请求时，**不向模型发送任何请求、不注入任何系统提示词或 `systemMessage`、不输出 `"decision": "continue"`**。
- 无论归档成功、跳过未绑定会话还是遇到锁超时/解析错误，stdout **恒定只输出 `{}`** 且进程退出码恒为 `0`，错误与警告仅写入日志，不会打断 AGY 正常对话。

---

## 4. 日常工作流：绑定、Quote 树/DAG 与解绑

### 4.1 绑定会话

**在 AGY 侧栏插件中绑定**：
1. 打开一个 AGY 对话，打开侧栏“对话树”视图（Aux Pane）。
2. 未绑定状态下，输入或确认预设的 Obsidian 学习目录，点击 **“开启并导入已有轮次”**。
3. 插件会调用 `branchlearn bind <conversation_id> <target_dir> --import-existing`，将当前对话已完成的轮次立即生成学习树并开启后续自动同步。

**使用 CLI 绑定**：
```bash
# 仅写入绑定（延迟导入：下一次正常触发 Stop Hook 时仍会回放该会话全部未处理的历史轮次）
branchlearn bind <conversation_id> "_BranchLearn/Algebra"

# 绑定并立即导入该会话已有的历史轮次
branchlearn bind <conversation_id> "_BranchLearn/Algebra" --import-existing

# 若记录不在默认 AGY 目录，可手动指定 transcript 文件
branchlearn bind <conversation_id> "_BranchLearn/Algebra" --import-existing --transcript /path/to/transcript_full.jsonl
```

> **注意**：不带 `--import-existing` 的裸 `bind` **不会**排除或跳过已有历史轮次，它只是把历史导入推迟到下一次正常触发 `Stop` Hook 时执行；届时 Hook 会按顺序回放并归档该对话中所有尚未记录到 `processed_user_steps` 的已完成轮次。若希望立即落盘已有轮次，请加上 `--import-existing`（默认按 `<BRANCHLEARN_AGY_HOME>/brain/<cid>/.system_generated/logs/transcript.jsonl` 定位，若同目录存在 `transcript_full.jsonl` 会自动优先使用）。

### 4.2 Quote 树与 DAG 规则

BranchLearn 根据用户提问中的 `@[Quote]` 文本块自动构建树状/DAG 结构：

- **无 `@[Quote]` 的直接提问**：挂载到根节点下，分配下一个顶层主线编号（`1.md`、`2.md`、`3.md`……）。
- **单 `@[Quote]` 追问**：在历史节点 `## Answer` 正文中定位命中块，挂为该父节点的下一个子节点（如 `1.1.md`、`1.2.md`、`1.1.1.md`）。
- **多个 `@[Quote]` 联合引用（DAG 汇合）**：
  - 默认策略 `lca`：取所有去重源节点的最近公共祖先作为文件树 `mount_parent`。例如同时引用 `1.1.1` 与 `2`，LCA 为根，新节点落为 `3.md`；同时引用 `1.1.1` 与 `1.2`，LCA 为 `1`，新节点落为 `1.3.md`。
  - 可选策略 `first_quote` / `last_quote`：按第一个或最后一个命中引用节点作为 `mount_parent`。
  - **全边保留**：无论落点在何处，新节点的 YAML Frontmatter（`parent_ids`、`parents`）、节点导航块以及**每一个**源节点的命中位置都会写入双链，并在 `_index.md` 的 Mermaid `flowchart TD` 中以实线 `-->` 表示树归属、虚线 `-.->` 表示跨分支联合引用。
- **未命中兜底**：当引用片段过短（如纯符号或骨架不足 4 字符且无唯一原文命中）或低于 `match_threshold` 时，降级挂载到最近活跃节点末尾的 `## Branches` 列表下（并在日志记录 warning，侧栏节点卡片显示兜底提示），避免丢节点。

**AGY 侧栏“对话树”视图快捷操作**：
- 工具栏按钮：`⊡` 适配整树、`◎` 定位最新节点、`＋` / `−` 缩放、`⛶` 全屏树视图。
- 单击节点：下方展示问题与引用、回答预览，提供标题输入框（保存标题）、**“↗ 在 Obsidian 打开”** 与 **“定位文件”**。
- 双击节点：直接通过 `obsidian://open` 协议在 Obsidian 中打开对应笔记。

### 4.3 解绑会话（保留所有数据）

当你不再希望某个对话继续向当前绑定的目录写入新节点时，可以随时解绑：

- **AGY 侧栏**：点击主题栏右侧 **“解除绑定”**。
- **CLI**：
  ```bash
  branchlearn unbind <conversation_id>
  ```

**解绑只会从配置文件的 `conversation_bindings` 中删除该会话 ID**。学习目录中的全部 `.md` 笔记、`assets/` 图片、`_index.md` 与 `.branchlearn/state.json` 均保持原样，不会删除任何学习资料。

> **关于停止自动捕获的规则边界**：
> - 在默认的 `"activation_mode": "bound_only"` 模式下，解绑后会立即停止该会话的后续 Hook 捕获。
> - 如果你启用了 `"activation_mode": "workspace_allowlist"` 且当前工作区仍命中 `workspace_allowlist`（且未被 `workspace_denylist` 排除），**仅执行 `unbind` 并不会阻止后续自动归档**：下一次 `Stop` Hook 仍会按工作区规则路由到 `<vault_root>/<default_subdir>/<YYYY-MM-DD>_<cid前8位>/` 并新建一棵自动归档树。若需彻底停止自动捕获，还需同时关闭或移除匹配的自动激活规则（例如改回 `"bound_only"`、将对应工作区从 `workspace_allowlist` 移除或加入 `workspace_denylist`，或设置 `"enabled": false`）。

---

## 5. 历史学习对话导入与增量同步

### 5.1 离线导入历史对话（`import`）

用于对已完成的 AGY 对话一次性生成完整学习树：

```bash
branchlearn import /path/to/transcript_full.jsonl --out "<vault_root>/_BranchLearn/HistoryTopic"
```

常用参数：
- `--out <OUT>`（必填）：输出学习树目录。
- `--policy <lca|first_quote|last_quote>`：临时覆盖本轮导入的多引用挂载策略。
- `--no-media`：本次导入不拷贝媒体图片到 `assets/`。
- `--conversation-id <CONVERSATION_ID>`：显式指定会话 ID（未提供时优先从标准 AGY 路径 `brain/<conversation_id>/.system_generated/logs/` 推断，否则回退为文件名）。

> 若传入的是 compact 版 `transcript.jsonl`，程序会自动优先查找同目录下的 `transcript_full.jsonl` 以获取未截断的完整回答。

### 5.2 手动增量补同步（`sync`）

若某些轮次因电脑休眠或配置调整未能及时写入，可对学习目录执行手动补同步（依据 `.branchlearn/state.json` 中记录的 `conversations` 与 `transcript_path`）：

```bash
branchlearn sync "<vault_root>/_BranchLearn/TopicA"
```

同步具有强幂等性：已记录在 `processed_user_steps` 中的 `(conversation_id, user_step)` 会自动跳过，不会产生重复节点或重复锚点。

---

## 6. 节点改名、Obsidian 集成与公式/媒体保留

### 6.1 三种改名方式

节点默认文件名为 `<node_id>.md`（如 `1.1.md`）。你可以随时为其添加或修改标题（格式 `<node_id> <标题>.md`）：

1. **在 Obsidian 中直接改名**：直接重命名文件（如 `1.1 中心扩张为什么必要.md`）。BranchLearn 按文件名前缀编号及 Frontmatter 的 `node_id` 兜底识别，后续新增引用或执行 `rebuild-index` / Sidecar 自动刷新时会自动更新相关双链与 `_index.md`。
2. **在 AGY 侧栏“对话树”中改名**：选中节点后在输入框填写标题并点击 **“保存标题”**。
3. **使用 CLI 改名**：
   ```bash
   branchlearn rename "<vault_root>/_BranchLearn/TopicA" 1.1 "中心扩张为什么必要"
   ```
   若将 `<new_title>` 设为空字符串 `""`，可恢复为纯编号文件名 `1.1.md`。

**标题合法性规则**（由 `validate_title` 强制校验）：
- 禁止控制字符及 `\ / : * ? " < > | [ ] # ^`；
- 不能以 `.` 或空格结尾；
- 字节长度上限为 `180`。

改名完成后，若你在外部批量重命名了多个文件，可运行一次索引重建：

```bash
branchlearn rebuild-index "<vault_root>/_BranchLearn/TopicA"
```

### 6.2 Obsidian 笔记结构与双轨 Frontmatter

每个节点 `.md` 文件包含：
- **YAML Frontmatter**：同时写入纯 ID 字段（`node_id`、`mount_parent`、`parent_ids`、`children`）与 Obsidian 原生双链列表（`parents: ["[[...]]"]`），既保证拓扑计算稳定，也让 Obsidian Graph View 与反向链接正常工作。
- **导航 Callout**：`> [!info] 节点导航` 链接回 `[[_index|总览]]` 与来源节点。
- **`## Question`**：按原顺序展示引用摘录（`> [!quote] 引用自 [[...]]`）、持久化图片嵌入（`![[assets/...]]`）与清洗后的问题正文。
- **`## Answer`**：原样保留 AI 输出的 Markdown 与 LaTeX；当后续提问命中其中某块时，仅在该块正下方追加一行（或行内追加）：
  ```markdown
  > ↳ [[1.1 中心扩张为什么必要|1.1]] — *这个等号怎么来的*
  ```
- **Obsidian Vault 自动定位与中文/空格文件名打开**：在生成 `obsidian://open` 跳转链接时，若配置了 `vault_root` 且学习目录位于其下则以 `vault_root` 作为 Vault 根；否则会从学习目录向上查找 `.obsidian` 目录，未找到时再回退为学习目录本身。无论从 AGY 侧栏还是 CLI 打开笔记，`obsidian://open` URI 均能正确处理文件名中的中文字符与空格（例如 `1.1 中心扩张为什么必要.md`）。

### 6.3 媒体附件与公式无损保障

- **媒体持久化**：当 `copy_media` 为 `true` 时，读取提问 `media` 列表中的本地文件，计算内容 SHA-256 前 10 位生成 `assets/media_<hash10><ext>`（不同内容发生前 10 位碰撞时自动回退为完整 SHA-256），存在相同文件则跳过拷贝，避免重复占用同步盘空间。
- **公式零破坏**：
  - 块切分器识别 8 类 Markdown 块（`heading`、`paragraph`、`display_math`、`list`、`blockquote`、`table`、`fenced_code`、`branch_anchor`）。
  - 骨架匹配仅在内存中进行 Unicode NFKC 规范化与 LaTeX 命令剥离（保留 `det`、`sin`、`cos`、`tan`、`log`、`ln`、`exp`、`lim`、`min`、`max` 等文本函数名），并对 AGY 多行 KaTeX 剪贴板复制格式（渲染树与 TeX 源码并存）进行多片段证据校验。
  - 在写入新锚点或改名重写双链前，均执行 `verify_math_integrity`，逐个比对 `$ ... $`、`$$ ... $$`、`\[ ... \]`、`\( ... \)` 原始切片字节（同时跳过围栏代码块与行内反引号代码）；一旦发现任何字节变动即中止该处插入并降级至 `## Branches`。

---

## 7. CLI 命令完整参考

全局选项（适用于所有子命令）：
- `--config <CONFIG>`：显式指定配置文件路径。
- `-h, --help`：查看帮助；`-V, --version`：查看版本号。

用户常用子命令（非 `hook` 命令均向 stdout 输出结构化 JSON，失败时向 stderr 输出错误并以退出码 `1` 退出）：

| 命令与参数 | 说明 |
| :--- | :--- |
| `branchlearn import <TRANSCRIPT_PATH> --out <OUT> [--policy <lca\|first_quote\|last_quote>] [--no-media] [--conversation-id <CONVERSATION_ID>]` | 离线回放对话记录生成学习树 |
| `branchlearn bind <CONVERSATION_ID> <TARGET_DIR> [--import-existing] [--transcript <TRANSCRIPT>]` | 绑定对话到目标学习目录（加 `--import-existing` 立即导入已有轮次；否则延迟至下次正常 Hook 回放未处理历史） |
| `branchlearn unbind <CONVERSATION_ID>` | 移除显式绑定（保留笔记文件；`bound_only` 下停止该会话捕获，详见 4.3 节） |
| `branchlearn rename <SESSION_DIR> <NODE_ID> <NEW_TITLE>` | 重命名节点标题并同步双链与索引 |
| `branchlearn sync <SESSION_DIR>` | 对已绑定会话增量补同步 |
| `branchlearn rebuild-index <SESSION_DIR>` | 重建 `_index.md` 与跨文件双链 |
| `branchlearn install [--plugin-dir <PLUGIN_DIR>] [--hooks-file <HOOKS_FILE>] [--plugin-source <PLUGIN_SOURCE>]` | 安装 Hook 与唯一 AGY 对话树插件 |
| `branchlearn doctor [--plugin-dir <PLUGIN_DIR>] [--hooks-file <HOOKS_FILE>]` | 运行环境、配置、插件与日志自检 |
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
  "vaultWritable": true,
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
| 升级后侧栏显示 `UI view does not exist` | 旧页签仍停留在升级前的版本路径，或旧 Sidecar 进程未重启 | 1. 关闭旧的“对话树”页签，再从唯一插件菜单重新打开；<br>2. 若仍提示错误，在 **Customizations** → 插件 **More actions** 中先 **Disable** 再 **Enable** 重启 Sidecar，并核对页面 `UI <8位哈希>` 与 `doctor` 的 `installedUiVersion` 一致 |
| `versionedAssets: false` | `branchlearn doctor` 输出的 `uiViewPath`（对应 `sidecars/tree/sidecar.json` 中的 `ui_config.views[0].path`）与当前插件资源哈希 `installedUiVersion` 不匹配 | 重新执行 `branchlearn install`，然后按 1.4 节关闭旧页签并重启 Sidecar |
| `ok: false` 且 `treePlugins` 数量 `> 1` 或为空 | `~/.gemini/config/plugins/` 下存在重复对话树插件或未安装 | 移除冲突的旧版对话树插件目录，重新执行 `branchlearn install` |
| `pluginComplete: false` | 插件目录缺少必要文件 | 重新执行 `branchlearn install` 覆盖修复 |
| `hookConfigured: false` | `~/.gemini/config/hooks.json` 缺少 `branchlearn.Stop` 项或 `enabled` 为 `false` | 检查 `hooks.json` 格式是否合法 JSON，再执行 `branchlearn install` |
| `vaultWritable: false` | `config.json` 中 `vault_root` 指向的目录不存在或无写权限 | 确认目录已创建且路径拼写/环境变量展开正确；若尚未设置 `vault_root`，该字段为 `null` |
| `configExists: false` | 尚未创建配置文件，当前使用内置默认值 | 手动创建 `~/.branchlearn/config.json`，或执行一次 `branchlearn bind` 自动生成 |
| AGY 回答结束后未生成节点 | 1. 当前会话未绑定且 `activation_mode` 为 `"bound_only"`；<br>2. `~/.branchlearn/bin` 缺失或 `branchlearn` 不在 `PATH` 中；<br>3. 本轮未正常结束（非 `NO_TOOL_CALL`） | 1. 在侧栏点击开启或执行 `branchlearn bind`；<br>2. 确认二进制位于 `~/.branchlearn/bin`（或 `PATH` 中）且 `branchlearn doctor` 的 `hookConfigured` 为 `true`；<br>3. 查看日志文件 |
| 日志位置与耗时追踪 | 需要排查运行时警告或锁冲突 | 检查全局日志 `<BRANCHLEARN_HOME>/hook.log` 与学习目录日志 `<session_dir>/.branchlearn/hook.log`（超过 1MB 自动轮转为 `hook.log.1`） |
