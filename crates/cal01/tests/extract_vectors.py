"""Transcribe the CAL-01 section 3 test vectors into vectors.tsv.

Usage: py -3 -I extract_vectors.py <path to CAL-01.md> <output vectors.tsv>
Columns: section, id, file (fr/en), expression, expected, selected.
- 3.1/3.2: one row per file; `{d}` becomes `,` (fr) or `.` (en);
  expected is the Text cell ("error N", "(empty)" or the text).
- 3.3: expected is the alert message, selected the highlighted part.
- 3.4: fr file; expected is the text shown.
"""
import re
import sys

src, out = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
w = re.search(r"fr-FR: `(.+?)`\.\n", text).group(1)  # the `$w` batch line


def cells(line):
    parts = re.split(r"(?<!\\)\|", line.strip())[1:-1]
    return [p.strip().replace("\\|", "|") for p in parts]


def code(cell):
    if cell.startswith("``") and cell.endswith("``"):
        c = cell[2:-2]
        # Markdown strips one space on each side when both are present.
        return c[1:-1] if c.startswith(" ") and c.endswith(" ") else c
    if cell == "(empty formula)":
        return ""
    if cell == "$w" or cell.startswith("CAL-15 TS07 batch line"):
        return w
    if cell == "(nothing)":
        return ""
    return cell


rows, section, counts = [], None, {}
for line in text.splitlines():
    m = re.match(r"### (3\.\d) ", line)
    if m:
        section = m.group(1)
        continue
    if line.startswith("## 4"):
        break
    if section is None or not line.startswith("|") or line.startswith("|---"):
        continue
    c = cells(line)
    if c[0] in ("ID", "File", "Expression"):
        continue
    counts[section] = counts.get(section, 0) + 1
    n = counts[section]
    if section in ("3.1", "3.2"):
        for f, d, exp in (("fr", ",", c[2]), ("en", ".", c[3])):
            rows.append((section, c[0], f, code(c[1]).replace("{d}", d), exp, ""))
    elif section == "3.3":
        f = "fr" if c[0] == "fr-FR" else "en"
        rows.append((section, f"EN{n:02}", f, code(c[1]), c[2], code(c[3])))
    else:
        rows.append((section, f"DV{n:02}", "fr", code(c[0]), c[1], ""))

assert counts == {"3.1": 90, "3.2": 118, "3.3": 40, "3.4": 16}, counts
with open(out, "w", encoding="utf-8", newline="\n") as o:
    o.write("section\tid\tfile\texpression\texpected\tselected\n")
    for r in rows:
        assert not any("\t" in x or "\n" in x for x in r), r
        o.write("\t".join(r) + "\n")
print(len(rows), "rows")
