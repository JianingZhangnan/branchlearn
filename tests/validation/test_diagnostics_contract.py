"""Diagnostic integrity checks; HTTP fixtures never certify real renderer paint."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
import unittest

from fixtures import CID, ROOT_TEXT, turn
from test_cli_contract import CliContract
from test_sidecar_http import SidecarHttp


class NativeDiagnostics(CliContract):
    def test_commit_metadata_is_opt_in_and_matches_published_bytes(self):
        self.env.pop('BRANCHLEARN_DIAGNOSTICS', None)
        ordinary = json.loads(self.import_(turn(0, 'fixture', ROOT_TEXT)).stdout)
        self.assertNotIn('diagnosticCommit', ordinary)
        self.env['BRANCHLEARN_DIAGNOSTICS'] = '1'
        before = time.time_ns() / 1_000_000
        result = json.loads(self.run_cli('rename', self.out, '1', 'Diagnostic fixture').stdout)
        after = time.time_ns() / 1_000_000
        commit = result['diagnosticCommit']
        self.assertRegex(commit['commitId'], r'^[a-f0-9]{64}$')
        self.assertGreaterEqual(commit['completedEpochMs'], before)
        self.assertLessEqual(commit['completedEpochMs'], after)
        self.assertEqual(commit['stateVersion'], hashlib.sha256(
            (self.out / '.branchlearn/state.json').read_bytes()).hexdigest())
        self.assertEqual(commit['nodeVersions']['1'], hashlib.sha256(self.note('1').read_bytes()).hexdigest())
        self.assertFalse((self.out / '.branchlearn/transaction.json').exists())

    def test_opt_in_hook_keeps_empty_stdout_contract(self):
        self.env['BRANCHLEARN_DIAGNOSTICS'] = '1'
        self.write(turn(0, 'fixture', ROOT_TEXT))
        result = self.hook()
        self.assertEqual(result.stdout.strip(), '{}')
        log = (self.home / '.branchlearn/hook.log').read_text(encoding='utf-8')
        rows = [json.loads(line.split('diagnostic_commit ', 1)[1])
                for line in log.splitlines() if 'diagnostic_commit ' in line]
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]['nodeVersions']['1'], hashlib.sha256(self.note('1').read_bytes()).hexdigest())
        self.assertNotIn(ROOT_TEXT, log)

    def test_recorder_failure_cannot_fail_an_already_committed_rename(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        plugin = Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR',
                                      Path(__file__).resolve().parents[2] / 'agy-plugin'))
        module = (plugin / 'sidecars/tree/branch_service.mjs').resolve().as_uri()
        script = """
const {BranchTreeService} = await import(process.argv[1]);
const service = new BranchTreeService({binary:process.argv[2], uiVersion:'a'.repeat(16)});
let calls = 0;
service.paintDiagnostics.control({action:'start', conversationId:process.argv[3], nodeId:'1'});
service.paintDiagnostics.recordCommit = () => {calls++; throw new Error('synthetic recorder fault');};
try {
  await service.rename({conversationId:process.argv[3], nodeId:'1', title:'Recorder survives', workspacePaths:[process.argv[4]]});
  const diagnostic = service.paintDiagnostics.control({action:'read', conversationId:process.argv[3]});
  console.log(JSON.stringify({ok:true,calls,errors:diagnostic.errors}));
} catch (error) {console.log(JSON.stringify({ok:false,calls,error:error.message}));}
finally {service.close();}
"""
        result = subprocess.run(['node', '--input-type=module', '-e', script, module,
                                 self.binary, CID, str(self.root)],
                                cwd=self.root, env=self.env, capture_output=True,
                                text=True, encoding='utf-8', timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        observed = json.loads(result.stdout)
        self.assertEqual(observed['calls'], 1, 'Fault injection must execute')
        self.assertTrue(observed['ok'], observed)
        self.assertIn('native-commit-rejected', [error['code'] for error in observed['errors']])
        self.assertEqual(self.note('1').stem, '1 Recorder survives')


class DiagnosticHttp(SidecarHttp):
    def diagnostic(self, action, **data):
        status, body, _ = self.request('/api/branch/diagnostics',
                                       dict(conversationId=CID, action=action, **data))
        return status, json.loads(body)

    def test_diagnostics_require_auth_and_reject_get(self):
        status, _, _ = self.request('/api/branch/diagnostics',
                                    {'conversationId': CID, 'action': 'read'}, authorized=False)
        self.assertEqual(status, 401)
        status, _, _ = self.request('/api/branch/diagnostics', method='GET')
        self.assertEqual(status, 405)

    def test_navigation_pause_requires_bound_existing_source_and_auth(self):
        payload = dict(conversationId=CID, action='navigation-pause', nodeId='1', durationMs=1000)
        status, _, _ = self.request('/api/branch/diagnostics', payload, authorized=False)
        self.assertEqual(status, 401)
        status, _ = self.diagnostic('navigation-pause', nodeId='1', durationMs=1000)
        self.assertEqual(status, 400, 'An unbound source cannot arm a native operation')
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        status, _ = self.diagnostic('navigation-pause', nodeId='999', durationMs=1000)
        self.assertEqual(status, 400)
        status, result = self.diagnostic('navigation-pause', nodeId='1', durationMs=1000)
        self.assertEqual(status, 200)
        self.assertTrue(result['enabled'])
        self.assertTrue(result['once'])
        status, disabled = self.diagnostic('navigation-pause', durationMs=0)
        self.assertEqual(status, 200)
        self.assertFalse(disabled['enabled'])

    def test_navigation_pause_invalid_duration_does_not_mutate_archive(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        before = {str(p.relative_to(self.out)): hashlib.sha256(p.read_bytes()).hexdigest()
                  for p in self.out.rglob('*') if p.is_file()}
        for duration in [-1, 10001, 0.5, '1000', None]:
            with self.subTest(duration=duration):
                status, _ = self.diagnostic('navigation-pause', nodeId='1', durationMs=duration)
                self.assertEqual(status, 400)
        status, _ = self.diagnostic('stop')
        self.assertEqual(status, 200)
        after = {str(p.relative_to(self.out)): hashlib.sha256(p.read_bytes()).hexdigest()
                 for p in self.out.rglob('*') if p.is_file()}
        self.assertEqual(after, before)

    def test_default_off_and_stop_remove_tree_observations(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        status, result = self.diagnostic('read')
        self.assertEqual(status, 200)
        self.assertFalse(result['enabled'])
        self.assertEqual(result['records'], [])
        _, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertNotIn('diagnostics', json.loads(body))
        status, active = self.diagnostic('start', nodeId='1')
        self.assertEqual(status, 200)
        self.assertTrue(active['enabled'])
        _, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(json.loads(body)['diagnostics']['runId'], active['runId'])
        self.diagnostic('stop')
        journal = self.out / '.branchlearn/transaction.json'
        journal.write_text('{}', encoding='utf-8')
        try:
            # An in-flight writer selects the server's cached snapshot path.
            _, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
            cached = json.loads(body)
            self.assertNotIn('diagnostics', cached)
            self.assertTrue(all('diagnosticVersion' not in node for node in cached['nodes']))
            status, _ = self.diagnostic('start', nodeId='1')
            self.assertEqual(status, 400, 'A cached observation from an old run cannot pin the new baseline')
        finally:
            journal.unlink()

    def test_invalid_ttl_and_expiry_cannot_accept_reports(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        for ttl in [0, -1, 999, 300001, 1.5]:
            with self.subTest(ttl=ttl):
                status, _ = self.diagnostic('start', nodeId='1', durationMs=ttl)
                self.assertEqual(status, 400)
        status, active = self.diagnostic('start', nodeId='1', durationMs=1000)
        self.assertEqual(status, 200)
        time.sleep(1.05)
        status, _ = self.diagnostic('report', runId=active['runId'], observationId='expired', frame={})
        self.assertEqual(status, 400)
        _, result = self.diagnostic('read')
        self.assertFalse(result['enabled'])
        self.assertEqual(result['records'], [])

    def test_new_run_rejects_old_renderer_run(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        _, first = self.diagnostic('start', nodeId='1')
        _, second = self.diagnostic('start', nodeId='1')
        self.assertNotEqual(first['runId'], second['runId'])
        status, result = self.diagnostic('report', runId=first['runId'], observationId='old', frame={})
        self.assertEqual(status, 400)
        self.assertNotIn(self.token, json.dumps(result))

    def test_old_bundle_http_and_stale_title_never_qualify(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        _, active = self.diagnostic('start', nodeId='1')
        status, body, _ = self.request('/api/branch/rename',
                                       {'conversationId': CID, 'nodeId': '1', 'title': 'Diagnostic fixture'})
        self.assertEqual(status, 200, body)
        status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(status, 200)
        tree = json.loads(body)
        observation = tree['diagnostics']
        node = next(node for node in tree['nodes'] if node['id'] == '1')
        node['diagnosticNode'] = dict(version=node['diagnosticVersion'], stateVersion=observation['stateVersion'])

        def stamp(text):
            value = 2166136261
            units = text.encode('utf-16-le')
            for i in range(0, len(units), 2):
                value = ((value ^ int.from_bytes(units[i:i + 2], 'little')) * 16777619) & 0xffffffff
            return f'{len(units) // 2}:{value:08x}'

        snapshot = dict(visibility='visible', graphVersion=observation['treeVersion'],
                        card=dict(id='1', version=node['diagnosticNode']['version'],
                                  titleStamp=stamp(node['title']), visible=True),
                        detail=dict(id='1', version=node['diagnosticNode']['version'],
                                    stateVersion=node['diagnosticNode']['stateVersion'],
                                    observationId=observation['observationId'],
                                    titleStamp=stamp(node['title']), visible=True))
        now = time.time_ns() / 1_000_000
        frame = dict(rendererId='synthetic-not-real-host-evidence', uiVersion=tree['uiVersion'],
                     protocol='plugin:', path=f"/ui/{tree['uiVersion']}/", visibility='visible',
                     currentObservationId=observation['observationId'], domUpdatedEpochMs=now - 2,
                     raf1EpochMs=now - 1, raf2EpochMs=now, performanceEpochMs=now,
                     timeOrigin=now - 100, raf1Time=99, raf2Time=100,
                     first=snapshot, second=snapshot)
        cases = [
            (dict(uiVersion='0' * 16, path='/ui/' + '0' * 16 + '/'), 'host-or-bundle-mismatch'),
            (dict(protocol='http:'), 'host-or-bundle-mismatch'),
            (dict(currentObservationId='superseded'), 'superseded-observation'),
            (dict(visibility='hidden'), 'document-hidden'),
            (dict(first={**snapshot, 'detail': {**snapshot['detail'], 'version': '0' * 64}}), 'detail-mismatch'),
        ]
        for changes, reason in cases:
            with self.subTest(reason=reason, changes=list(changes)):
                status, _ = self.diagnostic('report', runId=active['runId'],
                                             observationId=observation['observationId'], frame={**frame, **changes})
                self.assertEqual(status, 200)
                _, read = self.diagnostic('read')
                evaluation = read['records'][-1]['evaluation']
                self.assertFalse(evaluation['eligible'])
                self.assertFalse(evaluation['within500ms'])
                self.assertIn(reason, evaluation['reasons'])

    def test_report_size_is_bounded_and_old_observation_rejected(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        _, active = self.diagnostic('start', nodeId='1')
        _, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        observation = json.loads(body)['diagnostics']['observationId']
        now = time.time_ns() / 1_000_000
        frame = dict(rendererId='synthetic', **{key: now for key in
                     ['domUpdatedEpochMs', 'raf1EpochMs', 'raf2EpochMs', 'performanceEpochMs',
                      'timeOrigin', 'raf1Time', 'raf2Time']})
        for identifier, value in [(observation, {**frame, 'payload': 'x' * 9000}), ('unknown', frame)]:
            status, _ = self.diagnostic('report', runId=active['runId'],
                                         observationId=identifier, frame=value)
            self.assertEqual(status, 400)
        _, result = self.diagnostic('read')
        self.assertEqual(result['records'], [])


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(cls(name) for cls in [NativeDiagnostics, DiagnosticHttp]
                              for name in loader.getTestCaseNames(cls) if name in cls.__dict__)
