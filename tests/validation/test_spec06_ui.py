"""Spec06 structural and geometric checks; actual app remains an independent gate."""
from html.parser import HTMLParser
import json
import os
from pathlib import Path
import subprocess
import unittest


class Markup(HTMLParser):
    def __init__(self, text):
        super().__init__()
        self.ids, self.tags, self.parents, self.stack = {}, [], {}, []
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        self.tags.append(tag)
        if 'id' in attrs:
            self.ids[attrs['id']] = (tag, attrs)
            self.parents[attrs['id']] = tuple(self.stack)
        if tag not in {'meta', 'link', 'input', 'br', 'img'}:
            self.stack.append(attrs.get('id') or tag)

    def handle_endtag(self, tag):
        if self.stack:
            self.stack.pop()


class Spec06Ui(unittest.TestCase):
    @property
    def directory(self):
        return Path(os.environ.get('BRANCHLEARN_PLUGIN_DIR', Path(__file__).resolve().parents[2] / 'agy-plugin')) / 'sidecars/tree'

    def test_deleted_header_and_duplicate_title_are_absent_from_real_markup(self):
        html = (self.directory / 'index.html').read_text(encoding='utf8')
        dom = Markup(html)
        self.assertNotIn('header', dom.tags)
        self.assertNotIn('h1', dom.tags)
        for removed in ['node-title', 'count', 'status', 'question', 'answer', 'quotes', 'preview', 'raw-markdown']:
            self.assertNotIn(removed, dom.ids)
        for retained in ['topic', 'import-history', 'unbind', 'canvas', 'fit', 'latest', 'fullscreen']:
            self.assertIn(retained, dom.ids)
        self.assertTrue(any(attrs.get('aria-label') for _, attrs in dom.ids.values()))

    def test_title_controls_share_one_form_and_only_bottom_button_opens_obsidian(self):
        html = (self.directory / 'index.html').read_text(encoding='utf8')
        dom = Markup(html)
        self.assertEqual(dom.ids['node-name'][0], 'input')
        for control in ['node-id', 'node-name']:
            self.assertEqual(dom.parents[control][-1], 'rename-form')
        self.assertIn('在 Obsidian 中打开', html)
        self.assertNotIn('打开 AGY 原会话', html)
        self.assertEqual(html.count('id="node-name"'), 1)

    def run_graph(self, scenario):
        result = subprocess.run(['node', str(Path(__file__).with_name('vertical_graph_fixture.mjs')),
                                 str(self.directory.resolve()), scenario], capture_output=True,
                                text=True, encoding='utf8', timeout=15)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertTrue(json.loads(result.stdout)['pass'])

    def test_numeric_vertical_roots_sideways_subtrees_and_no_card_overlap(self):
        self.run_graph('placement')

    def test_tree_and_cross_branch_merge_edges_avoid_card_text(self):
        self.run_graph('routing')

    def test_existing_canvas_controls_and_single_double_click_remain_distinct(self):
        self.run_graph('controls')
