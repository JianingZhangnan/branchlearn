# Spec 04 — 运行时工程、配置、CLI、分发与测试规范

- **定位**：Rust 工程架构、配置路由、并发原子性、同步盘约束、CLI 契约、多平台零依赖傻瓜式分发与测试矩阵
- **所属模块**：`Cargo.toml`、`src/main.rs`、`src/config.rs`、`src/core/engine.rs`、`tests/`

---

## 1. 配置系统与会话路由（`src/config.rs`）

### 1.1 配置文件查找优先级（高 → 低）

1. CLI 全局参数 `--config <PATH>`（内部设置 `BRANCHLEARN_CONFIG`）或环境变量 `BRANCHLEARN_CONFIG` 指定的 JSON 文件
2. 用户全局 `~/.branchlearn/config.json`（`<BRANCHLEARN_HOME>/config.json`）

> 工作区根目录 `.branchlearn.json` **不再参与加载**，避免不同项目工作区携带分散配置将学习归档写回代码仓或 FPKS 内部。

### 1.2 配置 Schema 与默认值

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

> **中央归档根与可移植约定**：
> - `archive_root` 必须为非空绝对路径；Windows 默认 `"D:/learn/Branchlearn"`，其他平台（macOS / Linux）默认为 `<BRANCHLEARN_HOME>/archive`（即 `~/.branchlearn/archive`）。
> - `archive_root`、`workspace_allowlist`、`workspace_denylist` 与路径解析支持 `~` 主目录展开与 `${VAR}` / `%VAR%` / `$VAR` 环境变量展开；`conversation_bindings` 均须解析在 `archive_root` 之内（校验包含祖先符号链接/junction 解析）。
> - 旧版字段 `vault_root` / `default_subdir` 仅在配置解码与 `archive migrate-plan` 定位旧绑定时读取，不再作为自动归档目标。

### 1.3 会话路由决策顺序

1. 若 `enabled == false`、会话为空或 `conversationId` 存在于 `disabled_conversations` → 跳过（`None`）；
2. 若 `conversationId` 存在于 `conversation_bindings` → 通过 `central_target` 校验落点必须位于 `archive_root` 下：
   - 在 `archive_root` 内 → 直接路由至该绑定目录；
   - 位于 `archive_root` 之外（旧版项目内/任意目录绑定）→ 返回 `None` 且标记 `migrationRequired: true`，绝不继续向旧项目目录写入；
3. 若 `activation_mode == "bound_only"`（默认）→ 跳过未绑定会话（零写入，**`resolve` 只读查询也不会偷偷写入绑定**）；
4. 若 `activation_mode == "workspace_allowlist"` → 规范化比对 `cwd` 与 `workspacePaths`（Windows 下大小写不敏感、统一正斜杠）：
   - 任一路径落在 `workspace_denylist` 下 → 跳过；
   - 任一路径落在 `workspace_allowlist` 下 → 仅控制**启用**，写入落点始终固定在中央根：`<archive_root>/projects/<safe_project>-<16_sha256>/session-<full_cid_sha256>/`（首次由 Hook/bind 固定写入 `conversation_bindings`，此后 `cwd`/工作区变更仍稳定落回同一中央目录）。

> **工作区外隔离边界**：将学习归档集中置于项目仓库与 FPKS 之外属于**工作区外存储隔离**（避免污染工程目录、Git 历史与同步盘笔记规范），并非 OS 级访问控制沙箱，不宣称模型绝对无法读取同机其他路径的文件。

---

## 2. 并发、原子性与同步盘安全规范

1. **跨平台进程锁**：
   - 写入前获取 `<session_dir>/.branchlearn/lock` 排他锁（Rust crate `fs2` 封装 Windows `LockFileEx` 与 Unix `flock`）；
   - 竞争时以 25ms 间隔轮询重试，超时 `2.0s` 后放弃并写日志（Fail-Open，绝不阻塞 AGY）。
2. **原子文件替换**：
   - 所有 `.md`、`_index.md`、`state.json` 写入均先写同目录临时文件 `.tmp.<pid>.<ns>`，`sync_all()` 后执行原子重命名替换（Windows 下先替换/使用 `tempfile::NamedTempFile::persist`），杜绝 Obsidian 或百度同步盘读到半写文件。
3. **幂等性保证**：
   - **Turn 级幂等**：`(conversation_id, user_step)` 已记录在 `state.json.conversations[cid].processed_user_steps` 则跳过；
   - **锚点级幂等**：`(parent_node_id, target_node_id)` 已记录在父节点 `injected_links` 中则不重复插入。
4. **工作区外隔离与同步盘清洁约束**：
   - 自动归档永久放在项目仓库与 FPKS 之外的 `archive_root`，禁止在 `<archive_root>` 或同步盘知识库目录下生成 Rust `target/`、`node_modules` 或任何构建缓存；
   - `hook.log` 超过 `1MB` 自动轮转为 `hook.log.1`（仅保留 1 份备份）。

---

## 3. Rust 仓库目录结构与核心依赖

### 3.1 精简依赖清单（`Cargo.toml`）

严格控制依赖规模，保持编译快、二进制小（Release + LTO + strip 约 `2–4 MB`）：
- `serde` + `serde_json`：零拷贝风格高性能 JSON / JSONL 序列化
- `clap`（derive）：清晰自文档化 CLI
- `unicode-normalization`：Unicode NFKC 规范化
- `regex`：静态编译正则（`OnceLock`）
- `sha2`：媒体附件 SHA-256 去重
- `fs2`：跨平台文件锁（Windows `LockFileEx` / Unix `flock`）
- `chrono`：时间戳与目录日期格式化

### 3.2 目录规划

```text
branchlearn/
├── AGENTS.md
├── LICENSE
├── README.md
├── Cargo.toml
├── Cargo.lock
├── .github/
│   └── workflows/
│       └── release.yml            # 自动构建 Windows/macOS/Linux 单文件 Release
├── scripts/
│   ├── install.ps1                # Windows 一键傻瓜式安装脚本
│   └── install.sh                 # macOS / Linux 一键傻瓜式安装脚本
├── docs/
│   ├── PRD.md                     # 产品需求文档
│   └── spec/
│       ├── README.md              # Spec 导航索引与总体分层架构
│       ├── 01-tree-protocol.md
│       ├── 02-quote-matching-and-anchors.md
│       ├── 03-agy-hook-adapter.md
│       ├── 04-runtime-cli-and-testing.md
│       └── 05-agy-ui-sidecar.md
├── agy-plugin/                    # 唯一 AGY 对话树插件源码（纯 Quote Tree，原地替换 conversation-tree）
│   ├── plugin.json
│   ├── assets/logo.svg
│   └── sidecars/tree/
│       ├── sidecar.json
│       ├── main.mjs               # 极薄 Node.js Sidecar 壳（仅 /api/branch/*）
│       ├── branch_service.mjs     # 读 state.json / *.md、热监听、调 branchlearn 二进制
│       ├── native_navigation.mjs  # Windows 原生 UIA 导航子进程调度与取消控制
│       ├── index.html / styles.css / graph.css
│       └── app.js / graph.js / layout.js
├── src/
│   ├── main.rs                    # CLI 入口分发
│   ├── lib.rs                     # 供集成测试复用的库入口
│   ├── config.rs                  # 配置加载、中央根路由与项目/会话目录计算
│   ├── archive.rs                 # 旧绑定安全迁移规划与校验应用（archive migrate-plan/apply）
│   ├── navigation.rs              # 原生时间线序号映射与源记录校验
│   ├── native_windows.rs          # Windows UIA 原生时间线定位实现（与 Hook 解耦）
│   └── bin/
│       └── branchlearn-native.rs  # Windows 原生定位独立辅助入口（非 Windows 返回不支持）
│   ├── core/
│   │   ├── mod.rs
│   │   ├── models.rs              # TurnInput / QuoteMatch / NodeMeta 等数据结构
│   │   ├── blocks.rs              # 顶层 Markdown 块切分与公式完整性断言
│   │   ├── matcher.rs             # 极简骨架归一化与三级块级匹配
│   │   ├── tree.rs                # 统一 LCA 编号分配与改名感知解析
│   │   ├── injector.rs            # 块尾分支行无损注入器
│   │   ├── storage.rs             # 节点落盘、assets 去重、原子写、state.json、_index.md
│   │   └── engine.rs              # 增量同步、重命名、重建索引编排
│   └── adapter/
│       ├── mod.rs
│       ├── transcript.rs          # AGY transcript_full.jsonl 流式解析
│       ├── hook.rs                # AGY Stop Hook 入口与 Fail-Open 包装
│       └── installer.rs           # hooks.json 写入与唯一 AGY 插件安装/校验
└── tests/
    ├── transcript_tests.rs
    ├── blocks_and_matcher_tests.rs
    ├── tree_lca_tests.rs
    ├── injector_tests.rs
    └── e2e_import_tests.rs
```

---

## 4. CLI 命令契约（`src/main.rs`）

| 命令 | 参数与行为 |
| :--- | :--- |
| `branchlearn hook` | AGY `Stop` Hook 入口：从 stdin 读 JSON，执行增量同步，stdout 恒输出 `{}`，退出码恒 `0` |
| `branchlearn import <transcript_path> [--out <dir>] [--policy lca\|first_quote\|last_quote] [--no-media] [--conversation-id <cid>]` | 离线回放生成学习树与 `_index.md`；`--out` 可选（指定时须位于 `archive_root` 下；省略时按路由规则落入中央目录） |
| `branchlearn bind <conversation_id> [target_dir] [--import-existing] [--transcript <path>]` | 开启/绑定会话；`target_dir` 可选（默认写入中央根下的项目/会话目录；若指定须在 `archive_root` 下）；可同时解除 `disabled_conversations` 暂停并复用原中央目录 |
| `branchlearn unbind <conversation_id>` | 将会话加入 `disabled_conversations` 暂停未来自动捕获，同时保留 `conversation_bindings` 中央归档身份与已有笔记文件，再次 `bind` 可复用原目录 |
| `branchlearn rename <session_dir> <node_id> <new_title>` | 原子重命名节点文件、更新同目录相邻双链并重建 `_index.md`（供 CLI 与 AGY Sidecar 共用） |
| `branchlearn sync <session_dir>` | 按 `state.json` 中记录的 transcript 路径手动执行增量补同步 |
| `branchlearn rebuild-index <session_dir>` | 在用户批量重命名节点后，按磁盘实时文件名刷新 `_index.md` |
| `branchlearn install [--plugin-dir <path>] [--hooks-file <path>] [--plugin-source <path>]` | **一键傻瓜式安装**：自动配置 `hooks.json`、原地升级部署唯一 AGY 对话树插件（写入内容版本 `viewPath`）并校验无重复插件 |
| `branchlearn doctor [--plugin-dir <path>] [--hooks-file <path>]` | 自检二进制路径、配置、`archiveRoot` / `archiveWritable` / `migrationRequired`、`hooks.json`、插件唯一性、版本化 UI 资源与最近日志 |
| `branchlearn archive configure <root>` | 配置全局中央 `archive_root`（已有 `conversation_bindings` 时拒绝直接改根，提示使用迁移命令） |
| `branchlearn archive migrate-plan --out <plan> [--archive-root <root>]` | 为 `archive_root` 之外的旧绑定生成含文件 SHA-256 与配置指纹的安全迁移计划（不改动原目录） |
| `branchlearn archive migrate-apply <plan> --backup-dir <dir>` | 锁定源目录与配置、先全量备份（`config.before.json` + 源文件 + `plan.json`）、复制并校验哈希后发布至 `<archive_root>/projects/legacy-.../session-.../`，最后更新 `config.json`；**保留原归档与原文件不自动删除** |

---

## 5. 多平台零依赖傻瓜式分发规范

- **终端用户零环境要求**：用户**无需安装 Rust、Go 或 Python**。
- **GitHub Actions 自动构建（`.github/workflows/release.yml`）**：打 `v*` Tag 时自动在三平台 runner 编译并发布：
  - `branchlearn-x86_64-pc-windows-msvc.zip`（含 `branchlearn.exe` + `branchlearn-native.exe` + `agy-plugin/` + `LICENSE`）
  - `branchlearn-aarch64-apple-darwin.tar.gz` / `x86_64-apple-darwin.tar.gz`（含 `branchlearn` + `agy-plugin/` + `LICENSE`）
  - `branchlearn-x86_64-unknown-linux-musl.tar.gz`（含 `branchlearn` + `agy-plugin/` + `LICENSE`）
- **一键安装入口**：
  - Windows：`irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex`（安装 `branchlearn.exe` 与 `branchlearn-native.exe`）
  - macOS/Linux：`curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh`（安装 `branchlearn`）
- **一键安装入口**：
  - Windows：`irm https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.ps1 | iex`
  - macOS/Linux：`curl -fsSL https://raw.githubusercontent.com/JianingZhangnan/branchlearn/main/scripts/install.sh | sh`
  - 安装脚本自动解压至 `~/.branchlearn/bin/`、加入用户 `PATH` 并调用 `branchlearn install` 完成 Hook 与唯一 AGY 插件配置。

---

## 6. 测试与验收矩阵（`cargo test`）

### 6.1 单元与集成测试

| 测试文件 | 核心覆盖点 |
| :--- | :--- |
| `transcript_tests.rs` | `transcript_full.jsonl` 优先回退、多轮工具调用 Turn 提取、单/多 `@[Quote]` 与 `/skill` + `media` 混排隔离 |
| `blocks_and_matcher_tests.rs` | 8 类 Markdown 块切分、4 组本机实测 KaTeX-vs-LaTeX 样本块级匹配、跨块滑窗匹配、时间近邻消歧、低置信度兜底 |
| `tree_lca_tests.rs` | 无引用/单引用/同子树联合引用/跨顶层联合引用 LCA、`first_quote`/`last_quote` 策略、改名后解析与编号防撞 |
| `injector_tests.rs` | 块尾分支行格式、同一公式块先后 3 次追问叠加、重复注入幂等性、`verify_math_integrity` 字节级公式零破坏断言 |
| `e2e_import_tests.rs` | 模拟完整会话 `import` → `rename` → 增量 `sync` → 验证树结构、双链、`_index.md` 与 Mermaid 语法 |

### 6.2 真实环境端到端验收

1. **历史真对话回放**：用本机真实长对话 `transcript_full.jsonl` 执行 `branchlearn import`，在 Obsidian 中检查公式渲染零报错、节点层级与源块锚点准确、手写图片加载正常、Graph View 拓扑无误。
2. **AGY Live Hook、中央归档与 Aux Pane 唯一插件联调**：在测试工作区启用 `hooks.json` 并部署升级后的唯一对话树插件，连续完成 5 轮混合追问（无引用 / 单引用 / 联合引用 / 公式引用 / 改名后追问），核验：
   - Rust 二进制 Hook `< 15ms` 目标与原 5 轮真实 `Stop` 时长缺证按已知限制保留记录（历史实测未达标、不放宽指标；`1.0.0` 无新增性能工作）；归档重复触发幂等、始终落入项目与 FPKS 之外的 `archive_root`；
   - AGY Aux Pane 树状视图 `< 500ms` 自动热刷新，移除顶部 header 后保持会话操作行可用，主线节点竖向同列、追问向右展开且节点互不遮挡、连线不穿越文字并可辨识（允许树边汇合与联合引用线交叉），支持单行内联改名、按钮 **`在 Obsidian 中打开`** 在独立中央 Vault 真实打开中央归档 `.md`、中央默认路径一键开启；双击树节点跳回 AGY 原对话按 [06-phase1-ui-and-navigation-revision.md](./06-phase1-ui-and-navigation-revision.md) 执行——基线 `d74ed81`（UI `a93007cf17fa9ba2`）已实机验证 **13/13** 真实节点逐个双击、四类真实干扰取消恢复（切离前台仅等原窗口返回且不抢焦点）及真实用户 `externalPointerMoves=880` / `complete` 纯鼠标移动闭环（正常双击无需移入主窗口），`b1e0e9f78849c6e546dde15c79ba23dfd28f968e`（`5b31d3c`）已完成真实节点 `6.2` 原 `0x80040201` stale UIA 路径两次实机通过，最终源 `ab63b70fda88bb6b6f5571e98141c1c315cff591` 在此基础上仅共享 composer 发现对象并现场重读最终 draft 实时值（跨会话、纯图片与 macOS/Linux 按既有限制区分）；
   - `~/.gemini/config/plugins/` 下严格仅保留唯一一个对话树插件。
