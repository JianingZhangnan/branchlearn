"""Spec07 migration invariants on invented archives; never operate on user notes."""
import json
import os
from pathlib import Path
import csv
import subprocess
import tempfile
import unittest

from fixtures import CID, ROOT_TEXT, OTHER_TEXT, turn
from test_central_archive import CentralArchive


def all_bytes(root):
    return {p.relative_to(root).as_posix(): p.read_bytes()
            for p in root.rglob('*') if p.is_file()}


class ArchiveSettingsMigration(CentralArchive):
    def setUp(self):
        # Keep this multi-level fixture below legacy Windows MAX_PATH while all
        # persistent local artifacts remain under the ignored evidence directory.
        self.tmp = tempfile.TemporaryDirectory(prefix='s')
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.home = self.root/'home'
        self.home.mkdir()
        self.config = self.root/'config.json'
        self.env = dict(os.environ, HOME=str(self.home), USERPROFILE=str(self.home),
                        BRANCHLEARN_CONFIG=str(self.config),
                        BRANCHLEARN_HOME=str(self.home/'.branchlearn'),
                        BRANCHLEARN_AGY_HOME=str(self.home/'.gemini/antigravity'))
        self.container = self.root / 'c'
        self.vault = self.container / '旧 A 100%'
        self.vault.mkdir(parents=True)
        self.configure(archive_root=str(self.vault), vault_root='',
                       conversation_bindings={}, workspace_allowlist=['synthetic-allowlist'])
        self.alias_cid = CID[:-1] + '3'
        self.paused_cid = CID[:-1] + '2'
        self.sources = {}
        for cid in [CID, self.paused_cid]:
            self.out = Path(json.loads(self.run_cli('bind', cid).stdout)['sessionDir'])
            self.transcript = (self.home / '.gemini/antigravity/brain' / cid /
                               '.system_generated/logs/transcript_full.jsonl')
            self.transcript.parent.mkdir(parents=True, exist_ok=True)
            media = self.root / ('fixture-' + cid[-1] + '.png')
            media.write_bytes(b'Invented image payload\x00\xff' + cid.encode())
            self.import_(turn(0, 'Synthetic original question', ROOT_TEXT,
                               media=[{'mime_type':'image/png', 'uri':str(media)}]) +
                         turn(9, 'Synthetic quoted child', OTHER_TEXT, [ROOT_TEXT]))
            self.run_cli('rename', self.out, '1.1', '中文 改名 100%')
            self.sources[cid] = self.out
        self.run_cli('bind', self.alias_cid, self.sources[CID])
        self.run_cli('unbind', self.paused_cid)
        self.before_config = self.config.read_bytes()
        self.before = {cid:all_bytes(path) for cid,path in self.sources.items()}
        self.destination_root = self.container / '自由 新 20%'

    def make_plan(self, target, label='move'):
        receipt = self.root / (label + '-plan.json')
        result = self.run_cli('archive', 'migrate-plan', '--archive-root', target,
                              '--out', receipt)
        return receipt, json.loads(receipt.read_text(encoding='utf8'))

    def apply(self, receipt, label='move', check=True):
        return self.run_cli('archive', 'migrate-apply', receipt, '--backup-dir',
                            self.root / (label + '-private-backup'), check=check)

    def assert_sources_unchanged(self):
        for cid,source in self.sources.items():
            self.assertEqual(all_bytes(source), self.before[cid])

    def test_central_move_preserves_relative_identity_and_shared_paused_bindings(self):
        receipt, plan = self.make_plan(self.destination_root)
        self.assertEqual(len(plan['sessions']), 2, 'Three CID mappings share only two physical sessions')
        self.assertEqual(self.config.read_bytes(), self.before_config)
        self.assertFalse(self.destination_root.exists(), 'Preview publishes no destination')
        for cid,source in self.sources.items():
            matching = [item for item in plan['sessions'] if Path(item['source']).samefile(source)]
            self.assertEqual(len(matching),1,'Each physical source appears once')
            expected = self.destination_root / source.relative_to(self.vault)
            self.assertEqual(Path(matching[0]['destination']), expected,
                             'Moving central roots must preserve projects/session relative identity')
        self.apply(receipt)
        config = json.loads(self.config.read_text(encoding='utf8'))
        original = json.loads(self.before_config)
        for cid,source in self.sources.items():
            destination = self.destination_root / source.relative_to(self.vault)
            self.assertEqual(Path(config['conversation_bindings'][cid]), destination)
            for name,data in self.before[cid].items():
                if name.endswith('.md') or name.startswith('assets/') or name == '.branchlearn/state.json':
                    self.assertEqual((destination/name).read_bytes(), data, name)
        self.assertEqual(config['conversation_bindings'][CID], config['conversation_bindings'][self.alias_cid])
        for field in ['activation_mode','disabled_conversations','workspace_allowlist']:
            self.assertEqual(config.get(field), original.get(field), field)
        self.assertIn(self.paused_cid, config['disabled_conversations'])
        self.assertEqual(config['activation_mode'], 'bound_only')
        self.assert_sources_unchanged()

    def test_same_root_and_normal_ancestor_are_noop_without_migration_backup(self):
        for label,target in [('same',self.vault),('ancestor',self.container)]:
            with self.subTest(target=label):
                receipt, plan = self.make_plan(target,label)
                self.assertEqual(plan['sessions'], [])
                self.apply(receipt,label)
                self.assertFalse((self.root/(label+'-private-backup')).exists(),
                                 'A no-op root change needs no source migration backup')
                config = json.loads(self.config.read_text(encoding='utf8'))
                for cid,path in json.loads(self.before_config)['conversation_bindings'].items():
                    self.assertEqual(Path(config['conversation_bindings'][cid]).resolve(),Path(path).resolve())
                self.assert_sources_unchanged()

    def test_ancestor_noop_then_move_preserves_central_identity_and_return_conflict(self):
        ancestor,_=self.make_plan(self.container,'ancestor-first')
        self.apply(ancestor,'ancestor-first')
        self.assertFalse((self.root/'ancestor-first-private-backup').exists())
        receipt,plan=self.make_plan(self.destination_root,'after-ancestor')
        for source in self.sources.values():
            session=next(s for s in plan['sessions'] if Path(s['source']).samefile(source))
            with self.subTest(stage='preserve-central-identity',source=source.name):
                self.assertEqual(Path(session['destination']),
                                 self.destination_root/source.relative_to(self.vault))
        self.apply(receipt,'after-ancestor')
        retained=self.sources[CID]/'1.md'
        retained.write_bytes(retained.read_bytes()+b'\nUSER EDIT IN RETAINED ORIGINAL AFTER ANCESTOR MOVE\n')
        original_changed=all_bytes(self.vault)
        current_config=self.config.read_bytes()
        receipt,_=self.make_plan(self.vault,'return-after-ancestor')
        result=self.apply(receipt,'return-after-ancestor',check=False)
        with self.subTest(stage='refuse-original-conflict'):
            self.assertNotEqual(result.returncode,0,'A rehashed destination must not bypass an occupied original')
            self.assertEqual(self.config.read_bytes(),current_config)
            self.assertEqual(all_bytes(self.vault),original_changed)

    def test_physical_root_alias_is_noop(self):
        alias = self.container/'archive-alias'
        self.directory_alias(alias,self.vault)
        receipt, plan = self.make_plan(alias,'alias')
        self.assertEqual(plan['sessions'], [])
        self.apply(receipt,'alias')
        self.assertFalse((self.root/'alias-private-backup').exists())
        self.assert_sources_unchanged()

    def test_source_equal_or_inside_root_refused_without_config_or_source_writes(self):
        for target in [self.sources[CID],self.sources[CID]/'nested-root']:
            with self.subTest(target=target.name):
                result = self.run_cli('archive','migrate-plan','--archive-root',target,
                                      '--out',self.root/'invalid-plan.json',check=False)
                self.assertNotEqual(result.returncode,0)
                self.assertEqual(self.config.read_bytes(),self.before_config)
                self.assert_sources_unchanged()

    def assert_source_drift_rejected(self, mutate):
        receipt,_ = self.make_plan(self.destination_root)
        mutate()
        changed = {cid:all_bytes(path) for cid,path in self.sources.items()}
        result = self.apply(receipt,check=False)
        self.assertNotEqual(result.returncode,0,'A stale plan must not be silently recalculated')
        self.assertEqual(self.config.read_bytes(),self.before_config)
        self.assertFalse(self.destination_root.exists())
        for cid,path in self.sources.items():
            self.assertEqual(all_bytes(path),changed[cid])

    def test_rename_after_plan_refuses_old_plan_and_preserves_new_name(self):
        self.assert_source_drift_rejected(lambda:self.run_cli('rename',self.sources[CID],'1.1','用户后来改名'))

    def test_formula_edit_after_plan_refuses_old_plan_without_losing_edit(self):
        note=self.sources[CID]/'1.md'
        self.assert_source_drift_rejected(lambda:note.write_bytes(note.read_bytes()+b'\n$$\\alpha+\\beta=\\gamma$$\n'))

    def test_new_referenced_media_after_plan_refuses_old_plan(self):
        def mutate():
            asset=self.sources[CID]/'assets/new-user-image.png'
            asset.write_bytes(b'New user image after confirmation preview')
            note=self.sources[CID]/'1.md'
            note.write_bytes(note.read_bytes()+b'\n![[assets/new-user-image.png]]\n')
        self.assert_source_drift_rejected(mutate)

    def test_config_drift_after_plan_retains_new_binding_and_user_settings(self):
        receipt,_=self.make_plan(self.destination_root)
        config=json.loads(self.config.read_text(encoding='utf8'))
        config['conversation_bindings']['later-bound-conversation']=str(self.sources[CID])
        config['unrelated_extension']={'later user setting':True}
        self.config.write_text(json.dumps(config),encoding='utf8')
        current=self.config.read_bytes()
        result=self.apply(receipt,check=False)
        self.assertNotEqual(result.returncode,0)
        self.assertEqual(self.config.read_bytes(),current)
        self.assertFalse(self.destination_root.exists())
        self.assert_sources_unchanged()

    def test_destination_alias_retarget_after_preview_refuses_old_plan(self):
        first=self.container/'physical-first'
        second=self.container/'physical-second'
        first.mkdir();second.mkdir()
        alias=self.container/'retargetable-root'
        self.directory_alias(alias,first)
        receipt,_=self.make_plan(alias)
        # Remove only our fixture's junction/symlink, retaining both targets.
        if os.name=='nt':
            alias.rmdir()
        else:
            alias.unlink()
        self.directory_alias(alias,second)
        result=self.apply(receipt,check=False)
        self.assertNotEqual(result.returncode,0)
        self.assertEqual(list(first.iterdir()),[])
        self.assertEqual(list(second.iterdir()),[])
        self.assertEqual(self.config.read_bytes(),self.before_config)
        self.assert_sources_unchanged()

    def test_unbound_hook_remains_zero_write_after_migration(self):
        receipt,_=self.make_plan(self.destination_root)
        self.apply(receipt)
        config=self.config.read_bytes()
        old=all_bytes(self.vault)
        new=all_bytes(self.destination_root)
        self.hook(conversationId='unenabled-development-chat')
        self.assertEqual(self.config.read_bytes(),config)
        self.assertEqual(all_bytes(self.vault),old)
        self.assertEqual(all_bytes(self.destination_root),new)

    def test_busy_source_refuses_without_publish_then_same_plan_retries_after_release(self):
        receipt,_=self.make_plan(self.destination_root)
        with (self.sources[CID]/'.branchlearn/lock').open('a+b') as lock:
            if os.name=='nt':
                import msvcrt
                msvcrt.locking(lock.fileno(),msvcrt.LK_NBLCK,1)
            else:
                import fcntl
                fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            try:
                result=self.apply(receipt,check=False)
                self.assertNotEqual(result.returncode,0)
                self.assertEqual(self.config.read_bytes(),self.before_config)
                self.assertFalse(self.destination_root.exists())
                self.assertFalse((self.root/'move-private-backup').exists())
            finally:
                lock.seek(0)
                if os.name=='nt':
                    msvcrt.locking(lock.fileno(),msvcrt.LK_UNLCK,1)
                else:
                    fcntl.flock(lock,fcntl.LOCK_UN)
        self.assert_sources_unchanged()  # Windows byte-range locks also deny reads.
        # CLI receipts support explicit retry; HTTP consumed tokens still require
        # a new user preview, covered separately by the adapter lifecycle tests.
        self.apply(receipt)
        self.assertEqual(json.loads(self.config.read_text(encoding='utf8'))['archive_root'],
                         str(self.destination_root))
        self.assert_sources_unchanged()

    def test_return_to_retained_modified_destination_refuses_overwrite(self):
        receipt,_=self.make_plan(self.destination_root)
        self.apply(receipt)
        retained=self.sources[CID]/'1.md'
        retained.write_bytes(retained.read_bytes()+b'\nUSER LATER EDIT IN RETAINED ORIGINAL\n')
        original_changed=all_bytes(self.vault)
        config_before=self.config.read_bytes()
        receipt,_=self.make_plan(self.vault,'return')
        result=self.apply(receipt,'return',check=False)
        self.assertNotEqual(result.returncode,0,'Returning must retain conflict protection')
        self.assertEqual(self.config.read_bytes(),config_before)
        self.assertEqual(all_bytes(self.vault),original_changed)

    @unittest.skipUnless(os.name == 'nt','Windows directory attributes differ from access permissions')
    def test_windows_directory_readonly_attribute_does_not_deny_writable_target(self):
        self.configure(conversation_bindings={})
        target=self.container/'explorer-folder'
        target.mkdir()
        subprocess.run(['attrib.exe','+R',str(target)],check=True,capture_output=True)
        try:
            probe=target/'qa-own-write-check'
            probe.write_bytes(b'Normal writable directory despite its readonly attribute')
            probe.unlink()
            self.run_cli('archive','configure',target)
            config=json.loads(self.config.read_text(encoding='utf8'))
            self.assertTrue(Path(config['archive_root']).samefile(target))
        finally:
            subprocess.run(['attrib.exe','-R',str(target)],check=True,capture_output=True)

    @unittest.skipUnless(os.name == 'nt','Private Windows ACL fixture')
    def test_windows_acl_denied_target_rejected_with_original_config_intact(self):
        self.configure(conversation_bindings={})
        original=self.config.read_bytes()
        target=self.container/'acl-denied'
        target.mkdir()
        identity=subprocess.run(['whoami.exe','/user','/fo','csv','/nh'],
                                capture_output=True,text=True,check=True)
        sid=next(csv.reader([identity.stdout.strip()]))[1]
        principal='*'+sid  # icacls requires '*' when the principal is a numeric SID.
        deny=subprocess.run(['icacls.exe',str(target),'/deny',principal+':(OI)(CI)(W)'],
                            capture_output=True,text=True)
        self.assertEqual(deny.returncode,0,deny.stderr)
        try:
            with self.assertRaises(PermissionError):
                (target/'qa-denied-write').write_bytes(b'must fail')
            result=self.run_cli('archive','configure',target,check=False)
            self.assertNotEqual(result.returncode,0)
            self.assertEqual(self.config.read_bytes(),original)
        finally:
            restored=subprocess.run(['icacls.exe',str(target),'/remove:d',principal],
                                    capture_output=True,text=True)
            self.assertEqual(restored.returncode,0,restored.stderr)

    def test_file_or_dangling_directory_alias_rejected_without_config_write(self):
        self.configure(conversation_bindings={})
        original=self.config.read_bytes()
        target=self.container/'ordinary-file'
        target.write_bytes(b'Preserve ordinary file')
        physical=self.container/'alias-target'
        physical.mkdir()
        alias=self.container/'dangling-alias'
        self.directory_alias(alias,physical)
        physical.rmdir()
        for path in [target,alias]:
            with self.subTest(target=path.name):
                self.config.write_bytes(original)  # Reset only this invented fixture between cases.
                result=self.run_cli('archive','configure',path,check=False)
                self.assertNotEqual(result.returncode,0)
                self.assertEqual(self.config.read_bytes(),original)
        self.assertEqual(target.read_bytes(),b'Preserve ordinary file')
        self.assertFalse(physical.exists())


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(ArchiveSettingsMigration(name)
        for name in loader.getTestCaseNames(ArchiveSettingsMigration)
        if name in ArchiveSettingsMigration.__dict__)
