"""Additional fault, routing and Markdown boundary contracts."""
import json
import hashlib
import os
from pathlib import Path
import time

from fixtures import CID, ROOT_TEXT, OTHER_TEXT, answer, turn, user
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

    def test_long_exact_quote_spanning_eight_blocks(self):
        paragraphs = ['Section %d carries distinct mathematical evidence %d.' % (i, i * 137) for i in range(9)]
        raw = '\n\n'.join(paragraphs)
        quote = '\n\n'.join(paragraphs[:8])
        self.import_(turn(0, 'start', raw) + turn(2, '@[Quote] explain', 'result', [quote]))
        text = self.text('1')
        self.assertIn('> ↳ ', text, 'Long exact quotes must not degrade to fallback')
        self.assertLess(text.index(paragraphs[7]), text.index('> ↳ '))
        self.assertLess(text.index('> ↳ '), text.index(paragraphs[8]))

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

    def test_same_transcript_size_hint_does_not_skip_new_turn(self):
        entries = turn(0, 'source', ROOT_TEXT)
        self.write(entries)
        with self.transcript.open('ab') as stream:
            stream.write(b'\n' * 8192)
        original_size = self.transcript.stat().st_size
        self.hook()
        self.write(entries + turn(2, 'next', OTHER_TEXT))
        with self.transcript.open('ab') as stream:
            stream.write(b'\n' * (original_size - self.transcript.stat().st_size))
        self.assertEqual(self.transcript.stat().st_size, original_size)
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 2)
        self.assertIn(OTHER_TEXT, self.text('2'))

    def test_hook_bad_config_is_fail_open(self):
        self.config.write_text('{broken', encoding='utf-8')
        self.hook()
        self.assertFalse(self.out.exists())

    def test_allowlist_activation_and_denylist_cannot_change_central_destination(self):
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
        paused = json.loads(self.config.read_text(encoding='utf-8'))
        self.assertIn(CID, paused['disabled_conversations'])
        self.assertEqual(paused['conversation_bindings'], config['conversation_bindings'])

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

    def test_install_default_paths_in_isolated_home(self):
        self.run_cli('install')
        hooks = self.home / '.gemini/config/hooks.json'
        self.assertTrue(hooks.is_file())
        self.assertTrue((self.home / '.gemini/config/plugins/conversation-tree/plugin.json').is_file())

    def test_lock_contention_is_bounded_and_retryable(self):
        entries = turn(0, 'Aster', ROOT_TEXT)
        self.import_(entries)
        self.write(entries + turn(2, 'Birch', 'new answer'))
        lock = self.out / '.branchlearn/lock'
        with lock.open('a+b') as f:
            if os.name == 'nt':
                import msvcrt
                f.seek(0)
                msvcrt.locking(f.fileno(), msvcrt.LK_NBLCK, 1)
            else:
                import fcntl
                fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
            start = time.monotonic()
            try:
                self.hook()
                self.assertLess(time.monotonic() - start, 3.5)
                self.assertEqual(len(self.state()['nodes']), 1)
            finally:
                f.seek(0)
                if os.name == 'nt':
                    msvcrt.locking(f.fileno(), msvcrt.LK_UNLCK, 1)
                else:
                    fcntl.flock(f, fcntl.LOCK_UN)
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 2)

    def test_workspace_config_cannot_override_explicit_or_global_archive_routing(self):
        self.write(turn(0, 'Aster', ROOT_TEXT))
        local = self.root / '.branchlearn.json'
        data = json.loads(self.config.read_text(encoding='utf-8'))
        data['conversation_bindings'][CID] = 'local-topic'
        local.write_text(json.dumps(data), encoding='utf-8')
        global_config = self.home / '.branchlearn/config.json'
        global_config.parent.mkdir(parents=True, exist_ok=True)
        data['conversation_bindings'][CID] = 'global-topic'
        global_config.write_text(json.dumps(data), encoding='utf-8')
        self.hook()
        self.assertTrue(self.out.is_dir())
        self.assertFalse((self.vault / 'local-topic').exists())
        del self.env['BRANCHLEARN_CONFIG']
        self.hook()
        self.assertFalse((self.vault / 'local-topic').exists())
        self.assertTrue((self.vault / 'global-topic').is_dir())
        local.unlink()
        self.hook()
        self.assertTrue((self.vault / 'global-topic').is_dir())

    def test_config_path_environment_expansion(self):
        self.env['BRANCHLEARN_TEST_VAULT'] = str(self.vault)
        self.configure(archive_root='${BRANCHLEARN_TEST_VAULT}', vault_root=str(self.root / 'unused-project-vault'))
        self.write(turn(0, 'Aster', ROOT_TEXT))
        self.hook()
        self.assertEqual(len(self.state()['nodes']), 1)

    def test_inline_anchor_layout_preserves_math(self):
        self.configure(display_anchor_layout='inline')
        entries = turn(0, 'start', ROOT_TEXT)
        for step in (2, 4, 6):
            entries += turn(step, '@[Quote] explain', 'result ' + str(step), ['Aster group'])
        self.import_(entries)
        self.assertEqual(self.text('1').count('> ↳ '), 1)
        self.assertIn(' · [[1.2', self.text('1'))
        self.assertIn(' · [[1.3', self.text('1'))
        self.assertIn('$$\\pi(s(g)s(h)) = gh = \\pi(s(gh))$$', self.text('1'))

    def test_spec_vector_formula_quote(self):
        raw = '$$\\|R(u)\\vec{x}\\|^2 = -\\det\\big((R(u)\\vec{x})\\cdot\\vec{\\sigma}\\big)$$'
        self.import_(turn(0, 'start', raw) + turn(2, '@[Quote] explain', 'result', ['∥R(u)x∥2=−det((R(u)x)⋅σ)']))
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertIn(raw, self.text('1'))
        self.assertIn('> ↳ ', self.text('1'), 'Spec 02 mandatory vector formula must match its block, not fall back')
        self.assertLess(self.text('1').index(raw), self.text('1').index('> ↳ '))

    def test_question_heading_cannot_become_source_answer(self):
        question = 'A user quotes this heading:\n\n## Answer\n\nQuestion-only zebra sentinel.'
        self.import_(turn(0, question, ROOT_TEXT) + turn(2, 'new root', 'Birch answer is unrelated.') +
                     turn(4, '@[Quote] why', 'result', ['Question-only zebra sentinel.']))
        self.assertEqual(self.state()['nodes']['2.1']['parent_ids'], ['2'])
        self.assertIn('## Branches', self.text('2'))

    def test_duplicate_disk_identity_rejects_without_overwriting_notes(self):
        self.import_(turn(0, 'start', ROOT_TEXT))
        original = self.note('1').read_bytes()
        duplicate = self.out / '1 duplicate.md'
        duplicate.write_text('USER-OWNED-DUPLICATE', encoding='utf-8')
        result = self.run_cli('sync', self.out, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual((self.out / '1.md').read_bytes(), original)
        self.assertEqual(duplicate.read_text(encoding='utf-8'), 'USER-OWNED-DUPLICATE')

    def test_case_only_title_rename_works_across_platforms(self):
        self.import_(turn(0, 'start', ROOT_TEXT))
        self.run_cli('rename', self.out, '1', 'topic')
        self.run_cli('rename', self.out, '1', 'Topic')
        self.assertEqual(self.note('1').stem, '1 Topic')
        self.assertIn('[[1 Topic', (self.out / '_index.md').read_text(encoding='utf-8'))

    def test_rename_preserves_literal_code_and_math_links(self):
        protected = ['`[[1]]`', '``code ` [[1]]``',
                     '```text\n[[1]]\n```', '$x+[[1]]$', '$$y+[[1]]$$']
        raw = '\n\n'.join(protected) + '\n\nActual link [[1|source]].'
        self.import_(turn(0, 'source', ROOT_TEXT) + turn(2, 'literal examples', raw))
        self.run_cli('rename', self.out, '1', 'Renamed')
        rewritten = self.text('2')
        for literal in protected:
            self.assertIn(literal, rewritten)
        self.assertIn('Actual link [[1 Renamed|source]].', rewritten)

    def test_rename_rejects_separately_listed_hardlink_without_data_loss(self):
        self.import_(turn(0, 'source', ROOT_TEXT))
        original = self.note('1')
        alias = self.out / '1 occupied.md'
        os.link(original, alias)
        before = original.read_bytes()
        result = self.run_cli('rename', self.out, '1', 'occupied', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(original.read_bytes(), before)
        self.assertEqual(alias.read_bytes(), before)

    def _interrupted_case_rename(self):
        self.import_(turn(0, 'source', ROOT_TEXT))
        self.run_cli('rename', self.out, '1', 'topic')
        original = self.note('1').read_bytes()
        state = self.state()
        state['filenames']['1'] = '1 Topic'
        via = self.out / '.branchlearn-rename-fixture'
        self.note('1').rename(via)
        index = (self.out / '_index.md').read_text(encoding='utf-8')
        journal = self.out / '.branchlearn/transaction.json'
        journal.write_text(json.dumps({
            'writes': {'1 Topic.md': original.decode('utf-8'),
                       '_index.md': index.replace('1 topic', '1 Topic'),
                       '.branchlearn/state.json': json.dumps(state)},
            'removes': [],
            'renames': [{'from': '1 topic.md', 'to': '1 Topic.md',
                         'via': via.name,
                         'original_sha256': hashlib.sha256(original).hexdigest()}],
        }), encoding='utf-8')
        return original, via, journal

    def test_interrupted_case_rename_recovers_requested_spelling(self):
        original, via, journal = self._interrupted_case_rename()
        self.run_cli('sync', self.out)
        self.assertEqual(self.note('1').stem, '1 Topic')
        self.assertEqual(self.note('1').read_bytes(), original)
        self.assertIn('[[1 Topic', (self.out / '_index.md').read_text(encoding='utf-8'))
        self.assertFalse(via.exists())
        self.assertFalse(journal.exists())

    def test_interrupted_case_rename_preserves_modified_recovery_file(self):
        _, via, journal = self._interrupted_case_rename()
        edited = b'USER EDIT AFTER INTERRUPTION'
        via.write_bytes(edited)
        state_before = (self.out / '.branchlearn/state.json').read_bytes()
        result = self.run_cli('sync', self.out, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(via.read_bytes(), edited)
        self.assertEqual((self.out / '.branchlearn/state.json').read_bytes(), state_before)
        self.assertTrue(journal.exists())

    def test_recovery_journal_rejects_parent_directory_write(self):
        self.import_(turn(0, 'start', ROOT_TEXT))
        outside = self.out.parent / 'outside.md'
        journal = self.out / '.branchlearn/transaction.json'
        journal.write_text(json.dumps({'writes': {'../outside.md': 'escape'}, 'removes': []}), encoding='utf-8')
        self.hook()
        self.assertFalse(outside.exists())
        self.assertIn(ROOT_TEXT, self.text('1'))

    def test_partial_publication_recovers_all_nodes_without_duplicate_anchors(self):
        entries = turn(0, 'Aster', ROOT_TEXT) + turn(2, 'Cedar', OTHER_TEXT)
        self.import_(entries)
        entries += turn(4, '@[Quote] @[Quote] combine', 'Combined result',
                        ['Aster group has an identity element.', OTHER_TEXT])
        self.write(entries)
        # A directory where the index must publish deterministically fails an
        # atomic replacement after the journal and parent-note writes. It avoids
        # a timing-dependent kill race and never touches real user data.
        obstruction = self.out / '_index.md'
        obstruction.rename(self.out / '_index.before.md')
        obstruction.mkdir()
        result = self.run_cli('sync', self.out, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertTrue(obstruction.is_dir())
        self.assertTrue((self.out / '.branchlearn/transaction.json').is_file())
        self.assertEqual(len(self.state()['nodes']), 2, 'State cursor must publish last')
        obstruction.rmdir()
        self.run_cli('sync', self.out)
        self.assertEqual(len(self.state()['nodes']), 3)
        self.assertFalse((self.out / '.branchlearn/transaction.json').exists())
        self.assertEqual(self.text('1').count('> ↳ '), 1)
        self.assertEqual(self.text('2').count('> ↳ '), 1)
        self.assertIn('Combined result', self.text('3'))
        before = self.text('1')
        self.run_cli('sync', self.out)
        self.assertEqual(self.text('1'), before)

    def test_hook_error_log_rotates_at_one_megabyte(self):
        log = self.home / '.branchlearn/hook.log'
        log.parent.mkdir(parents=True, exist_ok=True)
        log.write_bytes(b'x' * (1_048_576 + 1))
        result = self.run_cli('hook', stdin='{')
        self.assertEqual(result.stdout.strip(), '{}')
        self.assertEqual(log.with_name('hook.log.1').stat().st_size, 1_048_576 + 1)
        self.assertLess(log.stat().st_size, 5000)


def load_tests(loader, standard_tests, pattern):
    own = [name for name in loader.getTestCaseNames(BoundaryContract)
           if name in BoundaryContract.__dict__]
    import unittest
    return unittest.TestSuite(BoundaryContract(name) for name in sorted(own))
