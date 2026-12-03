"""Isolated opaque-file transaction tests: no real host path or PE execution."""
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import sys
import subprocess
import tempfile
import unittest

source = Path(__file__).resolve().parents[2] / 'scripts/host_install_transaction.py'
spec = importlib.util.spec_from_file_location('independent_host_transaction', source)
transaction = importlib.util.module_from_spec(spec)
previous = sys.dont_write_bytecode
try:
    sys.dont_write_bytecode = True
    spec.loader.exec_module(transaction)
finally:
    sys.dont_write_bytecode = previous


class SimulatedExit(BaseException):
    pass


class HostTransactionContract(unittest.TestCase):
    def fixture(self, checkpoint=lambda _: None):
        temporary = tempfile.TemporaryDirectory(prefix='branchlearn-transaction-')
        self.addCleanup(temporary.cleanup)
        # This maintenance engine deliberately rejects every ancestor alias.
        # Give positive transaction cases a physical root; explicit alias
        # refusal cases below create their own aliases. CLI-routing fixtures
        # retain the original TEMP spelling and continue testing alias support.
        root = Path(temporary.name).resolve()
        sdk, controls, artifacts = (root / name for name in ('sdk', 'controls', 'artifacts'))
        for directory in (sdk, controls, artifacts):
            directory.mkdir()
        names = ['esm_resolver.js', 'index.mjs', 'package.json', 'preload.js', 'register_loader.js']
        files = {}
        for key, path in [('ls', controls / 'opaque-host.bin'), ('asar', controls / 'opaque-container.bin'),
                          ('electron', controls / 'opaque-shell.bin'),
                          *((name.replace('.', '_'), sdk / name) for name in names)]:
            before = ('Invented before ' + key).encode()
            path.write_bytes(before)
            after = ('Invented after ' + key).encode() if key in ('ls', 'preload_js') else before
            row = dict(path=str(path), before=hashlib.sha256(before).hexdigest(),
                       after=hashlib.sha256(after).hexdigest())
            if before != after:
                candidate = artifacts / (key + '.bin')
                candidate.write_bytes(after)
                row['source'] = str(candidate)
            files[key] = row
        definition = dict(files=files, sdkRoot=str(sdk), sdkNames=names)
        alive = [False]
        def guard():
            if alive[0]:
                raise RuntimeError('Synthetic live owner')
        engine = transaction.HostTransaction(definition, root / 'private-state', guard, checkpoint)
        return engine, alive

    def checksums(self, engine):
        return {key: transaction.digest(row['path']) for key, row in engine.files.items()}

    def expected(self, engine, version):
        return {key: row[version] for key, row in engine.files.items()}

    def test_apply_complete_backup_and_explicit_rollback(self):
        engine, _ = self.fixture()
        result = engine.apply()
        self.assertEqual(result['phase'], 'COMMITTED')
        self.assertEqual(self.checksums(engine), self.expected(engine, 'after'))
        self.assertEqual(len(list((engine.state / 'backup').iterdir())), 8)
        engine.verify_backups()
        self.assertEqual(engine.rollback()['phase'], 'ROLLED_BACK')
        self.assertEqual(self.checksums(engine), self.expected(engine, 'before'))

    def test_interrupted_apply_boundaries_recover_original_pair(self):
        for event in ('journal:PREPARING', 'backup:ls', 'journal:BACKED_UP',
                      'stage:ls', 'journal:STAGED', 'journal:APPLYING',
                      'publish:ls', 'publish:preload_js'):
            with self.subTest(event=event):
                def checkpoint(observed):
                    if observed == event:
                        raise SimulatedExit(event)
                engine, _ = self.fixture(checkpoint)
                with self.assertRaises(SimulatedExit):
                    engine.apply()
                engine.checkpoint = lambda _: None
                self.assertEqual(engine.rollback(recover=True)['phase'], 'ROLLED_BACK')
                self.assertEqual(self.checksums(engine), self.expected(engine, 'before'))

    def test_interrupted_rollback_can_resume(self):
        engine, _ = self.fixture()
        engine.apply()
        def checkpoint(event):
            if event == 'restore:ls':
                raise SimulatedExit(event)
        engine.checkpoint = checkpoint
        with self.assertRaises(SimulatedExit):
            engine.rollback()
        engine.checkpoint = lambda _: None
        self.assertEqual(engine.rollback(recover=True)['phase'], 'ROLLED_BACK')
        self.assertEqual(self.checksums(engine), self.expected(engine, 'before'))

    def test_new_live_owner_after_first_publish_blocks_until_stopped(self):
        engine, alive = self.fixture()
        def checkpoint(event):
            if event == 'publish:ls':
                alive[0] = True
        engine.checkpoint = checkpoint
        with self.assertRaises(RuntimeError):
            engine.apply()
        mixed = self.checksums(engine)
        self.assertEqual(mixed['ls'], engine.files['ls']['after'])
        self.assertEqual(mixed['preload_js'], engine.files['preload_js']['before'])
        with self.assertRaises(RuntimeError):
            engine.rollback(recover=True)
        self.assertEqual(self.checksums(engine), mixed)
        alive[0] = False
        engine.checkpoint = lambda _: None
        self.assertEqual(engine.rollback(recover=True)['phase'], 'ROLLED_BACK')
        self.assertEqual(self.checksums(engine), self.expected(engine, 'before'))

    def test_unknown_target_refuses_before_any_restore(self):
        engine, _ = self.fixture()
        engine.apply()
        Path(engine.files['preload_js']['path']).write_bytes(b'Unknown updater bytes')
        before = self.checksums(engine)
        journal = engine.journal.read_bytes()
        with self.assertRaises(ValueError):
            engine.rollback()
        self.assertEqual(self.checksums(engine), before)
        self.assertEqual(engine.journal.read_bytes(), journal)

    def test_missing_or_corrupt_backup_refuses_before_restore(self):
        for missing in (False, True):
            with self.subTest(missing=missing):
                engine, _ = self.fixture()
                engine.apply()
                backup = engine.state / 'backup/ls'
                if missing:
                    backup.unlink()
                else:
                    backup.write_bytes(b'Corrupted backup')
                before = self.checksums(engine)
                with self.assertRaises((ValueError, OSError)):
                    engine.rollback()
                self.assertEqual(self.checksums(engine), before)

    def test_live_owner_candidate_change_and_extra_sdk_refuse_apply(self):
        for mode in ('owner', 'candidate', 'extra-sdk'):
            with self.subTest(mode=mode):
                engine, alive = self.fixture()
                if mode == 'owner':
                    alive[0] = True
                elif mode == 'candidate':
                    Path(engine.files['ls']['source']).write_bytes(b'Unknown candidate')
                else:
                    (Path(engine.definition['sdkRoot']) / 'unowned.txt').write_text('preserve')
                before = self.checksums(engine)
                with self.assertRaises((ValueError, RuntimeError)):
                    engine.apply()
                self.assertEqual(self.checksums(engine), before)
                self.assertFalse(engine.journal.exists())

    def test_journal_mismatch_preserves_targets(self):
        engine, _ = self.fixture()
        engine.apply()
        record = json.loads(engine.journal.read_text())
        record['definitionSha256'] = '0' * 64
        engine.journal.write_text(json.dumps(record))
        before = self.checksums(engine)
        with self.assertRaises(ValueError):
            engine.rollback()
        self.assertEqual(self.checksums(engine), before)

    def test_concurrent_tool_lock_preserves_targets(self):
        engine, _ = self.fixture()
        before = self.checksums(engine)
        with transaction.exclusive_lock(engine.state.parent / (engine.state.name + '.lock')):
            with self.assertRaises(OSError):
                engine.apply()
        self.assertEqual(self.checksums(engine), before)
        self.assertFalse(engine.journal.exists())

    def test_recovery_needs_backups_not_original_candidate_worktree(self):
        engine, _ = self.fixture()
        engine.apply()
        for row in engine.files.values():
            if 'source' in row:
                Path(row['source']).unlink()
                row['source'] = str(engine.state.parent / 'removed-artifact' / Path(row['source']).name)
        recovered = transaction.HostTransaction(engine.definition, engine.state, lambda: None)
        self.assertEqual(recovered.rollback(recover=True)['phase'], 'COMMITTED')
        self.assertEqual(recovered.rollback()['phase'], 'ROLLED_BACK')
        self.assertEqual(self.checksums(recovered), self.expected(recovered, 'before'))

    def test_reapply_archives_original_journal_and_backups(self):
        engine, _ = self.fixture()
        first = engine.apply()
        engine.rollback()
        history = engine.state.with_name(engine.state.name + '-history-' + first['transactionId'])
        second = engine.apply()
        self.assertNotEqual(first['transactionId'], second['transactionId'])
        self.assertEqual(json.loads((history / 'journal.json').read_text())['phase'], 'ROLLED_BACK')
        for key, row in engine.files.items():
            self.assertEqual(transaction.digest(history / 'backup' / key), row['before'])
        self.assertEqual(self.checksums(engine), self.expected(engine, 'after'))

    def test_partial_rollback_intent_after_committed_recovers_original_pair(self):
        engine, _ = self.fixture()
        engine.apply()
        engine.journal.with_name('journal.json.new').write_bytes(b'{"phase":"ROLLING_BACK"')
        self.assertEqual(engine.rollback(recover=True)['phase'], 'ROLLED_BACK')
        self.assertEqual(self.checksums(engine), self.expected(engine, 'before'))
        self.assertFalse(engine.journal.with_name('journal.json.new').exists())

    def test_sdk_state_and_candidate_ancestor_aliases_refuse(self):
        for mode in ('sdk', 'state', 'source'):
            with self.subTest(mode=mode):
                engine, _ = self.fixture()
                root = engine.state.parent
                alias = root / 'synthetic-alias'
                original = (Path(engine.definition['sdkRoot']) if mode == 'sdk' else
                            root / 'artifacts' if mode == 'source' else root / 'physical-state-parent')
                original.mkdir(exist_ok=True)
                if os.name == 'nt':
                    result = subprocess.run(['powershell', '-NoProfile', '-Command',
                        'New-Item -ItemType Junction -Path $env:BL_TEST_ALIAS '
                        '-Target $env:BL_TEST_TARGET | Out-Null'],
                        env=dict(os.environ, BL_TEST_ALIAS=str(alias), BL_TEST_TARGET=str(original)),
                        capture_output=True, text=True, timeout=15)
                    self.assertEqual(result.returncode, 0, result.stderr)
                else:
                    alias.symlink_to(original, target_is_directory=True)
                before = self.checksums(engine)
                definition = json.loads(json.dumps(engine.definition))
                state = engine.state
                if mode == 'sdk':
                    definition['sdkRoot'] = str(alias)
                    for row in definition['files'].values():
                        if Path(row['path']).parent == original:
                            row['path'] = str(alias / Path(row['path']).name)
                elif mode == 'state':
                    state = alias / 'state'
                else:
                    definition['files']['ls']['source'] = str(alias / 'ls.bin')
                with self.assertRaises(ValueError):
                    guarded = transaction.HostTransaction(definition, state, lambda: None)
                    guarded.apply()
                self.assertEqual(self.checksums(engine), before)
