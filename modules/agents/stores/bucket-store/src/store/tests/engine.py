#!/usr/bin/env python3
"""Local rclone object protocol fixture; reads each complete put before commit.

Each run adds a line to `runs.log` beside it: its command, and how many
names it listed, and one to `requests.log` for each request rclone would
make of a bucket. A file beside it named `slow`, `fails-partly` or
`bucket` makes it so."""
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import time

args = sys.argv[1:]
while args and args[0].startswith("--"):
    flag = args.pop(0)
    if flag == "--config":
        args.pop(0)
command = args.pop(0)
path = Path(args[-1])
listed = None
if "--files-from-raw" in args:
    listed = Path(args[args.index("--files-from-raw") + 1]).read_text().splitlines()
elif "--s3-no-head-object" in args:
    # With no list, rclone takes the path for a folder.
    sys.exit(4)


def ran(listed=0):
    with (Path(__file__).parent / "runs.log").open("a") as log:
        log.write(f"{command} {listed}\n")


def asked(times):
    """As many requests of a bucket as rclone 1.75.1 makes, as measured."""
    with (Path(__file__).parent / "requests.log").open("a") as log:
        log.write("asked\n" * times)


def pages(count):
    """The requests a listing of `count` names takes, and the one that
    asks whether its folder is an object."""
    return max(1, -(-count // 1000)) + 1


def beside():
    return sum(1 for _ in path.parent.iterdir()) if path.parent.is_dir() else 0


def none_there():
    """What rclone 1.75.1 says of a folder or an object that isn't there.

    A bucket has no folders, so there it says nothing, and doesn't fail."""
    if turned("bucket"):
        print("[]" if command == "lsjson" else "", end="")
        sys.exit(0)
    print("ERROR : error listing: directory not found", file=sys.stderr)
    sys.exit(3)


def turned(name):
    """Whether the test left a file `name` beside this, asking for more."""
    return (Path(__file__).parent / name).exists()


if command != "lsjson":
    ran()
once = listed is None or "--s3-no-head-object" in args
if command == "cat":
    asked(1 if listed else pages(beside()) + 2)
elif command == "rcat":
    asked(4)
elif command == "deletefile":
    asked(3)
elif command == "delete":
    asked(len(listed) * (1 if once else 2))
elif command == "copy":
    asked(len(listed) * (1 if once and "--use-server-modtime" in args else 2))
if command == "cat":
    if listed is not None:
        path = path / listed[0]
        if not path.is_file():
            # A bucket is asked for the object, and says there's none. A
            # disk is looked at first, and one that isn't there passed over.
            if turned("bucket"):
                print("NOTICE: Failed to cat: object not found", file=sys.stderr)
                sys.exit(4)
            sys.exit(0)
    if not path.is_file():
        none_there()
    count = int(args[args.index("--count") + 1])
    with path.open("rb") as source:
        sys.stdout.buffer.write(source.read(count))
elif command == "rcat":
    body = sys.stdin.buffer.read()
    if len(body) != int(args[args.index("--size") + 1]):
        sys.exit(1)
    if turned("slow"):
        # Long enough for every other writer to have read what it replaces.
        time.sleep(0.3)
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as target:
        target.write(body)
        aside = target.name
    os.replace(aside, path)
elif command == "deletefile":
    path.unlink(missing_ok=True)
elif command == "delete":
    for name in listed:
        (path / name).unlink(missing_ok=True)
elif command == "copy":
    source = Path(args[-2])
    names = listed
    if turned("bucket") and "--s3-no-head-object" in args:
        if not all((source / name).is_file() for name in names):
            print("NOTICE: Failed to copy: object not found", file=sys.stderr)
            sys.exit(4)
    if turned("fails-partly"):
        # Some arrive, and one is refused.
        names = names[:-1]
    for name in names:
        # One that isn't there is passed over, as rclone passes over it.
        if (source / name).is_file():
            (path / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / name, path / name)
    if turned("fails-partly"):
        print("ERROR : last: Failed to copy: object not found", file=sys.stderr)
        sys.exit(1)
elif command == "lsjson":
    if path.is_file():
        ran(1)
        asked(2)
        json.dump([{"Path": path.name, "Size": path.stat().st_size}], sys.stdout)
        sys.exit(0)
    if not path.is_dir():
        ran()
        asked(2)
        none_there()
    if "--dirs-only" in args:
        found = [item for item in sorted(path.iterdir()) if item.is_dir()]
    else:
        found = [item for item in sorted(path.rglob("*")) if item.is_file()]
    ran(len(found))
    untimed = {"--no-modtime", "--dirs-only", "--use-server-modtime"} & set(args)
    asked(pages(len(found)) + (0 if untimed else len(found)))
    json.dump([
        {
            "Path": str(item.relative_to(path)),
            "Size": item.stat().st_size,
            "ModTime": "" if "--no-modtime" in args else time.strftime(
                "%Y-%m-%dT%H:%M:%SZ", time.gmtime(item.stat().st_mtime)
            ),
        }
        for item in found
    ], sys.stdout)
else:
    sys.exit(2)
