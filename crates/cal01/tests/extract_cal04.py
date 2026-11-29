"""Transcribe the CAL-04 section 3 test vectors into cal04.tsv.

Usage: py -3 -I extract_cal04.py <path to CAL-04.md> <output cal04.tsv>
Columns: section, id, expression, a, b, c.
- 3.1: a is the Result cell.
- 3.2: a is Wrapped, b is Shown. XL rows are numbered XL01...
- 3.2r (recursion bisection): the expression of section 2.4 with N;
  a is Shown, b is $n afterwards.
- 3.3: a, b, c are Text, Number, Err.
- 3.3m (missing names, find, layout): a is Shown.
"""
import re
import sys

src, out = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
rec = re.search(r"construction `(Let\(\[\$n=0;.*?\]\;Evaluate\(\$f\)\))`", text).group(1)


def cells(line):
    parts = re.split(r"(?<!\\)\|", line.strip())[1:-1]
    return [p.strip().replace("\\|", "|") for p in parts]


def code(cell):
    if cell.startswith("``") and cell.endswith("``"):
        c = cell[2:-2]
        return c[1:-1] if c.startswith(" ") and c.endswith(" ") else c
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
    if c[0] in ("ID", "Expression", "Expression (alone in the Data Viewer)"):
        sub = section + ("m" if c[0].startswith("Expression") else "")
        continue
    if c[0] == "N":
        sub = "3.2r"
        continue
    counts[sub] = counts.get(sub, 0) + 1
    n = counts[sub]
    if sub == "3.1":
        rows.append((sub, c[0], code(c[1]), c[2], "", ""))
    elif sub == "3.2":
        if c[0] == "XL":
            counts["XL"] = counts.get("XL", 0) + 1
        i = f"XL{counts['XL']:02}" if c[0] == "XL" else c[0]
        rows.append((sub, i, code(c[1]), c[2], c[3], ""))
    elif sub == "3.2r":
        e = rec.replace("$n<N", f"$n<{c[0]}")
        rows.append((sub, f"RB{c[0]}", e, c[1], c[2], ""))
    elif sub == "3.3":
        rows.append((sub, c[0], code(c[1]), c[2], c[3], c[4]))
    else:
        rows.append((sub, f"MN{n:02}", code(c[0]), c[1], "", ""))

assert counts == {"3.1": 72, "3.2": 27, "3.2r": 10, "3.3": 12, "3.3m": 9, "XL": 6}, counts
with open(out, "w", encoding="utf-8", newline="\n") as o:
    o.write("section\tid\texpression\ta\tb\tc\n")
    for r in rows:
        assert not any("\t" in x or "\n" in x for x in r), r
        o.write("\t".join(r) + "\n")
print(len(rows), "rows")
