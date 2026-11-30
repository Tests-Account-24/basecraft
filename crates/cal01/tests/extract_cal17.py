"""Transcribe the CAL-17 section 3 test vectors into cal17.tsv (spec v1.1).

Usage: py -3 -I extract_cal17.py <path to CAL-17.md> <output cal17.tsv>
Columns: group, id, locale (fr / en / s17), expression, expected text,
expected EvaluationError (`fail` when the whole expression fails; the text
is then what the Data Viewer shows).
- Series 1 gives two rows, fr-FR and en-US. The en-US form: a `,` followed
  by a digit outside a string becomes `.`, unless the en-US cell gives the
  typed expression.
- Series 2 (file `s17`, fr-FR) gives one row, locale `s17`.
- GetSummary (v1.1, file `s17g`) gives two rows: locale `s17g` (unsorted)
  and `s17gs` (sorted by `kx`). A cell is `(empty)`, `` `?` err n ``, a
  bare value or a code span.
- `\\|` in a cell is a literal `|`.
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


def summary(cell):
    if cell == "(empty)":
        return "", "0"
    m = re.fullmatch(r"`\?` err (\d+)", cell)
    if m:
        return "?", m.group(1)
    return (code(cell) if cell.startswith("`") else cell), "0"


def result(cell):
    m = re.fullmatch(r"whole expression fails: `(.*)`", cell)
    if m:
        return m.group(1), "fail", None
    m = re.fullmatch(r"`«(.*)»`(?: err (\d+))?(?:, typed (`.*`))?", cell)
    assert m, cell
    return m.group(1), m.group(2) or "0", m.group(3) and code(m.group(3))


rows, group, counts = [], None, {}
section3 = text.split("## 3. Test vectors", 1)[1].split("## 4.", 1)[0]
for line in section3.split("\n"):
    m = re.match(r"#### (.+?) \(", line)
    if m:
        group = m.group(1).split(",")[0] if "file `s17`" in line else m.group(1)
        continue
    if not line.startswith("| ") or line.startswith("| ID"):
        continue
    cells = re.split(r"(?<!\\)\|", line.strip())[1:-1]
    c = [p.strip().replace("\\|", "|") for p in cells]
    counts[group] = counts.get(group, 0) + 1
    if len(c) == 3:  # series 2
        vid, expr, res = c
        t, e, _ = result(res)
        rows.append((group, vid, "s17", code(expr), t, e))
        continue
    assert len(c) == 4, line
    if group == "GetSummary":
        vid, expr, unsorted, sorted_ = c
        for loc, cell in (("s17g", unsorted), ("s17gs", sorted_)):
            rows.append((group, vid, loc, code(expr), *summary(cell)))
        continue
    vid, expr, fr, en = c
    expr = code(expr)
    fr_text, fr_err, _ = result(fr)
    en_text, en_err, en_expr = result(en) if en else (fr_text, fr_err, None)
    rows.append((group, vid, "fr", expr, fr_text, fr_err))
    rows.append((group, vid, "en", en_expr or en_form(expr), en_text, en_err))

assert sum(counts.values()) == 170 + 8, counts
with open(out, "w", encoding="utf-8", newline="\n") as o:
    o.write("group\tid\tlocale\texpression\ttext\terror\n")
    for r in rows:
        assert not any("\t" in x or "\n" in x for x in r), r
        o.write("\t".join(r) + "\n")
print(len(rows), "rows", counts)
