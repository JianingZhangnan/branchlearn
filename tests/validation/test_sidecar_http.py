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
        main = plugin.resolve() / 'sidecars/tree/main.mjs'
        self.token = 'independent-synthetic-test-token'
        env = dict(self.env, BRANCHLEARN_BINARY=self.binary,
                   ANTIGRAVITY_LS_ADDRESS='127.0.0.1:1', ANTIGRAVITY_CSRF_TOKEN='synthetic-csrf',
                   ANTIGRAVITY_SIDECAR_UI_TOKEN=self.token, ANTIGRAVITY_SIDECAR_WEB_PORT='0')
        self.server = subprocess.Popen(['node', '--import', Path(os.environ['BRANCHLEARN_SDK_REGISTER']).resolve().as_uri(), str(main)],
                                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True,
                                       encoding='utf-8', cwd=self.root, env=env)
        self.addCleanup(self.stop_server)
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
        for operation in ['tree', 'node', 'rename', 'bind', 'unbind', 'open']:
            with self.subTest(operation=operation):
                status, body, _ = self.request('/api/branch/' + operation, {'conversationId': CID}, authorized=False)
                self.assertEqual(status, 401)
                self.assertNotIn(ROOT_TEXT, body)

    def test_note_routes_reject_get(self):
        for operation in ['tree', 'node', 'rename', 'bind', 'unbind', 'open']:
            with self.subTest(operation=operation):
                status, _, _ = self.request('/api/branch/' + operation, method='GET')
                self.assertEqual(status, 405)

    def test_unbound_tree_is_actionable(self):
        self.configure(conversation_bindings={})
        status, body, _ = self.request('/api/branch/tree', {'conversationId': CID})
        self.assertEqual(status, 200)
        result = json.loads(body)
        self.assertFalse(result['bound'])
        self.assertTrue(result['suggestedDir'])

    def test_binding_imports_then_node_preview_is_complete(self):
        self.configure(conversation_bindings={})
        status, body, _ = self.request('/api/branch/bind', {'conversationId': CID, 'targetDir': str(self.out)})
        self.assertEqual(status, 200, body)
        self.assertEqual(len(self.state()['nodes']), 1)
        status, body, _ = self.request('/api/branch/node', {'conversationId': CID, 'nodeId': '1'})
        self.assertEqual(status, 200, body)
        result = json.loads(body)
        self.assertEqual(result['answerPreview'], ROOT_TEXT)
        self.assertIn('synthetic question', result['question'])
        self.assertTrue(result['obsidianUri'].startswith('obsidian://open?'))

    def test_traversal_and_invalid_inputs_return_bounded_errors(self):
        for cid in ['../outside', '', 'a\nsecret', 'x' * 201]:
            status, body, _ = self.request('/api/branch/tree', {'conversationId': cid})
            self.assertEqual(status, 400)
            self.assertLess(len(body), 1500)
            self.assertNotIn(self.token, body)
        for node in ['../outside', '1/2', '0', '1..1']:
            status, body, _ = self.request('/api/branch/node', {'conversationId': CID, 'nodeId': node})
            self.assertEqual(status, 400)

    def test_rename_rejects_invalid_titles_without_mutation(self):
        self.import_(turn(0, 'synthetic question', ROOT_TEXT))
        before = self.note('1').read_bytes()
        for title in ['../outside', '<script>', 'bad|link', 'trailing.', 'bad\nline']:
            status, body, _ = self.request('/api/branch/rename', {'conversationId': CID, 'nodeId': '1', 'title': title})
            self.assertEqual(status, 400, body)
            self.assertEqual(self.note('1').read_bytes(), before)

    def test_obsidian_uri_preserves_spaces_in_renamed_note(self):
        self.import_(turn(0, 'synthetic question', ROOT_TEXT))
        self.run_cli('rename', self.out, '1', '中文 title+&')
        status, body, _ = self.request('/api/branch/node', {'conversationId': CID, 'nodeId': '1'})
        self.assertEqual(status, 200, body)
        uri = json.loads(body)['obsidianUri']
        raw = dict(pair.split('=', 1) for pair in urlsplit(uri).query.split('&'))
        # Obsidian's actual URI handler decodes percent escapes, but treats '+'
        # as a literal filename character. Verified in the real installed app.
        self.assertEqual(unquote(raw['file']), 'topic/1 中文 title+&.md')
        self.assertEqual(unquote(raw['vault']), self.vault.name)

    def test_obsidian_vault_uses_nearest_marker_without_matching_config(self):
        self.import_(turn(0, 'synthetic question', ROOT_TEXT))
        (self.vault / '.obsidian').mkdir()
        for configured in ['', str(self.root / 'unrelated-vault')]:
            with self.subTest(configured=bool(configured)):
                self.configure(vault_root=configured, conversation_bindings={CID: str(self.out)})
                status, body, _ = self.request('/api/branch/node', {'conversationId': CID, 'nodeId': '1'})
                self.assertEqual(status, 200, body)
                query = parse_qs(urlsplit(json.loads(body)['obsidianUri']).query)
                self.assertEqual(query['vault'], [self.vault.name])
                self.assertEqual(query['file'], ['topic/1.md'])

    def test_static_resources_have_correct_mime_and_loadable_payloads(self):
        for route, mime in [('/', 'text/html'), ('/app.js', 'application/javascript'),
                            ('/graph.js', 'application/javascript'), ('/layout.js', 'application/javascript'),
                            ('/styles.css', 'text/css'), ('/preload.js', 'application/javascript')]:
            status, body, headers = self.request(route, method='GET', authorized=False)
            self.assertEqual(status, 200)
            self.assertTrue(headers['Content-Type'].startswith(mime))
            self.assertTrue(body)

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
