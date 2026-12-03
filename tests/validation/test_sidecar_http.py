"""Local integration with the installed AGY SDK and invented conversations.

Enable with BRANCHLEARN_SDK_REGISTER pointing to the SDK's register_loader.js;
BRANCHLEARN_PLUGIN_DIR can point to another worktree's agy-plugin directory.
This starts a separate loopback server; it never drives or reads the real app.
"""
import json
import os
from pathlib import Path
import queue
import re
import shutil
import subprocess
import threading
import time
import unittest
from urllib.error import HTTPError
from urllib.request import Request, urlopen
from urllib.parse import parse_qs, unquote, urlsplit

from fixtures import CID, ROOT_TEXT, dag, turn
from test_cli_contract import CliContract


@unittest.skipUnless(os.environ.get('BRANCHLEARN_SDK_REGISTER'), 'Local installed AGY SDK integration requires BRANCHLEARN_SDK_REGISTER')
class SidecarHttp(CliContract):
    def setUp(self):
        super().setUp()
        self.write(turn(0, 'synthetic question', ROOT_TEXT))
        plugin = Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR', Path(__file__).resolve().parents[2] / 'agy-plugin'))
        self.plugin = self.root / 'source-plugin'
        shutil.copytree(plugin.resolve(), self.plugin)
        self.addCleanup(self.stop_server)
        self.start_server()

    def start_server(self):
        main = self.plugin / 'sidecars/tree/main.mjs'
        self.token = 'independent-synthetic-test-token'
        env = dict(self.env, BRANCHLEARN_BINARY=self.binary,
                   ANTIGRAVITY_LS_ADDRESS='127.0.0.1:1', ANTIGRAVITY_CSRF_TOKEN='synthetic-csrf',
                   ANTIGRAVITY_SIDECAR_UI_TOKEN=self.token, ANTIGRAVITY_SIDECAR_WEB_PORT='0')
        self.server = subprocess.Popen(['node', '--import', Path(os.environ['BRANCHLEARN_SDK_REGISTER']).resolve().as_uri(), str(main)],
                                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                       encoding='utf-8', cwd=self.root, env=env)
        lines = queue.Queue()
        threading.Thread(target=lambda: lines.put(self.server.stdout.readline()), daemon=True).start()
        try:
            line = lines.get(timeout=10)
        except queue.Empty:
            self.fail('Sidecar failed to listen within 10 seconds')
        match = re.search(r'listening on 127\.0\.0\.1:(\d+)', line)
        self.assertIsNotNone(match, line)
        self.base = 'http://127.0.0.1:' + match[1]

    def stop_server(self):
        if self.server.poll() is None:
            self.server.terminate()
        self.server.communicate(timeout=10)

    def request(self, route, data=None, method='POST', authorized=True):
        headers = {'Content-Type': 'application/json'}
        if authorized:
            headers['x-sidecar-token'] = self.token
        req = Request(self.base + route, data=json.dumps(data).encode() if data is not None else None,
                      headers=headers, method=method)
        try:
            response = urlopen(req, timeout=10)
        except HTTPError as error:
            response = error
        with response:
            return response.status, response.read().decode('utf-8'), response.headers

    def test_all_note_routes_require_authentication(self):
        for operation in ['tree', 'rename', 'bind', 'unbind', 'sourceTarget', 'openObsidian']:
            with self.subTest(operation=operation):
                status, body, _ = self.request('/api/branch/' + operation, {'conversationId': CID}, authorized=False)
                self.assertEqual(status, 401)
                self.assertNotIn(ROOT_TEXT, body)

    def test_note_routes_reject_get(self):
        for operation in ['tree', 'rename', 'bind', 'unbind', 'sourceTarget', 'openObsidian']:
            with self.subTest(operation=operation):
                status, _, _ = self.request('/api/branch/' + operation, method='GET')
                self.assertEqual(status, 405)

    def test_paused_tree_is_actionable_without_arbitrary_directory_input(self):
        self.configure(conversation_bindings={}, disabled_conversations=[CID])
        status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(status, 200)
        result = json.loads(body)
        self.assertFalse(result['bound'])
        self.assertNotIn('suggestedDir', result)
        _, html, _ = self.request('/', method='GET', authorized=False)
        for removed in ['id="target"', 'id="question"', 'id="answer"', 'id="reveal"']:
            self.assertNotIn(removed, html)

    def test_obsidian_open_rejects_client_paths_before_dispatch(self):
        for key in ['path', 'filePath', 'uri', 'vault', 'targetDir']:
            status, body, _ = self.request('/api/branch/openObsidian',
                {'conversationId': CID, 'nodeId': '1', key: 'outside-or-injected'})
            self.assertNotEqual(status, 200, body)
            self.assertNotIn(ROOT_TEXT, body)

    def test_unbound_tree_is_read_only_and_cannot_enable_development_chat(self):
        self.configure(conversation_bindings={}, activation_mode='bound_only')
        before = self.config.read_bytes()
        for _ in range(2):
            status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
            self.assertEqual(status, 200)
            self.assertFalse(json.loads(body)['bound'])
        self.assertEqual(self.config.read_bytes(), before)
        self.assertFalse(list(self.vault.rglob('state.json')))

    def test_binding_imports_into_central_archive_and_source_target_contains_no_preview(self):
        self.configure(conversation_bindings={})
        status, body, _ = self.request('/api/branch/bind', {'conversationId': CID})
        self.assertEqual(status, 200, body)
        self.out = Path(json.loads(body)['sessionDir'])
        self.assertTrue(self.out.is_relative_to(self.vault))
        self.assertEqual(len(self.state()['nodes']), 1)
        status, body, _ = self.request('/api/branch/sourceTarget', {'conversationId': CID, 'nodeId': '1'})
        self.assertEqual(status, 200, body)
        result = json.loads(body)
        self.assertEqual(result['sourceConversationId'], CID)
        self.assertEqual(result['userStep'], 0)
        self.assertEqual(result['assistantStep'], 1)
        self.assertTrue(result['mappingVerified'])
        for removed in ['question', 'quotes', 'answerPreview', 'obsidianUri', 'opened']:
            self.assertNotIn(removed, result)
        self.assertNotIn(ROOT_TEXT, body)

    def test_traversal_and_invalid_inputs_return_bounded_errors(self):
        for cid in ['../outside', '', 'a\nsecret', 'x' * 201]:
            status, body, _ = self.request('/api/branch/tree', {'conversationId': cid})
            self.assertEqual(status, 400)
            self.assertLess(len(body), 1500)
            self.assertNotIn(self.token, body)
        for node in ['../outside', '1/2', '0', '1..1']:
            status, body, _ = self.request('/api/branch/sourceTarget', {'conversationId': CID, 'nodeId': node})
            self.assertEqual(status, 400)

    def test_rename_rejects_invalid_titles_without_mutation(self):
        self.import_(turn(0, 'synthetic question', ROOT_TEXT))
        before = self.note('1').read_bytes()
        for title in ['../outside', '<script>', 'bad|link', 'trailing.', 'bad\nline']:
            status, body, _ = self.request('/api/branch/rename', {'conversationId': CID, 'nodeId': '1', 'title': title})
            self.assertEqual(status, 400, body)
            self.assertEqual(self.note('1').read_bytes(), before)

    def test_removed_node_preview_and_open_routes_are_unavailable(self):
        self.import_(turn(0, 'fixture', ROOT_TEXT))
        for operation in ['node', 'open']:
            for method in ['GET', 'POST']:
                status, body, _ = self.request('/api/branch/' + operation,
                                               {'conversationId': CID, 'nodeId': '1'}, method=method)
                self.assertIn(status, [404, 405])
                self.assertNotIn(ROOT_TEXT, body)
        _, script, _ = self.request('/app.js', method='GET', authorized=False)
        for forbidden in ['api("node"', 'api("open"', 'obsidian://', '$("question")', '$("answer")']:
            self.assertNotIn(forbidden, script)
        self.assertIn('sourceTarget', script)

    def test_bind_rejects_arbitrary_target_even_if_inside_central_root(self):
        self.configure(conversation_bindings={})
        config_before = self.config.read_bytes()
        status, _, _ = self.request('/api/branch/bind',
                                    {'conversationId': CID, 'targetDir': str(self.vault / 'arbitrary')})
        self.assertEqual(status, 400)
        self.assertEqual(self.config.read_bytes(), config_before)
        self.assertFalse((self.vault / 'arbitrary').exists())

    def test_static_resources_have_correct_mime_and_loadable_payloads(self):
        for route, mime in [('/', 'text/html'), ('/app.js', 'application/javascript'),
                            ('/graph.js', 'application/javascript'), ('/layout.js', 'application/javascript'),
                            ('/styles.css', 'text/css'), ('/preload.js', 'application/javascript')]:
            status, body, headers = self.request(route, method='GET', authorized=False)
            self.assertEqual(status, 200)
            self.assertTrue(headers['Content-Type'].startswith(mime))
            self.assertTrue(body)

    def test_versioned_bundle_is_immutable_until_restart_and_matches_installer(self):
        status, html, headers = self.request('/', method='GET', authorized=False)
        self.assertEqual(status, 200)
        version = headers.get('X-BranchLearn-UI-Version', '')
        self.assertRegex(version, r'^[a-f0-9]{16}$')
        self.assertIn('no-store', headers.get('Cache-Control', ''))
        self.assertIn('content="' + version + '"', html)
        prefix = '/ui/' + version + '/'
        for name in ['styles.css', 'graph.css', 'layout.js', 'graph.js', 'diagnostics.js', 'app.js']:
            self.assertIn(prefix + name, html)
            status, _, resource_headers = self.request(prefix + name, method='GET', authorized=False)
            self.assertEqual(status, 200)
            self.assertEqual(resource_headers.get('X-BranchLearn-UI-Version'), version)
            self.assertIn('no-store', resource_headers.get('Cache-Control', ''))
        _, css_before, _ = self.request(prefix + 'styles.css', method='GET', authorized=False)
        with (self.plugin / 'sidecars/tree/styles.css').open('a', encoding='utf-8') as stream:
            stream.write('\n/* synthetic upgrade sentinel */\n')
        _, css_running, _ = self.request(prefix + 'styles.css', method='GET', authorized=False)
        self.assertEqual(css_running, css_before, 'Running server must not mix old HTML with new assets')
        self.stop_server()
        self.start_server()
        _, new_html, new_headers = self.request('/', method='GET', authorized=False)
        new_version = new_headers.get('X-BranchLearn-UI-Version', '')
        self.assertRegex(new_version, r'^[a-f0-9]{16}$')
        self.assertNotEqual(new_version, version)
        self.assertIn('/ui/' + new_version + '/app.js', new_html)
        status, _, _ = self.request(prefix + 'styles.css', method='GET', authorized=False)
        self.assertEqual(status, 404, 'Obsolete version paths must not silently serve a different bundle')
        target = self.root / 'installed-plugins/conversation-tree'
        hooks = self.root / 'installed-hooks.json'
        installed = json.loads(self.run_cli('install', '--plugin-dir', target,
                               '--hooks-file', hooks, '--plugin-source', self.plugin).stdout)
        self.assertEqual(installed['uiVersion'], new_version)
        manifest = json.loads((target / 'sidecars/tree/sidecar.json').read_text(encoding='utf-8'))
        self.assertEqual(manifest['ui_config']['views'][0]['path'], '/ui/' + new_version + '/')
        doctor = json.loads(self.run_cli('doctor', '--plugin-dir', target, '--hooks-file', hooks).stdout)
        self.assertTrue(doctor['ok'], doctor)
        self.assertEqual(doctor['installedUiVersion'], new_version)

    def test_tree_preserves_solid_and_merge_edge_semantics(self):
        self.import_(dag())
        status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(status, 200, body)
        result = json.loads(body)
        edges = {(e['source'], e['target'], e['kind']) for e in result['edges']}
        self.assertEqual(edges, {('1', '1.1', 'tree'), ('1.1', '1.1.1', 'tree'),
                                 ('2', '3', 'merge'), ('1.1.1', '3', 'merge')})

    def test_external_rename_is_visible_and_reindexes_within_500ms(self):
        self.import_(turn(0, 'synthetic question', ROOT_TEXT))
        status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(status, 200, body)
        revision = json.loads(body)['revision']
        start = time.monotonic()
        self.note('1').rename(self.out / '1 外部改名.md')
        while time.monotonic() - start < .5:
            status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
            self.assertEqual(status, 200, body)
            result = json.loads(body)
            index = (self.out / '_index.md').read_text(encoding='utf-8')
            if result['nodes'][0]['title'] == '外部改名' and '[[1 外部改名' in index:
                self.assertNotEqual(result['revision'], revision)
                return
            time.sleep(.02)
        self.fail('External rename was not reflected in tree and index within 500ms')


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(SidecarHttp(name) for name in loader.getTestCaseNames(SidecarHttp)
                              if name in SidecarHttp.__dict__)
