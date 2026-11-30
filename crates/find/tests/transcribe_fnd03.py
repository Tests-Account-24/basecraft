"""Transcribes the 38 vectors of FND-03 §3, and the 3 v1.1 vectors of
§3.1 (X01-X03, on `fnd5`), into fnd03.tsv.

Usage: python transcribe_fnd03.py <path to FND-03.md>
Writes next to this script. Columns: id, section (the first §2.x that
cites the vector, else its letter's), request, found ids, alerts.

Request notation: requests joined by ` ‖ `, criteria of one request by
` && `, `omit: ` before an omit request, `Restrict: ` before a restrict.
Found: `a b … c` and `a … c` are expanded to every id from a to c.
"""
import pathlib
import re
import sys

spec = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
here = pathlib.Path(__file__).parent

# The sections of §2 and the vectors they cite: `(L01)`, `(U07, U08, U15)`.
cited, section = {}, None
for line in spec.splitlines():
    if line.startswith("## 3."):
        break
    m = re.match(r"### (2\.\d+) (.*)", line)
    if m:
        section = f"§{m.group(1)} {m.group(2)}"
        continue
    if section:
        for v in re.findall(r"\b[LUX]\d\d\b", line):
            cited.setdefault(v, section)
# Uncited L vectors (L02, L05, L15, L17) are single related criteria.
FALLBACK = {
    "L": "§2.1 One related criterion",
    "U": "§2.6 Unstored calculations",
    "X": "§2.2 Several related criteria in one request",
}


def found(cell):
    if cell == "—":
        return ""
    cell = re.sub(r"\(.*\)", "", cell).strip()
    out = []
    toks = cell.split()
    for i, t in enumerate(toks):
        if t == "…":
            out.extend(range(int(out[-1]) + 1, int(toks[i + 1])))
        else:
            out.append(int(t))
    return " ".join(map(str, out))


vectors = []
for line in spec.splitlines():
    if line.startswith("## 4."):
        break
    c = [x.strip() for x in line.strip().strip("|").split("|")]
    if len(c) != 4 or not re.fullmatch(r"[LUX]\d\d", c[0]):
        continue
    req = c[1]
    prefix = ""
    if req.startswith("Restrict"):
        prefix, req = "Restrict: ", req.split(":", 1)[1].strip()
    reqs = []
    for r in req.split(" ‖ "):
        omit = r.startswith("omit:")
        r = r.split(":", 1)[1].strip() if omit else r
        m = re.fullmatch(r"`(.*)`", r)
        reqs.append(("omit: " if omit else "") + m.group(1))
    alerts = "".join(re.findall(r"alert ([A-Z])", c[3]))
    sec = cited.get(c[0], FALLBACK[c[0][0]])
    vectors.append([c[0], sec, prefix + " ‖ ".join(reqs), found(c[2]), alerts])

assert len(vectors) == 38 + 3, len(vectors)
with open(here / "fnd03.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tsection\trequest\tfound\talerts\n")
    for row in vectors:
        f.write("\t".join(row) + "\n")
print(len(vectors), "vectors")
