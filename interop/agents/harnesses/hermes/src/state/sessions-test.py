# Hermes's storage interface standing in for `sessions.py`'s test: rows
# kept in a JSON file between runs, the store's `maintenance.import_sessions`
# taking each new id and skipping one it holds, as Hermes's SQLite store
# does. The sessions asked for come from a file, on stdin.
import json
import os
import sys
import types

ROWS = os.environ["SESSIONS_TEST_ROWS"]
sys.stdin = open(os.environ["SESSIONS_TEST_ASKED"])


def load():
    try:
        with open(ROWS) as file:
            return json.load(file)
    except FileNotFoundError:
        return {}


class Record:
    def __init__(self, row):
        self.session_id = row["id"]


class Result:
    def __init__(self, ok, errors):
        self.ok = ok
        self.errors = tuple(errors)


class Sessions:
    def get_by_title(self, title):
        row = next((row for row in load().values() if row.get("title") == title), None)
        return Record(row) if row else None


class Maintenance:
    def import_sessions(self, sessions):
        rows = load()
        for session in sessions:
            if any(not message.get("role") for message in session["messages"]):
                return Result(False, [{"error": "role must be a non-empty string"}])
            if session["id"] not in rows:
                rows[session["id"]] = session
        with open(ROWS, "w") as file:
            json.dump(rows, file)
        return Result(True, [])

    def export_all(self, source, include_compacted, include_inactive):
        return tuple(load().values())


class Store:
    sessions = Sessions()
    maintenance = Maintenance()

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        return False


assembly = types.ModuleType("persistence_assembly")
assembly.open_persistence = lambda scope: Store()
assembly.profile_scope = lambda: "default"
sys.modules["persistence_assembly"] = assembly
cli = types.ModuleType("hermes_cli")
export = types.ModuleType("hermes_cli.session_export")
export.to_legacy_export_dict = lambda row: row
cli.session_export = export
sys.modules["hermes_cli"] = cli
sys.modules["hermes_cli.session_export"] = export
