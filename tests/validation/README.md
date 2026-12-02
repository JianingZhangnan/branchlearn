# Independent Phase 1 validation

These tests exercise the published CLI and filesystem protocol, without importing
the implementation or modifying feature sources. All fixture text is invented.
Real conversations, screenshots, backups, and local evidence must stay outside Git.

Build a release binary, then run (Python 3.10+, standard library only):

```powershell
$env:BRANCHLEARN_BIN = 'D:/path/to/branchlearn.exe'
python -m unittest discover -s tests/validation -p 'test_*.py' -v
```

The concurrent producer API also has independent native error-boundary tests:

```text
cargo test --locked --test producer_contract
```

They verify reader errors/panics, simultaneous session-open failure, preservation
of committed notes, temporary-file cleanup and lock release for the next writer.
They also check fresh/nested directory creation through public commit and full-first
source selection through the public parser.
Run these against the same source head as the CLI build. The independent CI entry
runs both native API and CLI contracts.

The binary can come from another worktree. Missing binaries are an error, never a
passing/skipped acceptance run. Every test uses a temporary config, isolated home,
and disposable vault. Install tests never target the user's real AGY configuration.

`acceptance-matrix.md` tracks specification coverage and required manual evidence.
The real-app checklist is separate from automated results: CLI success does not
establish CUA acceptance. Record exact implementation head, binary SHA-256, command,
exit status, counts, timings, and private evidence location for every release review.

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
