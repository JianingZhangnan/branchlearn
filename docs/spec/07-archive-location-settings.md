# Spec 07 — 全局归档位置设置、安全迁移与跨平台一键安装（1.1）

- **目标版本**：**1.1（Spec First — 待实现与独立验收；当前已发布的 `v1.0.0` Tag 不受影响、不包含本特性）**
- **提出背景**：
  1. 配合正式多平台 GitHub Release 分发，验证并明确终端用户跨平台一键安装体验（无 Rust/Python 构建依赖）；
  2. 为用户提供界面化的全局中央归档根（`archive_root`）设置与安全迁移入口，并解除新机 Windows 无 `D:` 盘时无法开箱使用的默认路径阻塞。
- **既有不变量（保持不变）**：
  - 延续无正文预览、顶部无冗余 Header、主线 `1..7` 竖排 + 追问横展、单行标题编辑、“在 Obsidian 中打开”按钮及双击回跳 AGY 原对话；
  - 延续默认 `activation_mode = "bound_only"`（未绑定会话零写入）、项目与 FPKS 之外的集中隔离存储，不改动 AGY 本体或 `sidecar_sdk`；
  - 所有逻辑与默认路径零依赖本机 `D:/learn/FPKS`。

---

## 1. 界面入口与设置对话框契约（`agy-plugin/`）

### 1.1 设置入口位置（禁止恢复大 Header）

- **已绑定视图（`#bound`）**：在现有会话操作行 `.topic`（`主题名称` | `导入已有轮次` | `解除绑定`）右侧新增小型 **`设置`** 按钮。
- **未绑定 / 空视图（`#empty`）**：保留中央目录提示与 `开启并导入已有轮次` 按钮，同时提供同等 **`设置`** 入口按钮。
- **布局与面板禁令**：
  - **禁止恢复**已在 Spec 06 删除的顶部大 Header（`BRANCHLEARN` / `UI <hash>` / `对话树` / 节点数 / 状态栏）；
  - **禁止新增**常驻设置侧栏面板，保持树画布竖向可视空间不变；
  - 即使当前会话未绑定、处于多会话切换期、或旧默认 `archive_root`（如新机无 `D:` 盘）尚不可写，也必须能正常点击并打开全局设置。

### 1.2 紧凑设置对话框交互与状态

点击 `设置` 打开紧凑模态对话框，包含以下元素与状态流转：

1. **当前归档文件夹展示与输入**：
   - 显示当前生效的全局 `archive_root`（以及默认路径状态提示）；
   - 提供可编辑的绝对路径输入框，支持手动输入或粘贴路径（支持 UTF-8 中文、空格、`%`、`~` 及环境变量）。
2. **`浏览…` 原生选目录能力与跨平台降级**：
   - **Windows**：通过独立原生辅助能力（`branchlearn-native.exe` 扩展子命令，如 `pick-folder`）调用系统原生文件夹选择器回填所选目录；取消系统选择器不改输入框或配置；
   - **macOS / Linux / 无原生选择器环境**：若平台暂未实现正式原生目录选择对话框，对话框**不得整体禁用设置**，而是保留等效绝对路径输入框，并清晰标注“当前平台请直接输入或粘贴绝对文件夹路径”。
3. **语义规则（用户所选即全局 `archive_root`）**：
   - 用户选择或输入的文件夹本身直接作为全局 `archive_root`；
   - **目录命名自由**：文件夹名可任意，**不强制**要求命名为 `Branchlearn` 或 `_BranchLearn`，也**不得**擅自对所选目录追加 `/_BranchLearn`、`/Branchlearn` 或重复 `/projects/projects/` 嵌套；
   - 保存后，后续新绑定的会话按既有规则写入 `<新 archive_root>/projects/<safe_project>-<16_sha256>/session-<full_cid_sha256>/`；既有 `activation_mode = "bound_only"` 保持不变，新开聊天默认仍不自动捕获。
4. **操作按钮语义**：
   - **`取消`**：关闭对话框，配置与磁盘文件零改动；
   - **保存前静态检查与迁移预判**（输入变化或提交前调用只读检查）：
     - 若**没有需要迁移的现有绑定**（全新空环境，或目标路径与当前所有有效绑定已在同一物理根内）：主按钮显示 **`保存`**，点击后校验可写性并仅更新全局 `config.json`；
     - 若**存在已绑定会话位于旧归档目录**：对话框在确认前明确展示**待迁移会话数、节点笔记/文件总数、目标 `archive_root`**，主按钮切换为 **`迁移并保存`**，仅在用户主动确认后才执行迁移与配置切换；**禁止仅修改 `archive_root` 而把既有会话留在根外导致 `outside archive_root` / `migrationRequired` 错误**。

---

## 2. 路径校验、安全迁移与冲突保护（`src/config.rs` & `src/archive.rs`）

### 2.1 新 `archive_root` 合法性校验

保存或规划迁移前，Rust 核心层必须对目标 `archive_root` 执行严格校验：
1. 必须为非空**绝对路径**（支持 UTF-8 中文、空格、`%` 与真实目录别名/junction 解析，禁止空串或相对路径）；
2. **可写性与类型检查**：目标若已存在必须是目录且可写（不得指向普通文件或只读位置）；若目录尚不存在，其最深存在祖先必须是可写目录，禁止把悬空符号链接视为合法目标；
3. **循环重叠拒绝**：若新 `archive_root` 与任意现有绑定源会话目录存在父子包含重叠（新根等于源目录、位于源目录内部、或物理规范化别名重合，可能触发自我覆盖/无限嵌套），直接拒绝并保留原配置；
4. **越界与宿主保护**：严禁指向或改动 AGY 本体、`sidecar_sdk` 或项目仓库/FPKS 内部既有无关文件；禁止破坏现有 `disabled_conversations`、`workspace_allowlist` 等无关配置项。

### 2.2 复用既有事务迁移契约（`archive migrate-plan` / `archive migrate-apply`）

更换 `archive_root` 且存在已有归档会话时，Sidecar 与 CLI 共用统一安全迁移引擎（直接复用 `src/archive.rs` 事务保证，而非另起简陋拷贝逻辑）：

1. **规划阶段（Plan）**：
   - 生成迁移计划，记录配置路径、`config_sha256`、目标 `archive_root`、全部受影响会话、受管文件清单（`.branchlearn/state.json`、所有 `node_id` 节点 `.md`、`assets/*`、`_index.md`）与每文件字节数/`SHA-256`；
   - 保持每会话落盘在 `<新 archive_root>/projects/<project_dir>/session-<session_key>/`（不追加 `_BranchLearn` 或重复 `projects/`）。
2. **原子应用阶段（Apply）**：
   - **并发防护**：依次获取 `config.json` 锁与全部源会话 `.branchlearn/lock`，再次校验 `config_sha256` 与源目录文件哈希均未在规划后发生并发修改；
   - **先全量备份**：在源目录及新/旧 `archive_root` 之外的受控备份目录（如 `<BRANCHLEARN_HOME>/backups/<plan_id>/`）完成 `config.before.json`、全量源文件与 `plan.json` 写入并校验哈希；
   - **冲突保护与分段发布**：检查目标会话目录未被占用（仅允许同一 `plan_id` 的断点标记续传），经同父目录临时目录拷贝并复验 `SHA-256` 后发布；
   - **最后更新配置**：所有会话写入与源/目标双重哈希一致校验通过后，最后一步原子写入新 `config.json`（同步更新 `archive_root` 与全部迁移后的 `conversation_bindings`）；
   - **失败回滚与不删源**：任一阶段因只读、冲突、并发更改或中断失败时中止发布、不改动原 `config.json`，**原归档目录与全部原笔记永远不自动删除**；迁移成功后保留已改名标题、LaTeX 公式字节、图片、`disabled_conversations`（暂停绑定身份）与 `_index.md` 完整无损。

### 2.3 操作完成后的 Sidecar 与 Obsidian 联动

- **树刷新与 AGY 导航**：配置更新或迁移完成后，前端重新查询 `/api/branch/tree`（并重启相关目录监听），当前已绑定会话树视图即时刷新；双击树节点跳回 AGY 原对话继续正常工作。
- **Obsidian Vault 引导（不改动现有其它 Vault）**：
  - 点击 **`在 Obsidian 中打开`** 时，对新 `archive_root` 下节点按更新后的中央路径与完整 UTF-8 / 空格 / `%` URI 编码打开；
  - 若新的 `archive_root` 尚未在 Obsidian 注册为独立 Vault，明确提示用户在 Obsidian 通过“打开本地仓库”将新目录作为独立 Vault 打开，**严禁将笔记复制回旧 FPKS，也不自动修改或清理 Obsidian 既有的其它 Vault 配置**。

---

## 3. 新用户默认策略、跨平台一键安装与 Release 范围

### 3.1 新用户与无 `D:` 盘环境默认 `archive_root` 规则（`src/config.rs`）

必须严格区分“已有配置文件”与“全新安装/无配置文件默认值”：

1. **已有用户（存在 `config.json` 且含有效 `archive_root`）**：
   - 原样保留用户已配置的 `archive_root`（如老用户已有 `D:/learn/Branchlearn`）与全部绑定，**绝不因版本升级或工作区变化暗自替换**。
2. **全新用户（尚无 `config.json` 或未持久化设置时的默认策略）**：
   - **Windows**：
     - 若系统存在可访问、可写的 `D:\` 盘符根目录，沿用默认 `D:/learn/Branchlearn`；
     - **若系统不存在 `D:` 盘（或 `D:\` 不可用/不可写）**：自动回退为 **`<home_dir>/Branchlearn`**（即 `%USERPROFILE%/Branchlearn`；与现有 `<BRANCHLEARN_HOME>` 环境变量隔离，若无法写用户主目录再兜底 `<BRANCHLEARN_HOME>/archive`）；**绝不允许因 `D:` 不存在就令 `resolve` / Sidecar 插件报错不可用**；
   - **macOS / Linux**：固定默认为 `<BRANCHLEARN_HOME>/archive`（即 `~/.branchlearn/archive`）；
   - 一旦用户在设置中保存（或迁移）自定义 `archive_root`，该路径持久化写入全局 `config.json` 成为唯一权威配置。

### 3.2 跨平台“一键安装”边界与分发产物（`.github/workflows/release.yml` & `scripts/`）

- **用户侧无 Rust/Python 构建依赖**：
  - **Windows (PowerShell)**：`irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex`
  - **macOS / Linux (`sh`)**：`curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh`
  - 如需指定版本可通过 `BRANCHLEARN_VERSION=v1.x.y` 覆盖；脚本拉取对应平台归档与 `SHA256SUMS` 校验、安装二进制到 `~/.branchlearn/bin/`、配置用户 `PATH` 并执行 `branchlearn install` 部署 Hook 与唯一对话树插件。
- **使用前置边界（如实说明，避免误解“零手动前提”）**：
  - 安装前提：用户本机须**已安装兼容版本的 Antigravity（AGY）**；
  - 安装完成后：需在 AGY 插件/侧栏菜单开启“对话树”视图（覆写升级时按提示重开旧页签或重启 Sidecar）。
- **四平台包范围与能力边界**：
  - GitHub Release 产物包含：`windows-x86_64-msvc`（`branchlearn.exe` + `branchlearn-native.exe` + `agy-plugin/`）、`aarch64-apple-darwin`、`x86_64-apple-darwin`、`x86_64-unknown-linux-musl`（Unix 包不含 `branchlearn-native`）；
  - **非 Windows 定位范围**：macOS / Linux 支持中央归档设置、树视图、改名、“在 Obsidian 中打开”与切换回原对话；暂无原生时间线定位及独立桌面目录选择器，保持切换回原对话与绝对路径输入降级。
  - > **版本边界**：本规格属于 **1.1 开发范围**，独立于既定 `v1.0.0` Tag 与其对应发布包（`1.0.0` 不包含本设置与无 `D:` 盘默认回退特性）。

---

## 4. API 与 CLI 扩展草案（实现对照接口）

| 接口层 | 建议接口 | 行为摘要 |
| :--- | :--- | :--- |
| **Sidecar HTTP** | `POST /api/branch/archiveSettings` | 只读返回 `{ archiveRoot, defaultArchiveRoot, nativePickerAvailable, boundSessionsCount, boundNotesCount, canSaveWithoutMigration, writable }`（允许未绑定当前会话或默认盘缺失时调用） |
| **Sidecar HTTP** | `POST /api/branch/archiveBrowse` | 仅 Windows 且 `nativePickerAvailable === true` 时调原生选择器返回 `{ cancelled, path? }`；非 Windows 返回不支持原因供 UI 保持输入框可用 |
| **Sidecar HTTP** | `POST /api/branch/archivePlan` | 接收 `{ archiveRoot }`，校验合法性、可写性与无重叠循环，返回 `{ valid, needsMigration, sessionsCount, notesCount, filesCount, destinationPreview, error? }` |
| **Sidecar HTTP** | `POST /api/branch/archiveApply` | 接收 `{ archiveRoot }`，空绑定场景原子写入配置（`保存`）；存在已有绑定时执行完整备份+校验+配置最后更新事务（`迁移并保存`），返回 `{ applied, migrated, sessions, archiveRoot, backupDir? }` |
| **Rust CLI** | `branchlearn archive configure <root>` | 允许空绑定及**无既有 `D:` 盘新机**配置（当全部绑定已在目标根或为空时生效）；存在外部/旧根绑定时仍拒绝裸改根并要求 `migrate-plan/apply` |
| **Rust CLI** | `branchlearn archive migrate-plan / migrate-apply` | 支持 `--archive-root <new_root>` 将当前所有在旧根下的绑定安全迁移到任意合法新 `archive_root`，保留备份+哈希+并发锁+不删源+最后更新配置契约 |
| **Native Helper** | `branchlearn-native.exe pick-folder`（仅 Windows） | 弹出系统原生目录选择对话框并将 UTF-8 路径或取消状态以 JSON 输出至 stdout（不依赖/不干扰 AGY UIA 导航窗口状态） |

---

## 5. 验收矩阵（1.1 实机与自动化核验标准）

| 编号 | 验收场景 | 强制验证动作 | 通过标准 |
| :--- | :--- | :--- | :--- |
| **ST-1** | **设置入口、取消与全局可见性** | 在已绑定（`.topic` 行）及未绑定（`#empty`）两种界面点击 `设置`；查看当前全局 `archive_root`；修改输入框后点 `取消` | 无多余顶部大 Header、无新常驻面板；当前全局 `archive_root` 清晰可见；点 `取消` 后配置文件与磁盘零改动 |
| **ST-2** | **中文/空格/`%`、任意目录名与循环拒绝** | 通过 `浏览…`（Windows）及手动输入含中文、空格、`%` 的任意名称目录、目录别名，以及源会话子目录/只读目录 | 合法目标直接作为 `archive_root` 保存，不强制加 `_BranchLearn` 或重复 `projects/`；非法/只读/源包含循环目标明确拒绝且保留原配置 |
| **ST-3** | **无 `D:` 盘全新环境与既有配置兼容** | (a) 在无 `D:` 盘且无 `config.json` 环境首次运行 `resolve`/Sidecar；(b) 在已有 `D:/learn/Branchlearn` 配置下启动新版本 | (a) 不报错不可用，回退可写默认路径并可进设置改选可写目录；(b) 老用户既有 `D:/learn/Branchlearn` 与绑定完整保留不变 |
| **ST-4** | **多已有会话全量迁移（数量确认 + 不删旧目录）** | 存在多个已绑定会话（含中文改名标题、公式、媒体图片、`_index.md` 及一个 `unbind` 暂停会话）时更换 `archive_root` | 保存前准确展示待迁移会话/笔记数与目标目录；点击 `迁移并保存` 后完成独立备份与 `SHA-256` 校验；旧源目录不删除；所有节点/改名/公式/图片/`_index.md`/`disabled_conversations` 与 `bound_only` 全部保留 |
| **ST-5** | **失败回滚与并发修改冲突阻断** | 模拟目标目录已存在冲突、只读不可写、迁移中断，以及 `plan` 后写入期间并发篡改源目录/配置 | 所有异常场景均安全失败或回滚，原 `config.json` 与原归档笔记完整可用；不会暗中把 `archive_root` 改掉造成 `outside archive_root` |
| **ST-6** | **迁移后新会话、双击导航与 Obsidian 行为** | 迁移后开启一个未绑定新对话验证默认不捕获；在新根已绑定树上执行改名、双击跳回 AGY 原对话与点击 `在 Obsidian 中打开` | `bound_only` 生效（新聊天不自动写入）；树竖排/单行/无 header/无预览不回归；双击回跳 AGY 正常；`在 Obsidian 中打开` 针对新 Vault 正确打开或给出独立 Vault 指引，不复制回 FPKS、不改现有 Obsidian 其他 Vault |
| **ST-7** | **跨平台降级与一键安装检查** | 核验 `install.ps1` / `install.sh`（无 Rust 依赖、`windows-x64` / `macOS-ARM/x64` / `linux-x64` 产物范围）及非 Windows 无原生 picker 场景 | 非 Windows 未因缺 `branchlearn-native` / 原生 picker 禁用设置，保留等效绝对路径输入且非 Windows 原对话定位限制描述准确；无 `D:/learn/FPKS` 硬编码依赖 |
| **ST-8** | **真实 AGY 迁移往返与用户环境安全恢复** | 在本机真实 AGY 中通过 `设置` 将测试会话从旧位置安全迁移至私有指定测试目录，实测原树与 Obsidian 打开可用后，再安全恢复回用户原 `D:/learn/Branchlearn` | 仅操作 QA 测试文件与测试目录；用户原有笔记、新对话变化、已有 Obsidian Vault 与 `D:/learn/Branchlearn` 数据零覆盖、零丢失 |
