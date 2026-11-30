"""Transcribes FND-01 §3 into fnd01.tsv (vectors), fnd_data.tsv (§3.1,
plus the records 52-58 of `fnd2`, §3.2, with only `d` typed) and
fnd3_dates.tsv (the records 52-56 of `fnd3`, §3.3, with only `d`). The
v1.3 vectors (§3.4) are on `fnd5`, a copy of `fnd3` with the same dates.

Usage: python transcribe.py <path to FND-01.md>
Run from anywhere; writes next to this script.
"""
import pathlib
import re
import sys

spec = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
here = pathlib.Path(__file__).parent


def cells(line):
    # Split a markdown row on unescaped pipes; keep cell text as is.
    return [c.strip() for c in line.strip().strip("|").split("|")]


def code(cell):
    # `req`, or `Restrict: `req`` / `Extend: `req`` (kept as a prefix).
    m = re.fullmatch(r"((?:Restrict|Extend): )?`(.*)`", cell)
    return (m.group(1) or "") + m.group(2) if m else ""


# The v1.1 (§3.2, `fnd2`) and v1.2 (§3.3, `fnd3`) vectors: their section
# is their letter.
LATER = {
    "V": "v1.1 `==` and phrases",
    "Y": "v1.1 two-digit years",
    "H": "v1.1 AM/PM",
    "P": "v1.1 `!` in a restrict",
    "W": "v1.1 date wildcards",
    "J": "v1.2 dates in two parts",
}
data, fnd3, vectors, section, file = [], [], [], "", "fnd"
in_data = in_fnd2_data = False
for line in spec.splitlines():
    if line.startswith("### 3.1 Data"):
        in_data = True
        continue
    if line.startswith("### 3.2"):
        in_data, in_fnd2_data, file = False, True, "fnd2"
        continue
    if line.startswith("### 3.3"):
        in_fnd2_data, file = False, "fnd3"
        continue
    if line.startswith("### 3.4"):
        file = "fnd5"
        continue
    if file == "fnd3" and line.startswith("**File.**"):
        # "Records 52–56 were added with the dates a, b, c, d and e."
        m = re.search(r"Records (\d+)–(\d+) were added with the dates ([^.]*)\.", line)
        dates = re.findall(r"\d\d/\d\d/\d{4}", m.group(3))
        first, last = int(m.group(1)), int(m.group(2))
        assert len(dates) == last - first + 1, dates
        fnd3 = [[str(first + i), d] for i, d in enumerate(dates)]
        continue
    if line.startswith("#### "):
        in_data = False
        section = line[5:].split(" (")[0].strip()
        continue
    if line.startswith("## 4."):
        break
    if not line.startswith("| ") or line.startswith("| id |") or line.startswith("| ID |"):
        continue
    c = cells(line)
    if in_fnd2_data and re.fullmatch(r"\d+", c[0]):
        # `| 52 | `01/01/1957` | 01/01/1957 |`: the typed text is stored.
        data.append([c[0], "", "", code(c[1]), "", ""])
        continue
    if in_data:
        # The backticks keep leading and trailing spaces (record 32).
        raw = line.strip().strip("|").split("|")
        vals = [re.fullmatch(r"\s*`(.*)`\s*", v) for v in raw[1:]]
        data.append([c[0]] + [m.group(1) if m else "" for m in vals])
    elif re.fullmatch(r"[A-Z]\d\d", c[0]):
        req = code(c[1])
        found, msg = c[2], c[3]
        alerts = "".join(re.findall(r"alert ([A-Z])", msg))
        found = found.replace("unchanged:", "").strip()
        found = "" if found == "—" else found
        sec = LATER[c[0][0]] if file != "fnd" else section
        if file == "fnd5":
            sec = "v1.3 two-digit second part"
        vectors.append([c[0], file, sec, req, found, alerts])

assert len(data) == 33 + 7, len(data)
assert len(fnd3) == 5, fnd3
assert len(vectors) == 138 + 34 + 10 + 4, len(vectors)
with open(here / "fnd_data.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tt\tn\td\th\tts\n")
    for row in data:
        f.write("\t".join(row) + "\n")
with open(here / "fnd3_dates.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\td\n")
    for row in fnd3:
        f.write("\t".join(row) + "\n")
with open(here / "fnd01.tsv", "w", encoding="utf-8", newline="\n") as f:
    f.write("id\tfile\tsection\trequest\tfound\talerts\n")
    for row in vectors:
        f.write("\t".join(row) + "\n")
print(len(data), "records,", len(fnd3), "fnd3 dates,", len(vectors), "vectors")
