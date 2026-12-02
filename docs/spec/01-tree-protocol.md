# Spec 01 — 文件系统对话树协议（Tree & Storage Protocol）

- **定位**：前端无关的核心数据协议（Phase 1 AGY Hook 与未来 Phase 3 Obsidian ACP 100% 共享）
- **所属模块**：`src/core/tree.rs`、`src/core/storage.rs`、`src/core/models.rs`

---

## 1. 节点编号体系与文法

节点编号 `node_id` 是正整数点分序列，如 `1`、`2`、`1.1`、`1.2`、`1.1.1`。

- **文件名解析规则**：
  - 匹配前缀正整数点分序列 `^(\d+(?:\.\d+)*)(?:\s+(.*))?$`，提取 `node_id`（第 1 组）与可选用户标题（第 2 组）。
- **辅助运算**：
  - `parse_id("1.2.3") -> Option<Vec<u32>>`（返回 `Some(vec![1, 2, 3])`）
  - `format_id(&[1, 2, 3]) -> "1.2.3"`
  - `depth("1.2.3") -> 3`
  - `parent_of("1.2.3") -> "1.2"`；`parent_of("1") -> ""`（`ROOT`）
  - **自然数值排序键**：按 `Vec<u32>` 字典序比较，确保 `2` 排在 `10` 前、`1.2` 排在 `1.10` 前。

---

## 2. 树与 DAG 统一落点算法（树定落点，双链保图）

给定当前 Turn 匹配出的去重源节点有序列表 `source_ids: &[String]`：

### 2.1 最近公共祖先（LCA）计算

```rust
pub fn lca(node_ids: &[String]) -> String {
    if node_ids.is_empty() {
        return String::new(); // ROOT
    }
    let parsed: Vec<Vec<u32>> = node_ids.iter().filter_map(|id| parse_id(id)).collect();
    if parsed.is_empty() {
        return String::new();
    }
    let min_len = parsed.iter().map(|p| p.len()).min().unwrap_or(0);
    let mut prefix = Vec::with_capacity(min_len);
    for i in 0..min_len {
        let val = parsed[0][i];
        if parsed.iter().all(|p| p[i] == val) {
            prefix.push(val);
        } else {
            break;
        }
    }
    format_id(&prefix)
}
```

### 2.2 挂载父节点 `mount_parent` 决策策略

| 场景 | `source_ids` | `multi_quote_policy = "lca"`（默认） | `"first_quote"` | `"last_quote"` |
| :--- | :--- | :--- | :--- | :--- |
| 无引用（直接提问） | `[]` | `""`（根下主线：`1`, `2`, `3`…） | `""` | `""` |
| 单引用（单点追问） | `["1.1"]` | `"1.1"`（`1.1.1`, `1.1.2`…） | `"1.1"` | `"1.1"` |
| 同子树联合引用 | `["1.1.1", "1.2"]` | `"1"`（升为 `1.3`） | `"1.1.1"` | `"1.2"` |
| 跨顶层联合引用 | `["1.1.1", "2"]` | `""`（升为根下 `3`） | `"1.1.1"` | `"2"` |

### 2.3 下一个子编号分配（防冲突合并扫描）

为 `mount_parent` 分配新子编号时，必须**同时合并** `state.json` 已记录的节点集合与磁盘上现有 `*.md` 文件扫描到的 `node_id` 集合（防止用户手动删改文件后撞号）：
- 若 `mount_parent == ""`：筛出所有深度为 1 的编号 `(k,)`，取 `max(k, default=0) + 1`；
- 否则设 `p = parse_id(mount_parent)`：筛出所有以 `p` 为前缀且深度为 `len(p) + 1` 的编号，取末段 `max + 1`。

### 2.4 DAG 边全保留不变量

无论 `mount_parent` 落在何处：
1. 新节点在 `state.json` 与 YAML Frontmatter 中记录全部 `parent_ids = source_ids`；
2. **每一个** `p in source_ids` 的源节点文件都会在对应引用位置被注入指向新节点的 Obsidian 双链。

---

## 3. 改名感知文件解析器（Rename-Resilient Resolver）

用户随时可将 `<node_id>.md` 改名为 `<node_id> <任意标题>.md`（例如 `1.1.md` → `1.1 中心扩张为什么必要.md`）。

`resolve_node_file(session_dir: &Path, node_id: &str) -> Option<PathBuf>` 解析顺序：
1. **主通道（文件名扫描）**：遍历 `session_dir` 下所有顶层 `*.md`（排除 `_index.md` 及 `.` 开头文件），对 `file_stem` 提取数字前缀，若等于 `node_id` 即返回该路径。
2. **兜底通道（Frontmatter 扫描）**：若用户连数字前缀也删改了，扫描 `.md` 文件顶部 YAML Frontmatter 的 `node_id` 字段进行精确匹配。
3. **双链目标规范**：每次生成新双链时，实时读取解析后的 `target_path.stem` 构造 `[[<live_stem>|<display>]]`，永不硬编码历史文件名，永不覆盖用户修改过的文件名。

---

## 4. 目录布局与文件格式规范

### 4.1 主题目录结构

```text
<session_dir>/
├── .branchlearn/
│   ├── state.json            # 拓扑索引、处理游标、注入记录
│   ├── hook.log              # 轮转日志（上限 1MB）
│   └── lock                  # 并发互斥锁
├── assets/                   # 去重持久化存储的用户上传图片/手稿
│   └── media_<sha256_10>.jpg
├── _index.md                 # 自动生成层级目录树 + Mermaid DAG
├── 1.md                      # 默认纯数字；用户可加空格改名
├── 1.1 中心扩张为什么必要.md
├── 1.1.1.md
├── 2.md
└── 3.md
```

### 4.2 节点 `.md` 模板（双轨 Frontmatter）

```markdown
---
branchlearn: true
schema_version: 1
node_id: "3"
mount_parent: ""
parent_ids:
  - "1.1.1"
  - "2"
parents:
  - "[[1.1.1]]"
  - "[[2]]"
children: []
conversation_id: "371e743e-c517-4811-ac53-469d79d961df"
parent_conversation_id: null
user_step: 112
assistant_step: 113
model: "gemini-4-neon-high"
created_at: "2026-12-02T22:45:00+08:00"
match_confidence: 0.92
---

> [!info] 节点导航
> 归属：[[_index|总览]] ｜ 来源：[[1.1.1]] · [[2]]

## Question

> [!quote] 引用自 [[1.1.1]]
> （引用原文 1）

> [!quote] 引用自 [[2]]
> （引用原文 2）

![[assets/media_a1b2c3d4e5.jpg]]

（用户提问正文）

## Answer

（100% 原样保留的 AI Markdown + LaTeX 回答）
```

**关键约定**：
- **双轨 Frontmatter**：
  - `parent_ids`：纯字符串 ID 列表，供机器稳定计算树/DAG 拓扑；
  - `parents`：标准 Obsidian 双链列表（`"[[...]]"`），让 Graph View、反向链接和改名自动同步天然生效。
- **最小增量更新**：当子节点挂接到已有父节点时，仅修改父节点 Frontmatter 的 `children` 列表并在 `Answer` 区安全插入锚点，绝不重写或破坏用户在父节点内手动添加的批注与格式。

### 4.3 媒体附件持久化

- 读取 `TurnInput.media` 中每个本地存在的文件；
- 计算文件 SHA-256 前 10 位生成目标名 `media_<hash10><ext>`（若无后缀则根据 `mime_type` 推断 `.png` / `.jpg` / `.webp`）；
- 若 `<session_dir>/assets/media_<hash10><ext>` 不存在则拷贝，避免重复占用同步盘空间；
- 在节点 `## Question` 中写入 `![[assets/media_<hash10><ext>]]`。

---

## 5. `_index.md` 索引总览规范

每次新增节点或执行 `branchlearn rebuild-index` 时全量原子重建：

1. **层级目录树**：按 `parse_id(node_id)` 自然排序，按 `depth - 1` 级缩进（每级 2 空格）输出实时双链 + 问题简摘（默认上限 60 字）：
   ```markdown
   - [[1 射影表示定义]] — *什么是SO(3)的射影表示？*
     - [[1.1 中心扩张为什么必要]] — *这要求分裂扩张啊*
       - [[1.1.1]] — *这个式子怎么来的*
   - [[2]] — *...*
   - [[3]] *(联合引用: [[1.1.1]], [[2]])* — *...*
   ```
2. **Mermaid DAG 拓扑图**：
   - 使用 `flowchart TD`；
   - 节点标识符 `n<node_id.replace('.', '_')>`，显示标签强制双引号包裹并转义 `"`、`[`、`]`、`#`；
   - 树主归属边用实线 `-->`；联合引用产生的跨分支父边用虚线 `-.->`。

---

## 6. `.branchlearn/state.json` Schema 与多对话融合

```json
{
  "schema_version": 1,
  "topic_name": "SU2-SO3-Tree",
  "conversations": {
    "371e743e-c517-4811-ac53-469d79d961df": {
      "parent_conversation_id": null,
      "transcript_path": "C:/Users/zhang/.gemini/antigravity/brain/371e743e-.../.system_generated/logs/transcript_full.jsonl",
      "processed_user_steps": [0, 44, 48, 50, 52]
    }
  },
  "nodes": {
    "1": {
      "node_id": "1",
      "mount_parent": "",
      "parent_ids": [],
      "children": ["1.1"],
      "conversation_id": "371e743e-c517-4811-ac53-469d79d961df",
      "user_step": 0,
      "assistant_step": 1,
      "question_summary": "什么是SO(3)的射影表示？",
      "created_at": "2026-11-30T01:57:27Z",
      "injected_links": [
        {
          "target_node_id": "1.1",
          "block_kind": "display_math",
          "confidence": 0.94
        }
      ]
    }
  }
}
```

**多对话融合规则**：
- `conversations` 支持登记多个关联 `conversation_id`（例如从某话题派生的子对话或跨天新开对话），共享同一 `<session_dir>` 与同一套编号树；
- Turn 幂等去重键为 `(conversation_id, user_step)`，跨对话互不冲突。
