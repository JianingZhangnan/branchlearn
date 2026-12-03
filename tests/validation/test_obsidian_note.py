"""Resolve central notes using invented registry data; never dispatch an app in CI."""
import json
from urllib.parse import parse_qs, urlsplit
import unittest

from fixtures import turn, ROOT_TEXT
from test_cli_contract import CliContract, digest_files


class ObsidianNote(CliContract):
    def setUp(self):
        super().setUp()
        self.registry = self.root / 'obsidian-registry.json'
        self.env['BRANCHLEARN_OBSIDIAN_CONFIG'] = str(self.registry)
        self.import_(turn(0, 'invented root', ROOT_TEXT))

    def register(self, path=None):
        self.registry.write_text(json.dumps({'vaults': {'synthetic': {'path': str(path or self.vault)}}}), encoding='utf8')

    def test_unregistered_central_vault_gives_actionable_error_without_mutation(self):
        before = digest_files(self.out)
        for data in [None, '{malformed', json.dumps({'vaults': {}})]:
            if data is not None:
                self.registry.write_text(data, encoding='utf8')
            result = self.run_cli('open-note', self.out, '1', '--dry-run', check=False)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn('Open folder as vault', result.stderr)
            self.assertEqual(before, digest_files(self.out))

    def test_registered_current_renamed_path_encodes_chinese_space_percent_exactly(self):
        self.register()
        old = self.note('1')
        self.run_cli('rename', self.out, '1', '测试 title 100% 中文')
        current = self.note('1')
        before = digest_files(self.out)
        response = json.loads(self.run_cli('open-note', self.out, '1', '--dry-run').stdout)
        self.assertFalse(response['dispatched'])
        self.assertFalse(old.exists())
        self.assertEqual(parse_qs(urlsplit(response['uri']).query)['path'], [str(current).replace('\\', '/')])
        self.assertIn('%25', response['uri'])
        self.assertIn('%20', response['uri'])
        self.assertEqual(before, digest_files(self.out))

    def test_wrong_registered_vault_does_not_make_central_note_openable(self):
        self.register(self.root)
        result = self.run_cli('open-note', self.out, '1', '--dry-run', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('Open folder as vault', result.stderr)

    def test_unknown_node_and_external_session_are_rejected(self):
        self.register()
        for session, node in [(self.out, '../../outside'), (self.root, '1')]:
            result = self.run_cli('open-note', session, node, '--dry-run', check=False)
            self.assertNotEqual(result.returncode, 0)


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(ObsidianNote(name) for name in loader.getTestCaseNames(ObsidianNote)
                              if name in ObsidianNote.__dict__)
