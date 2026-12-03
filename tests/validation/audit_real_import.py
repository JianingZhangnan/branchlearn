"""Private local oracle for completed-turn, answer-byte and media completeness.

This reads only the explicitly supplied transcript and import directory. Reports
contain local identifiers: keep --report outside every Git worktree.
"""
import argparse
import hashlib
import json
from pathlib import Path
import re
from urllib.parse import unquote, urlparse


def expected_turns(path):
    turns, current = [], None

    def finish():
        if current and current['answers']:
            finals = [a for a in current['answers'] if not a.get('tool_calls')]
            selected = (finals or current['answers'])[-1]
            turns.append(dict(user=current['user'], answer=selected))

    for line in path.read_text(encoding='utf-8-sig').splitlines():
        if not line.strip():
            continue
        entry = json.loads(line)
        if entry.get('type') == 'USER_INPUT' and entry.get('source') == 'USER_EXPLICIT':
            finish()
            current = dict(user=entry, answers=[])
        elif current and entry.get('type') == 'PLANNER_RESPONSE' and entry.get('source') == 'MODEL' and entry.get('content', '').strip():
            current['answers'].append(entry)
    finish()
    return turns


def audit(transcript, session):
    state = json.loads((session / '.branchlearn/state.json').read_text(encoding='utf-8'))
    expected = expected_turns(transcript)
    nodes = state['nodes']
    issues, checked_media = [], []
    unique, collisions = {}, []
    for turn in expected:
        step = int(turn['user']['step_index'])
        if step in unique and turn != unique[step]:
            collisions.append(step)
        unique.setdefault(step, turn)
    if collisions:
        issues.append(dict(issue='source-identity-collision-requires-review', steps=sorted(set(collisions))))
    # Inspect every source record, including attachments on colliding identities.
    # A deduplication key must not silently remove evidence from the auditor.
    for turn in expected:
        step = int(turn['user']['step_index'])
        matches = [n for n in nodes.values() if n['user_step'] == step]
        if len(matches) != 1:
            issues.append(dict(step=step, issue='node-cardinality', actual=len(matches)))
            continue
        node = matches[0]
        nid = node['node_id']
        paths = [p for p in session.glob('*.md') if re.match('^' + re.escape(nid) + r'(?:\s|$)', p.stem)]
        if len(paths) != 1:
            issues.append(dict(step=step, issue='filename-cardinality'))
            continue
        raw = paths[0].read_bytes().decode('utf-8')
        marker = '\n## Answer\n'
        if marker not in raw:
            issues.append(dict(step=step, issue='missing-answer-heading'))
            continue
        body = raw.split(marker, 1)[1]
        # Strip only independently recognisable generated lines, preserving all
        # user prose and every byte within math/code blocks.
        body = re.sub(r'^> ↳ \[\[.*\n?', '', body, flags=re.M)
        body = body.split('\n## Branches\n', 1)[0].strip('\r\n')
        original = turn['answer']['content'].strip('\r\n')
        if body.encode('utf-8') != original.encode('utf-8'):
            issues.append(dict(step=step, issue='answer-bytes', node=nid,
                               source_sha256=hashlib.sha256(original.encode()).hexdigest(),
                               output_sha256=hashlib.sha256(body.encode()).hexdigest()))
        for media in turn['user'].get('media', []):
            uri = media.get('uri', '')
            if uri.startswith('file:'):
                uri = unquote(urlparse(uri).path).lstrip('/') if re.match(r'^file:///\w:', uri) else unquote(urlparse(uri).path)
            source = Path(uri)
            if not source.is_file():
                issues.append(dict(step=step, issue='source-media-missing'))
                continue
            digest = hashlib.sha256(source.read_bytes()).hexdigest()
            candidates = [p for p in (session / 'assets').glob('*') if p.is_file() and hashlib.sha256(p.read_bytes()).hexdigest() == digest]
            embedded = any('![[assets/' + p.name + ']]' in raw for p in candidates)
            checked_media.append(dict(step=step, sha256=digest, copies=len(candidates), embedded=embedded))
            if len(candidates) != 1 or not embedded:
                issues.append(dict(step=step, issue='media-copy-or-embed', sha256=digest))
    if len(nodes) != len(unique):
        issues.append(dict(issue='total-node-count', expected=len(unique), actual=len(nodes)))
    return dict(source_sha256=hashlib.sha256(transcript.read_bytes()).hexdigest(),
                expected_turns=len(expected), unique_user_steps=len(unique), actual_nodes=len(nodes),
                colliding_user_steps=sorted(set(collisions)),
                quote_turns=sum('@[Quote]' in t['user'].get('content', '') for t in expected),
                checked_media=checked_media, issues=issues, passed=not issues)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('transcript', type=Path)
    parser.add_argument('session', type=Path)
    parser.add_argument('--report', required=True, type=Path)
    args = parser.parse_args()
    target = args.report.resolve()
    if any((parent / '.git').exists() for parent in [target.parent, *target.parents]):
        parser.error('--report must be outside Git worktrees (private evidence)')
    result = audit(args.transcript, args.session)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text(json.dumps(result, ensure_ascii=False, indent=2), encoding='utf-8')
    print(json.dumps({k: result[k] for k in ['expected_turns', 'actual_nodes', 'quote_turns', 'passed']}))
    raise SystemExit(0 if result['passed'] else 1)
