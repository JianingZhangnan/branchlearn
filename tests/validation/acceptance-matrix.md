# Phase 1 independent acceptance matrix

This is the coverage map. Head-specific results and remaining gates are recorded
in PR reviews and private local evidence. Coverage alone does not establish passing
acceptance. Public reports use sample aliases and aggregate counts.

| Specification | Automated contract / review scope | Required local evidence |
| --- | --- | --- |
| PRD US1, Spec03 | normal Stop only; exact `{}`/exit 0 on success, malformed input and failure; no model instructions; complete final answer | five actual AGY turns, Hook logs and timings |
| US2/3/5, Spec01/02 | zero/single/multiple/deduplicated sources; root/same-subtree LCA; first/last policies; all parent links | tree solids and merge dashes; actual native Quote metadata |
| US4, Spec01/05 | CLI and external rename; frontmatter resolver; current-stem links; annotations retained; invalid title handling | inline rename and subsequent native Quote follow-up |
| US6, Spec01/03 | media hash and embed; dedup; missing media; no-media; file URI and Unicode paths | real attachment source/destination hashes and rendered image |
| US7, Spec03 | full transcript precedence/fallback; final_only/concat_visible; tool-only/incomplete turn; metadata mention boundaries | real import turn/answer/quote/media inventory, source hashes |
| US8, Spec01 | natural numeric order; index summaries; escaped Mermaid labels; live filenames; parent/conversation schema | Obsidian navigation, rendering and graph |
| Spec02 | eight blocks; precise/normalized/cross-block/ambiguous/fallback match; append order; math bytes and body preservation | real formulas byte slices and Obsidian rendering |
| Spec04 config | env/workspace/global precedence; bindings; allow/deny boundaries; Windows case/slashes; expansions; disabled | isolated routing tests; no development conversation capture |
| Spec04 storage | same/cross-conversation idempotence; process contention; lock timeout; atomic write review; log rotation; partial-publication and case-rename recovery; preserve edits after interruption | duplicate sync/hook hashes; fault/concurrency logs |
| US9/10, Spec05 | authenticated POST routes; missing token; no Fork RPC; only one plugin; startup/read/rename/bind/open failures; Vault detection and Obsidian space/delimiter encoding | CUA sidebar, resource-version adoption, bind-import, preview, pan/zoom/fit/latest, merge highlight, rename, hot refresh <500ms with observer overhead, double-click Obsidian |
| Spec04 deploy | backup and merge unrelated hooks; custom targets; conflicting plugins; doctor; portable scripts and release packages | predeploy manifest and rollback copies; live doctor; Windows/macOS/Linux CI |
| PRD performance | native release process wall time, successful new turn separate from no-op; no network/LLM dependencies | mean <15ms cold process to durable files; fixture size, n, p50/p95/max |

## Real app sequence

1. Capture predeployment plugin/hook/config inventory and backup hashes outside Git.
2. Deploy one plugin and Hook, preserve unrelated entries, run doctor; capture sidebar.
3. Bind the selected learning conversation from the sidebar with import enabled;
   compare every completed turn, quote source, answer byte sequence and attachment.
4. Perform new no-Quote, single-Quote, multi-Quote, formula-Quote, rename-follow-up
   turns through AGY UI, recording native transcript steps and resulting node IDs.
5. Check node preview, solid/merge dashed edges, source highlighting, fit/latest,
   hot refresh, external rename, double-click opening the correct Obsidian note.
6. Repeat sync/Hook; compare node, anchor and media counts/hashes; record timings.
7. Review the actual PR head and publish only sanitized reproducible findings;
   rerun against changed heads. Do not merge either PR.

## Sample selection

Selection reads candidate title/time/step metadata before bounded content samples.
Sample A is a recent confirmed pure SU(2) learning session: seven user turns, two
native Quote turns, one existing attachment. Newer unquoted sessions and a session
mixing learning with website publication were excluded. Identifiers, exact titles,
questions, paths and original screenshots belong only in the private manifest.
Supplemental stress sample B contains conflicting source records reusing a step.
It is excluded from the clean acceptance sample set pending source-history review;
the auditor checks all of its answer and media records and flags the collision.
Sample A remains the latest confirmed qualifying learning session.
