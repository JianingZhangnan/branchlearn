"""Original source identity and native ordinal contracts; invented records only."""
import json
import unittest
from fixtures import CID, ROOT_TEXT, OTHER_TEXT, turn, user
from test_cli_contract import CliContract


class NativeMapping(CliContract):
    def target(self, node):
        return json.loads(self.run_cli('source-target', self.out, node).stdout)

    def test_sparse_steps_and_unanswered_user_are_in_native_sequence(self):
        entries = turn(2, 'first invented prompt', ROOT_TEXT)
        entries += [user(8, 'unanswered interrupted prompt')]
        entries += turn(101, 'later invented prompt', OTHER_TEXT)
        self.import_(entries)
        result = self.target('2')
        self.assertEqual(result['userStep'], 101)
        self.assertEqual(result['timelineMappings'], [{'ordinal': 3, 'total': 3}])
        self.assertTrue(result['mappingVerified'])

    def test_pending_tail_counts_in_total_for_older_node(self):
        self.import_(turn(6, 'complete invented prompt', ROOT_TEXT) +
                     [user(300, 'pending tail')])
        result = self.target('1')
        self.assertEqual(result['timelineMappings'], [{'ordinal': 1, 'total': 2}])

    def test_edited_source_step_uses_latest_record_once(self):
        self.import_(turn(2, 'original invented prompt', ROOT_TEXT))
        self.write(turn(2, 'changed conflicting user', ROOT_TEXT) +
                   turn(2, 'original invented prompt', ROOT_TEXT))
        result = self.target('1')
        self.assertEqual(result['timelineMappings'], [{'ordinal': 1, 'total': 1}])
        self.assertTrue(result['questionUnique'])

    def test_revised_source_tags_use_latest_presentation_without_archive_mutation(self):
        original = turn(2, 'original invented prompt', ROOT_TEXT)
        self.import_(original)
        before = {str(p.relative_to(self.out)): p.read_bytes()
                  for p in self.out.rglob('*') if p.is_file()}
        for tags in [['voice_turn'], ['other_native_presentation']]:
            with self.subTest(tags=tags):
                changed = json.loads(json.dumps(original))
                changed[0]['tags'] = tags
                self.write(original + changed + [user(8, 'pending native turn')])
                result = self.target('1')
                self.assertEqual(result['timelineMappings'], [{'ordinal': 1, 'total': 2}])
                self.assertEqual(before, {str(p.relative_to(self.out)): p.read_bytes()
                                         for p in self.out.rglob('*') if p.is_file()})

    def test_latest_tags_control_voice_turn_filtering(self):
        original = turn(2, 'original invented prompt', ROOT_TEXT)
        self.import_(original)
        for old_tags, new_tags, totals in [([], ['voice_turn'], [3, 2]),
                                           (['voice_turn'], [], [3])]:
            with self.subTest(tags=new_tags):
                old = user(8, 'pending voice prompt')
                new = user(8, 'edited pending voice prompt')
                old['tags'], new['tags'] = old_tags, new_tags
                self.write(original + [old, new, user(14, 'pending tail')])
                self.assertEqual(self.target('1')['timelineMappings'],
                                 [{'ordinal': 1, 'total': total} for total in totals])

    def test_metadata_only_revision_does_not_block_target(self):
        original = turn(2, 'original invented prompt', ROOT_TEXT)
        self.import_(original)
        revised = user(2, 'original invented prompt',
                       metadata_tail='\nThe current local time is: 2026-12-04T19:00:00+08:00.')
        self.write(original + [revised])
        self.assertTrue(self.target('1')['mappingVerified'])

    def test_edit_at_another_step_does_not_block_any_existing_node(self):
        entries = turn(0, 'first invented prompt', ROOT_TEXT)
        entries += turn(29, 'second invented prompt', OTHER_TEXT)
        entries += turn(36, 'third invented prompt', 'third answer')
        entries += turn(36, 'edited third invented prompt', 'edited third answer')
        entries += turn(42, 'fourth invented prompt', 'fourth answer')
        self.import_(entries)
        for index in range(1, 5):
            with self.subTest(node=index):
                result = self.target(str(index))
                self.assertEqual(result['timelineMappings'], [{'ordinal': index, 'total': 4}])
                self.assertTrue(result['mappingVerified'])

    def test_unanswered_edit_at_another_step_counts_once(self):
        self.import_(turn(2, 'original invented prompt', ROOT_TEXT))
        self.write(turn(2, 'original invented prompt', ROOT_TEXT) +
                   [user(8, 'pending prompt'), user(8, 'edited pending prompt')])
        self.assertEqual(self.target('1')['timelineMappings'], [{'ordinal': 1, 'total': 2}])

    def test_unanswered_edit_of_target_does_not_use_old_question(self):
        self.import_(turn(2, 'original invented prompt', ROOT_TEXT))
        self.write(turn(2, 'original invented prompt', ROOT_TEXT) +
                   [user(2, 'edited pending prompt')])
        result = self.run_cli('source-target', self.out, '1', check=False)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn('source question was edited', result.stderr)

    def test_question_uniqueness_uses_latest_content_including_pending_edits(self):
        question = 'original invented prompt'
        self.import_(turn(2, question, ROOT_TEXT))
        for old, new, unique in [('different prompt', question, False),
                                 (question, 'different prompt', True)]:
            with self.subTest(unique=unique):
                self.write(turn(2, question, ROOT_TEXT) + [user(8, old), user(8, new)])
                self.assertEqual(self.target('1')['questionUnique'], unique)

    def test_identical_duplicate_source_inputs_do_not_add_native_turn(self):
        original = turn(2, 'original invented prompt', ROOT_TEXT)
        self.import_(original)
        self.write(original + original + [user(8, 'pending native turn')])
        result = self.target('1')
        self.assertEqual(result['timelineMappings'], [{'ordinal': 1, 'total': 2}])
        self.assertTrue(result['questionUnique'])

    def test_same_question_at_distinct_pending_or_completed_steps_is_not_unique(self):
        question = 'Explain this invented repeated source question'
        self.import_(turn(2, question, ROOT_TEXT))
        for duplicate in [[user(8, question)], turn(8, question, OTHER_TEXT)]:
            with self.subTest(pending=len(duplicate) == 1):
                self.write(turn(2, question, ROOT_TEXT) + duplicate)
                self.assertFalse(self.target('1')['questionUnique'])

    def test_full_question_uniqueness_uses_more_than_first_eighty_characters(self):
        prefix = 'Common invented source question prefix ' * 8
        self.import_(turn(2, prefix + ' ending Alpha', ROOT_TEXT) +
                     turn(8, prefix + ' ending Beta', OTHER_TEXT))
        self.assertTrue(self.target('1')['questionUnique'])
        self.assertTrue(self.target('2')['questionUnique'])

    def test_normalized_equivalent_question_is_conservatively_ambiguous(self):
        self.import_(turn(2, 'Explain Ａｓｔｅｒ group?', ROOT_TEXT))
        self.write(turn(2, 'Explain Ａｓｔｅｒ group?', ROOT_TEXT) +
                   [user(8, 'explain aster GROUP!')])
        self.assertFalse(self.target('1')['questionUnique'])

    def test_incomplete_original_source_fails_without_ordinal_guess(self):
        self.import_(turn(2, 'original invented prompt', ROOT_TEXT))
        with self.transcript.open('a', encoding='utf8') as stream:
            stream.write('{"type":"USER_INPUT",')
        result = self.run_cli('source-target', self.out, '1', check=False)
        self.assertNotEqual(result.returncode, 0)

    def test_cross_source_uses_original_native_sequence(self):
        other = CID[:-1] + '2'
        source = self.root / 'other.jsonl'
        self.import_(turn(2, 'owner prompt', ROOT_TEXT))
        source.write_text(__import__('fixtures').encode(
            turn(10, 'other first', OTHER_TEXT) + [user(11, 'pending other')] +
            turn(99, 'other later', 'final invented response')), encoding='utf-8')
        self.run_cli('import', source, '--out', self.out, '--conversation-id', other)
        result = self.target('3')
        self.assertEqual(result['sourceConversationId'], other)
        self.assertEqual(result['userStep'], 99)
        self.assertEqual(result['timelineMappings'], [{'ordinal': 3, 'total': 3}])


def load_tests(loader, standard_tests, pattern):
    return unittest.TestSuite(NativeMapping(name) for name in loader.getTestCaseNames(NativeMapping)
                              if name in NativeMapping.__dict__)
