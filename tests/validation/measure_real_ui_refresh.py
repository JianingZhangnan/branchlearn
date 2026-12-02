"""Collect opt-in timing from an already-open REAL AGY renderer.

The private access JSON supplies base, token, conversationId, sessionDir, nodeId,
originalTitle, temporaryTitle and binary. Establish real-host adoption with CUA
before running. This sends no learning/model prompt. Never use its output as a
replacement for real-host adoption evidence.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import time
from urllib.request import Request, urlopen
from urllib.parse import urlsplit


def snapshot(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob('*') if p.is_file() and (p.suffix == '.md' or p.parent.name == 'assets')}


def collect(access, report_path, release_file=None):
    base = access['base']
    url = urlsplit(base)
    if url.scheme != 'http' or url.hostname != '127.0.0.1' or url.query or url.path:
        raise ValueError('Expected the actual local Sidecar base URL')
    session = Path(access['sessionDir'])
    state = json.loads((session / '.branchlearn/state.json').read_text(encoding='utf-8'))
    expected_stem = access['nodeId'] + (' ' + access['originalTitle'] if access['originalTitle'] else '')
    if state['filenames'][access['nodeId']] != expected_stem:
        raise ValueError('Original title differs from the current managed filename')
    backup = report_path.parent / (report_path.stem + '-before')
    shutil.copytree(session, backup)
    before = snapshot(session)
    report = dict(measurement='Real AGY renderer DOM/double-rAF correlated with one native rename',
                  real_host_adoption_evidence=access.get('adoptionEvidence'),
                  base=base, node_id=access['nodeId'], before_hashes=before,
                  backup=str(backup),
                  source_commit_definition='Publication is within native invocation start and successful durable completion. Invocation-start delta is conservative and includes process/write overhead.',
                  clock_definition='Same-machine UTC epoch. Retain Date.now, renderer performance epoch, server epoch, and native epoch; never subtract unrelated monotonic clocks.')

    def save():
        report_path.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding='utf-8')

    def api(action, **data):
        request = Request(base + '/api/branch/diagnostics', method='POST',
                          data=json.dumps(dict(conversationId=access['conversationId'], action=action, **data)).encode(),
                          headers={'Content-Type': 'application/json', 'x-sidecar-token': access['token']})
        start = time.time_ns() / 1_000_000
        with urlopen(request, timeout=10) as response:
            result = json.load(response)
        end = time.time_ns() / 1_000_000
        if 'serverEpochMs' in result:
            report.setdefault('clock_checks', []).append(dict(client_before_ms=start, client_after_ms=end,
                                                               server_ms=result['serverEpochMs']))
        return result

    def rename(title, diagnostic):
        env = dict(os.environ, BRANCHLEARN_DIAGNOSTICS='1' if diagnostic else '0')
        start_epoch = time.time_ns() / 1_000_000
        start_counter = time.perf_counter_ns()
        result = subprocess.run([access['binary'], 'rename', str(session), access['nodeId'], title],
                                env=env, text=True, encoding='utf-8', capture_output=True,
                                timeout=15, creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
        end_counter = time.perf_counter_ns()
        end_epoch = time.time_ns() / 1_000_000
        if result.returncode:
            raise RuntimeError('Native rename failed: ' + result.stderr[:1000])
        return dict(invocation_start_epoch_ms=start_epoch, invocation_end_epoch_ms=end_epoch,
                    process_wall_ms=(end_counter - start_counter) / 1_000_000,
                    output=json.loads(result.stdout))

    active = False
    attempted = False
    try:
        report['start'] = api('start', nodeId=access['nodeId'], durationMs=60000)
        active = True
        # Baseline collection is outside the measured interval; no poll-phase targeting.
        time.sleep(1)
        report['baseline'] = api('read')
        baseline_renderers = {row['frame']['rendererId'] for row in report['baseline']['records']
                              if set(row['evaluation']['reasons']) <= {'awaiting-commit', 'baseline-frame'}
                              and row['frame'].get('hasFocus')}
        report['baseline_renderer_ids'] = sorted(baseline_renderers)
        if not baseline_renderers:
            report['gate_status'] = 'baseline-not-visible-or-matching'
            save()
            return report
        attempted = True
        mutation = rename(access['temporaryTitle'], True)
        report['mutation'] = mutation
        commit = mutation['output']['diagnosticCommit']
        report['commit_registration'] = api('commit', commit=commit)
        deadline = time.monotonic() + 8
        while True:
            observed = api('read')
            matching = [r for r in observed['records'] if r['evaluation']['commitId'] == commit['commitId']
                        and r['frame']['rendererId'] in baseline_renderers]
            report['observed'] = observed
            report['first_eligible'] = next((r for r in matching if r['evaluation']['eligible']), None)
            if report['first_eligible'] or time.monotonic() >= deadline:
                break
            time.sleep(.05)
        frame = (report['first_eligible'] or {}).get('frame')
        if frame:
            end_epoch = max(frame['raf2EpochMs'], frame['performanceEpochMs'])
            # +1ms covers Date.now quantization. Taking max with actual Date.now
            # avoids understating the upper bound when performance epoch differs.
            upper = end_epoch - mutation['invocation_start_epoch_ms'] + 1
            report['invocation_start_to_render_upper_ms'] = upper
            report['gate_status'] = 'pass' if upper < 500 else 'inconclusive'
        else:
            report['gate_status'] = 'missing-eligible-real-host-frame'
        save()
        if release_file:
            report['awaiting_cua_snapshot'] = True
            save()
            deadline = time.monotonic() + 45
            while not release_file.exists() and time.monotonic() < deadline:
                time.sleep(.05)
    finally:
        if active:
            try:
                report['stopped'] = api('stop')
            except Exception as error:
                report['stop_error'] = str(error)
        if attempted:
            report['restoration'] = rename(access['originalTitle'], False)
            time.sleep(.3)
        report['after_hashes'] = snapshot(session)
        report['note_media_bytes_restored'] = before == report['after_hashes']
        report['awaiting_cua_snapshot'] = False
        save()
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--access-file', type=Path, required=True)
    parser.add_argument('--report', type=Path, required=True)
    parser.add_argument('--release-file', type=Path)
    args = parser.parse_args()
    for output in [args.report, args.access_file]:
        if any((p / '.git').exists() for p in output.resolve().parents):
            parser.error('Access and reports must remain outside Git worktrees')
    result = collect(json.loads(args.access_file.read_text(encoding='utf-8')), args.report, args.release_file)
    print(json.dumps(dict(gate_status=result['gate_status'],
                          upper_ms=result.get('invocation_start_to_render_upper_ms'),
                          restored=result['note_media_bytes_restored'])))
    raise SystemExit(0 if result['gate_status'] == 'pass' and result['note_media_bytes_restored'] else 1)
