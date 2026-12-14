# Gaps: the ranked work list

Made 2026-12-13 from [USABILITY.md](USABILITY.md) (every 🟡 and ❌ row), the greyed menu items
of `crates/app/tests/app01/known.tsv` and the coverage tests of [COVERAGE.md](COVERAGE.md).
Within each group, the items an ordinary FileMaker user meets most come first.

**Spec**: the clean-room spec that covers the item, or **NEW SPEC** when none does and the
analyst must write one first. APP-01 only lists menu items and their states, so it does not
count as covering a behaviour.

## A. Missing dialogs, windows and commands a user meets often

1. **Done (Browse mode).** Format › Font / Size / Style / Alignment / Line Spacing / Text Color act on the selection in the field entered (text, number, date, global fields; alignment and line spacing on the paragraphs it touches), checked from the style at the insertion point, with Ctrl+Shift+P / B / I / U / L; the three vertical alignments stay greyed. View › Formatting Bar (Browse mode) shows font, size, text colour and its swatches, highlight, B, I, U and the alignments. The value is stored as APP-11's styled node (header word 3 = 5 / 6 / 7, `FF/01` 13-byte character runs, `FF/02` 36-byte paragraph runs, use counts), bold and italic setting the font to the face's entry in the font table `19` (its PostScript name read from the installed font); with no attribute left it is plain again. Everything that reads values (calculations, find, sort, export, Data API) sees the plain text. Styled values draw with their runs in Browse (while typing too), Preview and print; typing keeps the runs, Replace & Find Again keeps the replaced text's run (APP-12). Not done: the commands APP-11 left untested (🔸: word / double underline, condense, extend, small caps, lowercase, title case, subscript, justify) and the *Autre…* dialogs stay greyed; a character command with only an insertion point changes nothing; Format › Font lists the file's font table, not every installed font; the swatch grid's colours are BaseCraft's; line spacing is stored but not drawn; Layout mode's menu items stay greyed (the Inspector styles layout text). Spec: APP-11 v1.0.
2. **Done.** File › Print Setup… (every mode, and the Preview toolbar's Print Setup): BaseCraft's own dialog with *Papier* (*Taille*: A4, Letter, Legal, A3, A5; *Source*: one fixed, greyed entry) and *Orientation* (Portrait / Landscape); no printer part, since BaseCraft names no printer. The choice belongs to the open file (A4 portrait by default) and Preview, Print and Save Records as PDF lay their pages out on it; the printable area keeps the fixed bands (Preview 11/12/11/11 pt, PDF 12 pt) or the layout's fixed margins. The Print Setup step opens the dialog unless « no dialog ». Not done: the setup is not saved into the file (no spec for where), the step's stored page setup (value `87`) is not restored, no scale. Spec: PRN-01 §2.3, §2.7, §2.8; PRN-02 §2.1b.
3. **Done.** Edit › Copy with no field active (Browse and Preview mode, menu and Ctrl+C) and the context menu's Copy Record copy the whole record through the Copy Record step. Spec: SCR-12 §2.5, §2.8; APP-10.
4. **Done.** Edit › Find/Replace in Browse and Layout mode: the dialog keeps its texts and options between openings and across modes; Find Again (Ctrl+G) and Replace & Find Again (Ctrl+Alt+G) once a search has run, Find Selected (Ctrl+Alt+H) with text selected. Searches go in tab order, then the next records, and wrap; calculations are searched, and replacing in them gives the « … n'est pas modifiable. » alert; the match is selected in its field. Layout mode searches the text objects (nothing is replaced there). Not done: matches in calculations are not selected (BaseCraft does not enter calculation fields); Spec: APP-12.
5. **Done.** Insert › Field/Control › its seven items (Edit Box to Concealed Edit Box): each opens the Specify Field dialog, then places the field with its control style, 8.1 flags, style number and size, and its label on the left, centred on the point last clicked. The `0x100000` bit FileMaker also sets is not written (its meaning is 🔸). Spec: LAY-13 §2.1.
6. **Done.** Format › Set Script Triggers… (and the field context menu's item): a dialog for the selected object's events (script, modes, parameter), editing the same triggers as Inspector › Data. Spec: SCR-04.
7. **Done.** Insert › Picture… in Layout mode: « Insérer image » (all pictures, the application's folder) places a picture object as large in points as the image in pixels, centred on the point last clicked; the image goes to the file's picture store `1F` as REC-08 entries (MD5 key and index). PNG, JPEG and GIF only (the other formats' sizes are not read); no « Stocker uniquement la référence au fichier » check box (the system dialog has none, and reference storage is 🔸). Spec: LAY-13 §2.2.
8. **Done.** Insert › Merge Field…: the Specify Field dialog with Create label greyed; OK inserts the merge field (stored with its `01 01 0E` prefix) at the insertion point of the text being edited (7.1 becomes 8, the object widens), or else makes a new text object at the point last clicked, the selected object unchanged. The Ctrl+M key is not wired, and the edit ends after the insertion. Spec: LAY-09 v1.10 §2.1.1.
9. **Done.** View › Find Mode / Preview Mode (Ctrl+F, Ctrl+U) from Layout mode: the save question first (Save, Don't Save, Cancel keeps Layout mode with the change); the same layout and record, Find mode with one request, Preview at page 1. With it, APP-01 v1.2's annex correction: Format › Alignment (greyed, as with no field entered) and Tools › Debugging Controls (step, continue, halt while a script is stopped; Pause on Error) are in the menus; Format › Font and Layout mode's View › Show are listed as missing in `known.tsv`. Spec: APP-01 §2.3.
10. **Done.** Edit › Spelling › Correct Word… (Ctrl+Shift+Y): enabled with a word at the insertion point or selection of the field being edited (Browse mode); opens the spelling dialog on that word with its suggestions. Check Layout… stays with B5. Spec: LOC-03.
11. **Done.** Insert › Graphic Object › Rectangle, Rounded Rectangle, Oval make the shape at once (100 × 50 centred on the last click, selected; kind 5, 6, 7, field 9 the kind, style 51, 52, 53, only the rotation 613 local). Inspector › Appearance › Corner radius stores properties 32–35 (field 13, a pair of lengths) on the corners of the grid; a corner turned off stores 0 (35 = top-left); the box greys on an oval. Corners are drawn one by one in Layout, Browse, Preview and print (ovals too in print). Local properties are now stored in number order (613 last), as FileMaker writes them. Not done: the palette has no rounded rectangle tool; Text and Line still arm their tools. Spec: LAY-14 §2.1, §2.2.
12. **Done.** Window › New Window opens in the same mode and on the same layout, Layout mode included (the new window takes the layout as saved, 🔸); Hide Window keeps the window open but not drawn, the most recent visible window coming forward; Show Window is greyed until a window is hidden, then lists them; hiding the only window leaves the empty application window with its menus; Bring All to Front stays enabled and does nothing (🔸). Spec: APP-13 §2.1.
13. **Done.** File › Manage › Themes…: the list (name, # of layouts, default), built-in themes in brackets and not renamable; Import… (a file's own themes, with a box each), Rename…, Duplicate (« <name> Copie »), Delete (refused with an alert naming the first layout using it; an unused theme goes and its id is never given again), Set as Default (`06/01` key `18`, no layout changes theme); OK writes, Cancel drops. Header `06/01`: `00` = last id, `04` = count. Which theme New Layout takes is unchanged (🔸). Spec: LAY-04 v1.3 §2.8.
14. **Done.** Arrange › Group makes a kind-8 object with style 87 whose field 6 lists its members; members keep their records with bounds relative to it and leave the stacking order and the part lists. Add to Group (one group plus objects outside it) and Remove from Group (a member selected alone: a second click on a member of the selected group) move the object in or out (back before the group, absolute), the group fitting its members. Greyed states as §2.3. Not done (🔸): field 12 of the group, the order of field 6, nested groups. Spec: LAY-14 §2.3.
15. **Done.** Edit › Copy / Paste Object Style copy the local overrides (not the kind, bounds or style; the target keeps its rotation); Format › Format Painter arms (checked) with them and gives them to the next object clicked, once; Edit › Revert Style Changes removes them (LAY-04 §2.7). Greyed states as §2.4. Not done: Paste with nothing selected does nothing (BaseCraft does not save the layout's own style). Spec: LAY-14 §2.4.
16. **Done.** Guides dragged from the rulers (and moved) are kept with the layout in key `16` of its entry (count, then 13 bytes a guide), mark it modified and are saved; View › Guides › Show Guides (checked by default) hides them. Not done (🔸): Snap to Guides and Dynamic Guides stay greyed (BaseCraft's guides still snap); removing a guide by dragging it onto its ruler is BaseCraft's. Spec: LAY-14 §2.5.
17. **Done.** View › Page Breaks (checked toggle) draws a dotted line at the printable width of the Print Setup page (its margins or the layout's fixed ones); the fixed margins of Layout Setup › Printing were already read and written (key `02` field 12). Page Margins stays greyed, as in FileMaker. Not done (🔸): horizontal page lines; field 10 (285.0); the four margins kept in BaseCraft's order (top, left, bottom, right). Spec: LAY-14 §2.6.
18. **Done.** Layouts › Go to Layout › Go to… (Layout mode, no shortcut): the « Numéro » dialog, « Activer modèle [n] sur N. », N counting the layouts hidden from the menus; digits only; outside 1…N the alert « La valeur doit être comprise entre 1 et N inclus. », the dialog staying. Spec: APP-13 §2.2.
19. **Done.** Requests › Go to Request › Go to… (greyed with one request): the same « Numéro » dialog. Revert Request… is enabled once the current request changed since it became current; *Rétablir* gives it back as it was then, *Annuler* keeps it. Spec: APP-13 §2.2, §2.3.

## B. Partial dialogs and windows

1. File › Print…: BaseCraft's own Print dialog (records, blank-record style, first page) hands a PDF to the OS viewer; no printer, copies or stored options; not from Find or Layout mode. Spec: PRN-01 §2.8, PRN-02.
2. Insert › Current Date / Time / User Name: ~~not into find requests~~ done (FND-01 v1.4 §2.9: the text itself typed into the active request field, never `//`; greyed with no field active). Left: in Layout mode only Current Date works (Layout mode Insert is another branch's); in a number, date or time request field the format is 🔸.
3. File › Manage › Value Lists…: ~~no list from another file, no « Re-sort values based on »~~ done (SCH-06 §2.2: type `02` with a FileMaker data source and a list of its file, the re-sort language). Left: the file popup has no « Add FileMaker Data Source… » item (use Manage External Data Sources); the other file's values are a snapshot taken when the file opens and when its value lists change; the list row shows the data source's name and no values (not in SCH-06); `ValueListItems ( "otherfile" ; … )` still returns nothing. Spec: SCH-06.
4. Launch Center › Create › Blank: ~~the file is named at the first Save~~ done (APP-14): « Enregistrer sous » with `Sans titre.fmp12` first, the file written at once, its table named after it with the five standard fields, Manage Database on Fields; Cancel writes nothing and keeps the Launch Center. Left (🔸 in APP-14): the default folder, an existing name's overwrite, a file name that is not a valid table name.
5. Edit › Spelling: no Check Layout…, no spelling of layout text. **NEW SPEC** (LOC-03 covers fields).
6. Insert › User Name Symbol, Other Symbol…, Layout Calculation…: greyed (date, time, page and record symbols and Merge Variable work). The User Name symbol's stored number `{{n}}` is 🔸 in LAY-09 v1.10 (§2.3, §5), so it cannot be written yet: **NEW SPEC** (its number) for User Name Symbol, and for Other Symbol and Layout Calculation.
7. Themes in the Inspector: ~~Delete Style / Revert Theme Changes do nothing~~ done (LAY-04 v1.4 §2.9: the menu acts on the row whose badge was clicked; Delete Style held in the layout's key `21`; Revert empties it; Save Changes to Theme asks, then rewrites the theme in place, a built-in theme becoming the file's own). Left: Save Changes to Current Style greyed and Rename Style does nothing (🔸 in v1.4); the theme preview is not redrawn; objects on a deleted style keep it (🔸); Revert does not undo a style already saved into the theme by Save as New Style; Save as New Style stays enabled on a shape with a local change (T24 greys it; kept, it is how styles are made).
8. File › Manage › Custom Menus…: ~~no Custom Menu Sets tab, no item editor, no Install If~~ done: the sets tab (Create… / Edit…, « Select a Menu »), the file default set, the item editor (Command / Separator, based on a command through Specify FileMaker Command, item name, item Install If). Still missing: Duplicate and Delete of a set, Edit… in the set editor, Update, the menu's own Install If (its key is not in SCH-08), sub-menu items, moving items, Tools › Custom Menus listing the sets; item shortcut and action 🔸. Spec: SCH-08.
9. File › Manage › External Data Sources…: ~~add only, no edit or delete; Specify Table lists only the current file~~ done: a source is edited (name, paths) and deleted (refused while an occurrence or a value list uses it, 🔸 in SCH-05); Specify Table lists the data sources and the tables of their files, and stores the source in the occurrence (SCH-04 §2.5). Left: ODBC sources have their dialogs only (SCH-05 v1.5 §2.5–2.6: the ODBC panel, Create greyed until a DSN is set, « Sélectionner la source des données ODBC » listing the driver manager's DSNs) and are not stored (their catalog `20` form is 🔸); Specify Table's source menu lists Add FileMaker / Add ODBC / Manage Data Sources greyed (what they open over Manage Database is 🔸); an occurrence of another file's table shows no fields and no records (no spec for reading another file's records); a `$$variable` path is not read when listing tables; scripts using a deleted source are not checked. Spec: SCH-05 (FileMaker sources); **NEW SPEC** for ODBC source storage and for records of another file's table.
10. File › Manage › Containers…: Transfer Data… stays greyed, as REC-08 v1.7 has it (the transfer dialog is 🔸 there).
11. Format › ~~Popover Button Setup~~, ~~Button Bar Setup~~ done (they open the tools' own setup in the Inspector); Show Popover greyed (the popover is always drawn in Layout mode). **NEW SPEC** (APP-09 leaves popover buttons and button bars out of scope).
12. Checkbox Set and Radio Button Set controls: columns not checked against FileMaker (BaseCraft fills columns top to bottom, as many rows as fit, even column widths). LAY-02 v1.22 and LAY-08 v1.1 give no rule for the items per row, item size or wrapping. **NEW SPEC**.
13. Layout objects partial: Graphic (no GIF, SVG or PDF pictures), Rounded Rectangle (no tool), Web Viewer (placeholder on Wayland and in the other OS windows on macOS / Linux), Chart. Spec: LAY-02, NET-05, CHT-01/02.
14. View › Inspectors › New Inspector, Accessibility Inspector: ~~one Inspector only~~ done (APP-13 v1.1 §2.4: floating windows in Layout mode only, following the selection, not in the file, kept open or closed in the preferences). Left (🔸): one New Inspector at most; the Accessibility Inspector's boxes are read-only and its buttons open nothing (their storage is not specified).
15. Web version: Save downloads the file; web viewers are sandboxed iframes. No spec (platform limit).

## C. Calculation functions, Get flags, script steps and triggers

Functions (27 partial, 0 missing):

1. ExecuteSQL, ExecuteSQLe: no `alias.*`, no text `+` / `-`, ModCount 0, no FileMaker_ValueLists. Spec: CAL-41a/b.
2. TextColor, TextColorRemove, TextFont, TextFontRemove, TextFormatRemove, TextSize, TextSizeRemove, TextStyleAdd, TextStyleRemove: styles dropped, plain text kept. Spec: CAL-11.
3. GetLayoutObjectAttribute: empty in layout calculations, rotation 0, some attributes empty. Spec: CAL-21.
4. CryptEncrypt, CryptDecrypt, CryptEncryptBase64, CryptDecryptBase64: own byte layout, not FileMaker's. Spec: CAL-19.
5. GetLayoutObjectOwnerInfo: layout object UUIDs not decoded. Spec: CAL-21.
6. GetAddonInfo: always empty. Spec: CAL-21.
7. GetTextFromPDF: no PDF text extractor. Spec: CAL-19.
8. GetLiveText, GetLiveTextAsJSON: iOS features, not available. Spec: CAL-19.
9. GetEmbedding, GetTokenCount, ComputeModel, PredictFromModel, GetModelAttributes, GetRAGSpaceInfo: AI models, not available. **NEW SPEC** (CAL-42b gives only their codes).

`Get()` flags (8 partial; 24 answered only with cal01's default outside a host):

10. ActiveFieldName, ActiveFieldTableName, ActiveFieldContents, ActiveRepetitionNumber, ActiveLayoutObjectName: only fields a script entered, not the app's focus. Spec: CAL-34.
11. ModifiedFields: only a record a script opened. **NEW SPEC** (CAL-42b gives only its code).
12. RecordModificationCount: a change without a commit (Replace, Relookup, import) counts one. Spec: CAL-33.
13. ActiveModifierKeys: no Caps Lock. Spec: CAL-37.
14. CustomMenuSetName, WindowStyle, WindowUUID, WindowDesktopHeight, WindowDesktopWidth, PrinterName, AllowFormattingBarState: cal01's default (empty) where FileMaker gives the window's or app's value. Spec: CAL-32.
15. PersistentID, SessionIdentifier, AccountPasswordDaysRemaining: cal01's default. Spec: CAL-30.
16. SystemAppearance, DocumentsPathListing, OpenDataFileInfo, InstalledFMPluginsAsJSON, CacheFileName, CacheFilePath, SystemStorageAvailable: cal01's default. Spec: CAL-31.
17. SystemIPAddress, HostIPAddress, HostApplicationVersion, NetworkType, ConnectionAttributes: cal01's default. Spec: CAL-38.
18. TriggerGestureInfo, LastStepTokensUsed: FileMaker Go / AI only. **NEW SPEC** (CAL-42b gives only their codes).

Script steps (28 partial):

19. Open Manage Database, Open Manage Value Lists, Open Manage Layouts, Open Manage Data Sources, Open Manage Containers, Open File Options, Select Dictionaries, Edit User Dictionary: return the desktop error though BaseCraft now has these dialogs. Spec: SCR-20, SCR-12.
20. 43 Print, 42 Print Setup: Print reads its stored page numbering and range only; Print Setup opens the Print Setup dialog but its stored page setup (`87`) is not restored. Spec: PRN-01 §2.8, PRN-02 §2.1b, SCR-17.
21. 35 Import Records, 36 Export Records: first-row option not decoded, folder and XML sources use the dialog; ANSI, DOS and Mac export written as Latin-1. Spec: IO-01, IO-06.
22. 18 Check Selection, 19 Check Record, 20 Check Found Set: no spelling check. Spec: SCR-12, LOC-03.
23. 128 Perform Find/Replace: a script's "current field" searches every field. Spec: SCR-12.
24. 37 Save a Copy as: self-contained copy keeps external containers outside; automatic open and email ignored. Spec: SCR-17, STO-07.
25. 56 Insert Picture, 131 Insert File, 132 Export Field Contents: reference keeps data, storage and compression options not applied, automatic open and email ignored. Spec: REC-08 for Insert File; **NEW SPEC** for Insert Picture and Export Field Contents.
26. 207 Revert Transaction: condition, error code and message read as parameters 0-2, not checked. Spec: REC-07.
27. 146 Set Web Viewer, 175 Perform JavaScript in Web Viewer, 237 Flush Web Viewer Cookies: action codes and parameter layout assumed; cookies desktop only. Spec: SCR-21, NET-05.
28. 169 Close Popover: the popover is not closed. **NEW SPEC**.
29. 81 Scroll Window, 120 Arrange All Windows: do nothing. Spec: SCR-16.
30. 138 Re-Login: "with dialog" shows none. Spec: SCR-18.
31. 94 Set Use System Formats, 84 Set Multi-User: do nothing beyond the state. Spec: SCR-17, LOC-01.
32. 63 Send Mail: `mailto:` only, no SMTP. Spec: SCR-21.
33. 209 Set Dictionary: no dictionaries. Spec: SCR-12.
34. 3 Save a Copy as XML: no UUIDs, DDR_INFO or step parameters. Spec: IO-07.
35. 160 Insert from URL: http, https and file only; some cURL options ignored. Spec: NET-03.
36. 203 Execute FileMaker Data API: no portalData writes, modId always 0. Spec: SCR-21.
37. 225 Save Records as JSONL: no predefined system prompt, option slots not checked. **NEW SPEC**.

Triggers (22 fired, 4 never fired): see D.

## D. Rare or advanced items

1. Tools › Database Design Report…: missing. **NEW SPEC**.
2. Help menu: no help pages, keyboard shortcuts, update check or About box. **NEW SPEC** (BaseCraft's own content).
3. File › Sharing (Upload to Host, Share with Other Users, ODBC/JDBC, Configure for the Web), Records › Refresh Window: no server. **NEW SPEC** (basecraft-server is a separate repo).
4. File › Save/Send Records As › Snapshot Link, File › Send › Mail…, Link…: missing. **NEW SPEC**.
5. Import, export and Save/Send Records As from Layout or Preview mode; Find/Replace and Export Field Contents from Find or Layout mode: greyed. **NEW SPEC**.
6. View › Ruler in Browse and Find mode: missing. **NEW SPEC**.
7. Format › Orientation, Text Color › Other Color…: greyed. **NEW SPEC**.
8. Desktop-error steps that FileMaker runs on Windows: Recover File, Convert File, Open Help, Open Sharing, Open Hosts, Open Favorites, Open Starter Solution, Open Upload to Host, Open Manage Themes, Correct Word, Spelling Options, Allow Formatting Bar, Execute SQL, Install Plug-In File, Validate Scripts, Execute URL, Save Records as Snapshot Link. Spec: SCR-17, SCR-20, SCR-21, SCR-12; **NEW SPEC** for Validate Scripts, Execute URL, Save Records as Snapshot Link.
9. Desktop-error steps for AI, server, iOS and old platforms (Configure AI Account, Perform Script on Server, AVPlayer…, Send DDE Execute, Perform AppleScript, Speak, Dial Phone and the rest of the 60): FileMaker's own error on Windows. No work planned.
10. Triggers never fired: OnObjectAVPlayerChange, OnGestureTap, OnExternalCommandReceived, OnFileAVPlayerChange (FileMaker Go events). Spec: SCR-04. No work planned.
11. Error codes: 238 of 300 never raised (the source scan misses codes raised outside the scanned crates, e.g. Insert from URL's 1627–1631); for local files the ranges 103–119, 202–211, 301–310, 402–418 and 508–513 matter most. Spec: SCR-05.
