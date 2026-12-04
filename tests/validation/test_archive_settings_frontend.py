"""Deferred real frontend callbacks, synthetic host only; actual picker is a UI gate."""
import json
import os
from pathlib import Path
import subprocess
import unittest


class ArchiveSettingsFrontend(unittest.TestCase):
    def scenario(self,name):
        root=Path(__file__).resolve().parents[2]
        plugin=Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR',root/'agy-plugin'))
        result=subprocess.run(['node',str(Path(__file__).with_name('frontend_navigation_fixture.mjs')),
                               str(plugin.resolve()/'sidecars/tree/app.js'),name],
                              capture_output=True,text=True,encoding='utf8',timeout=15)
        self.assertEqual(result.returncode,0,result.stderr)
        self.assertTrue(json.loads(result.stdout)['pass'])

    def test_manual_cancel_discards_unsaved_input_without_apply(self):
        self.scenario('settings_manual_cancel')

    def test_late_native_result_cannot_refill_closed_and_reopened_dialog(self):
        self.scenario('settings_old_browse_after_reopen')

    def test_late_native_result_cannot_refill_after_current_conversation_changes(self):
        self.scenario('settings_old_browse_after_cid_change')

    def test_existing_debounce_preview_does_not_discard_valid_picker_selection(self):
        self.scenario('settings_preview_during_browse')
