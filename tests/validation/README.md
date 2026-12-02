# Independent Phase 1 validation

These tests exercise the published CLI and filesystem protocol, without importing
the implementation or modifying feature sources. All fixture text is invented.
Real conversations, screenshots, backups, and local evidence must stay outside Git.

Build a release binary, then run (Python 3.10+, standard library only):

```powershell
$env:BRANCHLEARN_BIN = 'D:/path/to/branchlearn.exe'
python -m unittest discover -s tests/validation -p 'test_*.py' -v
```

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
media separately. It does not certify quote placement: manually inspect every source
edge and formula anchor. Timing reports separate successful new turns from no-op
Hooks and include native process startup; uncontrolled OS caches are disclosed.
