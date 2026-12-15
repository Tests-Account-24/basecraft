"""Compares BaseCraft's window snapshots with FileMaker's (docs/VISUAL.md).

    python -I tools/visual/compare.py           (--check: parser self-test)

Reads, per VIS id of docs/visual/windows.tsv:
  - crates/app/tests/visual/bc/VIS-xx.png   BaseCraft's snapshot (ours)
  - target/visual/bc/VIS-xx.json            its labelled widgets' rectangles
  - <analyse>/visual/fm/VIS-xx.png           FileMaker's capture (local only)
  - <analyse>/spec/visual/VIS-xx.md          the measurement sheet
where <analyse> is $BASECRAFT_ANALYSE, else basecraft-cleanroom/analyse
beside a parent folder of this checkout.

Writes target/visual/VIS-xx-side.png (FileMaker | BaseCraft | differences;
it holds FileMaker pixels: never commit it), the report section of
docs/VISUAL.md and the « Visually verified » line of README.md.
"""

import json
import os
import re
import sys
from pathlib import Path

from PIL import Image, ImageChops

ROOT = Path(__file__).resolve().parents[2]
BC_PNG = ROOT / "crates" / "app" / "tests" / "visual" / "bc"
BC_JSON = ROOT / "target" / "visual" / "bc"
OUT = ROOT / "target" / "visual"
DOC = ROOT / "docs" / "VISUAL.md"
README = ROOT / "README.md"
TSV = ROOT / "docs" / "visual" / "windows.tsv"
START, END = "<!-- report:start -->", "<!-- report:end -->"

# A pixel differs when a channel differs by more than this (0-255).
THRESHOLD = 32
# Pass: rectangles within this many pixels.
TOLERANCE = 2


def analyse_dir():
    if os.environ.get("BASECRAFT_ANALYSE"):
        return Path(os.environ["BASECRAFT_ANALYSE"])
    for a in ROOT.parents:
        p = a / "basecraft-cleanroom" / "analyse"
        if p.is_dir():
            return p
    return None


def nums(s):
    return [float(n.replace(",", ".")) for n in re.findall(r"\d+(?:[.,]\d+)?", s)]


def cells(line):
    return [c.strip() for c in line.strip().strip("|").split("|")]


# Column names of the sheet's control table, English or French.
COLUMNS = {
    "label": ("label", "libellé", "libelle", "texte", "text", "nom", "contrôle", "control"),
    "x": ("x", "left", "gauche"),
    "y": ("y", "top", "haut"),
    "w": ("w", "width", "largeur", "l"),
    "h": ("h", "height", "hauteur"),
    "font": ("font", "police", "famille"),
    "size": ("size", "taille", "pt", "px"),
}


def column_map(header):
    out = {}
    for i, name in enumerate(header):
        n = name.lower().strip(" *`()")
        for key, names in COLUMNS.items():
            if key not in out and (n in names or n.split(" ")[0] in names):
                out[key] = i
                break
    return out if {"label", "x", "y", "w", "h"} <= out.keys() else None


def parse_sheet(text):
    """Window size, scale, client-area origin and controls of a sheet."""
    sheet = {"size": None, "scale": None, "client": None, "controls": [], "states": {}}
    lines = text.splitlines()
    for line in lines:
        key, _, value = line.lower().lstrip("|-* ").partition(":")
        if not value:
            key, _, value = line.lower().lstrip("|-* ").partition("|")
        n = nums(value)
        if sheet["size"] is None and len(n) >= 2 and any(k in key for k in ("window", "fenêtre", "taille")):
            sheet["size"] = (n[0], n[1])
        elif sheet["scale"] is None and n and any(k in key for k in ("scale", "échelle", "facteur", "pixels_per_point")):
            sheet["scale"] = n[0] / 100 if n[0] > 4 else n[0]
        elif sheet["client"] is None and len(n) >= 2 and any(k in key for k in ("client", "cliente")):
            sheet["client"] = (n[0], n[1])
    sheet["client"] = sheet["client"] or (0, 0)
    cols = None
    for line in lines:
        if not line.strip().startswith("|"):
            cols = None
            continue
        row = cells(line)
        if cols is None:
            cols = column_map(row)
            low = [c.lower() for c in row]
            state = next((i for i, c in enumerate(low) if c in ("état", "etat", "state")), None)
            if cols is None and state is not None:
                cols = {"label": 0, "state": state}
            continue
        if all(set(c) <= set("-: ") for c in row):
            continue
        if "state" in cols:
            if len(row) > cols["state"]:
                sheet["states"][unquote(row[0])] = row[cols["state"]]
            continue
        try:
            ctl = {k: row[i] for k, i in cols.items()}
            for k in ("x", "y", "w", "h"):
                ctl[k] = nums(ctl[k])[0]
        except (IndexError, ValueError):
            continue
        ctl["label"] = unquote(ctl["label"])
        if "size" in ctl:
            ctl["size"] = (nums(ctl["size"]) or [None])[0]
        sheet["controls"].append(ctl)
    return sheet


def norm(s):
    s = s.replace(" ", " ")
    s = s.replace(" / ", " ")
    # A caption of punctuation only (VIS-48's « … » buttons) stays.
    return (re.sub(r"[\s:…\.]+$", "", s).strip() or s.strip()).casefold()



def same_font(a, b):
    """Font families, ignoring spaces, the sheets' « * » (deduced) and a
    weight in parentheses (« Segoe UI* (gras) »)."""
    f = lambda s: norm(re.sub(r"\s*\([^()]*\)$", "", s)).replace(" ", "").rstrip("*")
    return f(a) == f(b)


# Descriptive words of the sheets' parenthesised labels, « (bouton
# Enregistrement suivant) »: what is left is BaseCraft's accessible name.
KINDS = ("bouton crayon", "bouton cadenas", "bouton", "icône", "zone de saisie", "zone de calcul", "zone de", "zone", "rubrique", "portail", "menu local", "onglet", "outil", "groupe", "volet", "case", "triangle", "style", "vignette")

# Parenthesised labels of what is drawn, not a control: compared by the
# pixel score, or found inside the BaseCraft control holding them.
DECOR = ("zone)", "groupe)", "séparateur", "image", "grande icône", "panneau", "bord", "icône", "élément", "fond", "barre de défilement", "rangée", "poignée", "liste des",
         "cadre", "page", "ligne", "ancre", "objet schématique", "flèche", "graphique", "barre de titre", "barre de menus")


def unquote(s):
    """« OK » → OK, `x` → x; « " " (opérateur guillemets) » kept: only a
    label quoted as a whole loses its quotes."""
    s = s.strip()
    for a, b in ("«»", "``", '""'):
        if len(s) > 1 and s[0] == a and s[-1] == b:
            return s[1:-1].strip()
    return s


def plain(label):
    """« Nom (titre de colonne) » → Nom; a text shown cut, « X (affiché
    « X cu... ») », → X (its own parentheses kept)."""
    m = re.fullmatch(r"(.*?)\s*\(affiché «.*»\)", label.strip())
    return m.group(1) if m else re.sub(r"\s*\([^()]*\)$", "", label)


def described(label):
    """« (bouton Enregistrement suivant) » → (« enregistrement suivant »,
    None); « (zone Numéro, « 1 ») » → (« numéro », « 1 »). « ( ) (opérateur
    parenthèses) » is not one: its first parenthesis closes early."""
    m = re.fullmatch(r"\((.*)\)", label.strip())
    depth = 0
    for c in m.group(1) if m else "":
        depth += {"(": 1, ")": -1}.get(c, 0)
        if depth < 0:
            m = None
            break
    if not m:
        return None, None
    s, value = m.group(1), None
    # « (liste X, « Factures », texte sélectionné) »: a state after the value.
    q = re.search(r",?\s*«\s*(.*?)\s*»(?:,[^«»]*)?\s*$", s)
    if q:
        s, value = s[: q.start()], q.group(1)
    # « (rubrique Factures::Montant, rangée 1) »: the row is where it is,
    # « … de l'inspecteur »: the pane it is in.
    s = s.split(",")[0]
    # « (bouton Continuer ▶) »: the glyph drawn is not part of the name.
    s = re.sub(r"\s+[▶■]$", "", s)
    s = re.sub(r"^[+?] ", "", s)
    s = re.sub(r" (de l'inspecteur|du volet objets|du portail)$", "", s, flags=re.I)
    for k in KINDS:
        if s.lower().startswith(k + " "):
            s = s[len(k) + 1:]
            break
    # « (zone d'édition du script) »: the edit zone « édition du script »;
    # « (zone du graphe) »: « graphe »; « (bouton + Créer…) »: « Créer… ».
    s = re.sub(r"^(d'|du |[+?] )", "", s)
    return norm(s), value


# What FileMaker shows that is not BaseCraft's to draw, in capture pixels:
# Claris's remote announcement banner (VIS-40); Claris's add-ons (their
# tiles, groups and details) and its Marketplace link (VIS-69); the
# MapQuest site template's fields and its address (VIS-79); a « U » panel
# Windows' colour dialog reports outside its window (VIS-93). Left to the
# pixel score.
NOT_OURS = {
    "VIS-79": [(226, 99, 282, 181), (12, 364, 408, 52)],
    "VIS-93": [(449, 331, 20, 60)],
    "VIS-40": [(121, 60, 558, 121)],
    "VIS-69": [(1, 83, 3499, 892), (3500, 31, 325, 944), (1597, 988, 308, 15)],
}


def not_ours(vis, ctl):
    """In a NOT_OURS area of window `vis` (`ctl` in capture pixels)."""
    return any(a[0] <= ctl["x"] and a[1] <= ctl["y"] and ctl["x"] + ctl["w"] <= a[0] + a[2] and ctl["y"] + ctl["h"] <= a[1] + a[3]
               for a in NOT_OURS.get(vis, []))


# A control the sheet names by its kind only, « (zone de saisie) », or by
# FileMaker's automation id, « btnSpecify », « OptionsComboBox (liste
# déroulante) » (v2 sheets, VIS-71 on): no caption to compare, found by
# where it is (the nearest BaseCraft widget left over, within NEAR px).
ANONYMOUS = ("zone de saisie", "liste déroulante", "liste", "case à cocher", "bouton radio", "bouton")
NEAR = 12


def anonymous(label):
    inner = label.strip()
    if inner.startswith("(") and inner.endswith(")") and inner[1:-1] in ANONYMOUS:
        return True
    return re.fullmatch(r"[a-z]*[A-Z]?[a-z]+(?:[A-Z][a-z0-9]+)+", plain(label)) is not None


def caption_of(ctl, earlier):
    """A v2 sheet lists a WPF label twice: the control, then its text box
    inside it (« Envoyer via : » 71 × 24, then 66 × 15): the second is the
    caption the first holds."""
    return any(e["label"] == ctl["label"] and inside((e["x"], e["y"], e["w"], e["h"]), ctl) for e in earlier)


def decorative(ctl, states):
    """Ink measured on the capture (icons, captions), a drawn element, or
    text masked in the capture (« masqué »: the user's own file names)."""
    label = ctl["label"]
    if "texte seul" in states.get(label, "") or "masqué" in label or label.endswith("(tooltip)"):
        return True
    # Unnamed parts: panels, frames, scroll arrows, close boxes, a split
    # button's arrow (« (texte) »).
    if label.strip() in ("(zone)", "(groupe)", "(onglets)", "(en-tête)", "(texte)"):
        return True
    # « StackedWndCtrl (panneau) », « Host (panneau) » (VIS-77): a Win32
    # or WPF container named by its class.
    if label.endswith("(panneau)") and (anonymous(label) or plain(label) == "Host"):
        return True
    inner = label.strip().lstrip("(").lower()
    return label.strip().startswith("(") and inner.startswith(DECOR)


# A control named by its kind alone, « (case à cocher) », takes the nearest
# free widget of that role, at any distance (its error then says how far).
ROLES = {
    "(case à cocher)": ("CheckBox",),
    "(zone de saisie)": ("TextInput", "MultilineTextInput"),
    "(liste déroulante)": ("ComboBox",),
    "(bouton radio)": ("RadioButton",),
}


def match(ctl, widgets, used):
    """BaseCraft's widget for a sheet control: same label, else same once
    normalised, else one containing it, else (a parenthesised description)
    one named as described; the nearest of the candidates."""
    want = ctl["label"]
    desc, value = described(want)
    if desc is None:
        # « Position (en-tête de section) », « pt (après Gauche) »: the
        # words in parentheses say which one.
        want = plain(want) or want
    # « Nom (colonne) » (v2 sheets): the header cell BaseCraft names
    # « colonne Nom », as the v1 sheets do.
    column = re.fullmatch(r"(.*) \(colonne\)", ctl["label"])
    for test in (
        lambda w: column and w["label"] == "colonne " + column.group(1),
        lambda w: (w["label"] or w["value"]) in (want, ctl["label"]),
        lambda w: norm(w["label"] or w["value"]) == norm(want),
        lambda w: len(norm(want)) >= 4 and norm(want) in norm(w["label"] + " " + w["value"]),
        lambda w: desc and norm(w["label"]) == desc,
        # « (rubrique ::ClientId du portail) »: a related field.
        lambda w: desc and desc.startswith("::") and norm(w["label"]).endswith(desc),
        lambda w: value and not w["label"] and w["value"] == value,
    ):
        found = [i for i, w in enumerate(widgets) if i not in used and test(w)]
        if found:
            # The nearest; of two at the same place (a WPF label's box and
            # its text), the one of the same size.
            return min(found, key=lambda i: (abs(widgets[i]["rect"][0] - ctl["x"]) + abs(widgets[i]["rect"][1] - ctl["y"]),
                                             abs(widgets[i]["rect"][2] - ctl["w"]) + abs(widgets[i]["rect"][3] - ctl["h"])))
    return None


def client_rect(sheet, size):
    """The client area in the capture: from the sheet's origin, with the
    same border width on the right and at the bottom as on the left."""
    dx, dy = sheet["client"] if sheet else (0, 0)
    w, h = size
    return int(dx), int(dy), int(w - 2 * dx), int(h - dy - dx)


def inside(r, ctl):
    """Whether rectangle `r` holds the control's, within the tolerance."""
    x, y, w, h = r
    return (x - TOLERANCE <= ctl["x"] and y - TOLERANCE <= ctl["y"]
            and ctl["x"] + ctl["w"] <= x + w + TOLERANCE and ctl["y"] + ctl["h"] <= y + h + TOLERANCE)


def layout_score(sheet, bc):
    """One row per sheet control in the client area. Decorative rows
    (drawn elements, ink-measured captions and icons) pass when a matching
    BaseCraft control holds them and are otherwise left to the pixel
    score: `decor` is set and they do not gate."""
    widgets = bc["widgets"]
    used, rows = set(), []
    dx, dy = sheet["client"]
    states = sheet.get("states", {})
    # Named controls first: the anonymous ones take what is left.
    controls = sorted(sheet["controls"], key=lambda c: anonymous(c["label"]))
    for n, ctl in enumerate(controls):
        # Capture pixels to client pixels; the title and menu bars (above
        # the client area, drawn by Windows) are not compared.
        ours = not not_ours(bc.get("id"), ctl)
        caption = caption_of(ctl, controls[:n])
        ctl = dict(ctl, x=ctl["x"] - dx, y=ctl["y"] - dy)
        if ctl["y"] + ctl["h"] <= 0 or ctl["x"] + ctl["w"] <= 0:
            continue
        if anonymous(ctl["label"]) and not decorative(ctl, states) and ours and not caption:
            free = [i for i in range(len(widgets)) if i not in used]
            roles = ROLES.get(ctl["label"].strip(), ())
            typed = [i for i in free if widgets[i].get("role") in roles]
            near = lambda i: abs(widgets[i]["rect"][0] - ctl["x"]) + abs(widgets[i]["rect"][1] - ctl["y"])
            i = min(typed or free, key=near, default=None)
            if i is None or (not typed and near(i) > NEAR):
                rows.append({"label": ctl["label"], "err": None, "note": "missing in BaseCraft"})
                continue
            used.add(i)
            x, y, ww, hh = widgets[i]["rect"]
            d = (x - ctl["x"], y - ctl["y"], ww - ctl["w"], hh - ctl["h"])
            rows.append({"label": ctl["label"], "err": max(map(abs, d)), "d": d, "note": ""})
            continue
        if decorative(ctl, states) or not ours or caption:
            i = match(ctl, widgets, set())
            if i is not None and inside(widgets[i]["rect"], ctl):
                got = widgets[i]["label"] or widgets[i]["value"]
                rows.append({"label": ctl["label"], "err": 0, "d": (0, 0, 0, 0), "note": "", "decor": f"inside « {got} »"})
            else:
                rows.append({"label": ctl["label"], "err": None, "note": "", "decor": "pixels only"})
            continue
        i = match(ctl, widgets, used)
        if i is None:
            rows.append({"label": ctl["label"], "err": None, "note": "missing in BaseCraft"})
            continue
        used.add(i)
        w = widgets[i]
        font = w.get("font") or bc["font"]
        x, y, ww, hh = w["rect"]
        d = (x - ctl["x"], y - ctl["y"], ww - ctl["w"], hh - ctl["h"])
        notes = []
        got = w["label"] or w["value"]
        desc, value = described(ctl["label"])
        bare = plain(ctl["label"])
        named = desc and (norm(got) == desc or (desc.startswith("::") and norm(got).endswith(desc)))
        # « A. / B. »: VIS-14's two paragraphs, one text in v2 sheets.
        ok = (ctl["label"], bare, value, "colonne " + bare)
        if got not in ok and got.replace(" / ", " ") not in ok and not named:
            notes.append(f"label « {got} »")
        if ctl.get("font") and not same_font(ctl["font"], font["family"]):
            notes.append(f"font {font['family']}")
        if ctl.get("size") and abs(ctl["size"] - font["size_px"]) > 0.5:
            notes.append(f"size {font['size_px']:g} px")
        rows.append({"label": ctl["label"], "err": max(map(abs, d)), "d": d, "note": ", ".join(notes)})
    return rows


def pixel_score(fm, bc, sheet, vis):
    x, y, w, h = client_rect(sheet, fm.size)
    fm = fm.crop((x, y, x + w, y + h))
    fm = fm.convert("RGB").resize(bc.size, Image.LANCZOS)
    bc = bc.convert("RGB")
    diff = ImageChops.difference(fm, bc)
    hist = diff.convert("L").histogram()
    total = bc.width * bc.height
    mad = sum(sum(diff.getchannel(c).histogram()[v] * v for v in range(256)) for c in range(3)) / (3 * total)
    mask = diff.convert("L").point(lambda v: 255 if v > THRESHOLD else 0)
    share = sum(hist[THRESHOLD + 1:]) / total
    marked = Image.blend(bc, Image.new("RGB", bc.size, "white"), 0.6)
    marked.paste(Image.new("RGB", bc.size, (230, 0, 0)), mask=mask)
    side = Image.new("RGB", (bc.width * 3, bc.height), "white")
    for i, im in enumerate((fm, bc, marked)):
        side.paste(im, (i * bc.width, 0))
    OUT.mkdir(parents=True, exist_ok=True)
    side.save(OUT / f"{vis}-side.png")
    return mad, share


def windows():
    rows = [line.split("\t") for line in TSV.read_text(encoding="utf-8").splitlines()[1:] if line.strip()]
    return [(r[0], r[1]) for r in rows]


def report():
    analyse = analyse_dir()
    out, passed = [], 0
    for vis, name in windows():
        fm_png = analyse / "visual" / "fm" / f"{vis}.png" if analyse else None
        sheet_md = analyse / "spec" / "visual" / f"{vis}.md" if analyse else None
        bc_png, bc_json = BC_PNG / f"{vis}.png", BC_JSON / f"{vis}.json"
        has_ref = fm_png is not None and fm_png.exists()
        sheet = parse_sheet(sheet_md.read_text(encoding="utf-8")) if sheet_md and sheet_md.exists() else None
        if not has_ref and sheet is None:
            continue
        lines = [f"### {vis} — {name}", ""]
        if not bc_png.exists():
            lines += ["Status: **no BaseCraft snapshot** (run the snapshot test).", ""]
            out.append(lines)
            continue
        if has_ref:
            mad, share = pixel_score(Image.open(fm_png), Image.open(bc_png), sheet, vis)
            lines.append(f"- Pixels: mean absolute difference {mad:.1f} / 255, {share:.1%} differ by more than {THRESHOLD} (not gating)")
        else:
            lines.append("- Pixels: no FileMaker capture yet")
        status = "no sheet"
        if sheet is not None and bc_json.exists():
            bc = json.loads(bc_json.read_text(encoding="utf-8"))
            if sheet["size"]:
                lines.append(f"- Window: FileMaker {sheet['size'][0]:g} × {sheet['size'][1]:g} px, BaseCraft {bc['size'][0]} × {bc['size'][1]} px (scale {sheet['scale'] or 1:g} / {bc['ppp']:g})")
            rows = layout_score(sheet, bc)
            decor = [r for r in rows if r.get("decor")]
            rows = [r for r in rows if not r.get("decor")]
            bad = [r for r in rows if r["err"] is None or r["err"] > TOLERANCE or r["note"]]
            ok = len(rows) - len(bad)
            lines.append(f"- Controls: {ok} of {len(rows)} within ±{TOLERANCE} px with the right label and font")
            held = sum(1 for r in decor if r["decor"] != "pixels only")
            lines.append(f"- Drawn elements and ink-measured captions: {held} of {len(decor)} inside their BaseCraft control, the rest left to the pixel score")
            if os.environ.get("BASECRAFT_VIS_ALL"):
                for r in rows + decor:
                    print(r, file=sys.stderr)
            status = "pass" if rows and not bad else "fail"
            # The worst controls on the console only: the report keeps
            # numbers (the sheets' labels stay with the analyst).
            worst = sorted(rows, key=lambda r: -1 if r["err"] is None else -r["err"])[:10]
            if worst:
                print(f"{vis}: worst controls")
                for r in worst:
                    if r["err"] is None:
                        print(f"  {r['label']}: {r['note']}")
                    else:
                        print(f"  {r['label']}: {r['err']:.0f} px " + " ".join(f"{v:+.0f}" for v in r["d"]) + f" {r['note']}")
        elif sheet is not None:
            lines.append("- Controls: no widget dump (run the snapshot test)")
        passed += status == "pass"
        lines += ["", f"Status: **{status}**", ""]
        out.append(lines)
    return out, passed, len(windows())


def check():
    sheet = parse_sheet(
        "- Fenêtre : 812 × 590 px\n- Échelle : 125 %\n- Zone cliente : 8, 31\n\n"
        "| Contrôle | x | y | largeur | hauteur | Police | Taille |\n|---|---|---|---|---|---|---|\n"
        "| « OK » | 700 | 550 | 88 | 26 | Segoe UI | 12 px |\n| Nom : | 10 | 20 | 30 | 15 | Segoe UI | 12 |\n"
    )
    assert sheet["size"] == (812, 590) and sheet["scale"] == 1.25 and sheet["client"] == (8, 31), sheet
    assert [c["label"] for c in sheet["controls"]] == ["OK", "Nom :"], sheet
    bc = {"font": {"family": "Segoe UI", "size_px": 12}, "widgets": [
        {"label": "OK", "value": "", "rect": [701, 550, 88, 26]},
        {"label": "Nom", "value": "", "rect": [10, 25, 30, 15]},
    ]}
    sheet["client"] = (0, 0)
    rows = layout_score(sheet, bc)
    assert rows[0]["err"] == 1 and rows[0]["note"] == "", rows
    assert rows[1]["err"] == 5 and rows[1]["note"] == "label « Nom »", rows
    assert described("(bouton Enregistrement suivant)") == ("enregistrement suivant", None)
    assert described("(zone Numéro d'enregistrement, « 1 »)") == ("numéro d'enregistrement", "1")
    assert described("Nom") == (None, None)
    assert plain("Nom (titre de colonne)") == "Nom"
    assert plain("F ( a ; b ) (affiché « F ( a... »)") == "F ( a ; b )"
    assert described("( ) (opérateur parenthèses)") == (None, None)
    assert unquote("« OK »") == "OK" and unquote("\" \" (opérateur)") == "\" \" (opérateur)"
    assert described("(liste Table, « Factures », texte sélectionné)") == ("liste table", "Factures")
    assert same_font("Helvetica Neue*", "HelveticaNeue") and same_font("Segoe UI* (gras)", "Segoe UI")
    assert described("(liste Table gauche, « Clients », grisée)") == ("liste table gauche", "Clients")
    assert described("(bouton …, titre X)") == ("…", None)
    assert described("(style Icône seule)") == ("icône seule", None)
    assert described("(zone d'édition du script)") == ("édition du script", None)
    assert described("(zone du graphe)") == ("graphe", None)
    assert decorative({"label": "(icône Trier)"}, {}) and not decorative({"label": "(bouton Aa)"}, {})
    assert decorative({"label": "(nom du fichier, rangée 1, masqué)"}, {})
    # A tab page (VIS-62) is drawn; a padlock button (VIS-60) is named by its action.
    assert decorative({"label": "(page Barres d'outils)"}, {})
    assert described("(bouton cadenas Authentifier, grisé)") == ("authentifier", None)
    assert described("(bouton Stop ■)") == ("stop", None) and decorative({"label": "(ligne 2)"}, {})
    assert not_ours("VIS-40", {"x": 136, "y": 143, "w": 78, "h": 25})
    assert not not_ours("VIS-40", {"x": 111, "y": 198, "w": 160, "h": 160})
    assert not_ours("VIS-69", {"x": 17, "y": 119, "w": 160, "h": 160}) and not_ours("VIS-69", {"x": 3515, "y": 258, "w": 286, "h": 15})
    assert not not_ours("VIS-69", {"x": 3645, "y": 983, "w": 75, "h": 22}) and not not_ours("VIS-01", {"x": 0, "y": 0, "w": 1, "h": 1})
    # v2 sheets: kinds alone and automation ids by position, captions twice.
    assert anonymous({"label": "(zone de saisie)"}["label"]) and anonymous("btnSpecify") and anonymous("OptionsComboBox (liste déroulante)")
    assert not anonymous("Annuler") and not anonymous("OK") and not anonymous("Nom : (zone de saisie)")
    assert caption_of({"label": "Type :", "x": 11, "y": 77, "w": 31, "h": 15}, [{"label": "Type :", "x": 11, "y": 77, "w": 49, "h": 15}])
    assert decorative({"label": "StackedWndCtrl (panneau)"}, {}) and not decorative({"label": "Etiquette (panneau)"}, {})
    assert decorative({"label": "(zone)"}, {}) and decorative({"label": "X. (tooltip)"}, {})
    assert client_rect({"client": (1, 51)}, (1266, 793)) == (1, 51, 1264, 741)
    sheet["client"] = (1, 51)
    bc["widgets"][0]["rect"] = [699, 499, 88, 26]
    assert layout_score(sheet, bc)[0]["err"] == 0
    sheet["controls"].append({"label": "Menu", "x": 1, "y": 31, "w": 40, "h": 19})
    assert [r["label"] for r in layout_score(sheet, bc)] == ["OK"], "above the client area: not compared"
    print("ok")


def main():
    sys.stdout.reconfigure(encoding="utf-8")
    if sys.argv[1:] == ["--check"]:
        return check()
    sections, passed, total = report()
    body = "\n".join(line for s in sections for line in s) or "No FileMaker reference or measurement sheet yet.\n"
    summary = f"Visually verified: {passed} of {total} windows"
    doc = DOC.read_text(encoding="utf-8")
    a, b = doc.index(START) + len(START), doc.index(END)
    DOC.write_text(doc[:a] + f"\n{summary}.\n\n" + body + "\n" + doc[b:], encoding="utf-8", newline="\n")
    readme = README.read_text(encoding="utf-8")
    README.write_text(re.sub(r"Visually verified: \d+ of \d+ windows", summary, readme), encoding="utf-8", newline="\n")
    print(summary)
    print(body)


if __name__ == "__main__":
    main()
