# Visual verification

BaseCraft's windows compared, one by one, with FileMaker Pro 26 on Windows
(French interface). The list of windows is
[`docs/visual/windows.tsv`](visual/windows.tsv). From `VIS-01` to `VIS-69`
the ids are the analyst's (one sheet each); `VIS-01` to `VIS-17`, `VIS-19`
to `VIS-30` and `VIS-32` to `VIS-34` have a snapshot test, the others with
a sheet say "reference, no snapshot yet". `VIS-35` (Print) is the system's
print dialog, not drawn by BaseCraft. BaseCraft's other windows follow from
`VIS-70`, listed with "no reference yet". Left out, as the user excluded
them: the login and encryption password dialogs, Developer Utilities, ODBC
and Open Remote.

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
a 110 pt top navigation part and a 600 pt body (it runs past the window),
its theme named « Bleu sommet » with the edit-box style names of VIS-27
(names only), the three fields and their labels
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
Manage Database (Tables and Rubriques), Field Options and the calculation
dialog, Manage Value Lists, Edit Value List, Portal Setup, Part Setup,
Specify Field, Specify Script, Import Field Mapping and Export Records) are their own OS
windows on the desktop; in the tests they are drawn in the main window under
a title strip, and the snapshot is their client area at the sheet's size.
Other dialogs are egui windows cropped to their own rectangle; VIS-16's
Button Setup palette has no OS frame (its title and × drawn inside, client
area at 0, 0). The chrome is drawn in the installed Segoe
UI (12 px for menus and dialogs, 11 px in the toolbars, 9 px in the
Inspector, as the sheets measure); layout objects in the file's fonts
(HelveticaNeue is not installed: the system's sans-serif, Arial, as
Windows shows it). Preview (VIS-34 v1.1) lays the records out on A4
portrait at 100 %, with the default printer's non-printable bands (11 pt
left and top, 12 pt right; the bottom one, not seen, as the top) unless the
layout stores fixed margins.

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
being the value (a state may follow it: « (liste Table gauche, « Clients »,
grisée) »); « Position (en-tête de section) » by the words before the
parentheses. Drawn elements (separators, borders, icons, parts, rows, handles,
scroll bars) and captions measured as ink (« texte seul mesuré ») are not
controls: they pass when the BaseCraft control holding them contains their
rectangle, else the pixel score covers them; they do not gate. Fonts are
per widget where BaseCraft records them (`fonts::note`, tests only), else
the window's body font; a weight in parentheses, « Segoe UI* (gras) », is
not compared. The kinds « case », « triangle » and « style » are descriptive words
too, « (zone d'édition du script) » names « édition du script » and
« (zone du graphe) » « graphe ». A
widget's rectangle may run past the window's right or bottom edge (VIS-07's
Actions rows do). The Script Workspace's steps are drawn in the installed
Consolas (`consola.ttf`) and its pane titles in Segoe UI Semibold
(`seguisb.ttf`, 10 px), the relationships graph (VIS-23) in Tahoma 11 px
(`tahoma.ttf`), all read at run time, never bundled. The graph's text is
measured as ink: BaseCraft names each text over its glyphs' ink.

## Report

Written by `tools/visual/compare.py`; numbers and text only.

<!-- report:start -->
Visually verified: 7 of 83 windows.

### VIS-01 — Main window, Browse mode (main.rs)

- Pixels: mean absolute difference 1.3 / 255, 0.9% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-02 — Main window, Layout mode with the Inspector (design.rs)

- Pixels: mean absolute difference 3.4 / 255, 2.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-03 — Manage Database (manage_db.rs)

- Pixels: mean absolute difference 2.7 / 255, 2.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-04 — Field Options (manage_db.rs)

- Pixels: mean absolute difference 6.5 / 255, 5.8% differ by more than 32 (not gating)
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

- Pixels: mean absolute difference 1.4 / 255, 1.1% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-10 — Preferences (prefs.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.3% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-11 — Field Options, Validation tab (manage_db.rs)

- Pixels: mean absolute difference 6.8 / 255, 5.5% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-12 — Field Options, Storage tab (manage_db.rs)

- Pixels: mean absolute difference 13.0 / 255, 12.4% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-13 — Specify Calculation, calculation field (manage_db.rs)

- Pixels: mean absolute difference 3.9 / 255, 3.8% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-14 — Edit Value List (value_lists_ui.rs)

- Pixels: mean absolute difference 5.1 / 255, 5.2% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-15 — Portal Setup (design.rs)

- Pixels: mean absolute difference 11.1 / 255, 9.9% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-16 — Button Setup palette (design/controls_ui.rs)

- Pixels: mean absolute difference 3.7 / 255, 3.1% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-17 — Part Setup (design/parts_ui.rs)

- Pixels: mean absolute difference 1.5 / 255, 1.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-18 — Find/Replace (records.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-19 — Import Field Mapping (records.rs)

- Pixels: mean absolute difference 7.1 / 255, 5.4% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-20 — Export Records (records.rs)

- Pixels: mean absolute difference 6.5 / 255, 6.0% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-21 — Edit Relationship (manage_db.rs)

- Pixels: mean absolute difference 7.8 / 255, 5.8% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-22 — Manage Database, Tables tab (manage_db.rs)

- Pixels: mean absolute difference 4.0 / 255, 3.9% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-23 — Manage Database, Relationships tab (manage_db.rs)

- Pixels: mean absolute difference 5.8 / 255, 4.6% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-24 — Specify Field (design.rs)

- Pixels: mean absolute difference 3.6 / 255, 3.1% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-25 — Layout Setup (layout_setup.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.4% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-26 — Conditional Formatting (design/objects.rs)

- Pixels: mean absolute difference 6.4 / 255, 6.5% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-27 — Main window, Layout mode, Inspector on Styles (design/panes.rs)

- Pixels: mean absolute difference 3.0 / 255, 2.2% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-28 — Main window, Layout mode, Inspector on Appearance (design/panes.rs)

- Pixels: mean absolute difference 3.1 / 255, 2.3% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-29 — Main window, Layout mode, Inspector on Data (design/panes.rs)

- Pixels: mean absolute difference 3.6 / 255, 2.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-30 — Specify Script, from a button (design/controls_ui.rs)

- Pixels: mean absolute difference 5.3 / 255, 4.4% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-31 — Show Custom Dialog options (script_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-32 — Main window, List view (views.rs)

- Pixels: mean absolute difference 1.4 / 255, 0.9% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-33 — Main window, Table view (views.rs)

- Pixels: mean absolute difference 2.6 / 255, 1.7% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-34 — Main window, Preview mode (preview.rs)

- Pixels: mean absolute difference 1.9 / 255, 1.1% differ by more than 32 (not gating)
- Controls: no widget dump (run the snapshot test)

Status: **no sheet**

### VIS-35 — Print (system dialog)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-36 — Manage Security (security_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-37 — Manage Custom Functions (custom_functions.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-38 — File Options (spelling_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-39 — Launch Center (launch.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-40 — Launch Center, Create tab (launch.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-41 — Field Options, Summary (manage_db.rs)

- Pixels: mean absolute difference 8.2 / 255, 7.0% differ by more than 32 (not gating)
- Window: FileMaker 555 × 392 px, BaseCraft 553 × 360 px (scale 1 / 1)
- Controls: 19 of 19 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-42 — Value list field values (value_lists_ui.rs)

- Pixels: mean absolute difference 5.5 / 255, 5.1% differ by more than 32 (not gating)
- Window: FileMaker 562 × 524 px, BaseCraft 560 × 492 px (scale 1 / 1)
- Controls: 16 of 16 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-43 — Relationship sort (manage_db.rs)

- Pixels: mean absolute difference 2.1 / 255, 2.0% differ by more than 32 (not gating)
- Window: FileMaker 588 × 471 px, BaseCraft 586 × 439 px (scale 1 / 1)
- Controls: 17 of 17 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-44 — Add Fields to Portal (design.rs)

- Pixels: mean absolute difference 2.0 / 255, 2.5% differ by more than 32 (not gating)
- Window: FileMaker 497 × 256 px, BaseCraft 495 × 224 px (scale 1 / 1)
- Controls: 11 of 11 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-45 — New Layout/Report (design.rs)

- Pixels: mean absolute difference 4.8 / 255, 5.6% differ by more than 32 (not gating)
- Window: FileMaker 653 × 495 px, BaseCraft 651 × 463 px (scale 1 / 1)
- Controls: 15 of 15 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-46 — Part Definition (design/parts_ui.rs)

- Pixels: mean absolute difference 8.6 / 255, 8.6% differ by more than 32 (not gating)
- Window: FileMaker 368 × 472 px, BaseCraft 366 × 440 px (scale 1 / 1)
- Controls: 25 of 25 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-47 — Tab Control Setup (design/controls_ui.rs)

- Pixels: mean absolute difference 2.6 / 255, 2.3% differ by more than 32 (not gating)
- Window: FileMaker 491 × 418 px, BaseCraft 489 × 386 px (scale 1 / 1)
- Controls: 16 of 16 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-48 — Chart Setup (design/objects.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-49 — Go to Record (browse.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-50 — Omit Multiple (records.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-51 — Replace Field Contents (records.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-52 — Insert from Index (editing.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-53 — Save Find (browse.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-54 — Edit Saved Finds (browse.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-55 — Delete confirmation (records.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-56 — Revert Record (browse.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-57 — Validation message (main.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-58 — Save layout changes? (main.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-59 — Delete layout (design.rs, manage_layouts.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-60 — Data Viewer (main.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-61 — Script Debugger (debugger.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-62 — Customize Status Toolbar (toolbar.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-63 — Save a Copy As (menus.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-64 — Recover (recover_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-65 — Import Folder (records.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-66 — Check Spelling (spelling_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-67 — Select Dictionaries (spelling_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-68 — Edit User Dictionary (spelling_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-69 — Add-ons (addons_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

<!-- report:end -->
