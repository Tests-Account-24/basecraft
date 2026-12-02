# Visual verification

BaseCraft's windows compared, one by one, with FileMaker Pro 26 on Windows
(French interface). The list of windows is
[`docs/visual/windows.tsv`](visual/windows.tsv): `VIS-01` to `VIS-10` have a
snapshot test; the others are listed with "no reference yet".

## Files

| File | What | Committed |
|------|------|-----------|
| `<analyse>/visual/fm/VIS-xx.png` | FileMaker's window-only capture | **never**: Claris UI imagery, local only |
| `<analyse>/spec/visual/VIS-xx.md` | the analyst's measurement sheet | no (analyst's folder) |
| `crates/app/tests/visual/bc/VIS-xx.png` | BaseCraft's snapshot of the same window | yes |
| `target/visual/bc/VIS-xx.json` | BaseCraft's labelled widgets and their rectangles | no (build output) |
| `target/visual/VIS-xx-side.png` | FileMaker, BaseCraft and the differences side by side | **never**: holds FileMaker pixels |

`<analyse>` is `$BASECRAFT_ANALYSE`, else `basecraft-cleanroom/analyse`
beside one of this checkout's parent folders. `target/` is gitignored.

## Commands

```sh
# 1. BaseCraft's snapshots (needs a GPU adapter; ~10 s)
cargo test -p basecraft --bin basecraft visual -- --ignored --test-threads=1
#    one window only: BASECRAFT_VIS=VIS-03 cargo test …
# 2. Scores, side-by-side images, the report below and the README line
python -I tools/visual/compare.py
#    the comparator's own self-test
python -I tools/visual/compare.py --check
```

The snapshot test (`crates/app/src/visual_tests.rs`) builds the `vis`
fixture through the engine, as the analyst's `vis.fmp12` (VIS-00): tables
Clients (Nom, Id, NomMaj = Upper ( Nom )) and Factures (ClientId, Montant,
Total = total of Montant), the relationship Clients::Id = Factures::ClientId,
value list « Liste » (Un, Deux, Trois), the Clients layout 1024 pt wide with
a 110 pt top navigation part and a body, the three fields and their labels
and a 3-row Factures portal at VIS-00's coordinates, script « S » (Show All
Records, Go to Record [First], Commit Records [No dialog]), clients Dupont
and Martin and invoices 120 and 80 of client 1. BaseCraft has its own theme,
not Claris's: the theme's measured look (field fill, borders, radius, 16 pt
HelveticaNeue, label and field padding, the top navigation colour) is set
as local styles. Where a sheet describes the fixture differently, the sheet
wins: change `vis_file()`.

Each window is opened in its reference state in French, at the sheet's
window size and display scale (default: 1060 × 900 logical points at scale
1). Whole-window states (Browse, Layout and Find modes) take the sheet's
client area (the capture without Windows' title bar, menu bar and border);
BaseCraft's own menu bar is drawn above it and cropped off, so the snapshot
is the client area. Dialogs drawn as WPF dialogs (`crates/app/src/wpf.rs`:
Manage Database, Field Options, Manage Value Lists) are their own OS
windows on the desktop; in the tests they are drawn in the main window under
a title strip, and the snapshot is their client area at the sheet's size.
Other dialogs are egui windows cropped to their own rectangle. The chrome is drawn in the installed Segoe
UI (12 px for menus and dialogs, 11 px in the toolbars, 9 px in the
Inspector, as the sheets measure); layout objects in the file's fonts
(HelveticaNeue is not installed: the system's sans-serif, Arial, as
Windows shows it).

## The measurement sheet

The comparator reads these from `VIS-xx.md`, in English or French:

- `Window: 812 x 590` (or `Fenêtre : 812 × 590 px`): the capture's size in
  pixels;
- `Scale: 1.25` (or `Échelle : 125 %`): the display scale factor;
- optional `Client: 8, 31` (or `Zone cliente : 8, 31`): where the client
  area starts in the capture (title bar and border above and left of it;
  the first mention counts). The comparator crops the capture to the client
  area (the border as wide on the right and at the bottom as on the left)
  and turns the sheet's capture coordinates into client coordinates;
  controls above the client area (title bar, menu bar) are not compared;
- a Markdown table of controls with the columns `Label` (or `Libellé`,
  `Contrôle`), `x`, `y`, `w` (or `Largeur`), `h` (or `Hauteur`) and
  optionally `Font` (`Police`) and `Size` (`Taille`, in px). Rectangles are
  in capture pixels, relative to the client origin.

## The loop

1. The analyst delivers `VIS-xx`: the capture and the sheet.
2. Run the snapshot test.
3. Run the comparator.
4. A fix agent adjusts the window's layout, fonts and colours from the
   sheet's measurements (never from the capture's pixels).
5. Re-run 2 and 3 until the window passes, then set its status in
   `windows.tsv` to "verified".

A window **passes** when every control of its sheet is found in BaseCraft
with its rectangle within ±2 px, its label exactly the same, and its font
of the same family and size. The pixel score (mean absolute difference and
share of pixels differing by more than 32 of 255) is reported, not gating.

Matching: a sheet label is found as BaseCraft's label or value; a
parenthesised description, « (bouton Enregistrement suivant) », by its
words after the kind (bouton, zone, rubrique, onglet, outil…), « , « 1 » »
being the value; « Position (en-tête de section) » by the words before the
parentheses. Drawn elements (separators, icons, parts, rows, handles,
scroll bars) and captions measured as ink (« texte seul mesuré ») are not
controls: they pass when the BaseCraft control holding them contains their
rectangle, else the pixel score covers them; they do not gate. Fonts are
per widget where BaseCraft records them (`fonts::note`, tests only), else
the window's body font; a weight in parentheses, « Segoe UI* (gras) », is
not compared. The kinds « case » and « triangle » are descriptive words
too, and « (zone d'édition du script) » names « édition du script ». A
widget's rectangle may run past the window's right or bottom edge (VIS-07's
Actions rows do). The Script Workspace's steps are drawn in the installed
Consolas (`consola.ttf`, read at run time, never bundled).

## Report

Written by `tools/visual/compare.py`; numbers and text only.

<!-- report:start -->
Visually verified: 0 of 85 windows.

### VIS-01 — Main window, Browse mode (main.rs)

- Pixels: mean absolute difference 1.3 / 255, 0.9% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-02 — Main window, Layout mode with the Inspector (design.rs)

- Pixels: mean absolute difference 3.5 / 255, 2.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-03 — Manage Database (manage_db.rs)

- Pixels: mean absolute difference 2.7 / 255, 2.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-04 — Field Options (manage_db.rs)

- Pixels: mean absolute difference 6.5 / 255, 5.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-05 — Manage Value Lists (value_lists_ui.rs)

- Pixels: mean absolute difference 5.8 / 255, 5.3% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-06 — Manage Layouts (manage_layouts.rs)

- Pixels: mean absolute difference 5.1 / 255, 4.4% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-07 — Script Workspace (workspace.rs)

- Pixels: mean absolute difference 4.4 / 255, 3.5% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-08 — Sort Records (browse.rs)

- Pixels: mean absolute difference 4.4 / 255, 3.6% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-09 — Main window, Find mode (main.rs)

- Pixels: mean absolute difference 1.5 / 255, 1.1% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-10 — Preferences (prefs.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.3% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-11 — Launch Center (launch.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-12 — Manage Database, Tables tab (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-13 — Manage Database, Relationships tab (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-14 — Edit Relationship (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-15 — Relationship sort (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-16 — Field Options, Validation tab (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-17 — Field Options, Storage tab (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-18 — Field Options, Calculation (manage_db.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

<!-- report:end -->
