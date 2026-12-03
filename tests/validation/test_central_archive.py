"""Revised central-archive and source-identity acceptance, invented data only."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import unittest

from fixtures import CID, ROOT_TEXT, OTHER_TEXT, turn
from test_cli_contract import CliContract


class CentralArchive(CliContract):
    def directory_alias(self, alias, target):
        if os.name == 'nt':
            # Junction creation needs no symlink privilege on Windows runners.
            env = dict(self.env, BL_TEST_ALIAS=str(alias), BL_TEST_TARGET=str(target))
            result = subprocess.run(['powershell', '-NoProfile', '-Command',
                'New-Item -ItemType Junction -Path $env:BL_TEST_ALIAS '
                '-Target $env:BL_TEST_TARGET | Out-Null'],
                env=env, capture_output=True, text=True, timeout=15)
            self.assertEqual(result.returncode, 0, result.stderr)
        else:
            alias.symlink_to(target, target_is_directory=True)

    def test_new_central_child_under_existing_root_alias(self):
        alias = self.root / 'archive-alias'
        self.directory_alias(alias, self.vault)
        self.configure(archive_root=str(alias), conversation_bindings={})
        target = alias / 'new-session'
        self.assertFalse(target.exists())
        self.run_cli('bind', CID, target)
        resolved = self.resolve()
        self.assertTrue(resolved['bound'])
        self.assertEqual(Path(resolved['sessionDir']).resolve(), target.resolve())
        self.write(turn(0, 'new aliased archive', ROOT_TEXT))
        self.hook()
        self.assertEqual(len(json.loads((target / '.branchlearn/state.json').read_text(
            encoding='utf-8'))['nodes']), 1)

    def test_central_child_alias_cannot_escape_into_project(self):
        outside = self.root / 'ordinary-project'
        outside.mkdir()
        alias = self.vault / 'escape-alias'
        self.directory_alias(alias, outside)
        self.configure(conversation_bindings={})
        before = self.config.read_bytes()
        result = self.run_cli('bind', CID, alias / 'new-session', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), before)
        self.assertEqual(list(outside.iterdir()), [])

    def test_uncreated_central_root_below_root_alias(self):
        physical = self.root / 'physical-archive-parent'
        physical.mkdir()
        alias = self.root / 'archive-parent-alias'
        self.directory_alias(alias, physical)
        archive = alias / 'new-archive'
        self.configure(archive_root=str(archive), conversation_bindings={})
        target = archive / 'new-session'
        self.run_cli('bind', CID, target)
        self.write(turn(0, 'new root through alias', ROOT_TEXT))
        self.hook()
        self.assertTrue((physical / 'new-archive/new-session/.branchlearn/state.json').is_file())

    def test_dangling_archive_alias_rejects_without_binding(self):
        physical = self.root / 'temporary-alias-target'
        physical.mkdir()
        alias = self.root / 'dangling-archive'
        self.directory_alias(alias, physical)
        physical.rmdir()
        self.configure(archive_root=str(alias), conversation_bindings={})
        before = self.config.read_bytes()
        result = self.run_cli('bind', CID, check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), before)
        self.assertFalse(physical.exists())

    def test_alias_parent_traversal_never_writes_back_to_project(self):
        project = self.root / 'ordinary-project'
        nested = project / 'nested'
        nested.mkdir(parents=True)
        alias = self.vault / 'shortcut'
        self.directory_alias(alias, nested)
        self.configure(conversation_bindings={})
        before = self.config.read_bytes()
        result = self.run_cli('bind', CID, alias / '..' / 'escape', check=False)
        if result.returncode == 0:
            # Windows resolves this parent before following a junction; POSIX
            # follows the alias first. Verify actual output containment on either
            # host rather than assuming identical parent traversal semantics.
            target = Path(json.loads(result.stdout)['sessionDir'])
            self.assertTrue(target.resolve().is_relative_to(self.vault.resolve()))
            self.write(turn(0, 'alias parent destination', ROOT_TEXT))
            self.hook()
            states = list(self.root.rglob('state.json'))
            self.assertEqual(len(states), 1)
            self.assertTrue(states[0].resolve().is_relative_to(self.vault.resolve()))
        else:
            self.assertEqual(self.config.read_bytes(), before)
        self.assertEqual(list(nested.iterdir()), [])
        self.assertFalse((project / 'escape').exists())

    def test_file_component_parent_traversal_rejects_without_binding(self):
        regular_file = self.vault / 'ordinary-user-file'
        regular_file.write_bytes(b'Preserve ordinary bytes')
        self.configure(conversation_bindings={})
        before = self.config.read_bytes()
        result = self.run_cli('bind', CID, regular_file / '..' / 'new-session', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), before)
        self.assertEqual(regular_file.read_bytes(), b'Preserve ordinary bytes')
        self.assertFalse((self.vault / 'new-session').exists())

    def resolve(self, cid=CID, *workspaces):
        args = ['resolve', cid]
        for item in workspaces:
            args += ['--workspace', item]
        return json.loads(self.run_cli(*args).stdout)

    def prepare_legacy(self):
        media = self.root / 'synthetic.png'
        media.write_bytes(b'invented-media-fixture')
        self.import_(turn(0, 'fixture', ROOT_TEXT, media=[{'mime_type': 'image/png', 'uri': str(media)}])
                     + turn(7, 'quoted fixture', OTHER_TEXT, [ROOT_TEXT]))
        self.run_cli('rename', self.out, '1.1', '旧标题 with spaces')
        self.unmanaged = self.out / 'ordinary-note.md'
        self.unmanaged.write_text('Ordinary user note, not managed', encoding='utf-8')
        (self.out / 'assets/unreferenced.bin').write_bytes(b'ordinary-unreferenced-user-data')
        self.legacy = self.out
        self.central = self.root / 'central-archive'
        config = json.loads(self.config.read_text(encoding='utf-8'))
        config.update(archive_root=str(self.central), conversation_bindings={CID: str(self.legacy)})
        self.config.write_text(json.dumps(config), encoding='utf-8')

    def migration_plan(self):
        plan = self.root / 'private-plan.json'
        self.run_cli('archive', 'migrate-plan', '--out', plan)
        return plan, json.loads(plan.read_text(encoding='utf-8'))

    def test_explicit_binding_is_stable_central_and_full_conversation_identity(self):
        self.configure(conversation_bindings={})
        config_before = self.config.read_bytes()
        first = self.resolve(CID, self.root)
        self.assertFalse(first['bound'])
        self.assertEqual(self.config.read_bytes(), config_before)
        self.assertFalse(list(self.vault.rglob('state.json')))
        target = Path(first['suggestedDir'])
        self.assertTrue(target.is_relative_to(self.vault))
        self.assertEqual(len(target.relative_to(self.vault).parts), 3)
        self.assertEqual(target.relative_to(self.vault).parts[0], 'projects')
        enabled = json.loads(self.run_cli('bind', CID).stdout)
        self.assertEqual(Path(enabled['sessionDir']), target)
        moved_workspace = self.root / 'different-workspace'
        moved_workspace.mkdir()
        second = self.resolve(CID, moved_workspace)
        self.assertEqual(str(target), second['sessionDir'])
        sibling = self.resolve(CID[:-1] + '2', self.root)
        self.assertFalse(sibling['bound'])
        self.assertNotEqual(str(target), sibling['suggestedDir'])
        self.assertEqual(target.parent, Path(sibling['suggestedDir']).parent)

    def test_unenabled_development_stop_is_zero_write_despite_workspace_config(self):
        self.configure(conversation_bindings={})
        self.write(turn(0, 'fixture', ROOT_TEXT))
        forbidden = self.root / 'project-output'
        (self.root / '.branchlearn.json').write_text(json.dumps(dict(
            enabled=True, archive_root=str(forbidden), vault_root=str(forbidden),
            conversation_bindings={CID: str(forbidden / 'topic')})), encoding='utf-8')
        before = self.config.read_bytes()
        self.hook()
        self.assertEqual(self.config.read_bytes(), before)
        self.assertFalse(list(self.vault.rglob('state.json')))
        self.assertFalse(forbidden.exists())
        self.run_cli('bind', CID)
        self.hook()
        config = json.loads(self.config.read_text(encoding='utf-8'))
        target = Path(config['conversation_bindings'][CID])
        self.assertTrue(target.is_relative_to(self.vault))
        self.assertEqual(len(json.loads((target / '.branchlearn/state.json').read_text(encoding='utf-8'))['nodes']), 1)

    def test_explicit_import_and_bind_reject_noncentral_destination(self):
        self.write(turn(0, 'fixture', ROOT_TEXT))
        outside = self.root / 'project/forbidden'
        for args in [('import', self.transcript, '--out', outside), ('bind', CID, outside)]:
            with self.subTest(command=args[0]):
                result = self.run_cli(*args, check=False)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(outside.exists())

    def test_legacy_binding_stop_cannot_write_back_before_migration(self):
        self.prepare_legacy()
        before = {p.relative_to(self.legacy).as_posix(): p.read_bytes() for p in self.legacy.rglob('*') if p.is_file()}
        self.write(turn(0, 'fixture', ROOT_TEXT) + turn(9, 'new fixture', OTHER_TEXT))
        self.hook()
        self.assertEqual(before, {p.relative_to(self.legacy).as_posix(): p.read_bytes() for p in self.legacy.rglob('*') if p.is_file()})
        self.assertFalse(self.central.exists())
        self.assertTrue(self.resolve()['migrationRequired'])

    def test_migration_backup_copy_repoint_preserves_original_bytes_and_unmanaged_data(self):
        self.prepare_legacy()
        config_before = self.config.read_bytes()
        before = {p.relative_to(self.legacy).as_posix(): p.read_bytes() for p in self.legacy.rglob('*') if p.is_file()}
        source_before = self.transcript.read_bytes()
        plan_file, plan = self.migration_plan()
        self.assertEqual(self.config.read_bytes(), config_before)
        self.assertFalse(self.central.exists(), 'Planning must not publish the archive')
        session = plan['sessions'][0]
        destination = Path(session['destination'])
        relative = destination.relative_to(self.central)
        self.assertEqual(relative.parts[0], 'projects', 'Migrated archives also require a stable project/session hierarchy')
        self.assertEqual(len(relative.parts), 3)
        self.assertNotIn('ordinary-note.md', [f['path'] for f in session['files']])
        self.assertNotIn('assets/unreferenced.bin', [f['path'] for f in session['files']])
        result = json.loads(self.run_cli('archive', 'migrate-apply', plan_file,
                                          '--backup-dir', self.root / 'private-backup').stdout)
        backup = Path(result['backupDir'])
        self.assertEqual((backup / 'config.before.json').read_bytes(), config_before)
        for file in session['files']:
            expected = before[file['path']]
            self.assertEqual(hashlib.sha256(expected).hexdigest(), file['sha256'])
            self.assertEqual((destination / file['path']).read_bytes(), expected)
            self.assertEqual((backup / 'session-0' / file['path']).read_bytes(), expected)
        after = json.loads(self.config.read_text(encoding='utf-8'))
        self.assertEqual(Path(after['conversation_bindings'][CID]), destination)
        self.assertEqual(Path(after['archive_root']), self.central)
        self.assertEqual(after['activation_mode'], 'bound_only')
        self.assertEqual(before, {p.relative_to(self.legacy).as_posix(): p.read_bytes() for p in self.legacy.rglob('*') if p.is_file()})
        self.assertEqual(self.transcript.read_bytes(), source_before)
        self.assertFalse((destination / 'ordinary-note.md').exists())
        self.assertFalse((destination / 'assets/unreferenced.bin').exists())
        published = self.config.read_bytes()
        # Stale receipt replay may report already applied or reject; it must be nonmutating.
        self.run_cli('archive', 'migrate-apply', plan_file, '--backup-dir', self.root / 'private-backup', check=False)
        self.assertEqual(self.config.read_bytes(), published)
        self.assertEqual(self.resolve()['sessionDir'], str(destination))

    def test_migration_rejects_source_changes_after_plan(self):
        self.prepare_legacy()
        plan_file, _ = self.migration_plan()
        original = self.config.read_bytes()
        note = self.legacy / '1.md'
        changed = note.read_bytes() + b'\nUser changed after planning\n'
        note.write_bytes(changed)
        result = self.run_cli('archive', 'migrate-apply', plan_file,
                              '--backup-dir', self.root / 'private-backup', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), original)
        self.assertEqual(note.read_bytes(), changed)
        self.assertFalse(self.central.exists())

    def test_migration_rejects_config_changes_and_occupied_destination(self):
        self.prepare_legacy()
        plan_file, plan = self.migration_plan()
        original = self.config.read_bytes()
        changed = original + b'\n '
        self.config.write_bytes(changed)
        result = self.run_cli('archive', 'migrate-apply', plan_file,
                              '--backup-dir', self.root / 'private-backup', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), changed)
        self.config.write_bytes(original)
        destination = Path(plan['sessions'][0]['destination'])
        destination.mkdir(parents=True)
        sentinel = destination / 'ordinary-user-file.md'
        sentinel.write_bytes(b'USER OWNED DESTINATION')
        result = self.run_cli('archive', 'migrate-apply', plan_file,
                              '--backup-dir', self.root / 'private-backup', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.config.read_bytes(), original)
        self.assertEqual(sentinel.read_bytes(), b'USER OWNED DESTINATION')
        self.assertFalse((destination / '1.md').exists())

    def test_migration_resumes_only_exact_receipt_and_preserves_modified_partial_files(self):
        self.prepare_legacy()
        plan_file, plan = self.migration_plan()
        destination = Path(plan['sessions'][0]['destination'])
        marker = destination / '.branchlearn/migration.json'
        marker.parent.mkdir(parents=True)
        marker.write_bytes(plan_file.read_bytes())
        partial = destination / '1.md'
        partial.write_bytes((self.legacy / '1.md').read_bytes() + b'\nUSER MODIFIED PARTIAL COPY')
        original_config = self.config.read_bytes()
        changed = partial.read_bytes()
        result = self.run_cli('archive', 'migrate-apply', plan_file,
                              '--backup-dir', self.root / 'private-backup', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(partial.read_bytes(), changed)
        self.assertEqual(self.config.read_bytes(), original_config)
        partial.unlink()  # Remove only this invented conflicting fixture.
        result = self.run_cli('archive', 'migrate-apply', plan_file,
                              '--backup-dir', self.root / 'private-backup')
        self.assertTrue(json.loads(result.stdout)['migrated'])
        for file in plan['sessions'][0]['files']:
            self.assertEqual((destination / file['path']).read_bytes(), (self.legacy / file['path']).read_bytes())

    def test_forged_plan_and_backup_inside_source_are_nonmutating(self):
        self.prepare_legacy()
        plan_file, plan = self.migration_plan()
        original = self.config.read_bytes()
        plan['sessions'][0]['files'][0]['path'] = '../ordinary-user-file'
        forged = self.root / 'forged-plan.json'
        forged.write_text(json.dumps(plan), encoding='utf-8')
        for receipt, backup in [(forged, self.root / 'private-backup'),
                                (plan_file, self.legacy / 'not-a-safe-backup')]:
            result = self.run_cli('archive', 'migrate-apply', receipt, '--backup-dir', backup, check=False)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(self.config.read_bytes(), original)
            self.assertFalse(self.central.exists())

    def test_source_target_uses_original_cross_conversation_steps_and_rejects_stale_mapping(self):
        self.import_(turn(2, 'old fixture', ROOT_TEXT) + turn(101, 'deep fixture', OTHER_TEXT, [ROOT_TEXT]))
        other = CID[:-1] + '2'
        self.transcript = self.home / '.gemini/antigravity/brain' / other / '.system_generated/logs/transcript_full.jsonl'
        self.transcript.parent.mkdir(parents=True)
        self.import_(turn(301, 'other fixture', 'Other conversation answer'))
        for node, cid, step in [('1', CID, 2), ('1.1', CID, 101), ('2', other, 301)]:
            target = json.loads(self.run_cli('source-target', self.out, node).stdout)
            self.assertEqual(target['sourceConversationId'], cid)
            self.assertEqual(target['userStep'], step)
            self.assertEqual(target['assistantStep'], step + 1)
            self.assertEqual(target['nativeTurnStartStepIndex'], step)
            self.assertTrue(target['mappingVerified'])
            self.assertNotIn('answerPreview', target)
            self.assertNotIn('obsidianUri', target)
            self.assertFalse(target['navigation']['exactPosition'], 'Installed host gap must be reported honestly')
        self.write(turn(999, 'changed source', 'Different complete answer'))
        result = self.run_cli('source-target', self.out, '2', check=False)
        self.assertNotEqual(result.returncode, 0)


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(CentralArchive(name) for name in loader.getTestCaseNames(CentralArchive)
                              if name in CentralArchive.__dict__)
