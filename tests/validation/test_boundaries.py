"""Additional fault, routing and Markdown boundary contracts."""
import json
from pathlib import Path

from fixtures import CID, ROOT_TEXT, answer, turn, user
from test_cli_contract import CliContract


class BoundaryContract(CliContract):
    # Inherit harness, but unittest would also inherit all test methods. Separate
    # this class below by excluding inherited tests from its module load suite.
    def test_concat_visible_mode(self):
        self.configure(answer_capture_mode='concat_visible')
        self.import_([user(0, 'start'), answer(1, 'visible interim', [{'name': 'tool'}]), answer(2, 'final visible')])
        self.assertIn('visible interim\n\nfinal visible', self.text('1'))

    def test_cross_block_quote_anchors_after_last_block(self):
        raw = 'Aster paragraph starts here.\n\nBirch paragraph ends here.\n\nCedar untouched tail.'
        self.import_(turn(0, 'start', raw) + turn(2, '@[Quote] explain', 'new answer',
                     ['Aster paragraph starts here.\n\nBirch paragraph ends here.']))
        text = self.text('1')
        self.assertLess(text.index('Birch paragraph ends here.'), text.index('> ↳ '))
        self.assertLess(text.index('> ↳ '), text.index('Cedar untouched tail.'))

    def test_fenced_code_and_list_table_blocks_preserved(self):
        blocks = ['```latex\n\\alpha $literal$\n```',
                  '- Aster first item\n  continuation\n- Birch second item',
                  '| Aster | Birch |\n| :--- | ---: |\n| Cedar | Delta |',
                  '> Aster blockquote\n> Birch continuation']
        for i, raw in enumerate(blocks):
            with self.subTest(block=i):
                self.out = self.vault / str(i)
                self.import_(turn(0, 'start', raw) + turn(2, '@[Quote] explain', 'new answer', [raw]))
                self.assertIn(raw, self.text('1'))
                self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
                self.assertGreater(self.text('1').index('> ↳ '), self.text('1').index(raw) + len(raw) - 1)

    def test_unmatched_quote_falls_back_without_damaging_parent(self):
        self.import_(turn(0, 'start', ROOT_TEXT) + turn(2, '@[Quote] explain', 'new answer', ['unrelated nebula zebra sentinel']))
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertIn('## Branches', self.text('1'))
        self.assertIn(ROOT_TEXT, self.text('1'))

    def test_missing_media_keeps_completed_answer(self):
        self.import_(turn(0, 'start', ROOT_TEXT, media=[{'mime_type': 'image/png', 'uri': str(self.root / 'missing.png')}]))
        self.assertIn(ROOT_TEXT, self.text('1'))

    def test_file_uri_and_extensionless_mime(self):
        source = self.root / '图片 with spaces'
        source.write_bytes(b'fixture-media-unique')
        self.import_(turn(0, 'start', ROOT_TEXT, media=[{'mime_type': 'image/png', 'uri': source.as_uri()}]))
        assets = list((self.out / 'assets').glob('*'))
        self.assertEqual(len(assets), 1)
        self.assertEqual(assets[0].suffix, '.png')
        self.assertEqual(assets[0].read_bytes(), source.read_bytes())

    def test_hook_partial_tail_is_retryable(self):
        entries = turn(0, 'start', ROOT_TEXT)
        self.write(entries)
        with self.transcript.open('a', encoding='utf-8') as f:
            f.write('{"type":')
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 1)
        self.write(entries + turn(2, 'next', 'next answer'))
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 2)

    def test_hook_bad_config_is_fail_open(self):
        self.config.write_text('{broken', encoding='utf-8')
        self.hook()
        self.assertFalse(self.out.exists())

    def test_allowlist_directory_boundary_and_denylist(self):
        allowed = self.root / 'allowed'
        blocked = allowed / 'blocked'
        self.configure(conversation_bindings={}, activation_mode='workspace_allowlist',
                       workspace_allowlist=[str(allowed)], workspace_denylist=[str(blocked)])
        self.write(turn(0, 'start', ROOT_TEXT))
        self.hook(cwd=str(self.root / 'allowed-sibling'), workspacePaths=[])
        self.assertFalse(list(self.vault.rglob('state.json')))
        self.hook(cwd=str(blocked / 'child'), workspacePaths=[str(allowed)])
        self.assertFalse(list(self.vault.rglob('state.json')))
        self.hook(cwd=str(allowed / 'child'), workspacePaths=[])
        self.assertEqual(len(list(self.vault.rglob('state.json'))), 1)

    def test_binding_precedes_workspace_denial(self):
        self.configure(activation_mode='workspace_allowlist', workspace_denylist=[str(self.root)])
        self.write(turn(0, 'start', ROOT_TEXT))
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 1)

    def test_bind_without_import_and_unbind(self):
        self.configure(conversation_bindings={})
        self.run_cli('bind', CID, self.out)
        config = json.loads(self.config.read_text(encoding='utf-8'))
        self.assertIn(CID, config['conversation_bindings'])
        self.run_cli('unbind', CID)
        self.assertNotIn(CID, json.loads(self.config.read_text(encoding='utf-8'))['conversation_bindings'])

    def test_multi_conversation_same_step_keeps_both(self):
        self.import_(turn(0, 'Aster', ROOT_TEXT))
        other = '00000000-0000-4000-8000-000000000002'
        self.transcript = self.home / '.gemini/antigravity/brain' / other / '.system_generated/logs/transcript_full.jsonl'
        self.transcript.parent.mkdir(parents=True)
        self.import_(turn(0, 'Birch', 'unrelated second conversation'))
        self.assertEqual(len(self.state()['nodes']), 2)
        self.assertEqual(set(self.state()['conversations']), {CID, other})

    def test_install_custom_paths_preserves_unrelated_hooks(self):
        hooks = self.home / '.gemini/config/hooks.json'
        hooks.parent.mkdir(parents=True)
        existing = {'independent-hook': {'enabled': True, 'Stop': [{'type': 'command', 'command': 'existing-safe-fixture', 'timeout': 1}]}}
        hooks.write_text(json.dumps(existing), encoding='utf-8')
        plugin = self.home / '.gemini/config/plugins/conversation-tree'
        self.run_cli('install', '--plugin-dir', plugin, '--hooks-file', hooks)
        merged = json.loads(hooks.read_text(encoding='utf-8'))
        self.assertEqual(merged['independent-hook'], existing['independent-hook'])
        self.assertIn('branchlearn', merged)
        self.assertTrue((plugin / 'plugin.json').is_file())


def load_tests(loader, standard_tests, pattern):
    own = [name for name in BoundaryContract.__dict__ if name.startswith('test_')]
    import unittest
    return unittest.TestSuite(BoundaryContract(name) for name in sorted(own))
