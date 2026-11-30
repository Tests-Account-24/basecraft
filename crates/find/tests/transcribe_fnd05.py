"""Transcribes the 34 chained vectors of FND-05 §3 into fnd05.tsv.

Usage: python transcribe_fnd05.py <path to FND-05.md>
Writes next to this script. Columns:
- id;
- action: `all`, `goto n`, `omit`, `omitn n`, `omitn n twice` (*Ignorer*
  twice), `omitn n cancel` (*Ignorer* then *Annuler*), `swap`, `find f=v`,
  `refind`, `sort f:a` / `sort f:d` (`, -keep` for « keep off »), `read`;
- before: the current record before the action, when the vector names it;
- max: the n the dialog shows after a refused *Ignorer*, when named;
- state, pos, cur (the current record's id), count: empty when not read;
- ids: the found set in order, expanded (« all », « all − x », « as O10,
  without y »).
"""
import pathlib
import re
import sys

spec = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
here = pathlib.Path(__file__).parent
ALL = list(range(1, 34)) + list(range(52, 69))


def nums(s):
    return [int(x) for x in re.findall(r"\d+", s)]


def action(cell):
    before = max_n = ""
    m = re.search(r"\(current record was (\d+)\)", cell)
    if m:
        before = m.group(1)
    m = re.search(r"n (?:is now|became) (\d+)", cell)
    if m:
        max_n = m.group(1)
    if cell.startswith("(read"):
        return "read", before, max_n
    code = re.findall(r"`([^`]*)`", cell)
    verb = code[0].split()[0]
    if verb == "sort":
        field = code[1]
        order = "d" if "descending" in cell else "a"
        act = f"sort {field}:{order}" + (" , -keep" if "keep off" in cell else "")
    elif verb == "find":
        act = f"find {code[1]}"
    else:
        act = code[0]
    if verb == "omitn" and "twice" in cell:
        act += " twice"
    elif verb == "omitn" and "Annuler" in cell:
        act += " cancel"
    return act, before, max_n


rows, sets = [], {}
for line in spec.splitlines():
    if line.startswith("## 4."):
        break
    c = [x.strip() for x in line.strip().strip("|").split("|")]
    if len(c) != 6 or not re.fullmatch(r"O\d\d[ab]?", c[0]):
        continue
    vid, act_cell, state, pos_cell, count, found = c
    if state == "—":
        # O20a: the outcome (« n is now 3; then *Annuler* ») is in the
        # found-set column.
        act, before, max_n = action(act_cell + " " + found)
        rows.append([vid, act, before, max_n, "", "", "", "", ""])
        continue
    act, before, max_n = action(act_cell)
    pos, cur = (pos_cell.split(" → ") + [""])[:2]
    if found == "(empty)":
        ids = []
    elif found == "all":
        ids = ALL
    elif found.startswith("all − "):
        drop = set(nums(found))
        ids = [i for i in ALL if i not in drop]
    elif found.startswith("as "):
        m = re.fullmatch(r"as (O\d\d)(?:, without (.*))?", found)
        drop = set(nums(m.group(2) or ""))
        ids = [i for i in sets[m.group(1)] if i not in drop]
    else:
        ids = nums(found)
    sets[vid] = ids
    assert len(ids) == int(count), (vid, len(ids), count)
    rows.append(
        [vid, act, before, max_n, state, pos, cur, count, " ".join(map(str, ids))]
    )

assert len(rows) == 34, len(rows)
with open(here / "fnd05.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\taction\tbefore\tmax\tstate\tpos\tcur\tcount\tids\n")
    for row in rows:
        f.write("\t".join(row) + "\n")
print(len(rows), "vectors")
