"""Confirmation lifecycle at the real Sidecar adapter, with invented CLI receipts."""
import json
import os
from pathlib import Path
import subprocess
import unittest


class ArchiveSettingsTokens(unittest.TestCase):
    def check_case(self,case):
        root=Path(__file__).resolve().parents[2]
        plugin=Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR',root/'agy-plugin'))
        result=subprocess.run(['node',str(Path(__file__).with_name('archive_settings_fixture.mjs')),
                               str(plugin.resolve()/'sidecars/tree/archive_settings.mjs'),case],
                              capture_output=True,text=True,encoding='utf8',timeout=15)
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertTrue(json.loads(result.stdout)['pass'])

    def test_opaque_summary_exact_confirmed_plan_and_replay_refusal(self):
        self.check_case('opaque_exact_plan_and_replay')

    def test_expired_wrong_owner_and_restarted_service_tokens_cannot_apply(self):
        self.check_case('expiry_owner_and_restart')

    def test_client_filesystem_paths_rejected_and_failed_apply_never_replans(self):
        self.check_case('client_paths_and_hash_failure_do_not_replan')

    def test_concurrent_application_refuses_second_execution_without_losing_confirmation(self):
        self.check_case('concurrent_apply_keeps_other_confirmation_pending')

    def test_same_owner_new_preview_invalidates_older_confirmation(self):
        self.check_case('new_owner_preview_invalidates_old_confirmation')

    def test_delayed_old_preview_cannot_replace_latest_confirmation(self):
        self.check_case('out_of_order_preview')

    def test_picker_cancel_does_not_save_and_nonwindows_manual_fallback(self):
        self.check_case('picker_cancel_and_nonwindows_fallback')
