"""Transcribe the CAL-02 section 3 test vectors into vectors.tsv.

Usage: py -3 -I extract_vectors.py <path to CAL-02.md> <output vectors.tsv>
Columns: section, id, expression (fr-FR form), fr-FR text, en-US text,
en-US expression (empty: the fr-FR form with `,` -> `.` outside quotes).

Table shapes (spec v1.4):
- ID | Expression | fr-FR | en-US | en-US expression | Source  (3.1-3.8)
- ID | Expression | fr-FR | en-US | Source                     (3.9, 3.10, 3.12)
  In 3.12 an expression may carry a note after its closing backtick
  (`(U+2212)`), and `? (err 0)` is the `?` cell.
  In 3.10 the en-US run swaps the separator inside quotes too (QA17).
- ID | Expression | Result | Source  (3.10 range probes: PW in en-US, the
  others in fr-FR)
- ID | Expression | Result | Kind    (3.11: fr-FR only, the text form of
  Evaluate(expression), the same cell as GetAsText)
"""
import sys

src, out = sys.argv[1], sys.argv[2]
section = None
rows = []
in_vectors = False
for line in open(src, encoding="utf-8"):
    line = line.rstrip("\n")
    if line.startswith("## 3."):
        in_vectors = True
    elif line.startswith("## ") and in_vectors:
        break
    if line.startswith("### 3."):
        section = line.split()[1]
        continue
    if not in_vectors or section is None or not line.startswith("| "):
        continue
    cells = [c.strip() for c in line.strip().strip("|").split("|")]
    if cells[0] == "ID" or set(cells[0]) <= set("-"):
        continue
    if len(cells) == 6:
        vid, expr, fr, en, en_expr, _source = cells
    elif len(cells) == 5:
        vid, expr, fr, en, _source = cells
        en_expr = expr.replace(",", ".") if section == "3.10" else ""
    elif len(cells) == 4:
        vid, expr, result, _source = cells
        if vid.startswith("PW"):
            fr, en, en_expr = "not run", result, expr
        else:
            fr, en, en_expr = result, "not run", ""
    else:
        raise AssertionError(line)
    if section == "3.12":
        expr = expr[: expr.rindex("`") + 1]
        fr, en = (c.removesuffix(" (err 0)") for c in (fr, en))
    for e in (expr, en_expr):
        assert e == "" or (e.startswith("`") and e.endswith("`")), line
    expr, en_expr = expr[1:-1], en_expr[1:-1]
    for cell in (expr, fr, en, en_expr):
        assert "\t" not in cell
    rows.append((section, vid, expr, fr, en, en_expr))

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write("section\tid\texpr_fr\tfr_FR\ten_US\texpr_en\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
print(len(rows), "vectors")
