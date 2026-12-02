# Spec 03 — AGY Hook 适配层规范（AGY Adapter）

- **定位**：Antigravity（AGY 2.0）专用的数据采集与生命周期适配规范（未来新增 ACP 适配层时与本文档并列，不污染核心树引擎）
- **所属模块**：`src/adapter/transcript.rs`、`src/adapter/hook.rs`

---

## 1. `hooks.json` 注册规范

配置于工作区 `.agents/hooks.json` 或全局 `~/.gemini/config/hooks.json`：

```json
{
  "branchlearn": {
    "enabled": true,
    "Stop": [
      {
        "type": "command",
        "command": "branchlearn hook",
        "timeout": 10
      }
    ]
  }
}
```

- **单二进制直连**：安装时将 `branchlearn.exe`（Windows）放入 `~/.branchlearn/bin/` 并加入 `PATH`（或在 `hooks.json` 写入绝对路径，如 `"C:/Users/<user>/.branchlearn/bin/branchlearn.exe hook"`），不依赖任何 Python/Node 运行时或虚拟环境。
- **同步执行约束**：AGY Hook 同步阻塞执行，Rust 原生二进制单轮冷启动到落盘目标 **`< 15ms`**，超时兜底 `10s`。

---

## 2. `Stop` Hook 输入/输出契约

### 2.1 输入（stdin JSON，camelCase）

依据 Antigravity `hooks.md` 实测字段：

```json
{
  "conversationId": "371e743e-c517-4811-ac53-469d79d961df",
  "workspacePaths": ["d:\\BaiduSyncdisk\\FPKS\\Group"],
  "transcriptPath": "C:\\Users\\zhang\\.gemini\\antigravity\\brain\\371e743e-...\\.system_generated\\logs\\transcript.jsonl",
  "artifactDirectoryPath": "C:\\Users\\zhang\\.gemini\\antigravity\\brain\\371e743e-...",
  "modelName": "gemini-4-neon-high",
  "lastUserInput": "...",
  "hookEventName": "Stop",
  "cwd": "d:\\BaiduSyncdisk\\FPKS\\Group",
  "executionNum": 1,
  "terminationReason": "NO_TOOL_CALL",
  "error": "",
  "fullyIdle": true,
  "continuationActive": false
}
```

**前置门禁（任一不通过即静默输出 `{}` 并以退出码 `0` 结束）**：
1. `terminationReason not in config.allowed_termination_reasons`（默认仅允许 `{"NO_TOOL_CALL"}`，过滤 `USER_CANCELED`、`ERROR`、`MAX_INVOCATIONS` 等）；
2. 会话路由未命中任何启用规则（见 [04-runtime-cli-and-testing.md](./04-runtime-cli-and-testing.md)）；
3. `transcriptPath` 为空或对应文件不存在。

### 2.2 输出（stdout JSON — 严格零干扰 & Fail-Open）

- 无论成功落盘、跳过或发生任何异常，stdout **必须且仅输出**：
  ```json
  {}
  ```
- 进程退出码**恒为 `0`**，绝不输出 `"decision": "continue"`，绝不注入 `systemMessage`；
- 所有运行日志与异常堆栈写往 `hook.log`，绝不污染 stdout。

---

## 3. `transcript_full.jsonl` 无损解析规范

### 3.1 规避 `transcript.jsonl` 截断

实测 AGY 日志表明：compact 版 `transcript.jsonl` 会对长 `PLANNER_RESPONSE.content` 截断并标记 `"truncated_fields": ["content"]`。

路径解析策略：
1. 取 `full_path = Path(transcriptPath).with_name("transcript_full.jsonl")`；
2. 优先读取 `full_path`；
3. 仅在 `full_path` 不存在时回退读取 `transcriptPath`（并记录 `warning`）。

### 3.2 记录类型与 Turn 切分状态机

| `type` | `source` | 处理方式 |
| :--- | :--- | :--- |
| `USER_INPUT` | `USER_EXPLICIT` | 开启新 Turn，记录 `user_step = int(step_index)`、`created_at`、`content`、`media` |
| `PLANNER_RESPONSE` | `MODEL` | 若 `content` 非空，收进本轮候选回答列表；忽略 `thinking` 与 `tool_calls` |
| `SYSTEM_MESSAGE` / `CHECKPOINT` / `GENERIC` | `SYSTEM` / `MODEL` | 忽略 |

**回答抽取策略（`answer_capture_mode`）**：
- `"final_only"`（默认）：在当前 `USER_INPUT` 与下一条 `USER_INPUT` 之间，优先取**最后一条无 `tool_calls` 且 `content` 非空**的 `PLANNER_RESPONSE`；若不存在则取最后一条 `content` 非空的 `PLANNER_RESPONSE`。
- `"concat_visible"`：将该 Turn 内所有 `content` 非空的 `PLANNER_RESPONSE` 按顺序以 `\n\n` 拼接。
- 若无任何非空可见回答（如纯工具调用中断），视为未完成 Turn，跳过不归档。

---

## 4. `USER_INPUT` 结构化提取规范

实测 `USER_INPUT.content` 样本：

```xml
<USER_REQUEST>
@[Quote] 这个式子怎么来的
</USER_REQUEST>
<ADDITIONAL_METADATA>
The current local time is: 2026-11-30T19:49:03+08:00.

The user has mentioned some items in the form @[ITEM]. Here is extra information about the items that were mentioned by the user, in the order that they appear:

@[Quote] is a [Text Block]:
π(s(g)s(h))=gh=π(s(gh))
</ADDITIONAL_METADATA>
```

### 4.1 精确字段切分规则

1. **`question_raw`**：用 `re.search(r"<USER_REQUEST>\s*(.*?)\s*</USER_REQUEST>", content, re.DOTALL)` 提取；缺失标签时回退为整段 `content.strip()`。
2. **`question_clean`**：移除 `question_raw` 中的 `@[Quote]` 占位符并折叠多余空白，用于节点展示与 `_index.md` 一句话摘要（默认截断 60 字）。
3. **多 `@[Quote]` 有序提取**：
   - 在 `<ADDITIONAL_METADATA>...</ADDITIONAL_METADATA>` 内部，用以下两类行首边界正则将内容切分为独立区块：
     - Mention 项头：`r"^(@\[[^\]]+\]|/[\w-]+|@[^\s]+)\s+is a \[([^\]]+)\]:\s*$"`
     - 附件清单头：`r"^The user has uploaded \d+ image\(s\):\s*$"`
   - 仅收集头匹配为 `@[Quote]` 且类型为 `Text Block` 的区块正文（去除首尾空行），**严格保留原始顺序**；
   - 自动隔离同段 metadata 中混排的 `/ssh-peer is a [Slash Command]:`、`@file is a [File]:` 与上传图片说明，杜绝误吞。
4. **`media` 附件提取**：
   - 直接读取 JSON 条目顶层字段 `entry.get("media", [])`，收集每项的 `mime_type` 与本地 `uri`，转为 `MediaRef`。

---

## 5. Phase 2 预留：AGY 对话树双向联动契约

为了在 Phase 2 实现“从 Obsidian 文件系统树任意节点反向在 AGY 开启干净新对话分支”，预留 `branchlearn fork` 适配器接口：

1. **祖先链组装**：沿 `state.json` 中目标节点的 `parent_ids`（拓扑去重排序）收集从根节点到当前节点的全部 `Question` + `Answer`；
2. **调用本地 AGY `ConversationService/CreateConversation`**：
   - 地址与鉴权读取环境变量 `ANTIGRAVITY_LS_ADDRESS` 与 `ANTIGRAVITY_CSRF_TOKEN`；
   - 传入 `projectId`（如存在）、`title`（节点标题）、`prompt`（祖先链上下文 + 用户新追问）；
3. **自动回绑同一学习树**：将接口返回的新 `conversationId` 登记到当前 `<session_dir>/.branchlearn/state.json` 的 `conversations` 中，并记录 `parent_conversation_id`，后续追问继续无缝落入同一棵树。
