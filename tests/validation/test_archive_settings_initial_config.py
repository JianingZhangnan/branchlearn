"""Missing-config and first-writer CAS cases for Spec07; synthetic homes only."""
import json
from pathlib import Path
import unittest

from fixtures import CID
from test_cli_contract import CliContract


class InitialArchiveConfiguration(CliContract):
    def setUp(self):
        super().setUp()
        self.config.unlink()  # Remove only the config created by this test's setup.
        self.target = self.root/'selected-archive'

    def plan(self):
        receipt=self.root/'missing-config-plan.json'
        self.run_cli('archive','migrate-plan','--archive-root',self.target,'--out',receipt)
        return receipt

    def apply(self, receipt, check=True):
        return self.run_cli('archive','migrate-apply',receipt,'--backup-dir',
                            self.home/'.branchlearn/backups',check=check)

    def test_missing_config_resolve_is_readonly_and_does_not_bind(self):
        before={str(p.relative_to(self.root)) for p in self.root.rglob('*')}
        result=json.loads(self.run_cli('resolve',CID).stdout)
        self.assertFalse(result['bound'])
        settings=json.loads(self.run_cli('archive','settings').stdout)
        self.assertFalse(settings['configured'])
        self.assertFalse(self.config.exists())
        self.assertEqual({str(p.relative_to(self.root)) for p in self.root.rglob('*')},before)

    def test_missing_config_preview_does_not_persist_default_or_create_archive(self):
        receipt=self.plan()
        self.assertTrue(receipt.is_file())
        self.assertFalse(self.config.exists())
        self.assertFalse(self.target.exists())
        self.assertFalse((self.home/'.branchlearn/backups').exists())

    def test_missing_config_confirm_creates_only_selected_root_and_bound_only(self):
        receipt=self.plan()
        self.apply(receipt)
        config=json.loads(self.config.read_text(encoding='utf8'))
        self.assertEqual(Path(config['archive_root']),self.target)
        self.assertEqual(config['activation_mode'],'bound_only')
        self.assertEqual(config['conversation_bindings'],{})
        self.assertFalse((self.home/'.branchlearn/backups').exists(),
                         'An empty initial save is not a session migration')

    def test_manual_tilde_and_environment_paths_use_exact_selected_folder(self):
        self.env['BL_QA_ARCHIVE_PARENT']=str(self.home)
        for raw in ['~/中文 空格 20%', '${BL_QA_ARCHIVE_PARENT}/中文 空格 20%',
                    '%BL_QA_ARCHIVE_PARENT%/中文 空格 20%']:
            with self.subTest(path=raw):
                result=json.loads(self.run_cli('archive','preview',raw).stdout)
                self.assertEqual(Path(result['summary']['archiveRoot']),self.home/'中文 空格 20%')
                self.assertFalse(self.config.exists())
                self.assertFalse((self.home/'中文 空格 20%').exists())

    def test_missing_identity_plan_cannot_overwrite_new_config_and_first_binding(self):
        receipt=self.plan()
        # A concurrent first configuration/binding writer publishes its own root.
        # This stays private even on a Windows host whose real D: drive exists.
        concurrent_root=self.root/'concurrent-first-root'
        self.run_cli('archive','configure',concurrent_root)
        binding=json.loads(self.run_cli('bind',CID).stdout)
        current=self.config.read_bytes()
        result=self.apply(receipt,check=False)
        self.assertNotEqual(result.returncode,0)
        self.assertEqual(self.config.read_bytes(),current)
        self.assertFalse(self.target.exists())
        config=json.loads(current)
        self.assertEqual(Path(config['archive_root']),concurrent_root)
        self.assertEqual(config['conversation_bindings'][CID],binding['sessionDir'])


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(InitialArchiveConfiguration(name)
        for name in loader.getTestCaseNames(InitialArchiveConfiguration)
        if name in InitialArchiveConfiguration.__dict__)
