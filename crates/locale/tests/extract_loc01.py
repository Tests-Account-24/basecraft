"""Transcribes the LOC-01 test vectors (§2.8, §3.1-§3.6) into TSV/text files.

Usage: python extract_loc01.py path/to/LOC-01.md

Writes, next to this script and in crates/cal15/tests:
  loc01_elements.tsv  §3.1  path, then one compact JSON cell per file ("—" = absent)
  loc01_lengths.tsv   §2.8  file, characters, CR, tabs
  jt-en.txt, jt-ja.txt §3.6 exact JSON texts (CR line separators, no final CR)
  ../../cal15/tests/loc01_probes.tsv   §3.2 + §3.5  id, expression, file, expected cell
  ../../cal15/tests/loc01_cu.tsv       §3.2b id, expression, text, number, err
  ../../cal15/tests/loc01_state.tsv    §3.3  id, state, file active, system active, calc
  ../../cal15/tests/loc01_entry.tsv    §3.4  id, field, typed, state, value, calc text
  ../../cal15/tests/loc01_find.tsv     §3.4  id, state, found, record
  ../../cal15/tests/loc01_display.tsv  §3.4  id, record, state, dE, nE, tE, sE, cTm
"""

import json
import os
import re
import sys

FILES = ["fr-FR", "en-US", "de-DE", "ja-JP", "fr-custom"]
HERE = os.path.dirname(os.path.abspath(__file__))
CAL = os.path.join(HERE, "..", "..", "cal15", "tests")


def section(md, title):
    start = md.index(title)
    nxt = re.search(r"^###? ", md[start + len(title):], re.M)
    return md[start: start + len(title) + (nxt.start() if nxt else len(md))]


def table(text):
    rows = []
    for line in text.splitlines():
        line = line.strip()
        if not line.startswith("|") or re.match(r"^\|[-| ]+\|$", line):
            continue
        rows.append([c.strip() for c in line.strip("|").split("|")])
    return rows[1:]  # drop the header


def unbt(c):
    return c[1:-1] if len(c) >= 2 and c.startswith("`") and c.endswith("`") else c


def element_cell(path, c):
    if c == "—":
        return c
    if c == "U+202F":
        return '" "'
    if path.endswith("List"):
        items = re.findall(r"`([^`]*)`", c)
        return json.dumps(items, ensure_ascii=False, separators=(",", ":"))
    return unbt(c)


def write(path, rows):
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        for r in rows:
            assert all("\t" not in c and "\n" not in c for c in r), r
            f.write("\t".join(r) + "\n")


def main():
    md = open(sys.argv[1], encoding="utf-8").read()

    els = [[unbt(r[0])] + [element_cell(unbt(r[0]), c) for c in r[1:]]
           for r in table(section(md, "### 3.1 "))]
    write(os.path.join(HERE, "loc01_elements.tsv"), [["path"] + FILES] + els)

    lengths = table(section(md, "- **Lengths:**").split("### 2.9")[0])
    write(os.path.join(HERE, "loc01_lengths.tsv"), [["file", "chars", "cr", "tabs"]] + lengths)

    for name in ("en", "ja"):
        block = re.search(r"\*\*JT-%s\*\*.*?````text\n(.*?)\n````" % name, md, re.S).group(1)
        with open(os.path.join(HERE, "jt-%s.txt" % name), "w", encoding="utf-8", newline="") as f:
            f.write(block.replace("\n", "\r"))

    probes = []
    for title in ("### 3.2 ", "### 3.5 "):
        for r in table(section(md, title)):
            for f, cell in zip(FILES, r[2:]):
                probes.append([r[0], unbt(r[1]), f, cell])
    write(os.path.join(CAL, "loc01_probes.tsv"), [["id", "expression", "file", "expected"]] + probes)

    cu = [[r[0], unbt(r[1]), r[2], r[3], r[4]] for r in table(section(md, "### 3.2b "))]
    write(os.path.join(CAL, "loc01_cu.tsv"), [["id", "expression", "text", "number", "err"]] + cu)

    st = [[r[0], r[2], r[3], r[4], unbt(r[5])] for r in table(section(md, "### 3.3 "))]
    write(os.path.join(CAL, "loc01_state.tsv"),
          [["id", "state", "file_active", "system_active", "calc"]] + st)

    s34 = section(md, "### 3.4 ")
    parts = s34.split("**Find requests.**")
    entry = [[r[0], unbt(r[1].split()[0]), unbt(r[2]), r[3], r[4].split()[0], unbt(r[5])]
             for r in table(parts[0])]
    write(os.path.join(CAL, "loc01_entry.tsv"),
          [["id", "field", "typed", "state", "value", "calc"]] + entry)
    find_part, disp_part = parts[1].split("**Display**")
    find = [[r[0], r[1], r[2], re.search(r"\((DE\d+)\)", r[3]).group(1)] for r in table(find_part)]
    write(os.path.join(CAL, "loc01_find.tsv"), [["id", "state", "found", "record"]] + find)
    disp = [[r[0], r[1], r[2]] + [unbt(c) for c in r[3:]]
            for r in table(disp_part.split('**"Ask" dialog**')[0])]
    write(os.path.join(CAL, "loc01_display.tsv"),
          [["id", "record", "state", "dE", "nE", "tE", "sE", "cTm"]] + disp)


main()
