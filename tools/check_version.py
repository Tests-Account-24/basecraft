"""Fails unless every crate under crates/ has the version of the release tag:
python tools/check_version.py v0.1.3. The release workflow's first job."""
import re, sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
want = sys.argv[1].removeprefix("v")
found = {p.parent.name: re.search(r'^version = "(.*?)"', p.read_text("utf-8"), re.M).group(1)
         for p in sorted((root / "crates").glob("*/Cargo.toml"))}
wrong = [f"{name} is {v}" for name, v in found.items() if v != want]
assert found, "no crates found"
if wrong:
    sys.exit(f"The tag says {want}, but " + ", ".join(wrong))
print(f"{len(found)} crates at {want}")
