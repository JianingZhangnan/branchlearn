"""Invented AGY records. No real conversations or machine identifiers."""
import json

CID = "00000000-0000-4000-8000-000000000001"


def user(step, question, quotes=(), media=(), metadata_tail=""):
    mentions = "\n\n".join("@[Quote] is a [Text Block]:\n" + q for q in quotes)
    return {"step_index": step, "type": "USER_INPUT", "source": "USER_EXPLICIT",
            "status": "DONE", "created_at": "2026-01-01T00:00:00Z",
            "content": "<USER_REQUEST>\n" + question + "\n</USER_REQUEST>\n"
                       "<ADDITIONAL_METADATA>\n" + mentions + metadata_tail +
                       "\n</ADDITIONAL_METADATA>", "media": list(media)}


def answer(step, text, tool_calls=None):
    e = {"step_index": step, "type": "PLANNER_RESPONSE", "source": "MODEL",
         "status": "DONE", "created_at": "2026-01-01T00:00:01Z", "content": text}
    if tool_calls:
        e["tool_calls"] = tool_calls
    return e


def turn(step, question, text, quotes=(), **kwargs):
    return [user(step, question, quotes, **kwargs), answer(step + 1, text)]


def encode(entries):
    return "".join(json.dumps(e, ensure_ascii=False) + "\n" for e in entries)


ROOT_TEXT = "Aster group has an identity element.\n\n$$\\pi(s(g)s(h)) = gh = \\pi(s(gh))$$"
CHILD_TEXT = "Birch subgroup is stable under composition."
OTHER_TEXT = "Cedar orbit contains the selected point."


def dag():
    return (turn(0, "Explain Aster", ROOT_TEXT) +
            turn(2, "@[Quote] Explain Birch", CHILD_TEXT, ["Aster group has an identity element."]) +
            turn(4, "Explain Cedar", OTHER_TEXT) +
            turn(6, "@[Quote] Explain Delta", "Delta kernel is a normal subgroup.", [CHILD_TEXT]) +
            turn(8, "@[Quote] @[Quote] Compare", "Elm combines two branches.",
                 [OTHER_TEXT, "Delta kernel is a normal subgroup."]))
