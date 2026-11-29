"""Transcribe the CAL-02 section 3 test vectors into vectors.tsv.

Usage: py -3 -I extract_vectors.py <path to CAL-02.md> <output vectors.tsv>
Columns: section, id, expression (fr-FR form), fr-FR text, en-US text.
"""
import re
import sys

src, out = sys.argv[1], sys.argv[2]
section = None
rows = []
in_vectors = False
for line in open(src, encoding="utf-8"):
    line = line.rstrip("\n")
    if line.startswith("## 3."):
        in_vectors = True
    elif line.startswith("## ") and in_vectors:
        break
    m = re.match(r"### (3\.\d+) ", line)
    if m:
        section = m.group(1)
        continue
    if not in_vectors or section is None or not line.startswith("| "):
        continue
    cells = [c.strip() for c in line.strip("|").split(" | ")]
    if len(cells) != 5 or cells[0] in ("ID",) or set(cells[0]) <= set("-"):
        continue
    vid, expr, fr, en, _source = cells
    assert expr.startswith("`") and expr.endswith("`"), line
    expr = expr[1:-1]
    for cell in (expr, fr, en):
        assert "\t" not in cell
    rows.append((section, vid, expr, fr, en))

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("section\tid\texpr_fr\tfr_FR\ten_US\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
print(len(rows), "vectors")
