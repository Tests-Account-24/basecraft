"""Transcribes the 73 vectors of FND-04 §3 into fnd04.tsv.

Usage: python transcribe_fnd04.py <path to FND-04.md>
Writes next to this script. Columns: id, reopen (1 when the file was
closed and reopened just before the line, from the notes on the vectors),
operation, state, ids.
"""
import pathlib
import re
import sys

spec = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
here = pathlib.Path(__file__).parent

reopen = set()
for line in spec.splitlines():
    m = re.search(r"closed and reopened \*\*just before\*\* ([^.]*)", line)
    if m:
        reopen.update(re.findall(r"R\d\d", m.group(1)))

vectors = []
for line in spec.splitlines():
    if line.startswith("## 4."):
        break
    c = [x.strip() for x in line.strip().strip("|").split("|")]
    if len(c) == 4 and re.fullmatch(r"[A-Z]\d\d", c[0]):
        op = c[1].replace("`", "")
        vectors.append([c[0], "1" if c[0] in reopen else "", op, c[2], c[3]])

assert len(vectors) == 73, len(vectors)
assert len(reopen) == 4, reopen
with open(here / "fnd04.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\treopen\toperation\tstate\tids\n")
    for row in vectors:
        f.write("\t".join(row) + "\n")
print(len(vectors), "vectors")
