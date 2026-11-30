"""Transcribes the 73 vectors of FND-04 §3, and the 3 vectors added in
v1.1, into fnd04.tsv; the v1.1 records of `fnd3` into fnd04_fnd3.tsv.

Usage: python transcribe_fnd04.py <path to FND-04.md>
Writes next to this script. Columns: id, reopen (1 when the file was
closed and reopened just before the line, from the notes on the vectors),
operation, state, ids. fnd04_fnd3.tsv: the found set of the v1.1
vectors, id and t (empty for the records of `fnd`, 1-33, whose t is in
fnd_data.tsv).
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

vectors, fnd3 = [], []
for line in spec.splitlines():
    if line.startswith("## 4."):
        break
    if line.startswith("**Vectors added in v1.1**"):
        # "The found set held records 15, 16 and 52–68. Records 52–56 have
        # an empty `t`; records 57–68 have the `t` values `ab`, …"
        held = re.search(r"found set held records ([^.]*)\.", line).group(1)
        found = set()
        for a, b in re.findall(r"(\d+)(?:–(\d+))?", held):
            found.update(range(int(a), int(b or a) + 1))
        e0, e1 = map(int, re.search(r"Records (\d+)–(\d+) have an empty", line).groups())
        m = re.search(r"records (\d+)–(\d+) have the `t` values (.*), in that order", line)
        values = re.findall(r"`([^`]*)`", m.group(3))
        v0, v1 = int(m.group(1)), int(m.group(2))
        assert len(values) == v1 - v0 + 1, values
        t = {i: "" for i in range(e0, e1 + 1)}
        t.update({v0 + i: v for i, v in enumerate(values)})
        fnd3 = [[str(i), t.get(i, "")] for i in sorted(found)]
        assert set(t) <= found
        continue
    c = [x.strip() for x in line.strip().strip("|").split("|")]
    if len(c) == 4 and re.fullmatch(r"[A-Z]\d\d", c[0]):
        op = c[1].replace("`", "")
        vectors.append([c[0], "1" if c[0] in reopen else "", op, c[2], c[3]])

assert len(vectors) == 73 + 3, len(vectors)
assert len(reopen) == 4, reopen
assert len(fnd3) == 19, fnd3
with open(here / "fnd04.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\treopen\toperation\tstate\tids\n")
    for row in vectors:
        f.write("\t".join(row) + "\n")
with open(here / "fnd04_fnd3.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tt\n")
    for row in fnd3:
        f.write("\t".join(row) + "\n")
print(len(vectors), "vectors,", len(fnd3), "fnd3 records")
