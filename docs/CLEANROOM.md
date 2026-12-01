# Clean-room rework

BaseCraft is being re-derived from clean specifications, milestone by milestone.
The aim is that every behaviour in the code can be traced to a written
specification produced by black-box observation of FileMaker Pro, not to the
original binaries.

## Process

| Role | Who | Sees the binaries? | Produces |
|---|---|---|---|
| Analyst | a separate Claude session | yes: licensed install, observation, and disassembly only where black box is not enough | one functional spec per milestone, in English, with observed test vectors |
| Reviewer | the BaseCraft session and the maintainer | no | review notes: contamination, clarity, consistency, coverage |
| Implementer | a fresh agent per milestone | no, and it does not read the existing code of that domain | a clean crate that passes the spec's vectors |
| Integrator | a fresh agent | no | replaces the old code with the clean crate; old tests that disagree are reported, not silently adapted |

Rules for the specs:
- no decompiled code or pseudo-code;
- no internal names, addresses or offsets;
- no strings from the binaries other than text the user can see;
- no Claris files.

Every test vector records its source: black box or deduced. Each open point is
marked with how to resolve it.

The cycle:
1. The analyst specifies one milestone.
2. The review sends remarks or accepts it.
3. Once accepted, a clean implementation is written, then integrated.

The specs themselves are not yet published in this repository. Their vectors
are, as test data: `crates/*/tests/vectors.tsv`.

## Progress

Started 2026-11-28. The phase 0 map has 124 milestones in 18 domains, plus a
ledger of 905 public items (calculation functions, script steps, error codes,
`Get` functions).

| Milestone | Spec | Review | Clean implementation | Integrated |
|---|---|---|---|---|
| CAL-15 Date and time functions | v1.3, about 1150 vectors (fr-FR, en-US) | accepted | `crates/cal15`: all vectors pass | yes. `calc` uses cal15 for all date/time behaviour, with the file locale (fr-FR / en-US) |
| LOC-01 File locale | v1.1: 5 locales (fr-FR, en-US, de-DE, ja-JP, custom) | accepted | `crates/locale` (fmlocale): all vectors pass; cal15 text forms now driven by locale elements | yes: number and date text follow the file locale; `Get(FileLocaleElements)` and related functions work (the locale is chosen from the file language until STO specs cover where it is stored) |
| CAL-02 Types and conversions | v1.4 (precision model observed, transcendental functions, range, Div/Mod/Floor) | accepted | `crates/cal02`: 923 cells pass | yes. `calc` uses cal02 v1.3 for all numbers: every FileMaker oracle row on numbers matches again (0 CAL-02 known differences) |
| CAL-01 Formula syntax | v1.1, 208 expressions × 2 locales + 56 entry/display tests | accepted | `crates/cal01` (parser + clean core evaluator): all 472 vectors pass | not yet |
| CAL-04 Calculation errors | v1.0, about 100 vectors | accepted | in `crates/cal01`: 127 vectors pass, 3 skipped (need find / layouts) | not yet |
| CAL-03 Evaluation and dependencies | v1.0 (stored / unstored recalculation, globals, cycles, context) | accepted | `cal01`: all vectors pass (v1.1) | not yet |
| STO-01 File header | v1.1: 36 altered-file openings, 7 before/after experiments | accepted | `crates/fmstore`: 74 vectors pass, 2 skipped (need FileMaker itself) | not yet |
| STO-02 Pages and chaining | v1.0 (page header, single doubly linked chain, no free pages, what is checked at open) | accepted | `crates/fmstore`: 39 vectors pass, 3 skipped (need STO-03) | yes: `fmp12` reads its sectors and the leaf chain through `fmstore::pages` (`File::sector`, `File::leaves`); its own sector reader is deleted. Writing pages is still `fmp12`'s |
| STO-03a Page instruction stream | v1.1 (one length table, 1000-byte slices; 7279 of 7279 pages decode exactly) | accepted | `crates/fmstore`: 37 vectors, byte-identical re-encoding | partly: every leaf `fmp12` reads is decoded by `fmstore::stream::decode`, mapped onto `fmp12`'s chunks; its own opcode decoder is deleted. Kept from `fmp12`: zero-padded data areas and a push with both flag bits read as push + pop. Two encodings now read as the spec says, not as `fmp12` did: `20 FE` + 8 bytes (occurrence cache `[TO].[7].[1]`) and `0E FF …` (`[3].[17].[1].[14]`); no catalogue reads them and every template still rebuilds byte for byte. The encoder is still `fmp12`'s |
| STO-03b Key order, page 1 index, lookup | v1.0 (byte-order full keys, index levels, sentinels, descent; 9163 of 9163 index keys checked) | accepted | `crates/fmstore`: 23 vectors + multi-level build/lookup property tests | partly: `fmp12` finds its first leaf through the index (`fmstore::tree::lowest_leaf`) and looks up the custom function keys `fmstore` does not type with `fmstore::tree::lookup`. Index pages are still built by `fmp12`'s writer |
| STO-03c What FileMaker accepts and writes | v1.0 (5 writer rules; 40+ openings of files rebuilt by our own encoder, pixel-identical display) | accepted | `crates/fmstore`: 42 vectors + 1000-step random update test (insert/replace/delete, compaction) | not yet |
| STO-04 Value encodings | v1.0 (every field value stored as text; SCSU + XOR; direct value vs node; record structure) | accepted | `crates/fmstore`: 83 vectors, full SCSU codec reproducing FileMaker's choices, record read/write | not yet |
| SCH-01 Tables | v1.0 (catalogue, ids tied to BaseTableIDs/TableIDs, name rules, create/rename/delete on disk) | accepted | `crates/fmstore`: 69 vectors + random catalogue operations | not yet |
| SCH-02 Fields: types and repetitions | v1.0 (field catalogue, 26-byte definition: kind/type/repetitions, ids tied to FieldType, name rules, rename/retype/delete on disk) | accepted | `crates/fmstore`: 65 vectors + random field operations with records | not yet |
| REC-01 Record storage | v1.0 (record id = Get(RecordID), never reused; existence bitmap; global values; create/duplicate/delete on disk) | accepted | `crates/fmstore`: 16 vectors + random record operations (no record limit) | not yet |
| REC-03a Index structure and keys | v1.0 (whole-value and word indexes, keys per index language, observed weights for 480 characters, compared with UCA) | accepted | `crates/fmstore`: 29 vectors + 420-step index property test (Unicode indexes kept in sync) | partly: the text keys `fmp12`'s index writer builds (Français / Anglais fields) are fmcollate's index keys; the index structure is still `fmp12`'s own |
| SCH-03 Field options | v1.0 (definition as 13 words: auto-enter, validation, storage, global flag, index language) | accepted | `crates/fmstore`: 237 checks (36 single-option fields + 5 defaults), auto-enter without calculation | not yet |
| REC-03b Index upkeep | v1.0 (FileMaker never checks an index against the data; a writer either updates it exactly or drops it and clears the flags, and FileMaker rebuilds on demand) | accepted | `crates/fmstore`: 15 checks + 300-step property test (every index exact, or dropped with its flags cleared; never stale) | not yet |
| CAL-42a Stored formulas: structure and tokens | v1.0 (source form 05 for display, prefix form 06 for evaluation, never cross-checked; names follow ids) | accepted | `crates/fmformula`: all vectors, 2000-expression round-trip, read/write of the formula node | not yet |
| CAL-42b Stored formulas: function and Get codes | v1.0 (all 230 functions, 138 Get parameters, five code forms, qualified references, long texts, number scale) | accepted | `crates/fmformula`: all 230 functions and 138 Get codes round-trip in both forms | not yet |
| SCH-04 Table occurrences and relationships | v1.0 (occurrence record, relationship graph and route table, criteria and operators, related-record order, cascade delete) | accepted | `crates/fmstore`: 44 checks + graph and resolution property tests | partly: `fmp12::graph::table_occurrences` and `relationships` read through `fmstore` (same results on every template and fixture). Editing the graph, related-record resolution and cascade delete are still `fmp12` / `engine` |
| CAL-10a Text functions (core) | v1.0 (20 functions, 446 vectors × 2 locales; text elements, case rules, Char/Code UTF-16 groups) | accepted | `crates/cal01`: all 892 vector rows pass (both locales) | not yet |
| CAL-10b Values, words, filters | v1.0 (14 functions, 275 vectors × 2 locales; value separators, three distinct equality rules, word joiners per locale, Quote) | accepted | `crates/cal01`: all 550 vector rows pass (both locales) | not yet |
| CAL-12 Number functions | v1.0 (18 functions, 157 vectors × 2 locales; argument rules, Round/Truncate precision, Combination, Random) | accepted | `crates/cal01`: all 314 vector rows pass (both locales) | not yet |
| CAL-17 Logical functions | v1.0 (170 vectors: Evaluate, IsValidExpression, While, SetRecursion, GetField, GetNthRecord, Lookup/LookupNext) | accepted | `crates/cal01`: all 303 vector rows pass | not yet |
| REC-03c Full weight table | v1.0 (all 63 487 BMP code points × 55 index languages, read from index keys; contractions; SortValues differences) | accepted | `crates/collate` (fmcollate): all spec vectors and all data rows; the fmstore index now uses it | yes: text collation runs on fmcollate, through `calc::collate`: `SortValues` / `UniqueValues` with their `locale` parameter, text Min/Max, summary groups (sort key of the field's language, case ignored, accents counting, FND-04 §2.7), value lists from a field and Insert From Index (index order of the field's language), and `fmp12`'s text index keys. Gaps: fmfind takes only a `&'static` locale, so the adapter still passes en-US. Not moved: the calculation comparison operators (and relationship matches through them), since FileMaker gives `"æ" = "ae"` false where every index language expands `æ` |
| FND-01 Find requests | v1.1 (172 finds via the Find mode UI: word-start matching on index keys, operators, numbers, partial dates, time and timestamp, multiple requests, constrain/extend) | accepted | `crates/find` (fmfind): all 186 vectors pass | yes. `engine::find`, `find_from` and `find_in` (constrain / extend) run on fmfind through an adapter over engine's tables; the app and script steps use them |
| FND-04 Record sort | v1.0 (73 vectors: ties keep creation order, blanks, language and accents, value-list sort, summary grouping, keep-sorted state, stored sort-key form) | accepted | `crates/find` (fmfind): all 73 vectors pass | yes. `engine::sort` and `sort_from` (value-list orders, and related fields through fmfind's `SortContext`, used by `script::sort`) run on fmfind's sort |
| FND-03 Related finds | v1.0 (38 vectors: a related criterion finds the parent if one child matches, criteria on one occurrence must hold for the same child, `=` finds empty children not missing ones, unstored calcs) | accepted | `crates/find` (fmfind): all 41 vectors pass | yes. Related criteria go through engine's `FindContext`, following the relationships from the layout's occurrence |
| FND-05 Found sets | v1.0 (34 vectors: omit, omit multiple, show omitted, show all, resulting sort state) | accepted | `crates/find` (fmfind): all 34 vectors pass | yes. Omit, omit multiple, show omitted only and show all (app and script steps) go through `engine::omit`, `show_omitted` and `show_all` on fmfind's `FoundSet` |
| SCH-06 Value lists | v1.0 (catalogue storage with 15 definitions in hex; 35 ValueListItems vectors: custom, field, second field, related, other file) | accepted | `crates/fmstore`: all 35 vectors pass, 15 definitions round-trip | not yet |
| SCH-07 Custom functions (storage) | v1.0 (catalogue, parameters, source and executable call forms, calls by id, 11 evaluation checks) | accepted | `fmstore`, `fmformula`, `cal01`: all vectors pass | partly: `fmp12::custom_functions::read` reads the catalogue through `fmstore`; the folder marker (header `07/<id>` key `F0`) and the stored availability are looked up raw, as `fmstore` does not type them. The schema editor and the calculation engine still use `fmp12`'s own forms |
| REC-06 Serial numbers and UUIDs | v1.0 (22 vectors: on creation or commit, duplicate, SerialIncrement rule, next value, Get(UUID) and Get(UUIDNumber) format) | accepted | `fmstore`, `cal01`: all vectors pass | not yet |
| REC-02 Global fields | v1.0 (26 vectors: storage and repetitions, no record opening, persistence, calculations on globals forced unstored, globals in relationships, ignored in finds) | accepted | `fmstore`, `fmfind`: all 26 vectors pass | not yet |
| REC-07 Locking and transactions | v1.0 (14 vectors: Open/Commit/Revert Transaction, revert on error, editor checks, locking between windows) | accepted | `fmstore`: all 14 vectors pass | not yet |
| SCR-01 Script storage | v1.1 (references, Perform Script, Exit, Halt, Go to Layout, error capture; catalogue, folders and separators, flags, 28-byte step records, step calculations) | accepted | `fmstore`: all 31 vectors pass, steps round-trip byte for byte | not yet |
| SCR-02 Script execution | v1.0 part 1 (sub-scripts, parameter and result, local and global variables, Exit and Halt, 100 000 nested calls) | accepted | `fmstore::runtime`: all vectors pass | not yet |
| SCR-03 / SCR-05 Error handling and codes | v1.0 (LastError reset rules, error capture shared by the stack, 8 observed codes and their triggers) | accepted | `fmstore::runtime`: all vectors pass | not yet |
| SCR-10 Control steps | v1.0 (codes, branch positions in nested blocks, Else If, loops, Pause, Allow User Abort, OnTimer) | accepted | `fmstore`: all 10 vectors pass | not yet |
| SCR-14 Records steps | v1.0 (New, Duplicate, Delete, Open, Revert, Commit options, Set Field By Name, windows, find steps) | accepted | `fmstore`: all 11 vectors pass | not yet |
| CAL-33 / CAL-36 Get functions (records, scripts) | v1.0 (21 functions: values in and out of scripts, in find mode, stored codes) | accepted | `cal01`, `fmformula`: all vectors pass | not yet |
| CAL-16 Aggregate and repeating functions | v1.0 (13 functions: fields vs expressions, constant-only refusal, empty and text values, sample vs population, related and found-set forms) | accepted | `cal01`: all vectors pass | partly: `calc` keeps its own aggregate code, aligned with the v1.3 rules. Routing to cal01 would need calc's `Context` bridged to cal01's (repetition counts, record sets, field types). Aligned: a lone `field[n]` is the whole field; `Last`, `Extend` and `GetRepetition` refuse a lone non-field with 1214; one value gives `?` for StDev, Variance and VarianceP (StDevP 0); `GetRepetition ( f ; 0 )` is `?`; Min/Max ignore a field's non-numeric text beside numbers. Not aligned: Count over a related number field still counts text; a lone Let name or variable is not refused at entry; `GetRepetition` beyond the field's repetitions is not `?` |
| CAL-18 JSON functions | v1.3 (compact output with sorted keys, value writing rules, paths, reading, types, formatting, exact error texts) | accepted | `cal01`: all 12 vectors pass | yes: `calc` routes JSONGetElement, JSONGetElementType, JSONListKeys, JSONListValues, JSONDeleteElement, JSONFormatElements and JSONSetElement (one or several triplets) to cal01; all 2022 FileMaker oracle rows match apart from the same 17 known differences |
| SCR-13 / SCR-15 Fields and found-set steps | v1.0 (codes; stored sort order and stored find requests in the step; Replace Field Contents modes; insert steps) | accepted | `fmstore`: SCR-15 29/29, SCR-13 28/28, real found sets in the runtime | not yet |
| LAY-01 Layouts and parts | v1.0 part 1 (catalogue like scripts, numbered-field property blocks, table occurrence, parts with types and heights, layout numbering) | accepted | `fmstore`: 9 passed, 1 skipped (🔸) | not yet |
| SCR-11 Navigation steps | v1.1 (Go to Record previous/next, Enter Browse Mode; Go to Layout, Field, Portal Row, Related Record, Object: storage, behaviour, errors; active-object Get codes) | accepted | `fmstore`, `fmformula`: all vectors pass | not yet |
| REC-04 Index keys for numbers, dates and times | v1.0 (number key nibbles, negatives inverted, date part, order, last-written repetition) | accepted | `fmstore`: 86 key checks and 25 upkeep checks pass | not yet |
| REC-08 Containers | v1.0 (store catalogue, streams, embedded / external / reference, sharing, GetAsText) | accepted | `fmstore`: 69 checks pass (own MD5) | not yet |
| STO-05 Consistent writing | v1.0 (in-place writes at commit, page stamps, header flag and counter at close, recovery after a crash) | accepted | `fmstore::session`: 33 checks pass | not yet |
| SCR-21 / SCR-20 / SCR-16 Misc, menu and window steps | v1.0 (codes 1–230 surveyed; window steps storage and effects; Show Custom Dialog; Comment; menu steps stored empty) | accepted | `fmstore`: 68 checks pass | not yet |
| SCH-05 External data sources | v1.1 (path list encoding, resolution order, variables, Open/Close File, hidden files) | accepted | `fmstore`: 16 checks pass | not yet |
| SCR-17 File steps | v1.0 (data file steps 188–199: storage, UTF-16/UTF-8 formats, positions, errors; file steps codes) | accepted | `fmstore`: 61 checks pass | not yet |
| APP-02 File options | v1.0 (one stored value: options word, open layout, file triggers; trigger order on open, close and new windows) | accepted | `fmstore`: 33 checks pass, triggers run in the script runtime | not yet |
| FND-06 Summary fields | v1.1 (storage of the 9 operations and options, value rules, running values with restart, grouping by the sort comparison without expansion) | accepted | `fmfind` 72 checks, `fmstore` 48 checks: all pass | partly: `engine::summary` (summary values in tables, GetSummary, `print` and the app's preview sub-summaries, running values) computes through `fmfind::summary` (`over`, `per_record`, `groups`) and groups break values with `fmfind::sort::group_key`; the copied key in `engine::find` is gone. Gaps: a fraction over a group is divided in `engine` (fmfind's `over` gives the total); repetitions are not summarised individually or together (the adapter reads repetition 1); date and time fields are summarised as their serial numbers (out of the spec's scope); the sample standard deviation of one value is 0, not `?` (spec v1.1, in fmfind) |
| CAL-20 Design functions | v1.0 (26 functions: general rules, TableNames sorted, FieldNames per layout object, FieldType/Bounds formats, LayoutObjectNames, RelationInfo, value lists) | accepted | `cal01` + runtime hook: 45 checks pass | partial: `calc` routes BaseTableNames, BaseTableIDs, BaseTableComment, TableNames, TableIDs (now sorted by name), LayoutNames, LayoutIDs, ScriptNames, ScriptIDs, ValueListNames, ValueListIDs, ValueListItems, FieldType, FieldComment, FieldNames, FieldIDs (one line per field object, no longer de-duplicated), FieldBounds, FieldRepetitions and FieldStyle to `cal01::design` through the `SchemaDesign` adapter shared with ExecuteSQL (the current file only, named by `Get ( FileName )`; FieldStyle's value list is appended by the adapter); calc's own versions are deleted. The oracle has no design rows (8 known differences, unchanged). Still `calc`'s: LayoutObjectNames (calc's layout objects do not say whether a container is a portal, group or tab control, which cal01's `<` `>` rule needs), RelationInfo (cal01 writes `Options:` empty and its hook has no relationship options), FieldAnnotation and FieldDisplayNames (cal01 answers them empty), GetNextSerialValue, GetFieldsOnLayout, GetTableDDL, GetBaseTableName and GetLayoutObjectAttribute (host). DatabaseNames and WindowNames are not in calc: the host does not list open files or windows |
| CAL-11 Text formatting functions | v1.1 (RGB, style constants, exact GetAsCSS / GetAsSVG output, removals) | accepted | `cal01`: 74 checks pass | yes: `calc` routes RGB, TextColor, TextFont, TextSize, TextStyleAdd, TextStyleRemove, the Text*Remove functions, TextFormatRemove, GetAsCSS and GetAsSVG to cal01; calc's `Value::Styled` carries cal01's runs both ways and behaves as text elsewhere. calc's own versions (plain-text pass-through, its CSS escaping) are deleted. The two GetAsCSS rows and GetAsSVG now match (8 known differences left). Not yet: `&` and the other text functions drop the runs |
| CAL-13 / CAL-14 Trigonometry and financial functions | v1.1 (binary floating point shown to 16 digits; exact decimal finance; NPV over repetitions) | accepted | `cal01`: 54 checks pass | yes: `calc` routes Sin, Cos, Tan, Asin, Acos, Atan, Degrees, Radians, Exp, Ln, Log, Lg, FV, PV, PMT and NPV (payments from the field's repetitions) to cal01 through `cal01::call`; Sin/Cos/Tan ( Pi / 6 ) now match FileMaker, all 2022 oracle rows match apart from 14 known differences |
| CAL-19 Containers, encodings and digests | v1.1 (Base64 MIME and RFC variants, Hex, TextEncode, CryptDigest, container attributes; encryption out of scope) | accepted | `cal01`: all vectors pass, own MD5/SHA family | yes: `calc` routes Base64Encode, Base64EncodeRFC, Base64Decode, HexEncode, HexDecode, TextEncode, TextDecode and CryptDigest to cal01 through `cal01::call_outcome` (containers cross both ways; a failed TextEncode keeps its code for EvaluationError); calc's own versions are deleted. `HexEncode ( TextEncode ( "é" ; "shift_jis" ; 1 ) )` now matches (11 known differences left); `日` in shift_jis still differs (cal01's CJK tables are partial). CryptAuthCode, the Crypt* encryption functions and GetContainerAttribute / GetWidth / GetHeight / VerifyContainer are still `calc`'s |
| CAL-21 Miscellaneous functions | v1.1 (path conversion, GetFieldName, GetRecordIDsFromFoundSet, layout object attributes, add-on and persistent data) | accepted | `cal01` + runtime hook: all vectors pass | yes: `calc` routes ConvertToFileMakerPath and ConvertFromFileMakerPath to cal01 through `cal01::call` (Windows paths); its own path code is deleted. The two PosixPath oracle rows now match (12 known differences left). GetFieldName, GetRecordIDsFromFoundSet and the layout-object, add-on and persistent-data functions are still `calc`'s |
| CAL-41a ExecuteSQL, part 1 | v1.0 (output format without quoting, number and date formats, parameters, case-sensitive text, ORDER BY rules, clauses, FQL errors) | accepted | `cal01` (own SQL engine) + runtime tables: 51 vectors pass | yes: `calc`'s ExecuteSQL / ExecuteSQLe run on `cal01::sql::execute`; an adapter serves every record of the occurrence's table (typed by its fields) from the host's `rows` / `schema` (engine: `Database::calc_rows` / `calc_schema`); the old SQL engine is deleted |
| LAY-03 Field data formats | v1.1 (179-byte stored format; number, date, time and timestamp display formats in fr-FR, observed through the displayed content) | accepted | `cal01::display` + `fmstore` stored format: 223 checks pass | not yet |
| LAY-05 Conditional formatting and hiding | v1.1 (full effect blocks, 32-bit colours, between and x-days operators; hide condition storage; 20 value operators and formula conditions; effects stack, last wins; stored effects) | accepted | `fmstore` + `cal01` + runtime: 72 checks pass | not yet |
| LAY-06 / LAY-09 Anchoring, tab order, merge fields and symbols | v1.0 (anchor bits and window-size moves, tab order stored twice, merge fields and numbered symbols stored, displayed values) | accepted | `fmstore` + `cal01` + runtime: 48 checks pass | not yet |
| IO-03 XML export | v1.0 (FMPXMLRESULT and FMPDSORESULT: single line, attributes, metadata, values, escapes, CR in data) | accepted | `fmstore`: 25 checks pass (own PRODUCT values) | partial: FMPXMLRESULT export is `fmstore::textio::write_xmlresult` (one line, raw CR, spec DATEFORMAT/TIMEFORMAT, LAYOUT only with formatting); engine's writer is deleted. Beyond the spec, repetitions and related records keep one DATA each, with MAXREPEAT and EMPTYOK from the field. MODID is 0 (engine keeps no modification count); FMPDSORESULT export is not offered; XML import stays engine's (IO-03 has none) and now reads a raw CR back as a return |
| IO-04 Import between FileMaker files | v1.0 (add, update with match fields, replace; mapping and ordering; found set; stored method, options and source) | accepted | `fmstore`: 33 checks pass | partial: the Import Records step reads its stored option bits (auto-enter, by name, add remaining) and map codes (import, skip, match) with fmstore's IO-04 definitions. The import itself (FileMaker source, mapping, add / replace / update, found set) is still `engine::import`, whose match is case-insensitive where IO-04 compares stored text exactly |
| PRN-01 Pagination and preview | v1.2 (pages and records per page, repeated header, sub-summary placement, preview Get values, page size, margins and fit rule; footers, trailing and grand summaries, page breaks, hide when printing, slide left, part types) | accepted | `fmstore::paginate` + preview mode: 57 checks pass (v1.1 27, v1.2 30) | not yet |
| LAY-07 Views and preview mode | v1.0 (LayoutViewState and WindowMode values, View As step and cycling, preview pages, stored default and allowed views) | accepted | `fmstore` + runtime: 36 checks pass | not yet |
| IO-02 Excel export and import | v1.1 (step storage, xlsx parts, shared strings, number/date/time cells, styles; Save Records as Excel with layout columns and portal rows; xlsx import) | accepted | done (`fmstore::xlsx`) | partial: `.xlsx` export (Export Records, Save Records as Excel, CLI) is `fmstore::xlsx::xlsx_file` and import is `read_xlsx` + `import_text`; engine's own xlsx module and its `miniz_oxide` dependency are deleted. A cell holds the first value (repetition 1, first related record), unformatted, typed with the file language's LOC-01 preset. Not yet: the sheet, title, subject and author options and the stored `XLXE` step options, Save Records as Excel's layout columns and portal rows, the cell types on import (a text cell of digits is read as a number), 1980-01-01 as the export date in the web build |
| CAL-32 Get functions for layouts and windows | v1.0 (10 window steps, 28 Get functions, content area, page numbering) | accepted | done (`fmstore::windows`, `cal01`) | — |
| SCH-08 Custom menus | v1.0 (catalogue 41 menus and item table, catalogue 40 menu sets, layout link, sort-key name index, added Tools and Quit) | accepted | done (`fmstore::menus`) | — |
| STO-07 Save a Copy As | v1.0 (step 37, page-for-page copy, compacted copy with descending chain, clone without data) | accepted | done (`fmstore::copies`) | — |
| CHT-01 Charts | v1.0 (type-13 object with CHRT code, title/axis/data calculations, settings block: type and source bytes) | accepted | done (`fmstore::charts`; new charts need a template until CHT-02) | — |
| CHT-02 Chart settings block | v1.1 (complete 2-series block in annex B; byte map option by option, default block with the 46 theme bytes masked, several Y series, related source) | accepted | done (`fmstore::charts`) | — |
| LAY-04 Styles and themes | v1.0 (theme catalogue 06, layout theme link, object style class and local properties, font catalogue 19, save to theme; no Claris theme content) | accepted | done (`fmstore::themes`; BaseCraft theme) | — |
| IO-07 Save a Copy as XML | v1.0 (form rules, 17 structure catalogues + metadata, UUIDs from D8/FC, Annex A inventory; security content excluded; `hash` unknown) | accepted | done (`fmstore::xmlcopy`; own hash, FC03 empty) | — |
| FND-02 Finds on numbers, dates and times | v1.0 (67 vectors: scientific notation, ignored characters, 400 refused vs 401 none, day names, month ranges, times past 24 h, timestamps) | accepted | done (`fmfind`) | — |
| CAL-34 Field and object Get functions | v1.0 (10 states × 11 values: active field, object, portal row, record, selection) | accepted | done (`fmstore`, `fmformula`, `cal01`) | — |
| PRN-02 PDF output | v1.0 (PDF form, content-stream operators, embedded subset fonts, Info and Catalog options, incremental append) | accepted | in progress (`print`) | — |
| SCR-23 PDF script steps | v1.0 (6 steps 242–247, one PDF per session surviving the script, errors 829/830/833, PDF 1.7 written by Close) | accepted | waits for PRN-02 | — |
| STO-06 Verify and Recover | in progress | — | — | — |
| REC-05 On-disk indexes | v1.1 (split at 4 empty words, empty values in key 01, number index; counters, single entries and bit blocks, immediate update, empty-subtree removal) | accepted | done (`fmstore::postings`) | — |
| SCR-04 Layout and object triggers | v1.1 (16 event numbers, observed firing order, mode mask, 16-byte stored entries, Get(TriggerKeystroke); returning False; triggers during scripts) | accepted | `fmstore`: 35 checks pass | not yet |
| CAL-41b ExecuteSQL, part 2 | v1.2 (FQL0025; alias.*, text + and -, missing parameters as NULL, ModCount, FileMaker_ValueLists; joins, subqueries, UNION, SQL functions, date arithmetic, FileMaker_Tables / Fields / BaseTables, write statements refused) | accepted | `cal01`: 74 vectors pass (with CAL-41a v1.1: 70) | yes: with CAL-41a; the system tables read the host's schema through a `Design` adapter in `calc` |
| IO-01 Text import and export | v1.1 (step options storage; tab, CSV and mailing export; CR LF and VT; CSV quoting; import parsing; file-language reading; found set after import) | accepted | `fmstore`: 67 checks pass, byte-exact exports, round trips and stored step options | partial: tab, CSV and merge export and import in `engine` (Export/Import Records dialogs, script steps, CLI) go through `fmstore::textio::write_text` and `parse`; engine's writer and splitters are deleted. Values are written unformatted whatever the layout option, merge uses `;` and unquoted names, a line break in a quoted value imports as a return. Still engine's: building the values (stored text, not re-displayed by `textio::display`), repetitions and related records joined with GS, the character sets (engine's wider set, BOMs, no UTF-8/windows-1252 detection), custom-separated text, and the step options storage |
| SCR-12 / SCR-19 Editing and spelling steps | v1.1 (option bytes; 16 codes; Set Selection with inclusive end, paste, cut to the system clipboard, undo/redo, error 3 without an active field) | accepted | `fmstore`: 69 checks pass, stored option bytes, annex A replayed | not yet |
| CAL-40 Custom function evaluation | v1.0 (arguments evaluated once in advance, lexical scope, shared $ variables, Evaluate scope, caller context, errors) | accepted | `cal01`: 26 vectors pass | not yet |
| CAL-31 / CAL-35 / CAL-39 Remaining Get functions | v1.0 (date and time, file and system, other: codes, types, value shapes) | accepted | `cal01`: 57 checks pass | not yet |
| LAY-02 Layout objects | v1.4 (object names, popover link, default front tab, objectType names; tab controls, slide panels, popovers, button bars, web viewers; object block, stacking order, object records: field, text, line, rectangle, portal, button; field references; text content; v1.1: control styles, value lists, script buttons, portal sort and filter) | accepted | `fmstore`: v1.1 9 passed; v1.3 containers 7 passed + 11 attribute checks | not yet |

### FileMaker Server (second analyst, started 2026-11-29)

A second analyst covers FileMaker Server, starting with the hosting protocol.
It runs in the test VM; FileMaker Pro is shared between the two analysts
through a lock file. Its phase 0 map, which is accepted, has 10 domains, 5 of them
out of scope, and 34 milestones. It also lists 20 Data API endpoints, 177 Admin API
endpoints, 26 fmsadmin commands and 17 FMDeveloperTool commands. Priority 1 is
a complete client session: transport, handshake, authentication, opening a
file, reading the schema and a record, editing it, and closing.

| Milestone | Spec | Review | Clean implementation | Integrated |
|---|---|---|---|---|
| SRV phase 0 Map of FileMaker Server | done | accepted | — | — |
| NET-01 Transport and framing | v0.2 (GIOP over TCP on 5003, client and server sides, callback connection) | accepted | — | — |
| NET-02 Handshake | v0.1 (partial) | accepted | — | — |
| NET-04 Authentication | v0.1, observable behaviour only, frozen by the user's security limits | frozen | — | — |
| HOST-01 Hosted file lifecycle | v0.2 (states, pause/close/verify/remove with event numbers; refusal rules from public docs) | accepted | — | — |
| API-01 Data API | v0.2 (public docs + installed reference, not observed) | accepted | — | — |
| API-03 Admin API | v0.2 (177 operations from the installed reference, not observed) | accepted | — | — |
| ADM-01 Settings / ADM-03 Logs / ADM-04 FMDeveloperTool | v0.1 (docs, reference and --help only) | accepted | — | — |

Server work is paused. The remaining milestones need observed tests with sign-ins, or resuming the protocol work. Anything touching credential protection, encryption, keys or licensing is out of scope.

Next, in order: SCH-01, SCH-02, REC-01, REC-03, then
the P2 milestones.

Coverage of the public-item ledger: 18 of 905 items specified (the CAL-15
functions).

### What the pilot showed

- From the spec alone, a fresh agent passed every checkable vector. It listed 29
  points where it had to choose a reading, and none of them contradicted an
  observation.
- The spec found 3 bugs in the previous date code.
- Integration showed 10 cases the spec had missed. They were real FileMaker
  results from our earlier oracle. The analyst observed them independently,
  without being told the expected results. They are now in the spec and pass.
