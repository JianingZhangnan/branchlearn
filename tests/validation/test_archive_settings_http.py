"""Authenticated Spec07 lifecycle against the actual SDK server and native CLI.

All conversations, notes, config files and tokens are synthetic and isolated.
These tests never invoke the native directory picker or certify actual AGY UI.
"""
import json
import os
from pathlib import Path
import shutil
import unittest

from fixtures import CID
from test_archive_settings_migration import ArchiveSettingsMigration, all_bytes
from test_sidecar_http import SidecarHttp


class ArchiveSettingsHttp(SidecarHttp):
    def setUp(self):
        ArchiveSettingsMigration.setUp(self)
        self.env['ANTIGRAVITY_CONVERSATION_ID']=CID  # Trusted SDK process context, not body auth.
        plugin=Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR',Path(__file__).resolve().parents[2]/'agy-plugin'))
        self.plugin=self.root/'source-plugin'
        shutil.copytree(plugin.resolve(),self.plugin)
        self.addCleanup(self.stop_server)
        self.start_server()

    def api(self,operation,**data):
        status,body,_=self.request('/api/branch/'+operation,dict(conversationId=CID,**data))
        return status,json.loads(body)

    def preview(self,target=None):
        status,result=self.api('archivePlan',archiveRoot=str(target or self.destination_root))
        self.assertEqual(status,200,result)
        return result

    def test_all_settings_routes_require_auth_and_refuse_get(self):
        for operation in ['archiveSettings','archiveBrowse','archivePlan','archiveApply']:
            with self.subTest(operation=operation):
                status,_,_=self.request('/api/branch/'+operation,{'conversationId':CID},authorized=False)
                self.assertEqual(status,401)
                status,_,_=self.request('/api/branch/'+operation,method='GET')
                self.assertEqual(status,405)

    def test_unbound_and_empty_current_cid_use_authenticated_sdk_global_context(self):
        original=self.config.read_bytes()
        for body in [{'conversationId':'invented-unbound-cid'},{'conversationId':''},{}]:
            with self.subTest(body=body):
                status,raw,_=self.request('/api/branch/archiveSettings',body)
                result=json.loads(raw)
                self.assertEqual(status,200,result)
                self.assertEqual(result['boundSessionsCount'],2)
                self.assertEqual(result['boundNotesCount'],4)
        self.assertEqual(self.config.read_bytes(),original)
        self.assertFalse((self.home/'.branchlearn/backups').exists())

    def test_preview_counts_physical_sessions_and_never_exposes_filesystem_plan(self):
        original=self.config.read_bytes()
        preview=self.preview()
        self.assertTrue(preview['needsMigration'])
        self.assertEqual(preview['sessionsCount'],2)
        self.assertEqual(preview['notesCount'],4)
        self.assertGreater(preview['filesCount'],preview['notesCount'])
        self.assertRegex(preview['planId'],r'^[a-f0-9]{64}$')
        for key in ['plan','backupDir','config_path','sessions','source']:
            self.assertNotIn(key,preview)
        self.assertEqual(self.config.read_bytes(),original)
        self.assertFalse(self.destination_root.exists())
        self.assertFalse((self.home/'.branchlearn/backups').exists())
        for cid,source in self.sources.items():
            self.assertEqual(all_bytes(source),self.before[cid])

    def test_apply_copies_actual_bytes_preserves_paused_shared_mapping_and_rejects_replay(self):
        config=json.loads(self.config.read_text(encoding='utf8'))
        config['unrelated_extension']={'preserve':'invented user config'}
        self.config.write_text(json.dumps(config),encoding='utf8')
        original=self.config.read_bytes()
        preview=self.preview()
        status,result=self.api('archiveApply',planId=preview['planId'])
        self.assertEqual(status,200,result)
        after=json.loads(self.config.read_text(encoding='utf8'))
        self.assertEqual(after['unrelated_extension'],config['unrelated_extension'])
        self.assertEqual(after['disabled_conversations'],config['disabled_conversations'])
        self.assertEqual(after['activation_mode'],'bound_only')
        self.assertEqual(after['conversation_bindings'][CID],after['conversation_bindings'][self.alias_cid])
        for cid,source in self.sources.items():
            destination=self.destination_root/source.relative_to(self.vault)
            self.assertEqual(Path(after['conversation_bindings'][cid]),destination)
            for name,data in self.before[cid].items():
                if name.endswith('.md') or name.startswith('assets/') or name=='.branchlearn/state.json':
                    self.assertEqual((destination/name).read_bytes(),data)
            self.assertEqual(all_bytes(source),self.before[cid])
        backups=list((self.home/'.branchlearn/backups').glob('*/config.before.json'))
        self.assertEqual(len(backups),1)
        self.assertEqual(backups[0].read_bytes(),original)
        published=self.config.read_bytes()
        status,_=self.api('archiveApply',planId=preview['planId'])
        self.assertEqual(status,400)
        self.assertEqual(self.config.read_bytes(),published)

    def test_missing_config_read_preview_and_cancel_equivalent_leave_config_absent(self):
        self.config.unlink()
        status,result=self.api('archiveSettings')
        self.assertEqual(status,200,result)
        self.assertFalse(result['configured'])
        self.assertEqual(result['boundSessionsCount'],0)
        preview=self.preview()
        self.assertFalse(preview['needsMigration'])
        self.assertEqual(preview['sessionsCount'],0)
        self.assertFalse(self.config.exists())
        self.assertFalse(self.destination_root.exists())
        # Closing without apply discards the server-only confirmation.
        self.stop_server()
        self.start_server()
        self.assertFalse(self.config.exists())
        status,_=self.api('archiveApply',planId=preview['planId'])
        self.assertEqual(status,400)
        self.assertFalse(self.config.exists())

    def test_initial_plan_refuses_concurrent_first_config_and_binding(self):
        self.config.unlink()
        preview=self.preview()
        root=self.root/'concurrent-root'
        self.run_cli('archive','configure',root)
        binding=json.loads(self.run_cli('bind',CID).stdout)
        current=self.config.read_bytes()
        status,_=self.api('archiveApply',planId=preview['planId'])
        self.assertEqual(status,400)
        self.assertEqual(self.config.read_bytes(),current)
        self.assertEqual(json.loads(current)['conversation_bindings'][CID],binding['sessionDir'])
        self.assertFalse(self.destination_root.exists())

    def test_source_drift_after_confirmation_preview_refuses_and_preserves_later_rename(self):
        original=self.config.read_bytes()
        preview=self.preview()
        self.run_cli('rename',self.sources[CID],'1.1','后来实际改名 50%')
        changed={cid:all_bytes(source) for cid,source in self.sources.items()}
        status,result=self.api('archiveApply',planId=preview['planId'])
        self.assertEqual(status,400,result)
        self.assertEqual(self.config.read_bytes(),original)
        self.assertFalse(self.destination_root.exists())
        for cid,source in self.sources.items():
            self.assertEqual(all_bytes(source),changed[cid])

    def test_client_plan_backup_root_and_config_overrides_refused_before_apply(self):
        preview=self.preview()
        before=self.config.read_bytes()
        for key in ['plan','backupDir','configPath','archiveRoot','source']:
            with self.subTest(key=key):
                status,_=self.api('archiveApply',planId=preview['planId'],**{key:str(self.root/'injected')})
                self.assertEqual(status,400)
                self.assertEqual(self.config.read_bytes(),before)
                self.assertFalse(self.destination_root.exists())


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(ArchiveSettingsHttp(name)
        for name in loader.getTestCaseNames(ArchiveSettingsHttp)
        if name in ArchiveSettingsHttp.__dict__)
