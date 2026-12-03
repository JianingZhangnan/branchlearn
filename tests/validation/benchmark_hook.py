"""Measure native release cold-process Hook wall time on invented records."""
import argparse
from contextlib import ExitStack
from datetime import datetime, timezone
import hashlib
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

from fixtures import CID, encode, turn


def summarize(samples):
    ordered = sorted(samples)
    return dict(n=len(samples), mean_ms=statistics.mean(samples), median_ms=statistics.median(samples),
                p95_ms=ordered[min(len(ordered) - 1, int(len(ordered) * .95))], max_ms=max(samples))


def benchmark(binary, count, temp_parent=None, vault_parent=None):
    started_utc = datetime.now(timezone.utc).isoformat()
    with tempfile.TemporaryDirectory(prefix='branchlearn-benchmark-', dir=temp_parent) as tmp, ExitStack() as extra:
        root = Path(tmp)
        home = root / 'home'
        home.mkdir()
        vault = root / 'vault'
        if vault_parent:
            vault = Path(extra.enter_context(tempfile.TemporaryDirectory(
                prefix='branchlearn-benchmark-output-', dir=vault_parent))) / 'vault'
        out = vault / 'topic'
        transcript = home / '.gemini/antigravity/brain' / CID / '.system_generated/logs/transcript_full.jsonl'
        transcript.parent.mkdir(parents=True)
        compact = transcript.with_name('transcript.jsonl')
        compact.write_text('', encoding='utf-8')
        config = root / 'config.json'
        config.write_text(json.dumps(dict(enabled=True, archive_root=str(vault), vault_root=str(vault), activation_mode='bound_only',
                                          conversation_bindings={CID: 'topic'})), encoding='utf-8')
        env = dict(os.environ, HOME=str(home), USERPROFILE=str(home), BRANCHLEARN_CONFIG=str(config),
                   BRANCHLEARN_HOME=str(home / '.branchlearn'), BRANCHLEARN_AGY_HOME=str(home / '.gemini/antigravity'))
        payload = json.dumps(dict(conversationId=CID, transcriptPath=str(compact), cwd=str(root),
                                  workspacePaths=[str(root)], hookEventName='Stop', terminationReason='NO_TOOL_CALL'))
        entries, successful, no_op = [], [], []

        def invoke():
            start = time.perf_counter_ns()
            result = subprocess.run([str(binary), 'hook'], input=payload, encoding='utf-8', text=True,
                                    capture_output=True, cwd=root, env=env, timeout=10)
            duration = (time.perf_counter_ns() - start) / 1_000_000
            if result.returncode or result.stdout.strip() != '{}':
                raise RuntimeError('Hook contract failed during benchmark: ' + result.stderr)
            return duration

        for i in range(count):
            entries += turn(i * 2, 'Synthetic question ' + str(i),
                            ('A synthetic visible paragraph with $x^2$ and context.\n\n' * 12) + str(i))
            transcript.write_text(encode(entries), encoding='utf-8')
            successful.append(invoke())
            state = json.loads((out / '.branchlearn/state.json').read_text(encoding='utf-8'))
            if len(state['nodes']) != i + 1:
                raise RuntimeError('Measured process did not archive the new turn')
            no_op.append(invoke())
        return dict(binary_sha256=hashlib.sha256(binary.read_bytes()).hexdigest(),
                    started_utc=started_utc, completed_utc=datetime.now(timezone.utc).isoformat(),
                    storage=dict(system_temp=tempfile.gettempdir(), fixture_root=str(root.resolve()),
                                 transcript=str(transcript.resolve()), output=str(out.resolve()),
                                 explicit_temp_parent=str(temp_parent) if temp_parent else None,
                                 explicit_vault_parent=str(vault_parent) if vault_parent else None,
                                 fixture_cleanup='Synthetic fixture removed after measurement; no cache purge.'),
                    measurement='Parent wall clock around each newly spawned process, including stdin/stdout and durable-write completion; OS caches uncontrolled.',
                    transcript_bytes=transcript.stat().st_size, final_nodes=count,
                    successful_new_turn_samples_ms=successful, idempotent_no_op_samples_ms=no_op,
                    successful_new_turn=summarize(successful), idempotent_no_op=summarize(no_op),
                    target_mean_ms=15, passed=statistics.mean(successful) < 15)


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--binary', required=True, type=Path)
    p.add_argument('--count', type=int, default=30)
    p.add_argument('--report', required=True, type=Path)
    p.add_argument('--temp-parent', type=Path, help='Existing private parent for the synthetic fixture; default: system TEMP')
    p.add_argument('--vault-parent', type=Path, help='Optional separate private parent for output; source/config remain in fixture root')
    args = p.parse_args()
    if args.count < 5:
        p.error('--count must be at least five')
    if args.temp_parent and not args.temp_parent.is_dir():
        p.error('--temp-parent must be an existing directory')
    if args.vault_parent and not args.vault_parent.is_dir():
        p.error('--vault-parent must be an existing directory')
    result = benchmark(args.binary.resolve(), args.count,
                       args.temp_parent.resolve() if args.temp_parent else None,
                       args.vault_parent.resolve() if args.vault_parent else None)
    args.report.parent.mkdir(parents=True, exist_ok=True)
    args.report.write_text(json.dumps(result, indent=2), encoding='utf-8')
    print(json.dumps(result, indent=2))
    raise SystemExit(0 if result['passed'] else 1)
