"""The skills of the profile Hermes works on that are still as Hermes
shipped them, by Hermes's own rule (`tools.skills_sync`): each one's folder,
relative to its skills folder, as JSON. A bundled skill its owner changed, or
added a file to, is not one.
"""
import json
import sys

from tools.skill_usage import read_skill_name
from tools.skills_sync import _matches_origin_hash, _read_manifest, _skills_dir

manifest = _read_manifest()
root = _skills_dir()
unchanged = []
for skill in root.rglob("SKILL.md"):
    origin = manifest.get(read_skill_name(skill, skill.parent.name))
    if origin and _matches_origin_hash(skill.parent, origin):
        unchanged.append(skill.parent.relative_to(root).as_posix())
json.dump(unchanged, sys.stdout)
