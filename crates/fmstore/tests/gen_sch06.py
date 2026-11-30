"""Transcribes the SCH-06 v1.0 §3 vectors and the test file's records.

Usage: python gen_sch06.py SCH-06.md FND-01.md FND-04.md fnd_data.tsv OUTDIR

- OUTDIR/vectors.tsv: id, section, kind, goto, file, list, expected
  (`¶` separates values; `as Vnn` resolved).
- OUTDIR/data.tsv: id, t, n, d of the 50 records of `vls` (FND-05 §3):
  records 1-33 from FND-01 §3.1 (`fnd_data.tsv`), the dates of 52-56
  (FND-01, file `fnd3`) and the texts of 57-68 (FND-04 v1.1 A18).
"""

import re
import sys

sch, fnd01, fnd04, data, out = sys.argv[1:6]


def cells(line):
    line = line.strip().replace("\\|", "\x00")
    return [c.strip().replace("\x00", "|") for c in line.strip("|").split("|")]


def unquote(c):
    return c[1:-1] if c.startswith("`") and c.endswith("`") else c


spec = open(sch, encoding="utf-8").read()
sec3 = spec.split("## 3. Test vectors")[1].split("## 4.")[0]
rows, results = [], {}
for line in sec3.splitlines():
    if not re.match(r"\|\s*[VRW]\d\d\s*\|", line):
        continue
    c = cells(line)
    vid, goto, expr, res = c[0], c[1], unquote(c[2]), c[3]
    m = re.fullmatch(r"as (V\d\d)", res)
    res = results[m.group(1)] if m else unquote(res)
    if res == "(empty)":
        res = ""
    results[vid] = res
    file, lst = "", ""
    if vid[0] == "R":
        kind, file, lst = "related", "vls", expr
    elif vid[0] == "W":
        kind, file = "window", "vls"
        lst = ",".join(re.findall(r'"(r\d)"', expr))
    elif "ValueListIDs" in expr and "ValueListNames" in expr:
        kind, file = "ids_names", "vls"
    elif "ValueListIDs" in expr:
        kind, file = "ids", "vls"
    elif "ValueListNames" in expr:
        kind, file = "names", "vls"
    else:
        kind = "isempty" if "IsEmpty" in expr else "items"
        m = re.search(r'ValueListItems \( (Get \( FileName \)|"[^"]*") ; "([^"]*)" \)', expr)
        if m:
            f = m.group(1)
            file = "vls" if f.startswith("Get") else f.strip('"')
            lst = m.group(2)
        else:
            m = re.fullmatch(r'… `"([^"]*)"`', expr)
            file, lst = "vls", m.group(1)
    section = {"V": "V lists", "R": "R related", "W": "W window"}[vid[0]]
    rows.append([vid, section, kind, goto, file, lst, res])

with open(f"{out}/vectors.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tsection\tkind\tgoto\tfile\tlist\texpected\n")
    for r in rows:
        f.write("\t".join(r) + "\n")

recs = {}
for line in open(data, encoding="utf-8").read().splitlines()[1:]:
    c = line.split("\t")
    if int(c[0]) <= 33:
        recs[int(c[0])] = [c[1], c[2], c[3]]
text01 = open(fnd01, encoding="utf-8").read()
m = re.search(r"Records 52.56 were added with the dates ([^.]*)\.", text01)
dates = re.findall(r"\d\d/\d\d/\d{4}", m.group(1))
for i, d in enumerate(dates):
    recs[52 + i] = ["", "", d]
text04 = open(fnd04, encoding="utf-8").read()
m = re.search(r"records 57.68 have the `t` values (.*?), in that order", text04)
texts = re.findall(r"`([^`]*)`", m.group(1))
for i, t in enumerate(texts):
    recs[57 + i] = [t, "", ""]
assert len(recs) == 50, len(recs)
with open(f"{out}/data.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tt\tn\td\n")
    for k in sorted(recs):
        f.write("\t".join([str(k)] + recs[k]) + "\n")
print(f"{len(rows)} vectors, {len(recs)} records")
