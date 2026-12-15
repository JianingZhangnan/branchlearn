# Spec 02 — 块级引用匹配与公式无损锚点引擎

- **定位**：以**极简块级粒度（Block-Level Only）**解决“AGY KaTeX 纯文本引用 → 源节点及对应块定位”与“Obsidian 公式 100% 无损双链注入”
- **所属模块**：`src/core/blocks.rs`、`src/core/matcher.rs`、`src/core/injector.rs`

---

## 1. 设计取舍：为什么严格采用“块级粒度”？

1. **不做字符级偏移回溯（零 `index_map`）**：AGY `@[Quote]` 仅提供 KaTeX 压扁后的纯文本，不提供源步号与字符坐标。只定位到 `(source_node_id, block_index)`，彻底省去脆弱的字符偏移反推。
2. **保留公式中的运算关系**：按块比较归一化文本，区分并置、复合、叉乘和点乘，同时兼容 KaTeX 复制上下标时的排列顺序。
3. **统一块尾外挂，公式天然 100% 无损**：锚点永远作为独立分支行插入在命中块**正下方**，绝不向任何正文句中或 `$ ... $` / `$$ ... $$` 内部插入字符。

---

## 2. 核心数据模型（Rust）

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockKind {
    Heading,
    Paragraph,
    DisplayMath,
    List,
    Blockquote,
    Table,
    FencedCode,
    BranchAnchor, // BranchLearn 先前注入的 "> ↳ [[...]]" 锚点行，匹配时自动忽略
}

#[derive(Debug, Clone)]
pub struct MarkdownBlock {
    pub index: usize,
    pub kind: BlockKind,
    pub start_line: usize, // 0-based inclusive（相对于 Answer 区）
    pub end_line: usize,   // 0-based exclusive
    pub raw_text: String,
}

#[derive(Debug, Clone)]
pub struct QuoteMatch {
    pub matched: bool,
    pub source_node_id: Option<String>,
    pub block_index: Option<usize>,
    pub block_kind: Option<BlockKind>,
    pub confidence: f32,
    pub quote_text: String,
}
```

---

## 3. 顶层 Markdown 块切分器（`blocks.rs`）

对每个历史节点的 `## Answer` 正文按行单遍切分，识别 8 类块：

1. **`FencedCode`**：行首 0~3 空格 + ```` ``` ```` 或 `~~~` 起至同字符同长度以上闭合围栏；内部不做公式解析。
2. **`DisplayMath`**：
   - 多行块：行首为 `$$` 起至闭合 `$$` 行；
   - 单行块：同一行内形如 `$$ ... $$`（单独成行）。
3. **`BranchAnchor`**：连续以 `> ↳ ` 开头的行（BranchLearn 自身已注入的分支引用行）；参与行号定位（用于顺序追加新锚点），但**不参与文本匹配**，防止历史锚点干扰后续引用。
4. **`Heading`**：`#` ~ `######` 标题行。
5. **`Table`**：连续含 `|` 且第二行为对齐分隔行（如 `| :--- |`）的完整表格块。
6. **`Blockquote`**：普通 `>` 开头引用块（非 `> ↳ `）。
7. **`List`**：无序/有序列表项（`- ` / `* ` / `+ ` / `1. `）；每个顶级列表项（含其缩进续行）作为独立块，便于对长列表中的某一条精准挂载。
8. **`Paragraph`**：其余连续非空行构成的段落块。

---

## 4. 极简块级归一化与三级匹配（`matcher.rs`）

### 4.1 极简归一化函数 `normalize_skeleton(input: &str) -> String`

> **铁律**：归一化结果仅驻留内存用于打分，**永不写回文件**。

使用 `unicode-normalization` 和 `regex` 生成用于比较的文本。

1. **Unicode NFKC 规范化**：将 KaTeX / 教科书复制出的数学字母（`𝑆𝑂(3)`、`ℂ`、`ℝ`、`ℤ`）统一为标准字符（`SO(3)`、`C`、`R`、`Z`），全角标点与负号 `−` 统一；
2. **剥离 LaTeX 控制序列名（仅针对原文本中的 `\cmd`）**：
   - 保留常见文本型函数名或直接将 `\([a-zA-Z]+)` 剥离（对包装宏 `\mathrm{SO}` / `\mathbb{C}` / `\vec{x}`，剥离 `\mathrm` 与 `{}` 后天然留下 `SO`、`C`、`x`！）；
3. **提取可比对骨架**：
   - 保留中日韩统一表意文字、ASCII 字母与数字、`= + - ( )`，并将 `\circ`、`\times`、`\cdot` 与 `∘`、`×`、`⋅` 分别对应。ASCII 字母统一转为小写。
4. **上下标次序**：对于形如 `C^1_{\mathrm{norm}}` 的相邻上下标，精确匹配同时检查源码顺序 `c1norm` 和复制顺序 `cnorm1`。跨块引用复用各块的归一化结果。
- **直觉验证**：
  - 原文 `$$\pi(s(g)s(h)) = gh = \pi(s(gh))$$` 与引用 `π(s(g)s(h))=gh=π(s(gh))` 的骨架均为 `(s(g)s(h))=gh=(s(gh))`。
  - `U(g)U(h)` 与 `U(g)\circ U(h)` 分别生成 `u(g)u(h)` 和 `u(g)∘u(h)`。
  - 原文 `旋转 $g \in \mathrm{SO}(3)$ 作用在自旋-$1/2$ 态空间 $\mathbb{C}^2$ 上` → 骨架 `旋转gso(3)作用在自旋-12态空间c2上`
  - 引用 `旋转 g∈SO(3) 作用在自旋-1/2 态空间 C2 上` → 骨架 `旋转gso(3)作用在自旋-12态空间c2上`（**100% 精确相等！**）

### 4.2 三级块匹配与消歧

若 `QuoteInput` 已自带前端精确提示（未来 ACP 模式传入 `hint_node_id` + `hint_block_index`），直接以 `confidence = 1.0` 返回。

否则，遍历当前会话全部历史节点（**按创建时间倒序**，越近越优先），跳过 `BranchAnchor` 块：

1. **Level 1 — 原文精确包含（`confidence = 1.0`）**：
   - 若 `quote.trim()` 是某块 `raw_text` 的精确子串（或跨多块拼接文本的精确子串，取命中**末块**），立即返回。
2. **Level 2 — 骨架精确包含（`confidence = 0.94`）**：
   - 令 `q_skel = normalize_skeleton(quote)`（长度 `>= 4` 时启用）；
   - 先在单块 `block_skel` 中查精确包含；若未命中（例如引用跨越多段或紧邻“段落 + 块级公式”），在相邻 2~5 块拼接的滑窗骨架中查包含，命中则定位到该窗口的**末块**。
3. **Level 3 — 块级字符 3-gram 相似度（`confidence = dice_score`，默认阈值 `>= 0.68`）**：
   - 用字符 3-gram Dice / containment 系数（`|Q ∩ B| / |Q|`，专为“引用是某长段落一小段”优化）对每个块打分；
   - 选最高分块（分差 `< 0.02` 时优先选择更新近的节点）。
4. **未命中兜底**：
   - 若最高分 `< match_threshold`（或短纯符号引用骨架过短无法唯一判定），返回 `QuoteMatch { matched: false, .. }`，降级至最近活跃节点末尾 `## Branches`（或无父节点时挂根级）并在日志记录 `warning`。

---

## 5. 块尾统一无损锚点注入（`injector.rs`）

### 5.1 注入规则（极简、零正文侵入）

定位到目标父节点的 `target_block`（`end_line`）后：
1. 检查紧接在 `target_block.end_line` 之后是否已有连续的 `BranchAnchor` 行（`> ↳ ...`）；
2. 将插入行号 `insert_line` 定位到该 `BranchAnchor` 序列的末尾（确保同一块先后被追问多次时按时间顺序整齐排列）；
3. 插入一行标准 Obsidian 双链分支行：
   - 当 `display_anchor_layout == "lines"`（默认）：
     ```markdown
     > ↳ [[<live_stem>|<node_id>]] — *<question_summary>*
     ```
   - 当 `display_anchor_layout == "inline"` 且下方已有 `> ↳ ` 行时，在同一行末尾追加 ` · [[<live_stem>|<node_id>]]`；
4. 若为未命中兜底（`matched == false`），在父节点末尾 `## Branches` 区块追加 `- [[<live_stem>]] — *<question_summary>*`。

**典型落盘效果示例**：
```markdown
$$
\|R(u)\vec{x}\|^2 = -\det\big((R(u)\vec{x})\cdot\vec{\sigma}\big)
$$
> ↳ [[1.1 这个等号怎么来的|1.1]] — *这个等号怎么来的？*
> ↳ [[1.2 为什么能代入 R(u)x|1.2]] — *为什么能代入 R(u)x？*
```

### 5.2 公式完整性硬断言（`verify_math_integrity`）

尽管块尾插入在结构上永不修改块内内容，写盘前仍执行一次微秒级后验断言：
- 提取修改前后文件中全部 `$ ... $` 与 `$$ ... $$` 原始切片序列；
- 断言数量与逐个字节序列 **100% 相等**；
- 若断言失败（防御极端边界 Bug），放弃该次块后插入并自动降级到 `## Branches` 区块，记录 `warning`。

### 5.3 未来扩展插槽（Tier 2 / Tier 3，Phase 2/3 可选）

`Injector` 保留 `AnchorStyle` 枚举扩展点，Phase 1 默认仅启用 `BlockCallout`（即上述块尾 `> ↳ ...`）：
- **Tier 2（实验预留）**：MathJax `\href{obsidian://open?...}{...}`（需放行 `safeProtocols.obsidian` + Frontmatter 双轨）；
- **Tier 3（联动 `mathjax4-pagella`）**：自定义 TeX 宏 `\qlink{<node_id>}{<expr>}`（适合未来 Phase 3 Obsidian ACP 前端拿到精确公式子选区后启用）。

---

## 6. 实测 KaTeX-vs-LaTeX 块级回归样本集

以下 4 组本机真实 AGY 对话样本作为 `tests/matcher_tests.rs` 强制回归测试：

| `@[Quote]`（AGY KaTeX 复制纯文本） | 节点原始 Markdown 块 | 预期定位与断言 |
| :--- | :--- | :--- |
| `对每个 g∈G 在大群 E 里挑一个原像 s(g)（满足 π(s(g))=g）。` | `Paragraph`：`对每个 $g \in G$ 在大群 $E$ 里挑一个原像 $s(g)$（满足 $\pi(s(g)) = g$）。` | Level 2 命中该 `Paragraph`，块尾插入 `> ↳ [[...]]`，公式字节不变 |
| `π(s(g)s(h))=gh=π(s(gh))` | `DisplayMath`：`$$\pi(s(g)s(h)) = gh = \pi(s(gh))$$` | Level 2 命中该 `DisplayMath`，闭合 `$$` 下一行插 `> ↳ [[...]]` |
| `旋转 g∈SO(3) 作用在自旋-1/2 态空间 C2 上` | `Paragraph`：`旋转 $g \in \mathrm{SO}(3)$ 作用在自旋-$1/2$ 态空间 $\mathbb{C}^2$ 上` | Level 2 命中该 `Paragraph`，公式字节不变 |
| `∥R(u)x∥2=−det((R(u)x)⋅σ)` | `DisplayMath`：`$$\|R(u)\vec{x}\|^2 = -\det\big((R(u)\vec{x})\cdot\vec{\sigma}\big)$$` | Level 2/3 命中该 `DisplayMath`，闭合 `$$` 下一行插 `> ↳ [[...]]` |
