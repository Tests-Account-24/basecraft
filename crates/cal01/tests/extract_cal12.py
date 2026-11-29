"""Transcribe the CAL-12 section 3 test vectors into cal12.tsv (spec v1.0).

Usage: py -3 -I extract_cal12.py <path to CAL-12.md> <output cal12.tsv>
Columns: group, id, locale (fr / en), expression, expected text, expected
EvaluationError. Every vector gives two rows, fr-FR and en-US.
- en-US form (section 3 *Method*): a `,` followed by a digit outside a
  string becomes `.`, unless the en-US cell gives the typed expression.
- `«,333…3» (400 decimals)` (SP03) is written out in full.
- RN04, RN05 and RN07 keep the observed text; the runner checks their
  properties instead.
"""
import re
import sys

src, out = sys.argv[1], sys.argv[2]
text = open(src, encoding="utf-8").read()
STRING = re.compile(r'"(?:\\.|[^"\\])*"')


def en_form(expr):
    parts, last = [], 0
    for m in STRING.finditer(expr):
        parts.append(re.sub(r",(?=\d)", ".", expr[last : m.start()]))
        parts.append(m.group(0))
        last = m.end()
    parts.append(re.sub(r",(?=\d)", ".", expr[last:]))
    return "".join(parts)


def code(cell):
    m = re.fullmatch(r"(`+) ?(.*?) ?\1", cell)
    assert m, cell
    return m.group(2)


def result(cell):
    m = re.fullmatch(r"`«(.)333…3» \(400 decimals\)`", cell)
    if m:
        return m.group(1) + "3" * 400, "0", None
    m = re.fullmatch(r"`«(.*)»`(?: err (\d+))?(?:, typed (`.*`))?", cell)
    assert m, cell
    return m.group(1), m.group(2) or "0", m.group(3) and code(m.group(3))


rows, group, counts = [], None, {}
section3 = text.split("## 3. Test vectors", 1)[1].split("## 4.", 1)[0]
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
    expr = code(expr)
    fr_text, fr_err, _ = result(fr)
    en_text, en_err, en_expr = result(en) if en else (fr_text, fr_err, None)
    counts[group] = counts.get(group, 0) + 1
    rows.append((group, vid, "fr", expr, fr_text, fr_err))
    rows.append((group, vid, "en", en_expr or en_form(expr), en_text, en_err))

assert sum(counts.values()) == 157, counts
with open(out, "w", encoding="utf-8", newline="\n") as o:
    o.write("group\tid\tlocale\texpression\ttext\terror\n")
    for r in rows:
        assert not any("\t" in x or "\n" in x for x in r), r
        o.write("\t".join(r) + "\n")
print(len(rows), "rows", counts)
