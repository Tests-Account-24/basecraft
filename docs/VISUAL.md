# Visual verification

BaseCraft's windows compared, one by one, with FileMaker Pro 26 on Windows
(French interface). The list of windows is
[`docs/visual/windows.tsv`](visual/windows.tsv). From `VIS-01` to `VIS-69`
the ids are the analyst's (one sheet each; `VIS-31b` is `VIS-31`'s second
tab); `VIS-01` to `VIS-34`, `VIS-36` to `VIS-62` and
`VIS-65` to `VIS-69` have a snapshot test, the others with a sheet say
"reference, no snapshot yet". `VIS-35` (Print), `VIS-63` (Save a Copy As)
and `VIS-64` (Recover) are the system's dialogs, not drawn by BaseCraft;
FileMaker's additions to the last two are in BaseCraft's own dialog before
the system's (Save a Copy As: the copy's type, open the copy after saving,
e-mail it greyed; Recover: Check Consistency). BaseCraft's other windows follow from
`VIS-70`; `VIS-84` to `VIS-104` (the dialogs asked of the analyst on
2026-12-15) and the references delivered with them (`VIS-70`, `71`, `74`,
`75`, `77` to `80`, `83`) have a snapshot, with four more states of known
windows: `VIS-78b` (Set Tab Order's arrows on the layout), `VIS-83s`
(Manage Layouts as it opens), `VIS-102m` (Manage External Data Sources)
and `VIS-104m` (Manage Value Lists). `VIS-78b`'s sheet measures drawn
arrows, no controls: it stays a snapshot with a pixel score (the
arrows' size and placement are checked by `tab_order_arrows_journey`).
`VIS-78` and `VIS-78b` open on the sheet's layout: the fixture's fields
completed to 21 in the tab order, a popover button and a slide control
(« 21 sur 23 éléments »). `VIS-76` and
`VIS-81` have no FileMaker window of their own (see their rows). Left out, as the user excluded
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
#    the self-check below (no reference needed; ~80 s)
cargo test -p basecraft --bin basecraft visual_self_check -- --ignored --nocapture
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
Specify Field, Specify Script, Import Field Mapping, Export Records, Manage
Security, Manage Custom Functions, File Options, Find/Replace, Show Custom Dialog's
options, Go to Record, Omit Multiple, Replace Field Contents, Insert from
Index, Save Find, Edit Saved Finds, Import Folder, the three spelling
dialogs, the add-ons chooser, Manage Themes, Manage Custom Menus and its
dialogs, the Database Design Report and the About box) are their own OS
windows on the desktop; in the tests they are drawn in the main window under
a title strip, and the snapshot is their client area at the sheet's size.
The Launch Center opened from File (VIS-39, VIS-40) is a tool window of
its own (1029 × 599 px client area) with its own menu bar on top; its
Recent fixture is ten neutral files « vis1 » to « vis10 » in the temp
folder, and its Create tab leaves FileMaker's announcement banner (Claris's
remote content) empty. Other dialogs are egui windows cropped to their own rectangle; VIS-16's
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
parentheses. Text masked in the capture (« masqué »: VIS-39's file names
and locations) and whatever lies in a window's `NOT_OURS` area of
`compare.py` (VIS-40's announcement banner) are left to the pixel score.
The kind « vignette » is descriptive too. Drawn elements (separators, borders, icons, images, panels, parts, rows, handles,
scroll bars) and captions measured as ink (« texte seul mesuré ») are not
controls: they pass when the BaseCraft control holding them contains their
rectangle, else the pixel score covers them; they do not gate. Fonts are
per widget where BaseCraft records them (`fonts::note`, tests only), else
the window's body font; a weight in parentheses, « Segoe UI* (gras) », is
not compared. The kinds « case », « triangle » and « style » are descriptive words
too, « (zone d'édition du script) » names « édition du script » and
« (zone du graphe) » « graphe ». A
widget's rectangle may run past the window's right or bottom edge (VIS-07's
Actions rows do). A step line (VIS-07, VIS-61) is 7 px character cells:
the leading space, the text with its option links, and a trailing space
unless the line ends with an option link filling its bracket
(« [Premièr(e)] »). The Script Workspace's steps are drawn in the installed
Consolas (`consola.ttf`) and its pane titles in Segoe UI Semibold
(`seguisb.ttf`, 10 px), the relationships graph (VIS-23) in Tahoma 11 px
(`tahoma.ttf`), all read at run time, never bundled. The graph's text is
measured as ink: BaseCraft names each text over its glyphs' ink. Chart
Setup (VIS-48) is a Win32 window: Segoe UI 11 px, its preview's
placeholders in the installed Georgia 15 px (`georgia.ttf`, read at run
time, never bundled) and BaseCraft's own drawings. A label made of
punctuation only (its « … » buttons) is compared as it is. The « FileMaker Pro »
alerts (VIS-55 to VIS-59) are one function, `wpf::alert`: BaseCraft's own
warning sign where Windows draws its icon, the message broken after spaces
and hyphens to the window's width less 81 px, a text box 2 px wider than
the text. The Data Viewer (VIS-60) shows six neutral expressions as wide
as the analyst's (« 1,2 », a cut `Left` call, a quoted text); its cells are
named after their column, their text as their value. The Script Debugger
(VIS-61) keeps its English name, as FileMaker does; its steps are drawn as
the Script Workspace's. Customize Status Toolbar (VIS-62) is a classic
property sheet in « MS Shell Dlg 2 », which Windows draws in Tahoma 11 px
(`tahoma.ttf`, read at run time, never bundled); « Help » stays in
English. The kinds « bouton cadenas » and the glyphs ▶ and ■ after a
button's name are descriptive; tab pages and lines (« page », « ligne »)
are drawn elements. Check Spelling (VIS-66) runs on a small word list
made in the test (BaseCraft ships no dictionary) that suggests Dupant,
Dupent and Dupons for « Dupont »; Select Dictionaries (VIS-67) shows a word
list named « Français » as the main dictionary and a neutral user
dictionary path (masked in the reference). The add-ons chooser (VIS-69)
follows the sheet's layout at 1000 × 600 px (FileMaker's was 3824 px wide):
the right- and bottom-anchored controls stay off by the size difference;
Claris's add-ons and Marketplace link are in `compare.py`'s `NOT_OURS`.

### Version 2 sheets (VIS-71 on)

The sheets delivered from `VIS-71` list the controls as UI Automation
gives them, with no curated names; `compare.py` reads them so:

- a control named by its kind only, « (zone de saisie) », « (liste
  déroulante) », or by FileMaker's automation id, « btnSpecify »,
  « OptionsComboBox (liste déroulante) », has no caption to compare: it is
  matched, after the named ones, to the nearest BaseCraft widget left
  (within 12 px), its rectangle compared;
- « (texte) » (scroll arrows, close boxes, a split button's arrow),
  « (zone) », « (groupe) », « (onglets) », « (en-tête) », a tooltip shown
  in the capture and a Win32 container named by its class
  (« StackedWndCtrl (panneau) ») are drawn elements;
- a WPF label listed twice, its box then its text inside it, counts once:
  the box; the text is its caption. BaseCraft names the box with a region
  over it (`chrome::region`), the text drawn as before; of two widgets at
  the same place the one of the sheet's size is taken;
- « Nom (colonne) » is the header cell BaseCraft names « colonne Nom »
  (the v1 sheets' name), and « A. / B. » (VIS-14's two paragraphs) is the
  same text as « A. B. ».

Win32 dialogs keep the WPF helpers with another font: `wpf::set_face`
(VIS-101: « MS Shell Dlg » 11 px, drawn in the installed Microsoft Sans
Serif; VIS-79: Segoe UI 11 px; VIS-99: Segoe UI 9 px, as the Inspector),
noted per widget for the comparator. What each window shows of its own:

- VIS-74: FileMaker's « Options « Ouvrir URL » » before the URL is opened;
  the URL in its box, read-only (BaseCraft opens the URL the script gave).
- VIS-75: the message in a 322 × 62 px panel (taller when it wraps), the
  inputs stacked under it, the buttons 100 × 22 px, button 1 on the right.
- VIS-79: no site templates (Claris's): the list holds « Adresse Web
  personnalisée ». The MapQuest template's fields and address are in
  `NOT_OURS`; the six options are shown greyed (set in Inspector › Data).
- VIS-80: BaseCraft draws no theme preview; its box says « Aperçu de thème
  introuvable », as FileMaker's did. Theme names are masked in the capture.
- VIS-94: attachments greyed (a `mailto:` URL carries none); the field
  pickers are the 22 px buttons right of each box.
- VIS-96: the analyst's file has 3 layouts; the test duplicates Clients
  first (« sur 3. »).
- VIS-97, VIS-98: panels with no Windows title bar; the popover's side and
  the bar's orientation are shown, greyed (not stored, 🔸).
- VIS-100: the New Inspector, 273 × 923 px, in a 1000 pt high test screen;
  its Position tab now places *Glissement et visibilité* (FileMaker's
  *Supprimer espace blanc par*: all or only the objects directly above as
  radio buttons) and *Grille* (show, snap; BaseCraft's fixed 12 pt grid
  shown greyed) at the sheet's rectangles, the main Inspector too.
- VIS-101: the *Imprimante* part shows no printer: its values stay blank,
  *Propriétés...* and *Réseau...* greyed. Never a real printer name.
- VIS-102, VIS-102m: Manage External Data Sources is FileMaker's two
  dialogs: the list (*Créer...*, *Modifier...*, *Supprimer*; each change is
  written at once, so *Annuler* closes as OK does) and the source editor
  over it (Name, Type, the FileMaker path list or the ODBC panel; its OK
  creates or edits). The ODBC DSN list (VIS-103) is masked in the capture.
- VIS-104m: the test file holds the analyst's list « vl » (b, c, a) in
  place of « Liste »; rows are named as WPF names them (« Réorganiser vl
  Valeurs personnalisées “b”, “c”, “a” »).

## Self-check

`visual_self_check` (`crates/app/src/visual_tests.rs`) opens every dialog
of the snapshot list in French, then in English, at 1060 × 900 pt, and
checks each by itself from egui's accessibility tree (widget rectangles)
and the dialog layer's paint list (text galleys and their clip
rectangles), with no FileMaker reference:

- text clipped by its clip rectangle, past its window, or past the button,
  check box, tab or pop-up it sits in;
- widgets overlapping (one inside the other is fine; a selected tab over
  its neighbours' edges is Windows'), texts overlapping;
- a shown text holding a word of the other language (short word lists;
  the fixture's names are data);
- buttons of one row not on one top and height; OK after Cancel, or not
  as wide;
- a window larger than the screen.

Widgets scrolled out of their list are left out. The offenders go to
`target/visual/self-check.txt`. Those of a window verified against
FileMaker are FileMaker's own layout, so reported only; the test fails on
any other offender not listed in `SELF_CHECK_LEFT`.
`BASECRAFT_SELF_DEBUG=1` prints each dialog's texts and widgets.

### Self-check 2026-12-15

Found and fixed (presentation only):

- Drawn in the title bar: the dialogs placing their controls from
  `wpf::origin` (capture coordinates, 31 px above the client area) with
  client-area numbers. Manage Custom Menus and its sub-dialogs (VIS-85 to
  VIS-90, Create, set editor, script step action), Print Setup (VIS-101)
  and Print, External Data Sources and its ODBC panel (VIS-102), the DSN
  chooser (VIS-103), Manage Containers and its base directory, the
  report's Specify Field: now placed from the client area, as their sizes
  meant (every control was 31 px too high, under the title).
- VIS-86: the three-line French paragraph ran over « 1 élément(s) » and
  « Afficher par »; the count, the list and its rows are 14 px lower.
- VIS-93 Couleurs: a vertical separator took the screen's height, the
  window grew to 900 pt and its OK and Annuler were cut off.
- VIS-91, VIS-93, VIS-94, VIS-95, VIS-84 (egui dialogs): their closing
  buttons were egui's, sized by their text, on the left; now
  `wpf::ok_cancel_row`, the measured dialogs' 75 × 22 px push buttons on
  the right, the default (blue border) first. VIS-91's « Incl. rubriques »
  box was a few pixels wide: both file boxes fill their column. VIS-94's
  address, subject and message boxes were ~40 px wide: 240 px. (Since
  rounds A and B these five are laid out at their sheets' rectangles and
  `wpf::ok_cancel_row` is gone.)
- English interface: VIS-66's status and counts were French
  (« Mot douteux », « mot(s) vérifié(s) », « Douteux ») and « Status: »
  ran into the status; VIS-87's default title read « <Aucun> ».

Left (only a FileMaker reference or a decision can settle them):

- VIS-87c, VIS-89, VIS-90 in English: the standard menus' and commands' names are
  FileMaker's French ones (`fmstore::menus`).
- VIS-100: the New Inspector is 273 × 923 px (VIS-100's sheet), its own
  OS window on the desktop; taller than the tests' 900 pt screen (its
  snapshot uses a 1000 pt one).
- Verified windows, English only: VIS-15's « Show related records from »
  and VIS-20's « Output file character set: » run into the pop-up beside
  them (the rectangles are the French sheet's); VIS-36's privilege sets
  and VIS-60's expression are the fixture's French data.
- Verified windows (FileMaker's own, within ±2 px): VIS-54's OK and
  Annuler 2 px above its other buttons, VIS-45's middle device 1 px lower,
  VIS-36's Annuler 80 px wide for OK's 75, VIS-62's « Help », VIS-48's
  axis captions and buttons, VIS-07's step list, VIS-08's check box over
  « Annuler tri », VIS-19's long check box text clipped at 406 px.

### Round A 2026-12-15: VIS-84 to VIS-93, VIS-87c

Laid out at their sheets' rectangles (capture pixels from
`wpf::origin`): Manage Themes (VIS-84), Manage Custom Menus and its
dialogs (VIS-85 to VIS-90, VIS-87c « Créer un menu personnalisé »), the
Database Design Report (VIS-91), the About box (VIS-92) and Couleurs
(VIS-93, Windows' colour dialog in « MS Shell Dlg », Tahoma 11 px, with
Windows' 48 basic colours). Presentation only, with these notes:

- The newer sheets name unlabelled controls by their kind:
  `compare.py` matches « (case à cocher) », « (zone de saisie) »,
  « (liste déroulante) » and « (bouton radio) » with the nearest widget
  of that role; « (zone) » and « (groupe) » are drawn elements. Lists
  are regions named as WPF names them, their rows « Réorganiser
  <name> » or their cells' texts, their headers' columns by title.
- FileMaker's own captions are copied as shown: « Utilisation(z) »,
  « Eléments de menu(k) : », « Définir...(h) », « Installer si (b): »,
  « Action: », « ... » for « … ».
- Buttons FileMaker has that BaseCraft has no rule for are drawn greyed:
  the menus' *Dupliquer* and *Supprimer*, the item's *Dupliquer*, the
  title, *Installer si* and item name *Définir...* (no calculation dialog
  here yet), « Sélectionner un menu »'s + and −. *Annuler* of Manage
  Custom Menus closes as its close box does (each change is already
  written). « Définir un Raccourci » has *Effacer* (clears the keys).
  The item type is a drop-down (*Commande*, *Sous-menu*, *Séparateur*),
  its *Définir...* the command or the sub-menu.
- The About box shows BaseCraft's logo and name where FileMaker has its
  logo, then the version, system and « Licence : MIT » (the licence itself
  behind *Contrat de licence*) and the main contributors.
- Left: VIS-84's layout count (fixture data), VIS-89's command list
  (BaseCraft knows 37 commands' ids), VIS-91's file name (vis.fmp12).

The 14 snapshots that had moved on main, each against its reference:

| Window | Changed by | Outcome |
|---|---|---|
| VIS-02 | (1 px at the Inspector's style badge) | accepted, equal |
| VIS-03 | 77e5204 (Manage Database Copy/Paste): *Coller* always active | fixed: greyed with nothing to paste, as FileMaker |
| VIS-13 | 6cf73d1 (Calcul dialog): context active, « Pas de calcul… » off | fixed: context greyed with one occurrence; the fixture's NomMaj has the box checked, as made in FileMaker |
| VIS-14 | « Utiliser la liste d'un autre fichier » now active | accepted, closer (active in FileMaker) |
| VIS-22 | 77e5204: *Copier* and *Coller* active | *Copier* accepted (active in FileMaker), *Coller* fixed |
| VIS-23 | 13e28ae (graph boxes at their stored place): Factures 3 px left, 2 px up | fixed in the fixture: Factures' box where the analyst's file has it |
| VIS-27 | d3b38a4 (style menus): the style badge red, local changes | accepted: the fixture's measured look is set as local styles |
| VIS-31b | 7d85747 (dialog inputs): the 3 boxes active, *Définir...* greyed unticked | fixed: *Définir...* active, as FileMaker |
| VIS-34 | ba8dd89 (A4 as 595 × 842 pt): the page 1 px narrower; 07654d3: *Configuration impression* active | accepted: active in FileMaker; the page within ±1 px (was 596 px with 595.28 pt) |
| VIS-38 | 003987e (file options): « Activer le modèle » a layout drop-down; states active | fixed: FileMaker's *Définir...* button (75 px) and the layout beside it |
| VIS-45 | f6c9f38 (LAY-12): Largeur/Hauteur/points shown with no device | fixed: shown once a device is chosen |
| VIS-46 | c439483 (part options): every page option active | fixed: a title header's page breaks greyed, as FileMaker |
| VIS-53 | *Avancées...* active | accepted, closer (active in FileMaker) |
| VIS-61 | dab0b35 (Debugger, SCR-02 v1.1 §2.6): the step buttons and the lock active while paused | accepted: the steps are active in FileMaker; the lock greyed in every state since SCR-02 v1.1.1, as the capture |

## Report

Written by `tools/visual/compare.py`; numbers and text only.

<!-- report:start -->
Visually verified: 92 of 110 windows.

### VIS-01 — Main window, Browse mode (main.rs)

- Pixels: mean absolute difference 1.3 / 255, 0.9% differ by more than 32 (not gating)
- Window: FileMaker 1266 × 793 px, BaseCraft 1264 × 741 px (scale 1 / 1)
- Controls: 34 of 34 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 13 of 25 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-02 — Main window, Layout mode with the Inspector (design.rs)

- Pixels: mean absolute difference 3.4 / 255, 2.7% differ by more than 32 (not gating)
- Window: FileMaker 1824 × 793 px, BaseCraft 1822 × 741 px (scale 1 / 1)
- Controls: 126 of 126 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 6 of 38 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-03 — Manage Database (manage_db.rs)

- Pixels: mean absolute difference 2.7 / 255, 2.7% differ by more than 32 (not gating)
- Window: FileMaker 716 × 516 px, BaseCraft 714 × 484 px (scale 1 / 1)
- Controls: 40 of 40 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 8 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-04 — Field Options (manage_db.rs)

- Pixels: mean absolute difference 6.5 / 255, 5.8% differ by more than 32 (not gating)
- Window: FileMaker 456 × 537 px, BaseCraft 454 × 505 px (scale 1 / 1)
- Controls: 28 of 28 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-05 — Manage Value Lists (value_lists_ui.rs)

- Pixels: mean absolute difference 5.8 / 255, 5.3% differ by more than 32 (not gating)
- Window: FileMaker 652 × 332 px, BaseCraft 650 × 300 px (scale 1 / 1)
- Controls: 20 of 20 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-06 — Manage Layouts (manage_layouts.rs)

- Pixels: mean absolute difference 5.1 / 255, 4.4% differ by more than 32 (not gating)
- Window: FileMaker 441 × 413 px, BaseCraft 439 × 381 px (scale 1 / 1)
- Controls: 23 of 23 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 6 of 14 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-07 — Script Workspace (workspace.rs)

- Pixels: mean absolute difference 4.4 / 255, 3.5% differ by more than 32 (not gating)
- Window: FileMaker 1046 × 673 px, BaseCraft 1044 × 641 px (scale 1 / 1)
- Controls: 69 of 69 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 9 of 17 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-08 — Sort Records (browse.rs)

- Pixels: mean absolute difference 4.4 / 255, 3.6% differ by more than 32 (not gating)
- Window: FileMaker 588 × 471 px, BaseCraft 586 × 439 px (scale 1 / 1)
- Controls: 23 of 23 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-09 — Main window, Find mode (main.rs)

- Pixels: mean absolute difference 1.4 / 255, 1.1% differ by more than 32 (not gating)
- Window: FileMaker 1266 × 793 px, BaseCraft 1264 × 741 px (scale 1 / 1)
- Controls: 31 of 31 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 10 of 21 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-10 — Preferences (prefs.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.3% differ by more than 32 (not gating)
- Window: FileMaker 721 × 563 px, BaseCraft 719 × 531 px (scale 1 / 1)
- Controls: 30 of 30 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-11 — Field Options, Validation tab (manage_db.rs)

- Pixels: mean absolute difference 6.8 / 255, 5.5% differ by more than 32 (not gating)
- Window: FileMaker 456 × 537 px, BaseCraft 454 × 505 px (scale 1 / 1)
- Controls: 29 of 29 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-12 — Field Options, Storage tab (manage_db.rs)

- Pixels: mean absolute difference 13.0 / 255, 12.4% differ by more than 32 (not gating)
- Window: FileMaker 456 × 537 px, BaseCraft 454 × 505 px (scale 1 / 1)
- Controls: 21 of 21 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 4 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-13 — Specify Calculation, calculation field (manage_db.rs)

- Pixels: mean absolute difference 3.9 / 255, 3.8% differ by more than 32 (not gating)
- Window: FileMaker 892 × 455 px, BaseCraft 890 × 421 px (scale 1 / 1)
- Controls: 51 of 51 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 9 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-14 — Edit Value List (value_lists_ui.rs)

- Pixels: mean absolute difference 5.0 / 255, 5.2% differ by more than 32 (not gating)
- Window: FileMaker 465 × 381 px, BaseCraft 463 × 349 px (scale 1 / 1)
- Controls: 15 of 15 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-15 — Portal Setup (design.rs)

- Pixels: mean absolute difference 11.1 / 255, 9.9% differ by more than 32 (not gating)
- Window: FileMaker 442 × 346 px, BaseCraft 440 × 314 px (scale 1 / 1)
- Controls: 20 of 20 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-16 — Button Setup palette (design/controls_ui.rs)

- Pixels: mean absolute difference 3.7 / 255, 3.1% differ by more than 32 (not gating)
- Window: FileMaker 282 × 215 px, BaseCraft 282 × 215 px (scale 1 / 1)
- Controls: 11 of 11 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-17 — Part Setup (design/parts_ui.rs)

- Pixels: mean absolute difference 1.5 / 255, 1.7% differ by more than 32 (not gating)
- Window: FileMaker 338 × 246 px, BaseCraft 336 × 214 px (scale 1 / 1)
- Controls: 6 of 6 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-18 — Find/Replace (records.rs)

- Pixels: mean absolute difference 7.0 / 255, 6.3% differ by more than 32 (not gating)
- Window: FileMaker 615 × 201 px, BaseCraft 613 × 169 px (scale 1 / 1)
- Controls: 19 of 19 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-19 — Import Field Mapping (records.rs)

- Pixels: mean absolute difference 7.1 / 255, 5.4% differ by more than 32 (not gating)
- Window: FileMaker 946 × 573 px, BaseCraft 944 × 541 px (scale 1 / 1)
- Controls: 51 of 51 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-20 — Export Records (records.rs)

- Pixels: mean absolute difference 6.5 / 255, 6.0% differ by more than 32 (not gating)
- Window: FileMaker 584 × 412 px, BaseCraft 582 × 380 px (scale 1 / 1)
- Controls: 21 of 21 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-21 — Edit Relationship (manage_db.rs)

- Pixels: mean absolute difference 7.8 / 255, 5.8% differ by more than 32 (not gating)
- Window: FileMaker 612 × 587 px, BaseCraft 610 × 555 px (scale 1 / 1)
- Controls: 33 of 33 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 8 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-22 — Manage Database, Tables tab (manage_db.rs)

- Pixels: mean absolute difference 3.8 / 255, 3.9% differ by more than 32 (not gating)
- Window: FileMaker 716 × 516 px, BaseCraft 714 × 484 px (scale 1 / 1)
- Controls: 37 of 37 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 6 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-23 — Manage Database, Relationships tab (manage_db.rs)

- Pixels: mean absolute difference 6.1 / 255, 5.0% differ by more than 32 (not gating)
- Window: FileMaker 716 × 516 px, BaseCraft 714 × 484 px (scale 1 / 1)
- Controls: 47 of 47 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-24 — Specify Field (design.rs)

- Pixels: mean absolute difference 3.6 / 255, 3.1% differ by more than 32 (not gating)
- Window: FileMaker 251 × 347 px, BaseCraft 249 × 315 px (scale 1 / 1)
- Controls: 8 of 8 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-25 — Layout Setup (layout_setup.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.4% differ by more than 32 (not gating)
- Window: FileMaker 436 × 420 px, BaseCraft 434 × 388 px (scale 1 / 1)
- Controls: 19 of 19 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-26 — Conditional Formatting (design/objects.rs)

- Pixels: mean absolute difference 6.4 / 255, 6.5% differ by more than 32 (not gating)
- Window: FileMaker 575 × 475 px, BaseCraft 573 × 443 px (scale 1 / 1)
- Controls: 27 of 27 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 4 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-27 — Main window, Layout mode, Inspector on Styles (design/panes.rs)

- Pixels: mean absolute difference 3.0 / 255, 2.2% differ by more than 32 (not gating)
- Window: FileMaker 1824 × 793 px, BaseCraft 1822 × 741 px (scale 1 / 1)
- Controls: 24 of 24 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-28 — Main window, Layout mode, Inspector on Appearance (design/panes.rs)

- Pixels: mean absolute difference 3.1 / 255, 2.3% differ by more than 32 (not gating)
- Window: FileMaker 1824 × 793 px, BaseCraft 1822 × 741 px (scale 1 / 1)
- Controls: 51 of 51 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-29 — Main window, Layout mode, Inspector on Data (design/panes.rs)

- Pixels: mean absolute difference 3.6 / 255, 2.7% differ by more than 32 (not gating)
- Window: FileMaker 1824 × 793 px, BaseCraft 1822 × 741 px (scale 1 / 1)
- Controls: 37 of 37 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-30 — Specify Script, from a button (design/controls_ui.rs)

- Pixels: mean absolute difference 5.3 / 255, 4.4% differ by more than 32 (not gating)
- Window: FileMaker 284 × 430 px, BaseCraft 282 × 398 px (scale 1 / 1)
- Controls: 13 of 13 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-31 — Show Custom Dialog options (workspace.rs)

- Pixels: mean absolute difference 7.1 / 255, 5.9% differ by more than 32 (not gating)
- Window: FileMaker 596 × 563 px, BaseCraft 594 × 531 px (scale 1 / 1)
- Controls: 38 of 38 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 4 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-31b — Show Custom Dialog options, Input Fields tab (workspace.rs)

- Pixels: mean absolute difference 5.1 / 255, 4.2% differ by more than 32 (not gating)
- Window: FileMaker 596 × 563 px, BaseCraft 594 × 531 px (scale 1 / 1)
- Controls: 26 of 26 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-32 — Main window, List view (views.rs)

- Pixels: mean absolute difference 1.4 / 255, 0.9% differ by more than 32 (not gating)
- Window: FileMaker 1266 × 793 px, BaseCraft 1264 × 741 px (scale 1 / 1)
- Controls: 35 of 35 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 13 of 25 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-33 — Main window, Table view (views.rs)

- Pixels: mean absolute difference 2.6 / 255, 1.7% differ by more than 32 (not gating)
- Window: FileMaker 1266 × 793 px, BaseCraft 1264 × 741 px (scale 1 / 1)
- Controls: 41 of 41 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 13 of 20 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-34 — Main window, Preview mode (preview.rs)

- Pixels: mean absolute difference 2.3 / 255, 1.3% differ by more than 32 (not gating)
- Window: FileMaker 1266 × 793 px, BaseCraft 1264 × 741 px (scale 1 / 1)
- Controls: 21 of 22 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 4 of 13 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-35 — Print (system dialog)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-36 — Manage Security (security_ui.rs)

- Pixels: mean absolute difference 3.2 / 255, 2.6% differ by more than 32 (not gating)
- Window: FileMaker 846 × 493 px, BaseCraft 844 × 461 px (scale 1 / 1)
- Controls: 28 of 28 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-37 — Manage Custom Functions (custom_functions.rs)

- Pixels: mean absolute difference 5.9 / 255, 4.9% differ by more than 32 (not gating)
- Window: FileMaker 786 × 333 px, BaseCraft 784 × 301 px (scale 1 / 1)
- Controls: 17 of 17 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-38 — File Options (spelling_ui.rs)

- Pixels: mean absolute difference 8.2 / 255, 8.3% differ by more than 32 (not gating)
- Window: FileMaker 481 × 480 px, BaseCraft 479 × 448 px (scale 1 / 1)
- Controls: 24 of 24 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-39 — Launch Center (launch.rs)

- Pixels: mean absolute difference 5.8 / 255, 3.2% differ by more than 32 (not gating)
- Window: FileMaker 1031 × 631 px, BaseCraft 1029 × 599 px (scale 1 / 1)
- Controls: 14 of 14 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 45 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-40 — Launch Center, Create tab (launch.rs)

- Pixels: mean absolute difference 10.2 / 255, 9.9% differ by more than 32 (not gating)
- Window: FileMaker 1031 × 631 px, BaseCraft 1029 × 599 px (scale 1 / 1)
- Controls: 25 of 25 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 2 of 20 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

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

- Pixels: mean absolute difference 8.8 / 255, 8.6% differ by more than 32 (not gating)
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

- Pixels: mean absolute difference 3.3 / 255, 2.8% differ by more than 32 (not gating)
- Window: FileMaker 1024 × 677 px, BaseCraft 1022 × 645 px (scale 1 / 1)
- Controls: 48 of 48 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-49 — Go to Record (browse.rs)

- Pixels: mean absolute difference 2.7 / 255, 3.1% differ by more than 32 (not gating)
- Window: FileMaker 288 × 125 px, BaseCraft 286 × 93 px (scale 1 / 1)
- Controls: 5 of 5 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-50 — Omit Multiple (records.rs)

- Pixels: mean absolute difference 7.9 / 255, 7.5% differ by more than 32 (not gating)
- Window: FileMaker 255 × 119 px, BaseCraft 253 × 87 px (scale 1 / 1)
- Controls: 6 of 6 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-51 — Replace Field Contents (records.rs)

- Pixels: mean absolute difference 10.1 / 255, 8.1% differ by more than 32 (not gating)
- Window: FileMaker 382 × 330 px, BaseCraft 380 × 298 px (scale 1 / 1)
- Controls: 13 of 13 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-52 — Insert from Index (editing.rs)

- Pixels: mean absolute difference 2.4 / 255, 2.5% differ by more than 32 (not gating)
- Window: FileMaker 281 × 313 px, BaseCraft 279 × 281 px (scale 1 / 1)
- Controls: 8 of 8 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-53 — Save Find (browse.rs)

- Pixels: mean absolute difference 8.4 / 255, 6.7% differ by more than 32 (not gating)
- Window: FileMaker 444 × 215 px, BaseCraft 442 × 183 px (scale 1 / 1)
- Controls: 6 of 6 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-54 — Edit Saved Finds (browse.rs)

- Pixels: mean absolute difference 6.3 / 255, 5.2% differ by more than 32 (not gating)
- Window: FileMaker 668 × 379 px, BaseCraft 666 × 347 px (scale 1 / 1)
- Controls: 12 of 12 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-55 — Delete confirmation (records.rs)

- Pixels: mean absolute difference 6.7 / 255, 6.0% differ by more than 32 (not gating)
- Window: FileMaker 367 × 172 px, BaseCraft 365 × 140 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-56 — Revert Record (browse.rs)

- Pixels: mean absolute difference 11.5 / 255, 10.1% differ by more than 32 (not gating)
- Window: FileMaker 339 × 134 px, BaseCraft 337 × 102 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-57 — Validation message (main.rs)

- Pixels: mean absolute difference 10.2 / 255, 9.4% differ by more than 32 (not gating)
- Window: FileMaker 293 × 145 px, BaseCraft 291 × 113 px (scale 1 / 1)
- Controls: 4 of 4 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-58 — Save layout changes? (main.rs)

- Pixels: mean absolute difference 11.5 / 255, 9.8% differ by more than 32 (not gating)
- Window: FileMaker 511 × 131 px, BaseCraft 509 × 99 px (scale 1 / 1)
- Controls: 5 of 5 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-59 — Delete layout (design.rs, manage_layouts.rs)

- Pixels: mean absolute difference 5.0 / 255, 4.7% differ by more than 32 (not gating)
- Window: FileMaker 367 × 172 px, BaseCraft 365 × 140 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-60 — Data Viewer (main.rs)

- Pixels: mean absolute difference 9.3 / 255, 7.8% differ by more than 32 (not gating)
- Window: FileMaker 369 × 300 px, BaseCraft 367 × 268 px (scale 1 / 1)
- Controls: 23 of 23 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 14 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-61 — Script Debugger (debugger.rs)

- Pixels: mean absolute difference 4.8 / 255, 3.7% differ by more than 32 (not gating)
- Window: FileMaker 492 × 493 px, BaseCraft 490 × 461 px (scale 1 / 1)
- Controls: 23 of 23 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 7 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-62 — Customize Status Toolbar (toolbar.rs)

- Pixels: mean absolute difference 4.5 / 255, 2.8% differ by more than 32 (not gating)
- Window: FileMaker 407 × 349 px, BaseCraft 405 × 317 px (scale 1 / 1)
- Controls: 10 of 10 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-63 — Save a Copy As (system dialog; menus.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-64 — Recover (system dialog; recover_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-65 — Import Folder (records.rs)

- Pixels: mean absolute difference 13.4 / 255, 10.7% differ by more than 32 (not gating)
- Window: FileMaker 467 × 360 px, BaseCraft 465 × 328 px (scale 1 / 1)
- Controls: 13 of 13 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-66 — Check Spelling (spelling_ui.rs)

- Pixels: mean absolute difference 5.8 / 255, 5.2% differ by more than 32 (not gating)
- Window: FileMaker 338 × 278 px, BaseCraft 336 × 246 px (scale 1 / 1)
- Controls: 14 of 15 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-67 — Select Dictionaries (spelling_ui.rs)

- Pixels: mean absolute difference 9.8 / 255, 9.1% differ by more than 32 (not gating)
- Window: FileMaker 449 × 207 px, BaseCraft 447 × 175 px (scale 1 / 1)
- Controls: 9 of 9 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-68 — Edit User Dictionary (spelling_ui.rs)

- Pixels: mean absolute difference 1.6 / 255, 1.9% differ by more than 32 (not gating)
- Window: FileMaker 297 × 277 px, BaseCraft 295 × 245 px (scale 1 / 1)
- Controls: 10 of 10 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-69 — Add-ons (addons_ui.rs)

- Pixels: mean absolute difference 4.4 / 255, 3.4% differ by more than 32 (not gating)
- Window: FileMaker 3826 × 1016 px, BaseCraft 1000 × 600 px (scale 1 / 1)
- Controls: 0 of 5 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 57 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-70 — Save record? (browse.rs)

- Pixels: mean absolute difference 9.5 / 255, 8.7% differ by more than 32 (not gating)
- Window: FileMaker 347 × 132 px, BaseCraft 345 × 100 px (scale 1 / 1)
- Controls: 4 of 4 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-71 — XML Data Source (records.rs)

- Pixels: mean absolute difference 4.8 / 255, 3.1% differ by more than 32 (not gating)
- Window: FileMaker 459 × 395 px, BaseCraft 457 × 363 px (scale 1 / 1)
- Controls: 12 of 12 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 4 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-74 — Open URL (objects.rs, script_ui.rs)

- Pixels: mean absolute difference 6.5 / 255, 10.0% differ by more than 32 (not gating)
- Window: FileMaker 368 × 131 px, BaseCraft 366 × 99 px (scale 1 / 1)
- Controls: 4 of 4 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-75 — Custom Dialog (main.rs)

- Pixels: mean absolute difference 4.1 / 255, 3.8% differ by more than 32 (not gating)
- Window: FileMaker 339 × 135 px, BaseCraft 337 × 103 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-76 — Confirm file write (script_ui.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-77 — Slide Control Setup (design/controls_ui.rs)

- Pixels: mean absolute difference 12.2 / 255, 10.1% differ by more than 32 (not gating)
- Window: FileMaker 261 × 180 px, BaseCraft 261 × 180 px (scale 1 / 1)
- Controls: 15 of 15 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 2 of 8 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-78 — Set Tab Order (design/objects.rs)

- Pixels: mean absolute difference 8.9 / 255, 8.1% differ by more than 32 (not gating)
- Window: FileMaker 342 × 158 px, BaseCraft 340 × 126 px (scale 1 / 1)
- Controls: 8 of 8 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-78b — Set Tab Order arrows (design/objects.rs)

- Pixels: mean absolute difference 7.3 / 255, 2.8% differ by more than 32 (not gating)
- Window: FileMaker 5120 × 1392 px, BaseCraft 5120 × 1349 px (scale 1 / 1)
- Controls: 0 of 0 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-79 — Web Viewer Setup (design/objects.rs)

- Pixels: mean absolute difference 15.4 / 255, 10.4% differ by more than 32 (not gating)
- Window: FileMaker 520 × 576 px, BaseCraft 518 × 544 px (scale 1 / 1)
- Controls: 14 of 14 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 18 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-80 — Change Theme (design/themes.rs)

- Pixels: mean absolute difference 5.9 / 255, 3.2% differ by more than 32 (not gating)
- Window: FileMaker 590 × 439 px, BaseCraft 588 × 407 px (scale 1 / 1)
- Controls: 6 of 6 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 35 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-81 — Import Themes (design/themes.rs)

Status: **no BaseCraft snapshot** (run the snapshot test).

### VIS-83 — Manage Layouts folder (manage_layouts.rs)

- Pixels: mean absolute difference 8.3 / 255, 9.9% differ by more than 32 (not gating)
- Window: FileMaker 348 × 102 px, BaseCraft 346 × 70 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-83s — Manage Layouts as it opens (manage_layouts.rs)

- Pixels: mean absolute difference 7.6 / 255, 7.6% differ by more than 32 (not gating)
- Window: FileMaker 441 × 413 px, BaseCraft 439 × 381 px (scale 1 / 1)
- Controls: 15 of 29 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 23 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-84 — Manage Themes (manage_themes.rs)

- Pixels: mean absolute difference 2.1 / 255, 2.2% differ by more than 32 (not gating)
- Window: FileMaker 612 × 368 px, BaseCraft 610 × 336 px (scale 1 / 1)
- Controls: 13 of 14 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 2 of 7 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-85 — Manage Custom Menus, Custom Menus tab (custom_menus_ui.rs)

- Pixels: mean absolute difference 4.3 / 255, 3.6% differ by more than 32 (not gating)
- Window: FileMaker 622 × 512 px, BaseCraft 620 × 480 px (scale 1 / 1)
- Controls: 17 of 17 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 3 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-86 — Manage Custom Menus, Custom Menu Sets tab (custom_menus_ui.rs)

- Pixels: mean absolute difference 5.7 / 255, 4.8% differ by more than 32 (not gating)
- Window: FileMaker 622 × 512 px, BaseCraft 620 × 480 px (scale 1 / 1)
- Controls: 18 of 18 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 3 of 6 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-87 — Edit Custom Menu (custom_menus_ui.rs)

- Pixels: mean absolute difference 6.3 / 255, 5.7% differ by more than 32 (not gating)
- Window: FileMaker 759 × 552 px, BaseCraft 757 × 520 px (scale 1 / 1)
- Controls: 40 of 40 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 4 of 9 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-87c — Create Custom Menu (custom_menus_ui.rs)

- Pixels: mean absolute difference 9.2 / 255, 7.7% differ by more than 32 (not gating)
- Window: FileMaker 426 × 285 px, BaseCraft 424 × 253 px (scale 1 / 1)
- Controls: 13 of 13 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 7 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-88 — Définir un Raccourci (custom_menus_ui.rs)

- Pixels: mean absolute difference 13.2 / 255, 10.2% differ by more than 32 (not gating)
- Window: FileMaker 392 × 165 px, BaseCraft 390 × 133 px (scale 1 / 1)
- Controls: 7 of 7 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 4 of 4 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-89 — Specify FileMaker Command (custom_menus_ui.rs)

- Pixels: mean absolute difference 12.0 / 255, 9.4% differ by more than 32 (not gating)
- Window: FileMaker 506 × 324 px, BaseCraft 504 × 292 px (scale 1 / 1)
- Controls: 6 of 38 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 23 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-90 — Select a Menu (custom_menus_ui.rs)

- Pixels: mean absolute difference 7.1 / 255, 7.9% differ by more than 32 (not gating)
- Window: FileMaker 444 × 326 px, BaseCraft 442 × 294 px (scale 1 / 1)
- Controls: 39 of 39 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 25 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-91 — Database Design Report (ddr.rs)

- Pixels: mean absolute difference 7.5 / 255, 5.9% differ by more than 32 (not gating)
- Window: FileMaker 587 × 532 px, BaseCraft 585 × 500 px (scale 1 / 1)
- Controls: 32 of 34 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 2 of 11 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-92 — About box (app15.rs)

- Pixels: mean absolute difference 6.3 / 255, 4.0% differ by more than 32 (not gating)
- Window: FileMaker 487 × 415 px, BaseCraft 485 × 383 px (scale 1 / 1)
- Controls: 3 of 3 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-93 — Couleurs (app15.rs)

- Pixels: mean absolute difference 17.4 / 255, 13.6% differ by more than 32 (not gating)
- Window: FileMaker 449 × 331 px, BaseCraft 447 × 299 px (scale 1 / 1)
- Controls: 20 of 20 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 6 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-94 — Send Mail (app15.rs)

- Pixels: mean absolute difference 5.4 / 255, 4.4% differ by more than 32 (not gating)
- Window: FileMaker 596 × 523 px, BaseCraft 594 × 491 px (scale 1 / 1)
- Controls: 21 of 21 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 8 of 22 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-95 — Other Symbol (design/objects.rs)

- Pixels: mean absolute difference 6.5 / 255, 6.2% differ by more than 32 (not gating)
- Window: FileMaker 336 × 335 px, BaseCraft 334 × 303 px (scale 1 / 1)
- Controls: 13 of 13 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 0 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-96 — « Numéro », Go to Layout / Request (browse.rs)

- Pixels: mean absolute difference 3.9 / 255, 3.4% differ by more than 32 (not gating)
- Window: FileMaker 288 × 125 px, BaseCraft 286 × 93 px (scale 1 / 1)
- Controls: 4 of 4 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 1 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-97 — Popover Button Setup panel (design/controls_ui.rs)

- Pixels: mean absolute difference 9.9 / 255, 7.8% differ by more than 32 (not gating)
- Window: FileMaker 282 × 276 px, BaseCraft 282 × 276 px (scale 1 / 1)
- Controls: 17 of 17 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 15 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-98 — Button Bar Setup panel (design/controls_ui.rs)

- Pixels: mean absolute difference 5.6 / 255, 4.0% differ by more than 32 (not gating)
- Window: FileMaker 292 × 381 px, BaseCraft 292 × 381 px (scale 1 / 1)
- Controls: 19 of 19 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 23 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-99 — Accessibility Inspector (design/panes.rs)

- Pixels: mean absolute difference 15.0 / 255, 9.4% differ by more than 32 (not gating)
- Window: FileMaker 245 × 152 px, BaseCraft 243 × 120 px (scale 1 / 1)
- Controls: 4 of 4 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 8 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-100 — New Inspector (design/panes.rs)

- Pixels: mean absolute difference 9.7 / 255, 9.2% differ by more than 32 (not gating)
- Window: FileMaker 275 × 955 px, BaseCraft 273 × 923 px (scale 1 / 1)
- Controls: 40 of 48 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 52 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-101 — Print Setup (script_ui.rs)

- Pixels: mean absolute difference 9.2 / 255, 5.6% differ by more than 32 (not gating)
- Window: FileMaker 434 × 321 px, BaseCraft 432 × 289 px (scale 1 / 1)
- Controls: 16 of 16 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 8 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-102 — External Data Sources, ODBC panel (sources_ui.rs)

- Pixels: mean absolute difference 4.3 / 255, 4.3% differ by more than 32 (not gating)
- Window: FileMaker 602 × 682 px, BaseCraft 600 × 650 px (scale 1 / 1)
- Controls: 25 of 25 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 3 of 5 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-102m — Manage External Data Sources (sources_ui.rs)

- Pixels: mean absolute difference 6.6 / 255, 5.6% differ by more than 32 (not gating)
- Window: FileMaker 512 × 387 px, BaseCraft 510 × 355 px (scale 1 / 1)
- Controls: 11 of 11 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-103 — ODBC DSN chooser (sources_ui.rs)

- Pixels: mean absolute difference 3.9 / 255, 4.0% differ by more than 32 (not gating)
- Window: FileMaker 434 × 358 px, BaseCraft 432 × 326 px (scale 1 / 1)
- Controls: 6 of 6 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 3 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

### VIS-104 — Edit Value List from another file (value_lists_ui.rs)

- Pixels: mean absolute difference 6.8 / 255, 5.9% differ by more than 32 (not gating)
- Window: FileMaker 465 × 381 px, BaseCraft 463 × 349 px (scale 1 / 1)
- Controls: 12 of 16 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 0 of 2 inside their BaseCraft control, the rest left to the pixel score

Status: **fail**

### VIS-104m — Manage Value Lists as it opens (value_lists_ui.rs)

- Pixels: mean absolute difference 6.2 / 255, 5.5% differ by more than 32 (not gating)
- Window: FileMaker 652 × 332 px, BaseCraft 650 × 300 px (scale 1 / 1)
- Controls: 17 of 17 within ±2 px with the right label and font
- Drawn elements and ink-measured captions: 1 of 6 inside their BaseCraft control, the rest left to the pixel score

Status: **pass**

<!-- report:end -->
