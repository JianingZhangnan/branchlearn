"""Authenticated companion orchestration boundaries using invented child streams."""
import json
import os
from pathlib import Path
import subprocess
import unittest


class NativeNavigationContract(unittest.TestCase):
    def run_case(self, case):
        root = Path(__file__).resolve().parents[2]
        plugin = Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR', root / 'agy-plugin'))
        result = subprocess.run(['node', str(Path(__file__).with_name('native_navigation_fixture.mjs')),
                                 str(plugin.resolve() / 'sidecars/tree/native_navigation.mjs'), case],
                                capture_output=True, text=True, encoding='utf8', timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)['pass'])

    def test_http_cannot_supply_native_target_or_window(self):
        self.run_case('reject_client_target')

    def test_bound_request_and_cross_source_ownership(self):
        self.run_case('bound_and_owner')

    def test_mismatched_step_or_unrestored_layout_refuses_success(self):
        for case in ['wrong_step_or_restore', 'maximized_receipt', 'missing_layout']:
            with self.subTest(case=case):
                self.run_case(case)

    def test_unrelated_request_receipt_fails(self):
        self.run_case('wrong_request')

    def test_exit_without_content_receipt_fails(self):
        self.run_case('exit_without_receipt')

    def test_cancelled_operation_cannot_report_success(self):
        self.run_case('cancel_prevents_success')

    def test_superseding_request_waits_for_previous_helper_exit(self):
        self.run_case('supersede_waits_for_exit')

    def test_closed_service_starts_no_more_helpers(self):
        self.run_case('close_prevents_new_work')

    def test_obsolete_input_policy_and_wrong_owner_refused(self):
        for case in ['obsolete_input_policy', 'wrong_binding_owner']:
            with self.subTest(case=case):
                self.run_case(case)

    def test_failed_input_kind_and_original_phase_survive_for_diagnosis(self):
        self.run_case('input_classification_diagnostic')

    def test_diagnostic_pause_default_off_overrides_parent_and_client(self):
        self.run_case('pause_default_and_client_override')

    def test_diagnostic_pause_scope_consumption_and_wrong_cid_disarm(self):
        self.run_case('pause_scope_once_and_disarm')

    def test_diagnostic_pause_expiry_stop_and_close(self):
        self.run_case('pause_expiry_stop_and_close')

    def test_diagnostic_pause_rejects_invalid_configuration_and_unsolicited_progress(self):
        for case in ['invalid_pause_configuration', 'unsolicited_pause_receipt']:
            with self.subTest(case=case):
                self.run_case(case)

    def test_bounded_foreground_recovery_does_not_uncancel_navigation(self):
        self.run_case('recovery_deadline')

    def test_foreground_recovery_rejects_malformed_or_extended_deadline(self):
        for suffix in ['past', 'future', 'type', 'extension']:
            with self.subTest(suffix=suffix):
                self.run_case('invalid_recovery_' + suffix)
