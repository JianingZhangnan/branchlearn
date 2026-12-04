# Independent Phase 1 validation

These tests exercise the published CLI, filesystem protocol and public service
error boundaries without modifying feature sources. All fixture text is invented.
Real conversations, screenshots, backups, and local evidence must stay outside Git.

Build a release binary, then run (Python 3.12+, standard library; Node 22 for
the service diagnostic fault-injection contract):

```powershell
$env:BRANCHLEARN_BIN = 'D:/path/to/branchlearn.exe'
python -m unittest discover -s tests/validation -p 'test_*.py' -v
```

The concurrent producer API also has independent native error-boundary tests:

```text
cargo test --locked --test producer_contract --test native_input_contract --test native_snapshot_contract
```

They verify reader errors/panics, simultaneous session-open failure, preservation
of committed notes, temporary-file cleanup and lock release for the next writer.
They also check fresh/nested directory creation through public commit, full-first
source selection through the public parser, native-only snapshot boundaries, exact
complete user-question selection, duplicate rejection and historical-pager labels.
Run these against the same source head as the CLI build. The independent CI entry
runs both native API and CLI contracts.

The binary can come from another worktree. Missing binaries are an error, never a
passing/skipped acceptance run. Every test uses a temporary config, isolated home,
and disposable central archive root. Install tests never target the user's real AGY configuration.

The December 3 contract removes question/quote/answer previews and Obsidian
double-click behavior. Selection edits titles locally; double-click resolves the
original conversation and source step. The user authorizes a standalone Windows
UIA companion without changing AGY/SDK. Actual tree double-click must expose the
original question at its native position, preserve drafts and leave a split with
the tree tab visible. Failure/cancellation restores the original layout. Synthetic
companion/bridge fixtures do not establish real application acceptance.
Archives require explicit learning activation and use only the configured central
root; workspace configuration cannot redirect them. Migration tests cover backups,
hash verification, conflicts, retry receipts and configuration updates. Directory
alias tests accept a legitimate root alias and reject child aliases escaping it.

Spec06 additionally requires all 13 existing real nodes, ordinary pointer motion,
four active-input cancellation classes, vertical roots and sideways branches,
a single compact title row and complete header removal. Only the bottom button
opens the current central Markdown in Obsidian; tree double-click stays native
AGY navigation. Actual central-vault registration and visible renamed-file content
are separate UI gates. Historical sampled navigation passes are superseded by the
user's whole-tree failure and do not satisfy this matrix.

The current suite discovers 214 Python tests plus 24 Rust tests (5 producer, 7 input policy and 12 snapshot/source boundaries). Hosted
CI explicitly skips 30 installed-SDK tests (14 SidecarHttp + 8 DiagnosticHttp +
8 ArchiveSettingsHttp), plus platform-specific Windows permission cases on Unix;
those must run locally. Counts describe coverage, not a passing result: consult
the exact-head run and private acceptance report for failures and real-app gates.
Five synthetic offline-candidate tests check strict compression streams and
refusal of unknown PE/security metadata, protected-region mutation and relocation
overlap. They neither require vendor binaries nor execute a candidate. Private
static binary/source audits and scratch rollback rehearsals stay outside Git.
Fourteen caller tests check capability fallback, correlated native ACKs, invalid
sources/receipts, timeouts and conversation/request races. Thirteen transaction
tests use only invented opaque files under isolated temporary directories. They
cover interruption/recovery, live-owner refusal, unknown updates, damaged backups,
ancestor aliases, lock exclusion, candidate-independent recovery and backup history.
They never execute a candidate or call the real host apply/rollback CLI.
Ten companion protocol tests also reject an obsolete input policy and incorrect
owner identity, and preserve actual failure-phase/input-kind diagnostics. Five
Spec06 UI checks execute actual layout/SVG code on invented branching forests,
check card/edge geometry and controls, and inspect real markup. DOM fixtures use
the actual HTML element IDs so removed header/title references fail. Four central
Obsidian CLI checks use isolated registry fixtures and dry-run dispatch only.
The optional Windows input observer records bounded event categories outside Git;
it never injects input and its traces alone do not establish causality.

Original-turn mapping cases cover sparse steps, pending inputs, edited/resubmitted
steps with latest-record body/tag selection, identical-record deduplication,
metadata-only revisions, incomplete sources and original cross-conversation
identity. They check complete question uniqueness against current pending edits,
repeated and normalized-equivalent questions, and reject a target whose latest
edit has no matching parsed answer. Eight companion service cases use synthetic child
streams to verify target/window injection refusal, scoped receipts, cancellation,
supersede serialization and exit/close boundaries. They never start a real helper.

`acceptance-matrix.md` tracks specification coverage and required manual evidence.
The real-app checklist is separate from automated results: CLI success does not
establish CUA acceptance. Record exact implementation head, binary SHA-256, command,
exit status, counts, timings, and private evidence location for every release review.

Spec07 adds 40 independent settings contracts: 16 migration/permission cases,
5 first-configuration cases, 7 token lifecycle cases, 8 authenticated SDK cases,
and 4 deferred frontend callback cases. These exercise central relative identity,
shared/paused bindings, exact formula/media bytes, retained-source conflicts,
physical alias drift, readonly directory attributes versus real ACL denial,
missing-config CAS, unbound Hook zero-write, opaque owner/server/TTL tokens and
late picker results after dialog or conversation changes, while retaining valid
picker selections across a previously queued preview. Fixture picker receipts
do not establish native dialog behavior. Real browse/select/cancel, timeout owner
recovery, manual migration, native navigation, Obsidian and protected-data recovery
remain separate actual-app gates. Run settings-only contracts with:

```powershell
$env:BRANCHLEARN_PLUGIN_DIR = 'D:/path/to/frozen/agy-plugin'
$env:BRANCHLEARN_SDK_REGISTER = 'C:/path/to/sidecar_sdk/register_loader.js'
python -m unittest discover -s tests/validation -p 'test_archive_settings_*.py' -v
```

Additional local-only evidence commands:

```text
python tests/validation/audit_real_import.py TRANSCRIPT SESSION --report PRIVATE/report.json
python tests/validation/benchmark_hook.py --binary BINARY --count 30 --report PRIVATE/timing.json
```

The audit compares complete visible answers after removing generated anchor lines,
checks completed turn counts and exact attachment hashes, and reports missing source
media separately. Conflicting source records reusing a user step require explicit
review and make the audit fail; their answers and media are all checked. The auditor
does not certify quote placement: manually inspect every source
edge and formula anchor. Timing reports separate successful new turns from no-op
Hooks and include native process startup; uncontrolled OS caches are disclosed.
Use `--temp-parent PRIVATE_DIRECTORY` for a separate storage-location comparison.
The workload, process timing, durable writes, count and 15ms threshold stay identical.
Retain both system-TEMP and alternate-location reports; reports include exact fixture
paths, UTC bounds and every raw timing. Location differences are environmental
observations and do not establish a code improvement.
To compare mixed storage, use `--vault-parent PRIVATE_DIRECTORY`: only the synthetic
vault/output moves, while transcript, config and isolated home stay in system TEMP
(or `--temp-parent`). This models source/output on separate volumes without
changing the real Vault or creating junctions.

The optional `test_sidecar_http.py` suite starts the real installed AGY SDK in an
isolated process with a synthetic token. Set `BRANCHLEARN_SDK_REGISTER` to the
installed `sidecar_sdk/register_loader.js` and `BRANCHLEARN_PLUGIN_DIR` to the
checkout's `agy-plugin`. Without the SDK, these tests explicitly skip in CI; they
must run locally for acceptance. Static HTTP 200 responses do not establish that
the actual AGY `plugin://` renderer executes its scripts or displays its controls.

`test_diagnostics_contract.py` verifies opt-in native commit receipts, unchanged
Hook stdout, collector fault isolation, authentication, default-off/expiry and
stale/hidden/old-bundle rejection. Its synthetic HTTP frames certify diagnostic
guards only. Actual renderer timing requires the real host and CUA evidence.
Native navigation protocol fixtures also verify one-shot CID/node-scoped pause
consumption, wrong-CID disarm isolation, inherited-environment override to zero,
and bounded, immutable foreground-recovery deadlines. These synthetic streams do
not establish real UI cancellation, restoration, or physical pointer movement.

`measure_real_ui_refresh.py` operates on an explicitly configured real session,
backs it up outside Git, and temporarily renames/restores one node through the
native CLI. Its private access file supplies the actual Sidecar base/token,
conversation/session/node, original and temporary title, binary and CUA adoption
evidence. It records native invocation epochs, the native commit receipt and all
renderer records. The invocation-start-to-double-rAF upper bound includes native
startup/write overhead and excludes screenshot round trips. `--release-file`
allows a CUA snapshot before automatic restoration (bounded to 45 seconds).
Never store access files, reports or backups in Git. No model prompt is sent.
