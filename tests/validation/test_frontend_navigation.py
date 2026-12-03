"""Controlled caller/ACK contracts; actual native navigation remains a UI gate."""
import json
import os
from pathlib import Path
import subprocess
import unittest


class FrontendNavigation(unittest.TestCase):
    def test_native_helper_correlates_receipt_and_restores_retained_canvas_label(self):
        self.run_scenario('native_success')

    def test_native_helper_rejects_wrong_source_step(self):
        self.run_scenario('native_bad_step')

    def test_native_helper_rejects_unrestored_layout(self):
        for case in ['native_bad_restore', 'native_maximized', 'native_missing_layout']:
            with self.subTest(case=case):
                self.run_scenario(case)

    def test_unrelated_conversation_cancels_pending_native_helper(self):
        self.run_scenario('native_unrelated_cid')

    def run_scenario(self, scenario):
        root = Path(__file__).resolve().parents[2]
        plugin = Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR', root / 'agy-plugin'))
        fixture = Path(__file__).with_name('frontend_navigation_fixture.mjs')
        result = subprocess.run(['node', str(fixture),
                                 str(plugin.resolve() / 'sidecars/tree/app.js'), scenario],
                                capture_output=True, text=True, encoding='utf-8', timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)['pass'])

    def test_supported_uses_original_step_and_correlated_receipt(self):
        self.run_scenario('supported_success')

    def test_unsupported_host_keeps_explicit_conversation_only_gap(self):
        self.run_scenario('unsupported_fallback')

    def test_sdk_failure_does_not_claim_success_or_fallback(self):
        self.run_scenario('sdk_rejection')

    def test_malformed_or_mismatched_ack_refuses_success(self):
        self.run_scenario('malformed_receipt')

    def test_unresponsive_capability_times_out_and_cleans_timer(self):
        self.run_scenario('timeout')

    def test_unverified_source_never_calls_host(self):
        self.run_scenario('unverified_source')

    def test_superseded_source_resolution_never_navigates(self):
        self.run_scenario('superseded_source')

    def test_late_old_failure_cannot_override_new_navigation(self):
        self.run_scenario('late_old_failure')

    def test_conversation_change_discards_pending_source(self):
        self.run_scenario('conversation_change')

    def test_unrelated_conversation_discards_late_sdk_failure_before_poll(self):
        self.run_scenario('unrelated_conversation_late_failure')
