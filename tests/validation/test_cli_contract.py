"""Independent black-box specification tests; Python standard library only."""
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import unittest

from fixtures import CID, ROOT_TEXT, CHILD_TEXT, OTHER_TEXT, answer, dag, encode, turn, user


def digest_files(root):
    return {str(p.relative_to(root)): hashlib.sha256(p.read_bytes()).hexdigest()
            for p in root.rglob('*') if p.is_file() and p.suffix in {'.md', '.png', '.jpg'}}


class CliContract(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        candidate = os.environ.get('BRANCHLEARN_BIN') or shutil.which('branchlearn')
        if not candidate or not Path(candidate).is_file():
            raise RuntimeError('Set BRANCHLEARN_BIN to a built native branchlearn binary')
        cls.binary = str(Path(candidate).resolve())

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix='branchlearn-independent-')
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.home = self.root / 'isolated-home'
        self.home.mkdir()
        self.vault = self.root / 'vault 学习 with spaces'
        self.vault.mkdir()
        self.out = self.vault / 'topic'
        self.transcript = self.home / '.gemini' / 'antigravity' / 'brain' / CID / '.system_generated' / 'logs' / 'transcript_full.jsonl'
        self.transcript.parent.mkdir(parents=True)
        self.config = self.root / 'config.json'
        self.env = dict(os.environ, HOME=str(self.home), USERPROFILE=str(self.home),
                        BRANCHLEARN_CONFIG=str(self.config),
                        BRANCHLEARN_HOME=str(self.home / '.branchlearn'),
                        BRANCHLEARN_AGY_HOME=str(self.home / '.gemini/antigravity'))
        self.configure()

    def configure(self, **overrides):
        data = dict(enabled=True, archive_root=str(self.vault), vault_root=str(self.vault), activation_mode='bound_only',
                    conversation_bindings={CID: 'topic'})
        data.update(overrides)
        self.config.write_text(json.dumps(data), encoding='utf-8')

    def run_cli(self, *args, stdin=None, check=True, timeout=15):
        result = subprocess.run([self.binary, *map(str, args)], input=stdin, text=True,
                                encoding='utf-8', capture_output=True, env=self.env,
                                cwd=self.root, timeout=timeout)
        if check:
            self.assertEqual(result.returncode, 0, result.stderr + result.stdout)
        return result

    def write(self, entries):
        self.transcript.write_text(encode(entries), encoding='utf-8')

    def import_(self, entries=None, *options):
        if entries is not None:
            self.write(entries)
        return self.run_cli('import', self.transcript, '--out', self.out, *options)

    def state(self):
        return json.loads((self.out / '.branchlearn/state.json').read_text(encoding='utf-8'))

    def note(self, node_id):
        paths = [p for p in self.out.glob('*.md')
                 if re.match(r'^' + re.escape(node_id) + r'(?:\s|$)', p.stem)]
        self.assertEqual(len(paths), 1, (node_id, paths))
        return paths[0]

    def text(self, node_id):
        return self.note(node_id).read_text(encoding='utf-8')

    def hook(self, **updates):
        data = dict(conversationId=CID, transcriptPath=str(self.transcript.with_name('transcript.jsonl')),
                    workspacePaths=[str(self.root)], cwd=str(self.root), hookEventName='Stop',
                    terminationReason='NO_TOOL_CALL', modelName='synthetic-model')
        data.update(updates)
        if self.transcript.exists() and not self.transcript.with_name('transcript.jsonl').exists():
            self.transcript.with_name('transcript.jsonl').write_text('', encoding='utf-8')
        result = self.run_cli('hook', stdin=json.dumps(data))
        self.assertEqual(result.stdout.strip(), '{}', result.stdout)
        return result

    def test_root_single_nested_and_cross_root_lca(self):
        self.import_(dag())
        nodes = self.state()['nodes']
        self.assertEqual(set(nodes), {'1', '1.1', '1.1.1', '2', '3'})
        self.assertEqual(nodes['3']['mount_parent'], '')
        self.assertEqual(set(nodes['3']['parent_ids']), {'2', '1.1.1'})
        for parent in ['2', '1.1.1']:
            self.assertIn('[[3', self.text(parent))
        self.assertIn('-.->', (self.out / '_index.md').read_text(encoding='utf-8'))

    def test_same_subtree_lca(self):
        entries = turn(0, 'Aster', ROOT_TEXT)
        entries += turn(2, '@[Quote] Birch', CHILD_TEXT, ['Aster group'])
        entries += turn(4, '@[Quote] Cedar', OTHER_TEXT, ['Aster group'])
        entries += turn(6, '@[Quote] @[Quote] Join', 'joined', [CHILD_TEXT, OTHER_TEXT])
        self.import_(entries)
        self.assertEqual(self.state()['nodes']['1.3']['mount_parent'], '1')
        self.assertEqual(set(self.state()['nodes']['1.3']['parent_ids']), {'1.1', '1.2'})

    def test_first_and_last_quote_policies(self):
        for policy, expected in [('first_quote', '2.1'), ('last_quote', '1.1.1.1')]:
            with self.subTest(policy=policy):
                self.out = self.vault / policy
                self.import_(dag(), '--policy', policy)
                self.assertIn(expected, self.state()['nodes'])
                self.assertEqual(set(self.state()['nodes'][expected]['parent_ids']), {'2', '1.1.1'})

    def test_pasted_text_without_quote_is_root(self):
        self.import_(turn(0, 'start', ROOT_TEXT) + turn(2, ROOT_TEXT, 'plain pasted text'))
        self.assertEqual(set(self.state()['nodes']), {'1', '2'})

    def test_duplicate_quotes_deduplicate_sources(self):
        self.import_(turn(0, 'start', ROOT_TEXT) + turn(2, '@[Quote] @[Quote] repeat', 'child', ['Aster group', 'identity element']))
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertEqual(self.text('1').count('> ↳ '), 1)

    def test_full_answer_and_final_visible_capture(self):
        long_answer = 'Full answer sentinel αβ\n' + ('Long visible reasoning line.\n' * 3000) + '\n$$x^2+y^2=z^2$$\nFINAL-END'
        entries = [user(0, 'start'), answer(1, 'interim', [{'name': 'read_file'}]),
                   answer(2, long_answer)]
        self.import_(entries)
        self.assertIn(long_answer, self.text('1'))
        self.assertNotIn('interim', self.text('1'))

    def test_incomplete_and_system_records_not_archived(self):
        entries = turn(0, 'start', 'visible') + [user(2, 'unfinished'), answer(3, '', [{'name': 'read_file'}]),
                   {'type': 'SYSTEM_MESSAGE', 'source': 'SYSTEM', 'content': 'private system sentinel', 'step_index': 4}]
        self.import_(entries)
        self.assertEqual(len(self.state()['nodes']), 1)
        self.assertNotIn('private system sentinel', self.text('1'))

    def test_mixed_metadata_quote_boundary(self):
        tail = '\n\n/tool is a [Slash Command]:\nPRIVATE-SLASH-SENTINEL\n\n@file is a [File]:\nPRIVATE-FILE-SENTINEL\n\nThe user has uploaded 1 image(s):\nPRIVATE-UPLOAD-SENTINEL'
        self.import_(turn(0, 'start', ROOT_TEXT) +
                     turn(2, '@[Quote] why', 'child', ['Aster group'], metadata_tail=tail))
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        text = self.text('1.1')
        for sentinel in ['PRIVATE-SLASH-SENTINEL', 'PRIVATE-FILE-SENTINEL', 'PRIVATE-UPLOAD-SENTINEL']:
            self.assertNotIn(sentinel, text)

    def test_formula_quote_preserves_full_math_bytes(self):
        formula = '$$\\pi(s(g)s(h)) = gh = \\pi(s(gh))$$'
        entries = turn(0, 'start', ROOT_TEXT)
        for step in (2, 4, 6):
            entries += turn(step, '@[Quote] derive', 'fresh result ' + str(step), ['π(s(g)s(h))=gh=π(s(gh))'])
        self.import_(entries)
        text = self.text('1')
        self.assertEqual(text.count(formula), 1)
        self.assertEqual(re.findall(r'\$\$.*?\$\$', text, re.S), [formula])
        self.assertEqual(text.count('> ↳ '), 3)
        for child in ('1.1', '1.2', '1.3'):
            self.assertEqual(self.state()['nodes'][child]['parent_ids'], ['1'])
        self.assertLess(text.index(formula) + len(formula), text.index('> ↳ '))

    def test_unicode_math_skeleton(self):
        raw = '旋转 $g \\in \\mathrm{SO}(3)$ 作用在自旋-$1/2$ 态空间 $\\mathbb{C}^2$ 上'
        quote = '旋转 g∈SO(3) 作用在自旋-1/2 态空间 C2 上'
        self.import_(turn(0, 'start', raw) + turn(2, '@[Quote] why', 'child', [quote]))
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertIn(raw, self.text('1'))

    def test_recent_identical_answer_wins(self):
        self.import_(turn(0, 'start', ROOT_TEXT) + turn(2, 'again', ROOT_TEXT) +
                     turn(4, '@[Quote] why', 'child', ['Aster group']))
        self.assertIn('2.1', self.state()['nodes'])

    def test_cli_rename_updates_links_and_preserves_annotations(self):
        self.import_(dag())
        p = self.note('1.1')
        p.write_text(p.read_text(encoding='utf-8') + '\nUSER-ANNOTATION $a_b$\n', encoding='utf-8')
        self.run_cli('rename', self.out, '1.1', '中心扩张')
        self.assertEqual(self.note('1.1').stem, '1.1 中心扩张')
        self.assertIn('USER-ANNOTATION $a_b$', self.text('1.1'))
        self.assertIn('[[1.1 中心扩张', self.text('1'))
        self.assertIn('[[1.1 中心扩张', (self.out / '_index.md').read_text(encoding='utf-8'))

    def test_external_rename_then_sync_resolves_current_file(self):
        entries = turn(0, 'start', ROOT_TEXT)
        self.import_(entries)
        self.note('1').rename(self.out / '1 改名.md')
        self.write(entries + turn(2, '@[Quote] why', 'child', ['Aster group']))
        self.run_cli('sync', self.out)
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertIn('[[1 改名', self.text('1.1'))
        self.assertFalse((self.out / '1.md').exists())

    def test_frontmatter_resolves_removed_numeric_prefix(self):
        entries = turn(0, 'start', ROOT_TEXT)
        self.import_(entries)
        self.note('1').rename(self.out / 'User-chosen title.md')
        self.write(entries + turn(2, '@[Quote] why', 'child', ['Aster group']))
        self.run_cli('sync', self.out)
        self.assertEqual(self.state()['nodes']['1.1']['parent_ids'], ['1'])
        self.assertIn('[[User-chosen title', self.text('1.1'))

    def test_invalid_rename_is_nonmutating(self):
        self.import_(turn(0, 'start', ROOT_TEXT))
        before = digest_files(self.out)
        for title in ('../escape', 'bad:title', 'bad|link', 'bad*title', 'bad?title', 'bad"title', 'bad<title', 'bad>title', 'bad\\title'):
            with self.subTest(title=title):
                result = self.run_cli('rename', self.out, '1', title, check=False)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(digest_files(self.out), before)

    def test_state_and_disk_number_collision(self):
        entries = turn(0, 'start', ROOT_TEXT)
        self.import_(entries)
        (self.out / '9 manual.md').write_text('USER-OWNED', encoding='utf-8')
        self.write(entries + turn(2, 'next', 'next root'))
        self.run_cli('sync', self.out)
        self.assertIn('10', self.state()['nodes'])
        self.assertEqual((self.out / '9 manual.md').read_text(encoding='utf-8'), 'USER-OWNED')

    def test_import_sync_hook_idempotence(self):
        self.import_(dag())
        before = digest_files(self.out)
        self.import_()
        self.run_cli('sync', self.out)
        self.hook()
        self.assertEqual(digest_files(self.out), before)
        self.assertEqual(len(self.state()['nodes']), 5)

    def test_media_bytes_hash_dedup_and_embed(self):
        source = self.root / 'media 图.png'
        payload = bytes(range(256)) * 4
        source.write_bytes(payload)
        media = [{'mime_type': 'image/png', 'uri': str(source)}]
        self.import_(turn(0, 'image', ROOT_TEXT, media=media) + turn(2, 'same image', 'again', media=media))
        assets = list((self.out / 'assets').glob('*'))
        self.assertEqual(len(assets), 1)
        self.assertEqual(assets[0].read_bytes(), payload)
        self.assertIn(hashlib.sha256(payload).hexdigest()[:10], assets[0].name)
        self.assertIn('![[assets/' + assets[0].name + ']]', self.text('1'))
        self.assertIn('![[assets/' + assets[0].name + ']]', self.text('2'))

    def test_no_media_option(self):
        source = self.root / 'image.png'
        source.write_bytes(b'synthetic image bytes')
        self.import_(turn(0, 'image', ROOT_TEXT, media=[{'mime_type': 'image/png', 'uri': str(source)}]), '--no-media')
        self.assertNotIn('![[assets/', self.text('1'))
        self.assertFalse(list((self.out / 'assets').glob('*')))

    def test_hook_full_transcript_precedence(self):
        self.write(turn(0, 'start', ROOT_TEXT + '\nFULL-ONLY-END'))
        compact = turn(0, 'start', 'COMPACT-TRUNCATED')
        compact[-1]['truncated_fields'] = ['content']
        self.transcript.with_name('transcript.jsonl').write_text(encode(compact), encoding='utf-8')
        self.hook()
        self.assertIn('FULL-ONLY-END', self.text('1'))
        self.assertNotIn('COMPACT-TRUNCATED', self.text('1'))

    def test_hook_compact_fallback(self):
        self.transcript.with_name('transcript.jsonl').write_text(encode(turn(0, 'start', ROOT_TEXT)), encoding='utf-8')
        self.hook()
        self.assertIn(ROOT_TEXT, self.text('1'))

    def test_hook_failure_is_exact_fail_open(self):
        for payload in ('', '{', 'null', '[]', '{"terminationReason":"NO_TOOL_CALL"}'):
            with self.subTest(payload=payload):
                result = self.run_cli('hook', stdin=payload)
                self.assertEqual(result.stdout.strip(), '{}')

    def test_hook_termination_gates(self):
        self.write(turn(0, 'start', ROOT_TEXT))
        for reason in ('USER_CANCELED', 'ERROR', 'MAX_INVOCATIONS', ''):
            self.hook(terminationReason=reason)
            self.assertFalse((self.out / '.branchlearn/state.json').exists())

    def test_disabled_unbound_and_explicitly_paused_conversation_do_not_write(self):
        self.write(turn(0, 'start', ROOT_TEXT))
        self.configure(enabled=False)
        self.hook()
        self.assertFalse(self.out.exists())
        self.configure(conversation_bindings={})
        before = self.config.read_bytes()
        self.hook()
        self.assertFalse(list(self.vault.rglob('state.json')))
        self.assertEqual(self.config.read_bytes(), before)
        self.configure(conversation_bindings={}, disabled_conversations=[CID])
        self.hook()
        self.assertFalse(self.out.exists())

    def test_corrupt_state_hook_preserves_existing_notes(self):
        self.import_(dag())
        before = digest_files(self.out)
        (self.out / '.branchlearn/state.json').write_text('{broken', encoding='utf-8')
        self.hook()
        self.assertEqual(digest_files(self.out), before)

    def test_concurrent_imports_have_no_duplicate_nodes(self):
        self.write(dag())
        with concurrent.futures.ThreadPoolExecutor(max_workers=4) as pool:
            results = list(pool.map(lambda _: self.import_(), range(4)))
        self.assertTrue(all(r.returncode == 0 for r in results))
        self.assertEqual(len(self.state()['nodes']), 5)
        self.assertEqual(len(list(self.out.glob('*.md'))), 6)
        self.assertEqual(self.text('1').count('> ↳ '), 1)

    def test_unbind_preserves_notes(self):
        self.import_(dag())
        before = digest_files(self.out)
        self.run_cli('unbind', CID)
        self.assertEqual(digest_files(self.out), before)
        paused = json.loads(self.config.read_text(encoding='utf-8'))
        self.assertIn(CID, paused['conversation_bindings'])
        self.assertIn(CID, paused['disabled_conversations'])
        self.hook()
        self.assertEqual(digest_files(self.out), before)

    def test_rebuild_uses_numeric_order_and_current_titles(self):
        entries = []
        for step in range(0, 24, 2):
            entries += turn(step, 'Question ' + str(step), 'Answer ' + str(step))
        self.import_(entries)
        self.note('2').rename(self.out / '2 live title.md')
        self.run_cli('rebuild-index', self.out)
        index = (self.out / '_index.md').read_text(encoding='utf-8')
        self.assertIn('[[2 live title', index)
        self.assertLess(index.index('[[2 live title'), index.index('[[10'))
        self.assertIn('flowchart TD', index)


if __name__ == '__main__':
    unittest.main()
