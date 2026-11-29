"""Transcribe the CAL-10a section 3 test vectors into cal10a.tsv.

Usage: py -3 -I extract_cal10a.py <path to CAL-10a.md> <output cal10a.tsv>
Columns: group, id, locale (fr / en), expression, expected text, expected
EvaluationError. Every vector gives two rows, fr-FR and en-US.
- en-US form (section 3 *Number literals*): a `,` followed by a digit
  outside a string becomes `.`; the strings of EX05 and EX10 too (EX10:
  `Exact(1,50;"1,5")` is 1 in en-US, so its string was written `"1.5"`).
- The expected text is the visible text: `⏎` return, `␊` line feed, `⇥` tab.
- UE12: the table writes `|` as `¦`; the expected `%7C` is that of `|`.
"""
import re
import sys

src, out = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
STRING = re.compile(r'"(?:\\.|[^"\\])*"')
EN_STRINGS = {"EX05", "EX10"}


def en_form(vid, expr):
    parts, last = [], 0
    for m in STRING.finditer(expr):
        parts.append(re.sub(r",(?=\d)", ".", expr[last : m.start()]))
        s = m.group(0)
        parts.append(re.sub(r"(?<=\d),(?=\d)", ".", s) if vid in EN_STRINGS else s)
        last = m.end()
    parts.append(re.sub(r",(?=\d)", ".", expr[last:]))
    return "".join(parts)


def result(cell):
    m = re.fullmatch(r"`«(.*)»`(?: err (\d+))?", cell)
    assert m, cell
    return m.group(1), m.group(2) or "0"


rows, group, counts = [], None, {}
section3 = text.split("## 3. Test vectors", 1)[1].split("## 4.", 1)[0]
# Not splitlines(): some results hold a vertical tab or other separators.
for line in section3.split("\n"):
    m = re.match(r"#### (.+?) \(", line)
    if m:
        group = m.group(1)
        continue
    if not line.startswith("| ") or line.startswith("| ID"):
        continue
    c = [p.strip() for p in line.strip().split("|")[1:-1]]
    assert len(c) == 4, line
    vid, expr, fr, en = c
    assert expr.startswith("`") and expr.endswith("`"), line
    expr = expr[1:-1]
    if vid == "UE12":
        expr = expr.replace("¦", "|")
    fr_text, fr_err = result(fr)
    en_text, en_err = result(en) if en else (fr_text, fr_err)
    counts[group] = counts.get(group, 0) + 1
    rows.append((group, vid, "fr", expr, fr_text, fr_err))
    rows.append((group, vid, "en", en_form(vid, expr), en_text, en_err))

assert sum(counts.values()) == 446, counts
with open(out, "w", encoding="utf-8", newline="\n") as o:
    o.write("group\tid\tlocale\texpression\ttext\terror\n")
    for r in rows:
        assert not any("\t" in x or "\n" in x for x in r), r
        o.write("\t".join(r) + "\n")
print(len(rows), "rows", counts)
