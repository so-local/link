"""Hermes's sessions for Link's ASP, through its own storage interface:
the store `persistence_assembly` opens for the profile Hermes works on.

`export` prints every session, each message its owner or Hermes said;
`import` takes sessions on stdin, each into a session of ACP's, once,
and prints each one's new id by its old, with why Hermes refused any
other. An imported session is a plain
`acp` row, with no route or provenance, so Hermes's gateway adopts it as
the owner's own when ACP's `session/resume` names it: a row carrying
`origin_json`, as `import_foreign_history` writes, it only shows read-only,
and its resume answers `not_found`.
"""
import hashlib
import json
import sys
import uuid

from hermes_cli.session_export import to_legacy_export_dict
from persistence_assembly import open_persistence, profile_scope


def message(raw):
    fields = ("role", "content", "tool_calls", "tool_call_id", "reasoning_content", "reasoning_details")
    result = {k: raw[k] for k in fields if raw.get(k) is not None and (k in ("role", "content") or raw[k])}
    if raw.get("is_summary"):
        result["is_summary"] = True
    if not result.get("reasoning_content") and raw.get("reasoning"):
        result["reasoning_content"] = raw["reasoning"]
    if isinstance(result.get("tool_calls"), str):
        try:
            result["tool_calls"] = json.loads(result["tool_calls"])
        except ValueError:
            pass  # Its reader names this session as left, and takes the others.
    result["raw"] = raw
    return result


def mint(session):
    """The id of `session`'s import: the same thread at the same state
    always the same, so a second import of it is the first's, and a later
    version of it a new snapshot. It has the shape of an id `hermes acp`
    mints (a version 4 UUID)."""
    portable = json.dumps(session["portable"], sort_keys=True, separators=(",", ":"))
    digest = hashlib.sha256((session["id"] + "\n" + portable).encode()).digest()
    return str(uuid.UUID(bytes=digest[:16], version=4))


def say(answer):
    """Prints `answer`. Half of a character, as text cut in its middle ends
    with, is no JSON to its reader: it's printed as the sign for one lost."""
    text = json.dumps(answer, ensure_ascii=False)
    whole = text.encode("utf-16-le", "surrogatepass").decode("utf-16-le", "replace")
    sys.stdout.buffer.write(whole.encode())


def main():
    with open_persistence(profile_scope()) as store:
        if sys.argv[1] == "export":
            # One at a time, as long as they are together.
            before = b"["
            for export in store.maintenance.export_all(None, True, True):
                session = to_legacy_export_dict(export)
                messages = [message(m) for m in session.get("messages") or []]
                sys.stdout.buffer.write(before)
                say({"id": session["id"], "title": session.get("title"), "messages": messages})
                before = b","
            sys.stdout.buffer.write(b"[]" if before == b"[" else b"]")
        elif sys.argv[1] == "import":
            taken, refused = {}, {}
            for session in json.load(sys.stdin):
                made = mint(session)
                title = session.get("title")
                held = store.sessions.get_by_title(title) if title else None
                if held and held.session_id != made:
                    # Titles are unique in a profile; the id's tail keeps it readable.
                    title = f"{title} ({made[-12:]})"
                result = store.maintenance.import_sessions([{
                    "id": made, "source": "acp", "title": title,
                    "cwd": session["cwd"], "messages": session["messages"],
                }])
                if result.ok:
                    taken[session["id"]] = made
                else:
                    refused[session["id"]] = str(list(result.errors))
            say({"taken": taken, "refused": refused})

main()
