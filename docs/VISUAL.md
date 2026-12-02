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
fixture through the engine, as the analyst's `vis.fmp12`: tables Clients
(Nom, Id, NomMaj = Upper ( Nom )) and Factures (ClientId, Montant, Total =
total of Montant), the relationship Clients::Id = Factures::ClientId, value
list « Liste », a Clients layout with the three fields and a Factures portal,
script « S » with 3 steps, and 2 clients with an invoice each. Where a sheet
describes the fixture differently, the sheet wins: change `vis_file()`.

Each window is opened in its reference state in French, at the sheet's
window size and display scale (default: 1060 × 900 logical points at scale
1). Whole-window states (Browse, Layout and Find modes) take the sheet's
size; dialogs are egui windows inside the main window and are cropped to
their own rectangle. The chrome is drawn in the installed Segoe UI, 12 px
(9 pt at 96 dpi), as FileMaker on Windows.

## The measurement sheet

The comparator reads these from `VIS-xx.md`, in English or French:

- `Window: 812 x 590` (or `Fenêtre : 812 × 590 px`): the capture's size in
  pixels;
- `Scale: 1.25` (or `Échelle : 125 %`): the display scale factor;
- optional `Client: 8, 31` (or `Zone cliente : 8, 31`): where the client
  area starts in the capture (title bar and border above and left of it).
  BaseCraft's snapshots have no OS frame; coordinates are taken from this
  origin;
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

Limits: the widget dump gives one font for the whole window (egui's body
style), not per widget; controls are matched by label, so unlabelled
controls (empty text boxes) need a label in the sheet that BaseCraft also
gives them (accessibility label).

## Report

Written by `tools/visual/compare.py`; numbers and text only.

<!-- report:start -->
Visually verified: 0 of 85 windows.

No FileMaker reference or measurement sheet yet.

<!-- report:end -->
