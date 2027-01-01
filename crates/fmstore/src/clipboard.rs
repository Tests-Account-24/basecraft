//! IO-08 v1.0: the FileMaker clipboard formats. Pure data: nothing here
//! touches the system clipboard.
//!
//! - [`Kind`]: the seven `Mac-XM??` formats and their `fmxmlsnippet`
//!   type; layout objects also carry [`IMAGE_FORMATS`] (🔸 no image is
//!   produced);
//! - [`encode`] / [`decode`]: the envelope (4-byte little-endian length,
//!   UTF-8 XML without a BOM) around the `fmxmlsnippet` root;
//! - [`copy`]: a selection of a file → the snippet's content; a layout
//!   in *Gérer les modèles*, a theme, the standard menu set and the
//!   relationship graph copy nothing (`Ok(None)`, §2.3);
//! - [`paste`]: snippet XML → objects created with this crate's writers.
//!   The XML's `id`s are ignored; a taken name gets « 2 » (then « 3 »…,
//!   🔸) through the add-on rename rule; formulas are compiled by a
//!   caller-supplied [`Compiler`]; without one they are listed in
//!   [`Pasted::skipped`]. A failed paste leaves the file unchanged.
//!
//! Choices, each 🔸 or silent in the spec:
//! - calculation text comes from a [`CalcText`] callback (the application
//!   language's function names, LOC-01); without it formulas are empty;
//! - fields follow §2.2's tree; `indexLanguage` is the language's
//!   English name,
//!   `maxLength` is empty unless set, `StrictValidation` is « no user
//!   override », `StrictDataType` is `Numeric` or `FourDigitYear`;
//!   what FileMaker's tree has no place for is in `<BaseCraft>`, an
//!   element of ours it ignores (CLP-D1 R13);
//! - value lists: custom values joined by CR (§2.2); a list from a field
//!   is `<Source value="Field">` with `PrimaryField` / `SecondaryField`
//!   holding `<Field table= id= name=>`; an external list is
//!   `<Source value="External">`; their options are in `<BaseCraft>`;
//! - steps (their per-step trees are SCR-*'s, not reproduced): the name
//!   is IO-07's English step name (FileMaker writes the application
//!   language's), then `<Options param= param2= repetition=>flags`, the
//!   reference (`<Field table= id= name=>`, `<Script id= name=>`,
//!   `<Layout id= name=>`), then each part's `<Name part=>` and
//!   `<Calculation part=>` (CDATA); the rest is [`steps`]'. On paste a missing
//!   `part` takes the next number, missing `Options` give
//!   `HAS_CALC` when a calculation is present; references are found by
//!   name (scripts of the same paste first); If / Else positions are
//!   recomputed;
//! - New Window also carries SCR-16 v1.2 §2.4's `<NewWndStyles>`: the
//!   style value of part `0000` key `03` in `Styles` and its options as
//!   `Oui` / `Non` attributes, both ways;
//! - Arrange All Windows and Scroll Window carry SCR-16 v1.3 §2.5's
//!   `<WindowArrangement value=>` / `<ScrollOperation value=>`, both
//!   ways; on paste it sets the param over `Options`';
//! - Save Records as PDF and Print carry PRN-02 v1.5 §2.1b's `<Restore>`,
//!   `<UniversalPathList>` and `<PDFOptions><Document><Pages>` (parts),
//!   and `<PrintSettings>` (value `88`; `<PlatformData>` only as read);
//! - Save Records as Excel carries IO-02 v1.5 §2.5.2's tree, both ways:
//!   `<UseFieldNames state="False">` is the names row (key `03` = `00`);
//!   without that element nothing is stored, which is the names row too.
//!   Its texts are read from an older BaseCraft's `<Calculation part=>`
//!   as well. 🔸 Record bits as Save Records as Snapshot Link's, bytes
//!   24–25 `02 00` « Définir options »;
//! - Import Records with an ODBC source (IO-05 v1.1) is the exception:
//!   its whole §2.6 tree, both ways ([`crate::odbcimport::OdbcStep`]);
//!   pasted, the table and target fields are found by name (a missing
//!   table drops the import order, a missing field its entry) and the
//!   credentials are compiled into parts `0001` / `0002`;
//! - scripts: `SiriShortcutVisible` is always `False`;
//! - layout objects: IO-07's `LayoutObject` tree named `Object`
//!   ([`crate::xmlcopy::layout_objects`]) inside `<Layout enclosingRect…>`
//!   (the union of the objects' bounds); one element per line, tabs; no
//!   trailing line break. Pasted: texts, fields (by occurrence and field
//!   name), rectangles and lines, at their bounds, in the part holding
//!   their top, popover buttons with their popover (its size, side, title
//!   and contents, APP-09 v1.3 §2.7, v1.4 §2.9), button bars (orientation
//!   and segments, §2.8); other objects are skipped. `Object`'s `flags` attribute
//!   maps to the stored flags through [`layouts::flags_from_xml`] (LAY-06
//!   v1.3 §2.5), both ways; `findMode` is not applied (LAY-05 v1.4 🔸).
//!   An `Object` carries `type`, `key`, `LabelKey`, `name`, `flags`,
//!   `rotation` (LAY-06 v1.5); `key` is ignored on paste (new objects get
//!   new keys); a field's `LabelKey` naming an object of the same
//!   clipboard becomes that object's new id (field 51), any other is
//!   dropped (v1.7, V23); `rotation` is stored in the style's entry 613
//!   (v1.6), the bounds as given (already the rotated rectangle, kept
//!   even when they are not); the flags' bit
//!   [`layouts::SELECTED_AT_SAVE`] is dropped (v1.7); LAY-04 v1.2 §2.6:
//!   `LocalCSS`'s rules are stored as the override blocks of field 5.1
//!   ([`crate::xmlcopy::parse_local_css`]: fonts, text styles, sizes and
//!   colours; v1.7 §2.12: a text's runs from `CharacterStyleVector`), and
//!   copying writes them back the same;
//! - a third copy of a name gives « 3 » (§4 🔸, the add-on rule).

use std::collections::BTreeMap;
use std::fmt::Debug;

use crate::addons::unique;
use crate::customfunctions::{
    CfDef, create_custom_function, read_custom_functions, update_custom_function,
};
use crate::fields::{
    DataType, Field, Kind as FieldKind, NewField, create_field, delete_field, read_fields,
};
use crate::layouts::{self, Bounds, NewObject, Place, add_object, set_object_name};
use crate::occurrences::OccDef;
use crate::odbcimport::OdbcStep;
use crate::options::{IndexLang, Options as FieldOptions};
use crate::runtime::windowsteps::{ARRANGEMENTS, SCROLL_OPS, option_name, option_param};
use crate::scripts::{self, Calc, FieldRef, ObjRef, Part, ScriptDef, Step};
use crate::tables::{self, Author, Catalog, create_table, id_value, parse_id_value};
use crate::themes::{ObjectStyle, PROP_FONT, PROP_ROTATION, ensure_font, style_class};
use crate::tree::ItemKey;
use crate::update::Layout as Storage;
use crate::valuelists::{self, VlDef, create_value_list, read_value_lists};
use crate::xmlcopy::{self, CalcText, escape_text, step_name};
use crate::xmlimport::{Element, ParseError, parse};

/// A clipboard format of FileMaker (§2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    LayoutObjects,
    Steps,
    Scripts,
    Fields,
    /// Tables, each with all its fields.
    Tables,
    CustomFunctions,
    ValueLists,
}

/// The image formats put beside [`Kind::LayoutObjects`] (§2.1; 🔸 not
/// produced).
pub const IMAGE_FORMATS: [&str; 3] = ["CF_DIB", "CF_BITMAP", "CF_DIBV5"];

impl Kind {
    pub const ALL: [Self; 7] = [
        Self::LayoutObjects,
        Self::Steps,
        Self::Scripts,
        Self::Fields,
        Self::Tables,
        Self::CustomFunctions,
        Self::ValueLists,
    ];

    /// The registered Windows format name.
    pub fn format_name(self) -> &'static str {
        match self {
            Self::LayoutObjects => "Mac-XML2",
            Self::Steps => "Mac-XMSS",
            Self::Scripts => "Mac-XMSC",
            Self::Fields => "Mac-XMFD",
            Self::Tables => "Mac-XMTB",
            Self::CustomFunctions => "Mac-XMFN",
            Self::ValueLists => "Mac-XMVL",
        }
    }

    pub fn from_format_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.format_name() == name)
    }

    /// The root's `type`.
    pub fn snippet_type(self) -> &'static str {
        match self {
            Self::LayoutObjects => "LayoutObjectList",
            _ => "FMObjectList",
        }
    }
}

/// Why a decode, copy or paste failed.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipError {
    /// Fewer than 4 bytes.
    Short,
    /// The length prefix is not the size of what follows.
    Length {
        declared: u32,
        actual: usize,
    },
    NotUtf8,
    Xml(ParseError),
    /// The root is not `fmxmlsnippet`.
    Root(String),
    /// The paste needs this target (a table, a script, a layout).
    Target(&'static str),
    /// Nothing to copy at this place (an unknown id).
    NotFound(&'static str, u32),
    /// A reader or writer of the file failed.
    File(String),
}

fn file_err<E: Debug>(e: E) -> ClipError {
    ClipError::File(format!("{e:?}"))
}

// ---------------------------------------------------------------- envelope

const DECL: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>";

/// The full snippet: `content` inside `<fmxmlsnippet type=…>`; layout
/// objects with the XML declaration and line breaks (§2.1).
pub fn snippet(kind: Kind, content: &str) -> String {
    let t = kind.snippet_type();
    match kind {
        Kind::LayoutObjects => {
            format!("{DECL}\n<fmxmlsnippet type=\"{t}\">\n{content}</fmxmlsnippet>")
        }
        _ => format!("<fmxmlsnippet type=\"{t}\">{content}</fmxmlsnippet>"),
    }
}

/// The clipboard data of `kind`: the length of the XML (u32 LE), then
/// [`snippet`] in UTF-8.
pub fn encode(kind: Kind, content: &str) -> Vec<u8> {
    let xml = snippet(kind, content);
    let mut out = (xml.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(xml.as_bytes());
    out
}

/// The root's `type` and the XML of clipboard data. The length must be
/// the size minus 4; the root must be `fmxmlsnippet`.
pub fn decode(bytes: &[u8]) -> Result<(String, String), ClipError> {
    let (len, rest) = bytes.split_first_chunk::<4>().ok_or(ClipError::Short)?;
    let declared = u32::from_le_bytes(*len);
    if usize::try_from(declared).ok() != Some(rest.len()) {
        return Err(ClipError::Length {
            declared,
            actual: rest.len(),
        });
    }
    let xml = std::str::from_utf8(rest).map_err(|_| ClipError::NotUtf8)?;
    let root = parse(xml).map_err(ClipError::Xml)?;
    if root.name != "fmxmlsnippet" {
        return Err(ClipError::Root(root.name));
    }
    Ok((
        root.attr("type").unwrap_or_default().to_string(),
        xml.into(),
    ))
}

// ---------------------------------------------------------------- writer

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

type Attrs<'a> = &'a [(&'a str, String)];

macro_rules! at {
    ($($k:literal => $v:expr),* $(,)?) => { &[$(($k, ($v).to_string())),*] };
}

mod steps;

/// One-line XML.
#[derive(Default)]
struct W(String);

impl W {
    fn el(&mut self, tag: &str, attrs: Attrs<'_>, f: impl FnOnce(&mut Self)) {
        self.0.push('<');
        self.0.push_str(tag);
        for (k, v) in attrs {
            self.0.push_str(&format!(" {k}=\"{}\"", escape_text(v)));
        }
        self.0.push('>');
        f(self);
        self.0.push_str(&format!("</{tag}>"));
    }

    fn empty(&mut self, tag: &str, attrs: Attrs<'_>) {
        self.el(tag, attrs, |_| {});
    }

    fn text(&mut self, tag: &str, attrs: Attrs<'_>, t: &str) {
        self.el(tag, attrs, |w| w.0.push_str(&escape_text(t)));
    }

    fn cdata(&mut self, tag: &str, attrs: Attrs<'_>, t: &str) {
        self.el(tag, attrs, |w| {
            w.0.push_str("<![CDATA[");
            w.0.push_str(&t.replace("]]>", "]]]]><![CDATA[>"));
            w.0.push_str("]]>");
        });
    }
}

// ---------------------------------------------------------------- copy

/// What is selected when Copy is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection<'a> {
    /// Layout mode: objects of a layout.
    LayoutObjects {
        layout: u32,
        ids: &'a [u32],
    },
    /// Script workspace: steps of a script, by position from 0.
    Steps {
        script: u32,
        positions: &'a [usize],
    },
    Scripts(&'a [u32]),
    Fields {
        table: u32,
        ids: &'a [u32],
    },
    Tables(&'a [u32]),
    CustomFunctions(&'a [u32]),
    ValueLists(&'a [u32]),
    /// A layout in *Gérer les modèles* (copies nothing, C8).
    ManagedLayout(u32),
    /// A theme (copies nothing, C9).
    Theme,
    /// The standard menu set (copies nothing, C9).
    StandardMenuSet,
    /// The relationship graph (copies nothing, C9).
    RelationshipGraph,
}

/// What the caller adds to a copied field `(table, field)`: the children
/// of its `<AutoEnter>` after `<ConstantData>`, and those of its `<Field>`.
pub type FieldExtra<'a> = &'a dyn Fn(u32, u32) -> (String, String);

struct Src<'a> {
    file: &'a [u8],
    calc_text: Option<CalcText<'a>>,
    field_extra: Option<FieldExtra<'a>>,
    occs: Catalog,
    tables: Catalog,
    scripts: BTreeMap<u32, scripts::ScriptEntry>,
    layouts: BTreeMap<u32, layouts::LayoutEntry>,
}

/// W5 `0040`: furigana (not typed by SCH-03).
const W5_FURIGANA: u16 = 0x0040;

/// The index language of English name `name` ([`lang_name`]).
fn lang_named(name: &str) -> Option<IndexLang> {
    (0..=u16::from(u8::MAX))
        .map(IndexLang::from_code)
        .find(|l| !name.is_empty() && lang_name(*l) == name)
}

/// The English name of an index language, as IO-07 writes it.
fn lang_name(lang: IndexLang) -> String {
    match lang {
        IndexLang::Known(_) if lang.code() == 2 => "Unicode".into(),
        IndexLang::Known(l) => l.name().into(),
        IndexLang::Other(_) => String::new(),
    }
}

fn data_type_word(t: Option<DataType>) -> &'static str {
    match t {
        Some(DataType::Container) => "Binary",
        Some(t) => t.word(),
        None => "",
    }
}

impl Src<'_> {
    fn calc(&self, source: &[u8]) -> String {
        self.calc_text.map(|f| f(source)).unwrap_or_default()
    }

    fn occ_name(&self, id: u32) -> String {
        self.occs
            .entries
            .get(&id)
            .map(|e| e.name.clone())
            .unwrap_or_default()
    }

    fn field_name(&self, occ: u32, id: u32) -> String {
        self.occs
            .entries
            .get(&occ)
            .and_then(|e| OccDef::parse(e.link.as_deref()?))
            .filter(|d| d.source == 0)
            .and_then(|d| read_fields(self.file, d.table).ok())
            .and_then(|fc| fc.fields.get(&id).map(|f| f.name.clone()))
            .unwrap_or_default()
    }

    fn field_ref(&self, w: &mut W, occ: u32, field: u32) {
        let mut a = vec![
            ("table", self.occ_name(occ)),
            ("id", field.to_string()),
            ("name", self.field_name(occ, field)),
        ];
        a.extend(self.field_file(occ).map(|f| ("file", f)));
        w.empty("Field", &a);
    }

    /// For a field of another file, whose name is not in this one: that
    /// file (an attribute of BaseCraft's).
    fn field_file(&self, occ: u32) -> Option<String> {
        let d = OccDef::parse(self.occs.entries.get(&occ)?.link.as_deref()?)?;
        (d.source != 0).then(|| self.source_key(d.source))
    }

    /// SCR-21 v1.1 §2.3.1: Show Custom Dialog's `<Title>`, `<Message>`,
    /// `<Buttons>` (three, an unused one empty) and `<InputFields>`; a new
    /// step (nothing stored) has none.
    fn custom_dialog(&self, w: &mut W, s: &Step) {
        if s.parts.is_empty() && s.reference.is_none() {
            return;
        }
        let d = scripts::custom_dialog_of(s);
        let calc =
            |w: &mut W, c: &scripts::Calc| w.cdata("Calculation", &[], &self.calc(&c.source));
        for (tag, c) in [("Title", &d.title), ("Message", &d.message)] {
            if let Some(c) = c {
                w.el(tag, &[], |w| calc(w, c));
            }
        }
        w.el("Buttons", &[], |w| {
            for b in &d.buttons {
                let commit = b.as_ref().is_some_and(|b| b.commit);
                w.el("Button", at!["CommitState" => tf(commit)], |w| {
                    match b.as_ref().map(|b| (&b.label, &b.text)) {
                        Some((Some(c), _)) => calc(w, c),
                        Some((None, t)) if !t.is_empty() => {
                            let lit = format!("\"{}\"", t.replace('"', "\\\""));
                            w.cdata("Calculation", &[], &lit)
                        }
                        _ => {}
                    }
                });
            }
        });
        if d.inputs.iter().all(Option::is_none) {
            return;
        }
        w.el("InputFields", &[], |w| {
            for i in d.inputs.iter().flatten() {
                let pw = at!["UsePasswordCharacter" => tf(i.password)];
                w.el("InputField", pw, |w| {
                    match &i.target {
                        scripts::InputTarget::Field(f) => self.field_ref(w, f.occurrence, f.field),
                        scripts::InputTarget::Variable(v) => w.text("Field", &[], v),
                    }
                    w.el("Label", &[], |w| {
                        if let Some(c) = &i.label {
                            calc(w, c);
                        }
                    });
                });
            }
        });
    }

    /// A field of `table` (§2.2's tree).
    fn field(&self, w: &mut W, table: u32, f: &Field) {
        let def = f.definition;
        let kind = def.and_then(|d| d.kind());
        let o = f.options();
        let field_type = match kind {
            Some(FieldKind::Calculation) => "Calculated",
            Some(FieldKind::Summary) => "Summary",
            _ => "Normal",
        };
        let get = |k: u8| {
            f.formula
                .iter()
                .find(|(i, _)| i.full == [vec![k]])
                .map(|(_, v)| v.clone())
        };
        let formula = get(0x05).map(|src| {
            let occ = get(0x04).and_then(|v| parse_id_value(&v)).unwrap_or(0);
            (self.occ_name(occ), self.calc(&src))
        });
        let calc_el = |w: &mut W| {
            if let Some((table, text)) = &formula {
                w.cdata("Calculation", at!["table" => table], text);
            }
        };
        let standard = kind == Some(FieldKind::Standard);
        let auto_calc = o.auto_calc() && standard;
        let (auto_extra, extra) = (self.field_extra)
            .map(|x| x(table, f.id))
            .unwrap_or_default();
        w.el(
            "Field",
            at![
                "id" => f.id,
                "dataType" => data_type_word(def.and_then(|d| d.data_type())),
                "fieldType" => field_type,
                "name" => f.name,
            ],
            |w| {
                w.text("Comment", &[], f.comment.as_deref().unwrap_or_default());
                let mut a: Vec<(&str, String)> = vec![
                    ("allowEditing", tf(!o.prohibit_modification()).into()),
                    ("constant", tf(o.auto_data()).into()),
                    ("furigana", tf(standard && o.word(5) & W5_FURIGANA != 0).into()),
                    // SCH-03 §2.10.
                    ("lookup", tf(auto_extra.contains("<Lookup>")).into()),
                    ("calculation", tf(auto_calc).into()),
                ];
                if auto_calc {
                    a.push(("overwriteExistingValue", tf(o.calc_replaces()).into()));
                    // SCH-03 §2.9.
                    a.push((
                        "alwaysEvaluate",
                        tf(o.skip_if_refs_empty()).into(),
                    ));
                }
                // SCH-03 v1.7 §2.11.
                if o.last_visited() {
                    a.push(("value", "PreviousRecord".into()));
                }
                w.el("AutoEnter", &a, |w| {
                    w.text("ConstantData", &[], f.side.data.as_deref().unwrap_or_default());
                    if auto_calc {
                        calc_el(w);
                    }
                    w.0.push_str(&auto_extra);
                });
                let max = if o.max_chars() {
                    o.max_length().to_string()
                } else {
                    String::new()
                };
                w.el(
                    "Validation",
                    at![
                        "messageCalc" => tf(false),
                        "message" => tf(false),
                        "maxLength" => max,
                        "valuelist" => "",
                        "calculation" => tf(false),
                        "alwaysValidateCalculation" => tf(false),
                        "type" => if o.validate_always() { "Always" } else { "OnlyDuringDataEntry" },
                    ],
                    |w| {
                        w.empty("NotEmpty", at!["value" => tf(o.not_empty())]);
                        w.empty("Unique", at!["value" => tf(o.unique())]);
                        w.empty("Existing", at!["value" => tf(o.existing())]);
                        w.empty("StrictValidation", at!["value" => tf(o.no_override())]);
                        if o.numeric_only() {
                            w.text("StrictDataType", &[], "Numeric");
                        } else if o.four_digit_year() {
                            w.text("StrictDataType", &[], "FourDigitYear");
                        }
                    },
                );
                let index = if o.word_index() {
                    "All"
                } else if o.value_index() {
                    "Minimal"
                } else {
                    "None"
                };
                w.empty(
                    "Storage",
                    at![
                        "index" => index,
                        "indexLanguage" => lang_name(o.index_lang()),
                        "global" => tf(o.global()),
                        "maxRepetition" => def.map_or(1, |d| d.repetitions()),
                    ],
                );
                w.el("Annotation", &[], |w| w.text("Text", &[], ""));
                w.empty("DisplayNames", at!["enable" => tf(false)]);
                if kind == Some(FieldKind::Calculation) {
                    calc_el(w);
                }
                w.0.push_str(&extra);
            },
        );
    }

    fn step(&self, w: &mut W, s: &Step) {
        // IO-05 §2.6: Import Records from ODBC, its whole tree.
        if let Some(o) = OdbcStep::of_step(s, |o| self.occ_name(o), |o, f| self.field_name(o, f)) {
            w.0.push_str(&o.to_xml());
            return;
        }
        if let Some(x) = self.account(s) {
            w.0.push_str(&x);
            return;
        }
        let name = step_name(s.code).map_or_else(|| s.code.to_string(), str::to_string);
        w.el(
            "Step",
            at!["enable" => tf(s.enabled), "id" => s.code, "name" => name],
            |w| {
                w.text(
                    "Options",
                    at!["param" => s.param, "param2" => s.param2, "repetition" => s.repetition],
                    &s.flags.to_string(),
                );
                let dialog = s.code == scripts::SHOW_CUSTOM_DIALOG;
                let gtrr = s.code == scripts::GO_TO_RELATED_RECORD;
                // SCR-16 v1.4 §2.4.1: in a new window, its name and style.
                let gtrr_window = gtrr && scripts::related_of(s).new_window;
                match s.reference {
                    // SCR-21 v1.1: input field 1, in `<InputFields>`.
                    _ if dialog => {}
                    // SCR-D2 R14: FileMaker reads no attribute as 1.
                    Some(ObjRef::Field(f)) if s.repetition != 1 => {
                        let mut a = at![
                            "table" => self.occ_name(f.occurrence),
                            "id" => f.field,
                            "name" => self.field_name(f.occurrence, f.field),
                            "repetition" => s.repetition,
                        ]
                        .to_vec();
                        a.extend(self.field_file(f.occurrence).map(|f| ("file", f)));
                        w.empty("Field", &a);
                    }
                    Some(ObjRef::Field(f)) => self.field_ref(w, f.occurrence, f.field),
                    // An object of another file: naming this file's one
                    // with that number would paste a step that uses it.
                    Some(ObjRef::Object(_)) if !self.object_named(s) => {}
                    Some(ObjRef::Object(id)) if steps::SCRIPT_STEPS.contains(&s.code) => {
                        let n = self.scripts.get(&id).map(|e| e.name.as_str());
                        w.empty("Script", at!["id" => id, "name" => n.unwrap_or_default()]);
                    }
                    Some(ObjRef::Object(id)) if steps::LAYOUT_STEPS.contains(&s.code) => {
                        let n = self.layouts.get(&id).map(|e| e.name.as_str());
                        w.empty("Layout", at!["id" => id, "name" => n.unwrap_or_default()]);
                    }
                    _ => {}
                }
                if s.code == scripts::NEW_WINDOW {
                    new_window_styles(w, s, false);
                }
                if gtrr {
                    w.empty("ShowInNewWindow", at!["state" => tf(gtrr_window)]);
                }
                if gtrr_window {
                    if let Some(c) = s.parts.get(&0).and_then(|p| p.calc.as_ref()) {
                        w.el("Name", &[], |w| {
                            w.cdata("Calculation", &[], &self.calc(&c.source))
                        });
                    }
                    new_window_styles(w, s, true);
                }
                if let Some((tag, v)) = window_option(s.code, s.param) {
                    w.empty(tag, at!["value" => v]);
                }
                let pdf = s.code == scripts::SAVE_RECORDS_AS_PDF;
                if pdf {
                    self.pdf_options(w, s);
                }
                if s.code == scripts::PRINT {
                    print_settings(w, s);
                }
                self.tree(w, s);
                self.more(w, s);
                self.extra(w, s);
                if s.code == scripts::SAVE_RECORDS_AS_EXCEL {
                    return;
                }
                if dialog {
                    self.custom_dialog(w, s);
                    return;
                }
                for (n, p) in &s.parts {
                    if let Some(name) = &p.name {
                        w.text("Name", at!["part" => n], name);
                    }
                    match &p.calc {
                        Some(_) if gtrr_window && *n == 0 => {}
                        // In `<CURLOptions>` and `<PDFName>`.
                        Some(_)
                            if *n == 1
                                && matches!(
                                    s.code,
                                    scripts::INSERT_FROM_URL | crate::pdfsteps::CLOSE_PDF
                                ) => {}
                        // PRN-02 v1.5 §2.1b: in `<Pages>`.
                        Some(_)
                            if pdf && (scripts::PDF_NUMBER_FROM..=scripts::PDF_TO).contains(n) => {}
                        Some(c) => w.cdata("Calculation", at!["part" => n], &self.calc(&c.source)),
                        None => {}
                    }
                }
            },
        );
    }

    /// SCR-24 / SCR-25: the option trees of `pasted_tree`'s
    /// steps, in FileMaker's order (after `<Options>`; read back by `pasted_tree`).
    fn tree(&self, w: &mut W, s: &Step) {
        use scr24::*;
        let flag = |b: u16| s.flags & b != 0;
        let st = |w: &mut W, tag: &str, on: bool| w.empty(tag, at!["state" => tf(on)]);
        let paths = |w: &mut W, attrs: Attrs<'_>| {
            let lines: Vec<String> = s
                .parts
                .get(&0)
                .and_then(|p| p.paths.as_ref())
                .map(|ps| ps.iter().map(|p| p.display()).collect())
                .unwrap_or_default();
            w.text("UniversalPathList", attrs, &lines.join("\n"));
        };
        let calc = |w: &mut W, tag: &str, n: u16| {
            if let Some(c) = s.parts.get(&n).and_then(|p| p.calc.as_ref()) {
                w.el(tag, &[], |w| {
                    w.cdata("Calculation", &[], &self.calc(&c.source))
                });
            }
        };
        match s.code {
            INSERT_PICTURE => {
                let t = if flag(REFERENCE) {
                    "Reference"
                } else {
                    "Embedded"
                };
                paths(w, at!["type" => t]);
            }
            EXPORT_FIELD | SAVE_AS_JSONL => {
                if s.code == SAVE_AS_JSONL {
                    st(w, "Option", false);
                }
                st(w, "CreateDirectories", flag(CREATE_FOLDERS));
                if s.code == SAVE_AS_JSONL {
                    st(w, "FineTuneFormat", flag(FINE_TUNE));
                    st(w, "DisableStepCollapsed", false);
                }
                st(w, "AutoOpen", s.param2 & AUTO_OPEN != 0);
                st(w, "CreateEmail", s.param2 & CREATE_EMAIL != 0);
                paths(w, &[]);
                if s.code == SAVE_AS_JSONL {
                    w.el("SaveAsJSONL", &[], |w| {
                        calc(w, "SystemPrompt", JSONL_SYSTEM)
                    });
                }
            }
            SAVE_AS_SNAPSHOT => {
                st(w, "CreateDirectories", flag(CREATE_FOLDERS));
                st(w, "CreateEmail", s.param2 & CREATE_EMAIL != 0);
                let t = if s.param == 2 {
                    "CurrentRecord"
                } else {
                    "BrowsedRecords"
                };
                w.empty("SaveType", at!["value" => t]);
                paths(w, &[]);
            }
            // SCR-13 v1.6, SCR-14 v1.1.
            scripts::RELOOKUP | scripts::REVERT_RECORD | scripts::REPLACE_FIELD_CONTENTS => {
                st(w, "NoInteract", flag(scripts::NO_DIALOG));
            }
            scripts::SAVE_RECORDS_AS_EXCEL => {
                let (current, x) = crate::textio::save_excel_of(s);
                st(w, "NoInteract", flag(scripts::NO_DIALOG));
                st(w, "CreateDirectories", flag(CREATE_FOLDERS));
                st(w, "DisableStepCollapsed", false);
                st(w, "Restore", s.param2 & scripts::RESTORE_PARAM != 0);
                st(w, "AutoOpen", s.param2 & AUTO_OPEN != 0);
                st(w, "CreateEmail", s.param2 & CREATE_EMAIL != 0);
                if s.parts.get(&0).is_some_and(|p| p.paths.is_some()) {
                    w.0.push_str(EXCEL_PROFILE);
                    paths(w, &[]);
                }
                for (tag, n) in EXCEL_TEXTS {
                    calc(w, tag, n);
                }
                let t = if current {
                    "CurrentRecord"
                } else {
                    "BrowsedRecords"
                };
                w.empty("SaveType", at!["value" => t]);
                let state = crate::textio::use_field_names_of_names_row(x.names_row);
                st(w, "UseFieldNames", state);
            }
            RECOVER => {
                st(w, "NoInteract", flag(scripts::NO_DIALOG));
                paths(w, &[]);
            }
            // APP-13 v1.4 §2.6.2.
            scripts::SAVE_A_COPY_AS_XML => {
                st(w, "SpecifyJSONOptions", flag(XML_JSON));
                paths(w, &[]);
                calc(w, "JSONOptions", XML_JSON_PART);
            }
            scripts::PERFORM_JAVASCRIPT => {
                calc(w, "ObjectName", 0);
                calc(w, "FunctionName", 1);
                let n = s
                    .parts
                    .get(&0)
                    .and_then(|p| p.k03.as_ref())
                    .map_or(0, |b| b.iter().fold(0u32, |n, x| (n << 8) | u32::from(*x)))
                    .min(JS_PARAMETERS_MAX);
                w.el("Parameters", at!["Count" => n], |w| {
                    for i in 0..n as u16 {
                        w.el("P", &[], |w| {
                            if let Some(c) = s
                                .parts
                                .get(&(JS_PARAMETERS + i))
                                .and_then(|p| p.calc.as_ref())
                            {
                                w.cdata("Calculation", &[], &self.calc(&c.source));
                            }
                        });
                    }
                });
            }
            scripts::EXECUTE_DATA_API => {
                st(w, "SelectAll", flag(SELECT_ALL));
                if let Some(v) = s.parts.get(&TARGET_PART).and_then(|p| p.name.as_ref()) {
                    w.text("Field", &[], v);
                }
            }
            _ => {}
        }
    }

    /// PRN-02 v1.4 §2.1a, v1.5 §2.1b: Save Records as PDF's `<Restore>`,
    /// output path, and `<PDFOptions source appearance>` with `<Pages
    /// AllPages>`, `<NumberFrom>` and `<PageRange><From><To>`.
    fn pdf_options(&self, w: &mut W, s: &Step) {
        use scr24::*;
        for (tag, on) in [
            ("NoInteract", s.flags & scripts::NO_DIALOG),
            ("CreateDirectories", s.flags & CREATE_FOLDERS),
            ("Restore", s.param2 & scripts::RESTORE_PARAM),
            ("AutoOpen", s.param2 & AUTO_OPEN),
            ("CreateEmail", s.param2 & CREATE_EMAIL),
        ] {
            w.empty(tag, at!["state" => tf(on != 0)]);
        }
        let part = |n| s.parts.get(&n);
        if let Some(paths) = part(0).and_then(|p| p.paths.as_ref()) {
            let lines: Vec<String> = paths.iter().map(|p| p.display()).collect();
            w.text("UniversalPathList", &[], &lines.join("\n"));
        }
        let (src, look) = scripts::pdf_source(s.param);
        let mut a = vec![("source", src.to_string())];
        a.extend(look.map(|l| ("appearance", l.to_string())));
        let calc = |n| part(n).and_then(|p| p.calc.as_ref());
        let all = part(scripts::PDF_ALL_PAGES).and_then(|p| p.k03.as_ref());
        let calcs = [scripts::PDF_NUMBER_FROM, scripts::PDF_FROM, scripts::PDF_TO].map(calc);
        if all.is_none() && calcs.iter().all(Option::is_none) {
            w.empty("PDFOptions", &a);
            return;
        }
        let all = all.is_some_and(|v| v.last().is_some_and(|b| *b != 0));
        let formula = |w: &mut W, tag: &str, c: Option<&Calc>| {
            if let Some(c) = c {
                w.el(tag, &[], |w| {
                    w.cdata("Calculation", &[], &self.calc(&c.source))
                });
            }
        };
        w.el("PDFOptions", &a, |w| {
            w.el("Document", &[], |w| {
                w.el("Pages", at!["AllPages" => tf(all)], |w| {
                    formula(w, "NumberFrom", calcs[0]);
                    if calcs[1].is_some() || calcs[2].is_some() {
                        w.el("PageRange", &[], |w| {
                            formula(w, "From", calcs[1]);
                            formula(w, "To", calcs[2]);
                        });
                    }
                });
            });
        });
    }

    fn script(&self, id: u32) -> Result<&scripts::ScriptEntry, ClipError> {
        self.scripts
            .get(&id)
            .ok_or(ClipError::NotFound("script", id))
    }
}

/// Copy (§2.2): the kind and the snippet's content (to give to
/// [`encode`]), or `None` when the selection copies nothing (§2.3).
pub fn copy(
    file: &[u8],
    sel: Selection<'_>,
    calc_text: Option<CalcText<'_>>,
) -> Result<Option<(Kind, String)>, ClipError> {
    copy_with(file, sel, calc_text, None)
}

/// [`copy`], each field with what `field_extra` gives.
pub fn copy_with(
    file: &[u8],
    sel: Selection<'_>,
    calc_text: Option<CalcText<'_>>,
    field_extra: Option<FieldExtra<'_>>,
) -> Result<Option<(Kind, String)>, ClipError> {
    let src = Src {
        file,
        calc_text,
        field_extra,
        occs: tables::read_catalog(file, &tables::OCCURRENCES).map_err(file_err)?,
        tables: tables::read_catalog(file, &tables::TABLES).map_err(file_err)?,
        scripts: scripts::read_scripts(file).map_err(file_err)?,
        layouts: layouts::read_layouts(file).map_err(file_err)?,
    };
    let mut w = W::default();
    let kind = match sel {
        Selection::ManagedLayout(_)
        | Selection::Theme
        | Selection::StandardMenuSet
        | Selection::RelationshipGraph => return Ok(None),
        Selection::LayoutObjects { layout, ids } => {
            let objs = layouts::read_objects(file, layout).map_err(file_err)?;
            let rect = ids
                .iter()
                .filter_map(|id| objs.get(*id)?.bounds)
                .reduce(|a, b| Bounds {
                    top: a.top.min(b.top),
                    left: a.left.min(b.left),
                    bottom: a.bottom.max(b.bottom),
                    right: a.right.max(b.right),
                })
                .map_or([0.0; 4], |b| [b.top, b.left, b.bottom, b.right]);
            let o = xmlcopy::Options {
                calc_text,
                ..Default::default()
            };
            let body = xmlcopy::layout_objects(file, layout, ids, &o, 2).map_err(file_err)?;
            w.0 = format!(
                "\t<Layout enclosingRectTop=\"{}\" enclosingRectLeft=\"{}\" enclosingRectBottom=\"{}\" enclosingRectRight=\"{}\">\n{body}\t</Layout>\n",
                rect[0], rect[1], rect[2], rect[3]
            );
            Kind::LayoutObjects
        }
        Selection::Steps { script, positions } => {
            let s = src.script(script)?;
            for st in positions.iter().filter_map(|&i| s.steps.get(i)) {
                src.step(&mut w, st);
            }
            Kind::Steps
        }
        Selection::Scripts(ids) => {
            for &id in ids {
                let s = src.script(id)?;
                w.el(
                    "Script",
                    at![
                        "includeInMenu" => tf(s.in_menu()),
                        "SiriShortcutVisible" => tf(false),
                        "runFullAccess" => tf(s.full_access()),
                        "id" => s.id,
                        "name" => s.name,
                    ],
                    |w| {
                        for st in &s.steps {
                            src.step(w, st);
                        }
                    },
                );
            }
            Kind::Scripts
        }
        Selection::Fields { table, ids } => {
            let fc = read_fields(file, table).map_err(file_err)?;
            for &id in ids {
                let f = fc.fields.get(&id).ok_or(ClipError::NotFound("field", id))?;
                src.field(&mut w, table, f);
            }
            Kind::Fields
        }
        Selection::Tables(ids) => {
            for &id in ids {
                let e = src
                    .tables
                    .entries
                    .get(&id)
                    .ok_or(ClipError::NotFound("table", id))?;
                let fc = read_fields(file, id).map_err(file_err)?;
                w.el(
                    "BaseTable",
                    at!["comment" => e.comment, "name" => e.name],
                    |w| {
                        for f in fc.list() {
                            src.field(w, id, f);
                        }
                    },
                );
            }
            Kind::Tables
        }
        Selection::CustomFunctions(ids) => {
            let all = read_custom_functions(file).map_err(file_err)?;
            for &id in ids {
                let f = all
                    .get(&id)
                    .ok_or(ClipError::NotFound("custom function", id))?;
                w.el(
                    "CustomFunction",
                    at![
                        "id" => f.id,
                        "functionArity" => f.def.params.len(),
                        "visible" => tf(f.def.all_accounts),
                        "parameters" => f.def.params.join(";"),
                        "name" => f.def.name,
                    ],
                    |w| w.cdata("Calculation", &[], &src.calc(&f.def.source)),
                );
            }
            Kind::CustomFunctions
        }
        Selection::ValueLists(ids) => {
            let all = read_value_lists(file).map_err(file_err)?;
            for &id in ids {
                let l = all.get(&id).ok_or(ClipError::NotFound("value list", id))?;
                w.el("ValueList", at!["id" => l.id, "name" => l.name], |w| {
                    let kind = l.def.as_ref().map_or(valuelists::CUSTOM, |d| d.kind);
                    match (kind, &l.def) {
                        (valuelists::FIELD, Some(d)) => {
                            w.empty("Source", at!["value" => "Field"]);
                            w.el("PrimaryField", &[], |w| {
                                src.field_ref(w, d.first.occurrence, d.first.field)
                            });
                            if !d.second.is_none() {
                                w.el("SecondaryField", &[], |w| {
                                    src.field_ref(w, d.second.occurrence, d.second.field)
                                });
                            }
                            // (FileMaker's clipboard form is not known.)
                            let mut a = at!["options" => d.second_options].to_vec();
                            if d.related_from != 0 {
                                a.push(("relatedFrom", src.occ_name(d.related_from)));
                            }
                            a.extend((d.resort).map(|r| ("language", r.language.to_string())));
                            if d.second_options != 0 || a.len() > 1 {
                                w.empty("BaseCraft", &a);
                            }
                        }
                        (valuelists::EXTERNAL, Some(d)) => {
                            w.empty("Source", at!["value" => "External"]);
                            let file = src.source_key(d.data_source);
                            w.empty("BaseCraft", at!["file" => file, "list" => d.external_list]);
                        }
                        _ => {
                            w.empty("Source", at!["value" => "Custom"]);
                            w.el("CustomValues", &[], |w| {
                                w.text("Text", &[], &l.values.join("\r"))
                            });
                        }
                    }
                });
            }
            Kind::ValueLists
        }
    };
    Ok(Some((kind, w.0)))
}

// ---------------------------------------------------------------- paste

/// Where a formula being pasted is evaluated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalcSite<'a> {
    /// A field's formula, from this table and occurrence.
    Field {
        table: u32,
        occurrence: u32,
    },
    CustomFunction {
        params: &'a [String],
    },
    /// A script step (current context).
    Step,
}

/// The file as a paste left it so far, for a [`Compiler`]'s names.
#[derive(Debug, Clone, Copy)]
pub struct Now<'a> {
    pub file: &'a [u8],
    /// Changes when a table, field or custom function is added.
    pub version: u32,
    pub renamed: &'a Renamed,
}

/// The items this paste made: the pasted formulas name them as in the
/// snippet, whatever name they got (CLP-D1 R15).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Renamed {
    /// (Base table, field) → the name in the snippet.
    pub fields: BTreeMap<(u32, u32), String>,
    /// Occurrences of the pasted tables.
    pub occurrences: BTreeMap<u32, String>,
    pub functions: BTreeMap<u32, String>,
}

/// Compiles formula text (the active locale's separators, the
/// application language's names: LOC-01) into its stored forms; `None`
/// when it does not parse.
pub type Compiler<'a> = &'a dyn Fn(&str, CalcSite<'_>, Now<'_>) -> Option<Calc>;

/// Where Paste is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Anywhere: tables, scripts, custom functions, value lists.
    File,
    /// *Rubriques* of this base table: fields.
    Table(u32),
    /// The script workspace: steps go after the step at `after` (from 0),
    /// or at the end.
    Script { id: u32, after: Option<usize> },
    /// Layout mode.
    Layout(u32),
}

/// What a paste created.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pasted {
    /// (element name, new id, final name).
    pub created: Vec<(String, u32, String)>,
    /// What could not be pasted, and why.
    pub skipped: Vec<String>,
    pub renamed: Renamed,
    /// The fields made, for the options this crate does not write.
    pub fields: Vec<PastedField>,
}

/// A field a paste made, and the `<Field>` it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PastedField {
    pub table: u32,
    pub id: u32,
    pub source: Element,
}

/// A formula kept as a comment (CAL-42a §2.4, LOC-01): the source form is
/// one `0D` token with its whole text, the compiled one `00`. `None` when
/// it is too long.
pub fn comment_calc(text: &str) -> Option<Calc> {
    let text = text.replace("\r\n", "\r").replace('\n', "\r");
    Some(Calc {
        source: [vec![0x0D], crate::containers::text_constant(&text)?].concat(),
        exec: vec![0],
    })
}

/// SCR-16 v1.2 §2.4: New Window's `<NewWndStyles>`, the style value of
/// part `0000` key `03` in `Styles` (decimal) and its options as
/// attributes, `Oui` / `Non` as the spec's example. v1.4 §2.4.1: Go to
/// Related Record's (`gtrr`) the same; with no value, [`crate::windows::UNSET`]
/// without `DimParentWindow`, `Toolbars` and `MenuBar`.
fn new_window_styles(w: &mut W, s: &Step, gtrr: bool) {
    use crate::windows::{UNSET, bits, style_of, value_of};
    let k03 = s.parts.get(&0).and_then(|p| p.k03.as_deref());
    let unset = gtrr && k03.is_none();
    let v = if unset { UNSET } else { value_of(k03) };
    let yn = |b: u32| (if v & b != 0 { "Oui" } else { "Non" }).to_string();
    let style = ["Document", "Floating", "Dialog", "Card"][usize::from(style_of(v))];
    let mut a = vec![];
    if !unset {
        a.push(("DimParentWindow", yn(bits::DIM)));
        a.push(("Toolbars", yn(bits::TOOLBARS)));
        a.push(("MenuBar", yn(bits::MENU_BAR)));
    }
    a.extend([
        ("Style", style.to_string()),
        ("Close", yn(bits::CLOSE)),
        ("Minimize", yn(bits::MINIMIZE)),
        ("Maximize", yn(bits::MAXIMIZE)),
        ("Resize", yn(bits::RESIZE)),
        ("Styles", v.to_string()),
    ]);
    w.empty("NewWndStyles", &a);
}

/// SCR-16 v1.3 §2.5: Arrange All Windows' `<WindowArrangement>`, Scroll
/// Window's `<ScrollOperation>`: the element and the value of option
/// `param` (none for a new step), with the param an unknown value takes.
/// PRN-02 v1.5 §2.1b: Print's `<Restore>` and, when value `88` has a
/// `Comm` block, `<PrintSettings>` with its other blocks as
/// `<PlatformData>` (only those read; none is ever made up).
fn print_settings(w: &mut W, s: &Step) {
    for (tag, on) in [
        ("NoInteract", s.flags & scripts::NO_DIALOG),
        ("Restore", s.param2 & scripts::RESTORE_PARAM),
    ] {
        w.empty(tag, at!["state" => tf(on != 0)]);
    }
    let Some(blocks) = s
        .raw
        .get(&scripts::PRINT_JOB)
        .and_then(|v| scripts::print_blocks(v))
    else {
        return;
    };
    let Some(j) = blocks
        .iter()
        .find(|(t, _)| *t == scripts::PrintJob::TAG)
        .and_then(|(_, b)| scripts::PrintJob::parse(b))
    else {
        return;
    };
    // ponytail: bytes 9–10 are 🔸 (collated, to file, print type): the
    // attributes are written as observed with `00 00`.
    let mut a = vec![
        ("PageNumberingOffset", j.offset.to_string()),
        ("PrintToFile", "False".into()),
        ("AllPages", tf(j.all_pages).into()),
        ("collated", "False".into()),
        ("NumCopies", j.copies.to_string()),
        ("PrintType", "BrowsedRecords".into()),
    ];
    if !j.all_pages {
        a.push(("FromPage", j.from.to_string()));
        a.push(("ToPage", j.to.to_string()));
    }
    w.el("PrintSettings", &a, |w| {
        for (tag, data) in blocks.iter().filter(|(t, _)| *t != scripts::PrintJob::TAG) {
            let hex: String = data.iter().map(|b| format!("{b:02X}")).collect();
            let t = String::from_utf8_lossy(tag).into_owned();
            w.text("PlatformData", at!["PlatformType" => t], &hex);
        }
    });
}

/// PRN-02 v1.5 §2.1b: `<PrintSettings>` into value `88`: the `Comm`
/// block (`PageNumberingOffset`, `FromPage`, `ToPage`, `NumCopies`,
/// `AllPages`; bytes 9–10 `00 00` as observed), then each `<PlatformData>`
/// given, as given. `false` when there is none.
fn pasted_print(e: &Element, s: &mut Step) -> bool {
    let Some(p) = kid(e, "PrintSettings") else {
        return false;
    };
    let all = p.attr("AllPages") != Some("False");
    let job = scripts::PrintJob {
        offset: num(p, "PageNumberingOffset").unwrap_or(0),
        from: if all {
            1
        } else {
            num(p, "FromPage").unwrap_or(1)
        },
        to: if all {
            scripts::ALL_PAGES_TO
        } else {
            num(p, "ToPage").unwrap_or(scripts::ALL_PAGES_TO)
        },
        copies: num(p, "NumCopies").unwrap_or(1),
        all_pages: all,
        rest: [0, 0],
    };
    let mut blocks = vec![(scripts::PrintJob::TAG, job.encode())];
    for d in kids(p, "PlatformData") {
        let Ok(tag) = <[u8; 4]>::try_from(d.attr("PlatformType").unwrap_or_default().as_bytes())
        else {
            continue;
        };
        let t = d.text();
        let hex = t.trim().as_bytes();
        let data: Option<Vec<u8>> = hex
            .chunks(2)
            .map(|c| u8::from_str_radix(std::str::from_utf8(c).ok()?, 16).ok())
            .collect();
        if let Some(data) = data.filter(|_| hex.len() % 2 == 0) {
            blocks.push((tag, data));
        }
    }
    s.raw
        .insert(scripts::PRINT_JOB, scripts::encode_print_blocks(&blocks));
    true
}

fn window_option(code: u16, param: u16) -> Option<(&'static str, &'static str)> {
    let (tag, names, fallback) = window_option_kind(code)?;
    Some((tag, option_name(names, param, fallback)?))
}

fn window_option_kind(code: u16) -> Option<(&'static str, &'static [&'static str], u16)> {
    match code {
        scripts::ARRANGE_ALL_WINDOWS => {
            Some(("WindowArrangement", &ARRANGEMENTS, scripts::ARRANGE_CASCADE))
        }
        scripts::SCROLL_WINDOW => {
            Some(("ScrollOperation", &SCROLL_OPS, scripts::SCROLL_TO_SELECTION))
        }
        _ => None,
    }
}

/// The style value of a pasted `<NewWndStyles>`: `Styles`, else the
/// `Style`'s default with the options the attributes turn off.
fn pasted_styles(e: &Element) -> u32 {
    use crate::windows::{DEFAULTS, bits, set_option};
    if let Some(v) = num(e, "Styles") {
        return v;
    }
    let style = ["Document", "Floating", "Dialog", "Card"]
        .iter()
        .position(|n| e.attr("Style") == Some(n))
        .unwrap_or(0);
    let opts = [
        ("DimParentWindow", bits::DIM),
        ("Toolbars", bits::TOOLBARS),
        ("MenuBar", bits::MENU_BAR),
        ("Close", bits::CLOSE),
        ("Minimize", bits::MINIMIZE),
        ("Maximize", bits::MAXIMIZE),
        ("Resize", bits::RESIZE),
    ];
    opts.iter().fold(DEFAULTS[style], |v, (a, b)| {
        let on = e.attr(a).map(|x| matches!(x, "Oui" | "Yes" | "True"));
        match on {
            Some(on) if (v & b != 0) != on => set_option(v, *b, on),
            _ => v,
        }
    })
}

/// Part `0020`: a step's variable target (its key `01`), SCR-25 §2.1.
const TARGET_PART: u16 = 32;

/// SCR-24 v1.0 / SCR-25 v1.0: the steps whose FileMaker option trees are
/// read and written, and their stored bits (flags, bytes 26–27; `param2`,
/// bytes 24–25).
mod scr24 {
    pub const INSERT_PICTURE: u16 = 56;
    pub const RECOVER: u16 = 95;
    pub const EXPORT_FIELD: u16 = 132;
    pub const SAVE_AS_SNAPSHOT: u16 = 152;
    pub const SAVE_AS_JSONL: u16 = 225;
    /// Flags: a field is given (Export Field Contents).
    pub const FIELD: u16 = 0x0001;
    /// Flags: a path list is present.
    pub const PATH_LIST: u16 = 0x0020;
    /// Flags: *Créer des dossiers*.
    pub const CREATE_FOLDERS: u16 = 0x0200;
    /// Flags: Insert Picture stores only a reference.
    pub const REFERENCE: u16 = 0x0800;
    /// Flags: Save Records as JSONL's *Format pour l'affinement*; Execute
    /// FileMaker Data API's « Sélectionner tout ».
    pub const FINE_TUNE: u16 = 0x1000;
    pub const SELECT_ALL: u16 = 0x1000;
    /// Param byte 3 (`param2`'s first byte): *Ouverture automatique*,
    /// *Créer un courrier électronique*.
    pub const AUTO_OPEN: u16 = 0x2000;
    pub const CREATE_EMAIL: u16 = 0x4000;
    /// Save Records as JSONL's system prompt (part `0002`).
    pub const JSONL_SYSTEM: u16 = 2;
    /// IO-02 v1.5 §2.5.2: Save Records as Excel's output type, and its
    /// four texts with their parts.
    pub const EXCEL_PROFILE: &str = "<Profile FieldDelimiter=\"&#09;\" IsPredefined=\"-1\" FieldNameRow=\"-1\" DataType=\"XLXE\"></Profile>";
    pub const EXCEL_TEXTS: [(&str, u16); 4] = [
        ("WorkSheet", 0),
        ("Title", 2),
        ("Subject", 3),
        ("Author", 4),
    ];
    /// Save a Copy as XML's flag *Spécifier les options au format JSON*,
    /// and the part of its calculation (docs/FORMAT.md).
    pub const XML_JSON: u16 = 0x8000;
    pub const XML_JSON_PART: u16 = 1;
    /// Perform JavaScript's first parameter (part `000A`; the count is
    /// part `0000` key `03`).
    pub const JS_PARAMETERS: u16 = 10;
    /// More than a step has: a hostile snippet's stop here.
    pub const JS_PARAMETERS_MAX: u32 = 1000;
}

fn kids<'a>(e: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
    e.all(name)
}

fn kid<'a>(e: &'a Element, name: &'a str) -> Option<&'a Element> {
    e.all(name).next()
}

fn num<T: std::str::FromStr>(e: &Element, attr: &str) -> Option<T> {
    e.attr(attr)?.trim().parse().ok()
}

/// An `Object`'s `Bounds`.
pub(crate) fn bounds(o: &Element) -> Bounds {
    let b = kid(o, "Bounds");
    // (NaN is not equal to itself: the layout would never be saved.)
    let side = |n| {
        let v = b.and_then(|b| num::<f64>(b, n)).filter(|v| v.is_finite());
        v.map_or(0.0, |v| v.clamp(-32_767.0, 32_767.0))
    };
    Bounds {
        top: side("top"),
        left: side("left"),
        bottom: side("bottom"),
        right: side("right"),
    }
}

/// The popover inside popover button `e`: the `Object` with a
/// `PopoverObj` (APP-09 v1.4 §2.9: in `PopoverButtonObj`; at any depth, as
/// BaseCraft wrote it before).
fn popover_in(e: &Element) -> Option<&Element> {
    e.children.iter().find_map(|c| match c {
        crate::xmlimport::Node::El(c) if c.name == "Object" && kid(c, "PopoverObj").is_some() => {
            Some(c)
        }
        crate::xmlimport::Node::El(c) => popover_in(c),
        crate::xmlimport::Node::Text(_) => None,
    })
}

/// The label in button `o`'s `TextObj` (APP-09 v1.4 §2.9; 🔸 its children,
/// read as `xmlcopy` writes them).
fn label_text(o: &Element) -> Option<String> {
    let t = kid(kid(kid(o, "TextObj")?, "StyledText")?, "Data")?.text();
    (!t.is_empty()).then_some(t)
}

fn is_true(e: Option<&Element>, attr: &str) -> bool {
    e.and_then(|e| e.attr(attr)) == Some("True")
}

fn data_type(word: &str) -> Option<DataType> {
    match word {
        "Binary" => Some(DataType::Container),
        w => DataType::ALL.into_iter().find(|t| t.word() == w),
    }
}

/// A pasted layout object: XML `key`, new id, `LabelKey`.
pub(crate) type PastedObject = (Option<u64>, u32, Option<u64>);

/// Also what an add-on's install goes through ([`crate::addons`]).
pub(crate) struct Paster<'a> {
    pub(crate) file: &'a mut Vec<u8>,
    compile: Option<Compiler<'a>>,
    pub(crate) who: Author<'a>,
    pub(crate) storage: Storage,
    pub(crate) out: Pasted,
    /// Scripts created by this paste: XML name → id.
    scripts: BTreeMap<String, u32>,
    /// How deep [`Paster::objects`] is.
    nested: u8,
    /// [`Now::version`].
    pub(crate) version: u32,
}

impl<'a> Paster<'a> {
    pub(crate) fn new(
        file: &'a mut Vec<u8>,
        compile: Option<Compiler<'a>>,
        who: Author<'a>,
        storage: Storage,
    ) -> Self {
        Self {
            file,
            compile,
            who,
            storage,
            out: Pasted::default(),
            scripts: BTreeMap::new(),
            nested: 0,
            version: 0,
        }
    }

    pub(crate) fn compile(&mut self, text: &str, site: CalcSite<'_>, what: &str) -> Option<Calc> {
        let Some(c) = self.compile else {
            self.out
                .skipped
                .push(format!("{what}: formula not compiled"));
            return None;
        };
        let now = Now {
            file: self.file,
            version: self.version,
            renamed: &self.out.renamed,
        };
        let r = c(text, site, now);
        if r.is_some() {
            return r;
        }
        // LOC-01: a formula that does not parse is kept as a comment.
        let r = comment_calc(text);
        let why = match r {
            Some(_) => "formula kept as a comment",
            None => "formula refused",
        };
        self.out.skipped.push(format!("{what}: {why}"));
        r
    }

    fn occurrences(&self) -> Result<Catalog, ClipError> {
        tables::read_catalog(self.file, &tables::OCCURRENCES).map_err(file_err)
    }

    /// A `<Field table= name=>` of the target, by names.
    fn field_ref(&self, e: &Element) -> Result<Option<FieldRef>, ClipError> {
        let (occ, name) = (
            e.attr("table").unwrap_or_default(),
            e.attr("name").unwrap_or_default(),
        );
        let occs = self.occurrences()?;
        let Some(o) = occs.entries.values().find(|o| o.name == occ) else {
            return Ok(None);
        };
        let Some(d) = o.link.as_deref().and_then(OccDef::parse) else {
            return Ok(None);
        };
        if d.source != 0 {
            // In another file: by number, when it is the same one.
            let key = e.attr("file").unwrap_or_default();
            let same = self.source_named(key)? == Some(d.source);
            let field = num(e, "id").filter(|_| same);
            return Ok(field.map(|field| FieldRef {
                occurrence: o.id,
                field,
            }));
        }
        let fc = read_fields(self.file, d.table).map_err(file_err)?;
        Ok(fc.named(name).map(|f| FieldRef {
            occurrence: o.id,
            field: f.id,
        }))
    }

    /// The occurrence of base table `table` named like it, else its first.
    fn own_occurrence(&self, table: u32) -> Result<u32, ClipError> {
        let name = tables::read_catalog(self.file, &tables::TABLES)
            .map_err(file_err)?
            .entries
            .get(&table)
            .map(|e| e.name.clone())
            .ok_or(ClipError::NotFound("table", table))?;
        let occs = self.occurrences()?;
        let of: Vec<_> = occs
            .entries
            .values()
            .filter(|o| {
                o.link
                    .as_deref()
                    .and_then(OccDef::parse)
                    .is_some_and(|d| d.source == 0 && d.table == table)
            })
            .collect();
        of.iter()
            .find(|o| o.name == name)
            .or(of.first())
            .map(|o| o.id)
            .ok_or(ClipError::NotFound("occurrence of table", table))
    }

    /// CLP-D1 R17: the functions first, then their formulas, which may call
    /// one another.
    fn custom_functions(&mut self, list: &[&Element]) -> Result<(), ClipError> {
        let mut made = vec![];
        for e in list {
            made.extend(self.custom_function(e)?);
        }
        for (e, id, mut def) in made {
            let text = kid(e, "Calculation").map(Element::text).unwrap_or_default();
            let site = CalcSite::CustomFunction {
                params: &def.params,
            };
            let what = format!("custom function {}", e.attr("name").unwrap_or_default());
            if let Some(c) = self.compile(&text, site, &what) {
                (def.source, def.exec) = (c.source, c.exec);
            }
            update_custom_function(self.file, id, &def, self.who, self.storage)
                .map_err(file_err)?;
        }
        Ok(())
    }

    /// Function `e` without its formula: what [`Self::custom_functions`]
    /// completes.
    fn custom_function<'e>(
        &mut self,
        e: &'e Element,
    ) -> Result<Option<(&'e Element, u32, CfDef)>, ClipError> {
        let given = e.attr("name").unwrap_or_default().to_string();
        let mut taken: Vec<String> = read_custom_functions(self.file)
            .map_err(file_err)?
            .into_values()
            .map(|f| f.def.name)
            .collect();
        let name = unique(&given, &mut taken);
        let params: Vec<String> = e
            .attr("parameters")
            .unwrap_or_default()
            .split(';')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect();
        if self.compile.is_none() {
            (self.out.skipped).push(format!("custom function {given}: formula not compiled"));
            return Ok(None);
        }
        let empty = comment_calc("").unwrap_or_default();
        let def = CfDef {
            name: name.clone(),
            params,
            source: empty.source,
            exec: empty.exec,
            all_accounts: e.attr("visible") != Some("False"),
        };
        let id =
            create_custom_function(self.file, &def, self.who, self.storage).map_err(file_err)?;
        self.out.renamed.functions.insert(id, given);
        self.version += 1;
        self.out.created.push(("CustomFunction".into(), id, name));
        Ok(Some((e, id, def)))
    }

    fn value_list(&mut self, e: &Element) -> Result<(), ClipError> {
        let given = e.attr("name").unwrap_or_default();
        let source = kid(e, "Source").and_then(|s| s.attr("value"));
        let mut values = vec![];
        let def = match source.unwrap_or("Custom") {
            "Custom" => {
                // (Empty lines are values: SCH-06 V32.)
                values = kid(e, "CustomValues")
                    .and_then(|c| kid(c, "Text"))
                    .map(Element::text)
                    .unwrap_or_default()
                    .replace("\r\n", "\r")
                    .split(['\r', '\n'])
                    .map(String::from)
                    .collect();
                VlDef::new(valuelists::CUSTOM)
            }
            "Field" => {
                let f = |tag| -> Result<Option<FieldRef>, ClipError> {
                    match kid(e, tag).and_then(|p| kid(p, "Field")) {
                        Some(f) => self.field_ref(f),
                        None => Ok(None),
                    }
                };
                let Some(first) = f("PrimaryField")? else {
                    self.out
                        .skipped
                        .push(format!("value list {given}: unknown field"));
                    return Ok(());
                };
                let mut d = VlDef::field(valuelists::FieldRef::new(first.occurrence, first.field));
                let mut lost = vec![];
                let own = kid(e, "BaseCraft");
                d.second_options = own.and_then(|o| num(o, "options")).unwrap_or(0);
                if let Some(s) = f("SecondaryField")? {
                    d.second = valuelists::FieldRef::new(s.occurrence, s.field);
                } else if kid(e, "SecondaryField").is_some() {
                    lost.push("unknown second field");
                    d.second_options &= !(valuelists::BY_SECOND | valuelists::SECOND_ONLY);
                }
                if let Some(t) = own.and_then(|o| o.attr("relatedFrom")) {
                    let all = self.occurrences()?;
                    match all.entries.values().find(|o| o.name == t) {
                        Some(o) => d.related_from = o.id,
                        None => {
                            lost.push("related values: unknown table");
                            d.second_options &= !valuelists::RELATED;
                        }
                    }
                }
                let language = own.and_then(|o| num(o, "language"));
                d.resort = language.map(|language| valuelists::Resort {
                    block: valuelists::RESORT_BLOCK,
                    language,
                });
                let read = ["Source", "PrimaryField", "SecondaryField", "BaseCraft"];
                let what = format!("value list {given}");
                self.out
                    .skipped
                    .extend(lost.iter().map(|l| format!("{what}: {l}")));
                self.unread(e, &what, &read);
                d
            }
            "External" if kid(e, "BaseCraft").is_some() => {
                let o = kid(e, "BaseCraft");
                let key = o.and_then(|o| o.attr("file")).unwrap_or_default();
                let Some(data_source) = self.source_named(key)? else {
                    self.out
                        .skipped
                        .push(format!("value list {given}: unknown data source"));
                    return Ok(());
                };
                VlDef {
                    data_source,
                    external_list: o.and_then(|o| num(o, "list")).unwrap_or(0),
                    ..VlDef::new(valuelists::EXTERNAL)
                }
            }
            s => {
                self.out
                    .skipped
                    .push(format!("value list {given}: source {s}"));
                return Ok(());
            }
        };
        let mut taken: Vec<String> = read_value_lists(self.file)
            .map_err(file_err)?
            .into_values()
            .map(|l| l.name)
            .collect();
        let name = unique(given, &mut taken);
        let vals: Vec<&str> = values.iter().map(String::as_str).collect();
        let id = create_value_list(self.file, &name, &def, &vals, self.who, self.storage)
            .map_err(file_err)?;
        self.out.created.push(("ValueList".into(), id, name));
        Ok(())
    }

    /// A field into `table` (its occurrence `occ`).
    pub(crate) fn field(&mut self, e: &Element, table: u32, occ: u32) -> Result<(), ClipError> {
        let given = e.attr("name").unwrap_or_default();
        let what = format!("field {given}");
        let Some(ty) = data_type(e.attr("dataType").unwrap_or_default()) else {
            self.out.skipped.push(format!("{what}: data type"));
            return Ok(());
        };
        let kind = match e.attr("fieldType").unwrap_or("Normal") {
            "Normal" => FieldKind::Standard,
            "Calculated" => FieldKind::Calculation,
            // The caller completes it ([`Pasted::fields`]).
            "Summary" if kid(e, "BaseCraft").is_some_and(|b| kid(b, "Summary").is_some()) => {
                FieldKind::Summary
            }
            k => {
                self.out.skipped.push(format!("{what}: {k}"));
                return Ok(());
            }
        };
        let site = CalcSite::Field {
            table,
            occurrence: occ,
        };
        let formula = |c: Calc| -> Option<BTreeMap<ItemKey, Vec<u8>>> {
            Some(BTreeMap::from([
                (ItemKey::value(vec![vec![0x04]]), id_value(occ)?),
                (ItemKey::value(vec![vec![0x05]]), c.source),
                (ItemKey::value(vec![vec![0x06]]), c.exec),
            ]))
        };
        let items = tables::items(self.file).map_err(file_err)?;
        let mut spec = NewField::standard_in(ty, crate::locale_data::elements_of(&items));
        spec.kind = kind;
        let mut o: FieldOptions = spec.options;
        let auto = kid(e, "AutoEnter");
        o = o
            .with_prohibit_modification(auto.and_then(|a| a.attr("allowEditing")) == Some("False"));
        // SCH-03 v1.7 §2.11.
        o = o.with_last_visited(auto.and_then(|a| a.attr("value")) == Some("PreviousRecord"));
        if is_true(auto, "constant") {
            o = o.with_auto_data(true);
            spec.side.data = auto.and_then(|a| kid(a, "ConstantData")).map(Element::text);
        }
        if kind == FieldKind::Standard && is_true(auto, "calculation") {
            let text = auto
                .and_then(|a| kid(a, "Calculation"))
                .map(Element::text)
                .unwrap_or_default();
            if let Some(f) = self.compile(&text, site, &what).and_then(formula) {
                spec.formula = f;
                o = o
                    .with_auto_calc(true)
                    .with_calc_replaces(is_true(auto, "overwriteExistingValue"))
                    .with_skip_if_refs_empty(is_true(auto, "alwaysEvaluate"));
            }
        }
        if kind == FieldKind::Calculation {
            let text = kid(e, "Calculation").map(Element::text).unwrap_or_default();
            let Some(f) = self.compile(&text, site, &what).and_then(formula) else {
                return Ok(());
            };
            spec.formula = f;
        }
        if let Some(v) = kid(e, "Validation") {
            let flag = |tag| is_true(kid(v, tag), "value");
            o = o
                .with_validate_always(v.attr("type") == Some("Always"))
                .with_not_empty(flag("NotEmpty"))
                .with_unique(flag("Unique"))
                .with_existing(flag("Existing"))
                .with_no_override(flag("StrictValidation"));
            if let Some(n) = num::<u16>(v, "maxLength").filter(|&n| n > 0) {
                o = o.with_max_chars(true).with_max_length(n);
            }
            match kid(v, "StrictDataType").map(Element::text).as_deref() {
                Some("Numeric") => o = o.with_numeric_only(true),
                Some("FourDigitYear") => o = o.with_four_digit_year(true),
                _ => {}
            }
        }
        if let Some(s) = kid(e, "Storage") {
            o = o.with_global(is_true(Some(s), "global"));
            match s.attr("index") {
                Some("All") => o = o.with_value_index(true).with_word_index(true),
                Some("Minimal") => o = o.with_value_index(true),
                _ => {}
            }
            spec.repetitions = num(s, "maxRepetition").filter(|&n| n > 0).unwrap_or(1);
            // SCH-03 §2.1 W3: the source's, else the file's.
            if let Some(l) = s.attr("indexLanguage").filter(|l| !l.is_empty()) {
                match lang_named(l) {
                    Some(l) => o = o.with_index_lang(l),
                    None => (self.out.skipped).push(format!("{what}: index language {l}")),
                }
            }
        }
        spec.options = o;
        let comment = kid(e, "Comment").map(Element::text).unwrap_or_default();
        spec.comment = (!comment.is_empty()).then_some(comment);
        let mut taken: Vec<String> = read_fields(self.file, table)
            .map_err(file_err)?
            .fields
            .into_values()
            .map(|f| f.name)
            .collect();
        let name = unique(given, &mut taken);
        let (id, _) = create_field(self.file, table, &name, &spec, self.who, self.storage)
            .map_err(file_err)?;
        self.version += 1;
        (self.out.renamed.fields).insert((table, id), given.to_string());
        self.out.fields.push(PastedField {
            table,
            id,
            source: e.clone(),
        });
        self.out.created.push(("Field".into(), id, name));
        Ok(())
    }

    fn table(&mut self, e: &Element) -> Result<(), ClipError> {
        let mut taken: Vec<String> = tables::read_catalog(self.file, &tables::TABLES)
            .map_err(file_err)?
            .entries
            .into_values()
            .map(|e| e.name)
            .collect();
        let given = e.attr("name").unwrap_or_default();
        let name = unique(given, &mut taken);
        let c = create_table(self.file, &name, self.who, self.storage).map_err(file_err)?;
        (self.out.renamed.occurrences).insert(c.occurrence, given.to_string());
        self.version += 1;
        // The pasted fields replace the default ones.
        let defaults = read_fields(self.file, c.id).map_err(file_err)?;
        for id in defaults.fields.keys() {
            delete_field(self.file, c.id, *id, self.who, self.storage).map_err(file_err)?;
        }
        self.out.created.push(("BaseTable".into(), c.id, name));
        for f in kids(e, "Field") {
            self.field(f, c.id, c.occurrence)?;
        }
        Ok(())
    }

    /// IO-05 v1.1: an ODBC import, stored as one set up in the dialogs
    /// (I10); the table and fields by name.
    fn odbc_step(&mut self, e: &Element, what: &str) -> Result<Option<Step>, ClipError> {
        let Some(mut o) = OdbcStep::from_element(e) else {
            return Ok(None);
        };
        let occs = self.occurrences()?;
        let occ = occs.entries.values().find(|x| x.name == o.table.1);
        let fields = match occ.and_then(|x| OccDef::parse(x.link.as_deref()?)) {
            Some(d) => Some(read_fields(self.file, d.table).map_err(file_err)?),
            None => None,
        };
        if o.restore && fields.is_none() {
            self.out.skipped.push(format!("{what}: unknown table"));
            o.restore = false;
        }
        let mut calc = |t: &str| match t.is_empty() {
            true => None,
            false => self.compile(t, CalcSite::Step, what),
        };
        let (user, password) = (calc(&o.user), calc(&o.password));
        let field = |t: &crate::odbcimport::Target| Some(fields.as_ref()?.named(&t.name)?.id);
        let unknown = (o.targets.iter().filter(|t| t.map != "DoNotImport"))
            .find(|t| o.restore && field(t).is_none());
        let mut lost = vec![];
        lost.extend(unknown.map(|t| format!("import order, unknown field {}", t.name)));
        lost.extend(o.verify_ssl.then(|| "VerifySSLCertificates".to_string()));
        let s = o.to_step(occ.map_or(0, |x| x.id), field, user, password);
        lost.extend(s.is_none().then(|| "text too long".to_string()));
        for why in lost {
            self.out.skipped.push(format!("{what}: {why}"));
        }
        Ok(s)
    }

    /// The script named `n`: pasted just now, or in the file.
    fn script_id(&self, n: &str) -> Result<Option<u32>, ClipError> {
        Ok(match self.scripts.get(n) {
            Some(&id) => Some(id),
            None => scripts::read_scripts(self.file)
                .map_err(file_err)?
                .into_values()
                .find(|s| s.name == n)
                .map(|s| s.id),
        })
    }

    /// LAY-02 v1.14 §2.5 (X31–X32): a pasted button: Perform Script of
    /// its `ScriptReference` with its calculation and `<CurrentScript>`
    /// (16.3.2), flags `0040` + `0002` (pasting adds it) + `4000` with a
    /// calculation; field 16.2 = 2 and 16.5 = 16 as observed on the
    /// pasted copies. No script reference: no action. 🔸 Other actions
    /// (one step) are not in the copied XML, nor the label.
    fn button(&mut self, o: &Element, b: Bounds) -> Result<NewObject, ClipError> {
        let action = kid(o, "Button").and_then(|b| kid(b, "action"));
        let mut step = Step {
            enabled: true,
            ..Step::default()
        };
        let named = action
            .and_then(|a| kid(a, "ScriptReference"))
            .and_then(|r| r.attr("name"));
        if let Some(n) = named {
            match self.script_id(n)? {
                Some(id) => {
                    step.code = scripts::PERFORM_SCRIPT;
                    step.reference = Some(ObjRef::Object(id));
                    step.flags = 0x0042;
                    step.param = kid(o, "CurrentScript")
                        .and_then(|c| c.attr("value"))
                        .and_then(|v| xmlcopy::CURRENT_SCRIPT.iter().position(|x| *x == v))
                        .map_or(0, |i| i as u16 + 1);
                }
                None => self.out.skipped.push(format!("button: unknown script {n}")),
            }
        }
        if step.code != 0
            && let Some(c) = action.and_then(|a| kid(a, "Calculation"))
        {
            let calc = self.compile(&c.text(), CalcSite::Step, "button parameter");
            if calc.is_some() {
                step.flags |= scripts::HAS_CALC;
            }
            step.parts.entry(0).or_default().calc = calc;
        }
        let mut obj = layouts::button_record(b, &step, None).map_err(file_err)?;
        if let Some(mut f) = obj.record.block(16) {
            let own = kid(o, "ButtonObj");
            let icon = self.pasted_icon(own)?;
            let n = |a| own.and_then(|x| num::<u64>(x, a));
            f.set(2, layouts::Value::Int(2));
            if let Some(n) = icon {
                f.set(4, layouts::Value::Int(n.into()));
            }
            // Without an icon: size 16 (X32) and the label.
            let n = |a| n(a).filter(|_| icon.is_some());
            let size = n("iconSize").filter(|n| (1..=1000).contains(n));
            f.set(5, layouts::Value::Int(size.unwrap_or(16)));
            let display = n("displayType").filter(|&d| d <= layouts::BUTTON_ICON_RIGHT);
            if let Some(d) = display {
                f.set(6, layouts::Value::Int(d));
            }
            obj.record.set(16, layouts::Value::Bytes(f.encode()));
        }
        Ok(obj)
    }

    /// LAY-10 §2.4: the icon in the streams of `<ButtonObj>`, in the
    /// file's library.
    fn pasted_icon(&mut self, o: Option<&Element>) -> Result<Option<u32>, ClipError> {
        let Some(o) = o.filter(|o| kid(o, "Stream").is_some()) else {
            return Ok(None);
        };
        let stream = |t: &str| {
            kids(o, "Stream")
                .find(|s| kid(s, "Type").is_some_and(|k| k.text().trim() == t))
                .and_then(|s| steps::unhex(&kid(s, "HexData")?.text()))
        };
        let svg = stream("SVG").and_then(|b| String::from_utf8(b).ok());
        let name = stream("FNAM").and_then(|b| crate::occurrences::parse_paths(&b));
        let name = name.and_then(|p| Some(p.into_iter().next()?.name));
        let Some(svg) = svg.filter(|s| s.contains("<svg")) else {
            self.out.skipped.push("button: its icon".into());
            return Ok(None);
        };
        let name = name.unwrap_or_else(|| "icon.svg".into());
        crate::icons::add_icon(self.file, &svg, &name, self.who, self.storage)
            .map(Some)
            .map_err(file_err)
    }

    fn step(&mut self, e: &Element) -> Result<Step, ClipError> {
        let code: u16 = num(e, "id").unwrap_or(0);
        let what = format!("step {}", e.attr("name").unwrap_or_default());
        if let Some(s) = self.odbc_step(e, &what)? {
            return Ok(s);
        }
        if let Some(s) = self.account_step(e, &what) {
            return Ok(s);
        }
        let mut s = Step {
            code,
            enabled: e.attr("enable") != Some("False"),
            ..Step::default()
        };
        let opts = kid(e, "Options");
        // SCR-25 §2.1: a variable target is `<Field>$name</Field>` (part
        // `0020` key `01`).
        let var = kid(e, "Field").filter(|f| f.attr("table").is_none() && !f.text().is_empty());
        if let Some(v) = var {
            s.parts.entry(TARGET_PART).or_default().name = Some(v.text());
        }
        if let Some(f) = kid(e, "Field").filter(|_| var.is_none()) {
            match self.field_ref(f)? {
                Some(r) => {
                    s.reference = Some(ObjRef::Field(r));
                    // SCR-D2 R14: 1 when not given, 0 with a formula.
                    s.repetition = num(f, "repetition").unwrap_or(1);
                }
                None => self.out.skipped.push(format!("{what}: unknown field")),
            }
        }
        // 🔸 Where FileMaker writes a repetition's formula was not observed.
        if kid(e, "Repetition").is_some_and(|r| kid(r, "Calculation").is_some()) {
            (self.out.skipped).push(format!("{what}: the formula of the repetition"));
        }
        if let Some(sc) = kid(e, "Script").filter(|_| steps::SCRIPT_STEPS.contains(&code)) {
            let n = sc.attr("name").unwrap_or_default();
            match self.script_id(n)? {
                Some(id) => s.reference = Some(ObjRef::Object(id)),
                None => self.out.skipped.push(format!("{what}: unknown script {n}")),
            }
        }
        if let Some(l) = kid(e, "Layout").filter(|_| steps::LAYOUT_STEPS.contains(&code)) {
            let n = l.attr("name").unwrap_or_default();
            // CLP-D1 R14: by name; of several, the one with this number,
            // else the oldest.
            let mut named: Vec<u32> = layouts::read_layouts(self.file)
                .map_err(file_err)?
                .into_values()
                .filter(|l| l.name == n)
                .map(|l| l.id)
                .collect();
            named.sort_unstable();
            let given = named.iter().find(|&&id| num(l, "id") == Some(id));
            match given.or(named.first()) {
                // SCR-11 §2.1: a chosen layout, as FileMaker's own form,
                // without `Options`, means.
                Some(&id) if code == scripts::GO_TO_LAYOUT && opts.is_none() => {
                    let made = scripts::go_to_layout(id);
                    (s.reference, s.param, s.flags) = (made.reference, made.param, made.flags);
                }
                Some(&id) => s.reference = Some(ObjRef::Object(id)),
                None => self.out.skipped.push(format!("{what}: unknown layout {n}")),
            }
        }
        let mut next = 0u16;
        let mut has_calc = false;
        for c in &e.children {
            let crate::xmlimport::Node::El(c) = c else {
                continue;
            };
            if c.name != "Name" && c.name != "Calculation" {
                continue;
            }
            let n = num(c, "part").unwrap_or(next);
            next = n.saturating_add(1);
            // SCR-16 v1.4 §2.4.1: Go to Related Record's window name,
            // `<Name><Calculation>`.
            let formula = match kid(c, "Calculation") {
                Some(k) if c.name == "Name" => Some(k.text()),
                _ if c.name == "Calculation" => Some(c.text()),
                _ => None,
            };
            let calc = formula.map(|f| self.compile(&f, CalcSite::Step, &what));
            let part: &mut Part = s.parts.entry(n).or_default();
            match calc {
                Some(k) => {
                    has_calc = true;
                    part.calc = k;
                }
                None => part.name = Some(c.text()),
            }
        }
        s.parts.retain(|_, p| p.name.is_some() || p.calc.is_some());
        // v1.4 §2.4.1: Go to Related Record's style never set: `Styles`
        // 3606018 (or none) without `DimParentWindow`, `Toolbars`,
        // `MenuBar`; no stored value.
        let never_set = |st: &Element| {
            code == scripts::GO_TO_RELATED_RECORD
                && num::<u32>(st, "Styles").is_none_or(|v| v == crate::windows::UNSET)
                && ["DimParentWindow", "Toolbars", "MenuBar"]
                    .iter()
                    .all(|a| st.attr(a).is_none())
        };
        if let Some(st) = kid(e, "NewWndStyles").filter(|st| !never_set(st)) {
            let v = pasted_styles(st).to_be_bytes().to_vec();
            s.parts.entry(0).or_default().k03 = Some(v);
        }
        if code == scripts::SHOW_CUSTOM_DIALOG {
            self.pasted_dialog(e, &mut s, &what)?;
        }
        match opts {
            Some(o) => {
                s.flags = o.text().trim().parse().unwrap_or(0);
                s.param = num(o, "param").unwrap_or(0);
                s.param2 = num(o, "param2").unwrap_or(0);
                s.repetition = num(o, "repetition").unwrap_or(s.repetition);
            }
            None if has_calc => s.flags |= scripts::HAS_CALC,
            None => {}
        }
        if code == scripts::GO_TO_RELATED_RECORD
            && let Some(w) = kid(e, "ShowInNewWindow")
        {
            let on = is_true(Some(w), "state");
            s.param2 = s.param2 & 0xFF00 | if on { 2 } else { 0 };
        }
        // PRN-02 v1.4 §2.1a: `PDFOptions`' source and appearance in bytes
        // 22–23; v1.5 §2.1b: the path, « Toutes les pages » and the three
        // formulas in parts; with no `Options`, the flags `00A0` (`40A0`
        // with a formula).
        if code == scripts::SAVE_RECORDS_AS_PDF {
            self.pasted_pdf(e, &mut s, &what);
            if opts.is_none() {
                s.param2 = scripts::RESTORE_PARAM;
                let calc = s.parts.values().any(|p| p.calc.is_some());
                s.flags = scripts::PDF_FLAGS | if calc { scripts::HAS_CALC } else { 0 };
                for (tag, bit) in [
                    ("AutoOpen", scr24::AUTO_OPEN),
                    ("CreateEmail", scr24::CREATE_EMAIL),
                ] {
                    s.param2 |= if is_true(kid(e, tag), "state") {
                        bit
                    } else {
                        0
                    };
                }
                if is_true(kid(e, "CreateDirectories"), "state") {
                    s.flags |= scr24::CREATE_FOLDERS;
                }
            }
        }
        // v1.5 §2.1b: Print's `<PrintSettings>` as value `88`.
        if code == scripts::PRINT {
            let set = pasted_print(e, &mut s);
            if opts.is_none() {
                (s.param, s.flags) = if set {
                    (1, scripts::PRINT_SET_FLAGS)
                } else {
                    (0, scripts::NO_DIALOG)
                };
            }
        }
        // §2.1b: bytes 24–25 `02 00` are « Rétablir ».
        if matches!(code, scripts::SAVE_RECORDS_AS_PDF | scripts::PRINT)
            && let Some(r) = kid(e, "Restore")
        {
            s.param2 &= !scripts::RESTORE_PARAM;
            if is_true(Some(r), "state") {
                s.param2 |= scripts::RESTORE_PARAM;
            }
        }
        // Without the element, as it always was: no dialog.
        if matches!(code, scripts::SAVE_RECORDS_AS_PDF | scripts::PRINT)
            && opts.is_none()
            && let Some(n) = kid(e, "NoInteract")
            && !is_true(Some(n), "state")
        {
            s.flags &= !scripts::NO_DIALOG;
        }
        self.pasted_tree(e, &mut s, &what, opts.is_none());
        self.pasted_more(e, &mut s, &what, opts.is_none())?;
        self.pasted_extra(e, &mut s, &what)?;
        if opts.is_none() {
            self.unread_options(e, &s, &what);
        }
        if code == scripts::SHOW_CUSTOM_DIALOG && opts.is_none() && !s.parts.is_empty() {
            s.flags = 0x4005;
        }
        if let Some((tag, names, fallback)) = window_option_kind(code)
            && let Some(v) = kid(e, tag)
        {
            s.param = option_param(names, v.attr("value").unwrap_or_default(), fallback);
            s.flags |= scripts::WINDOW_FLAG;
        }
        Ok(s)
    }

    /// SCR-24 / SCR-25: the option trees FileMaker writes for Insert
    /// Picture, Export Field Contents, Save Records as JSONL / Snapshot
    /// Link, Recover File, Perform JavaScript in Web Viewer and Execute
    /// FileMaker Data API, into the stored flags and parameter (`flags`:
    /// only when no `<Options>` gave them) and parts.
    fn pasted_tree(&mut self, e: &Element, s: &mut Step, what: &str, flags: bool) {
        use scr24::*;
        let code = s.code;
        let on = |tag: &str| is_true(kid(e, tag), "state");
        let mut f = 0u16;
        let mut p2 = 0u16;
        if matches!(
            code,
            INSERT_PICTURE
                | EXPORT_FIELD
                | SAVE_AS_JSONL
                | SAVE_AS_SNAPSHOT
                | RECOVER
                | scripts::SAVE_RECORDS_AS_EXCEL
                | scripts::SAVE_A_COPY_AS_XML
        ) && let Some(l) = kid(e, "UniversalPathList")
        {
            let paths = steps::paths_of(&l.text());
            f |= PATH_LIST;
            if !paths.is_empty() {
                s.parts.entry(0).or_default().paths = Some(paths);
            }
            // §2.4: `Reference` (and `External`) store only a reference.
            if code == INSERT_PICTURE && l.attr("type").is_some_and(|t| t != "Embedded") {
                f |= REFERENCE;
            }
        }
        match code {
            EXPORT_FIELD | SAVE_AS_JSONL | SAVE_AS_SNAPSHOT => {
                if on("CreateDirectories") {
                    f |= CREATE_FOLDERS;
                }
                if on("AutoOpen") && code != SAVE_AS_SNAPSHOT {
                    p2 |= AUTO_OPEN;
                }
                if on("CreateEmail") {
                    p2 |= CREATE_EMAIL;
                }
                if code == EXPORT_FIELD && matches!(s.reference, Some(ObjRef::Field(_))) {
                    f |= FIELD;
                }
                if code == SAVE_AS_JSONL {
                    if on("FineTuneFormat") {
                        f |= FINE_TUNE;
                    }
                    let prompt = kid(e, "SaveAsJSONL")
                        .and_then(|j| kid(j, "SystemPrompt"))
                        .and_then(|p| kid(p, "Calculation"));
                    if let Some(c) =
                        prompt.and_then(|c| self.compile(&c.text(), CalcSite::Step, what))
                    {
                        s.parts.entry(JSONL_SYSTEM).or_default().calc = Some(c);
                        f |= scripts::HAS_CALC;
                    }
                }
                if code == SAVE_AS_SNAPSHOT && flags {
                    let t = kid(e, "SaveType").and_then(|t| t.attr("value"));
                    s.param = if t == Some("CurrentRecord") { 2 } else { 1 };
                }
            }
            RECOVER
            | scripts::RELOOKUP
            | scripts::REVERT_RECORD
            | scripts::REPLACE_FIELD_CONTENTS
                if on("NoInteract") =>
            {
                f |= scripts::NO_DIALOG;
            }
            scripts::SAVE_RECORDS_AS_EXCEL => {
                for (tag, bit) in [
                    ("NoInteract", scripts::NO_DIALOG),
                    ("CreateDirectories", CREATE_FOLDERS),
                ] {
                    f |= if on(tag) { bit } else { 0 };
                }
                for (tag, bit) in [
                    ("Restore", scripts::RESTORE_PARAM),
                    ("AutoOpen", AUTO_OPEN),
                    ("CreateEmail", CREATE_EMAIL),
                ] {
                    p2 |= if on(tag) { bit } else { 0 };
                }
                for (tag, n) in EXCEL_TEXTS {
                    let c = kid(e, tag).and_then(|x| kid(x, "Calculation"));
                    if let Some(c) = c.and_then(|c| self.compile(&c.text(), CalcSite::Step, what)) {
                        s.parts.entry(n).or_default().calc = Some(c);
                    }
                }
                if s.parts.values().any(|p| p.calc.is_some()) {
                    f |= scripts::HAS_CALC;
                }
                if let Some(t) = kid(e, "SaveType") {
                    let v = 1 + u8::from(t.attr("value") == Some("CurrentRecord"));
                    s.parts.entry(1).or_default().k03 = Some(vec![0, v]);
                }
                if let Some(u) = kid(e, "UseFieldNames") {
                    let on = crate::textio::names_row_of_use_field_names(is_true(Some(u), "state"));
                    s.parts.entry(0).or_default().k03 = Some(vec![u8::from(!on)]);
                }
            }
            scripts::PERFORM_JAVASCRIPT => {
                for (tag, n) in [("ObjectName", 0u16), ("FunctionName", 1)] {
                    let c = kid(e, tag).and_then(|x| kid(x, "Calculation"));
                    if let Some(c) = c.and_then(|c| self.compile(&c.text(), CalcSite::Step, what)) {
                        s.parts.entry(n).or_default().calc = Some(c);
                    }
                }
                // §2.2: one `P` per parameter; other children are dropped.
                if let Some(ps) = kid(e, "Parameters") {
                    let mut n = 0u32;
                    for p in kids(ps, "P").take(JS_PARAMETERS_MAX as usize) {
                        let c = kid(p, "Calculation").map(Element::text).unwrap_or_default();
                        let c = self.compile(&c, CalcSite::Step, what);
                        s.parts.entry(JS_PARAMETERS + n as u16).or_default().calc = c;
                        n += 1;
                    }
                    s.parts.entry(0).or_default().k03 = Some(n.to_be_bytes().to_vec());
                }
                if s.parts.values().any(|p| p.calc.is_some()) {
                    f |= scripts::HAS_CALC;
                }
            }
            scripts::SAVE_A_COPY_AS_XML => {
                if on("SpecifyJSONOptions") {
                    f |= XML_JSON;
                }
                let c = kid(e, "JSONOptions").and_then(|j| kid(j, "Calculation"));
                if let Some(c) = c.and_then(|c| self.compile(&c.text(), CalcSite::Step, what)) {
                    s.parts.entry(XML_JSON_PART).or_default().calc = Some(c);
                }
                if s.parts.values().any(|p| p.calc.is_some()) {
                    f |= scripts::HAS_CALC;
                }
            }
            scripts::EXECUTE_DATA_API => {
                if on("SelectAll") {
                    f |= SELECT_ALL;
                }
                if s.parts.values().any(|p| p.calc.is_some()) {
                    f |= scripts::HAS_CALC;
                }
            }
            _ => {}
        }
        if flags && (f != 0 || p2 != 0) {
            s.flags |= f;
            s.param2 |= p2;
        }
    }

    /// PRN-02 v1.5 §2.1b: step 144's `<UniversalPathList>` (part `0000`
    /// key `82`) and `<PDFOptions>`: its source and appearance (bytes
    /// 22–23), `<Document><Pages AllPages>` (part `0001` key `03`) and the
    /// `<NumberFrom>`, `<PageRange><From>` / `<To>` formulas (parts `0004`
    /// to `0006`).
    fn pasted_pdf(&mut self, e: &Element, s: &mut Step, what: &str) {
        if let Some(l) = kid(e, "UniversalPathList") {
            let paths = steps::paths_of(&l.text());
            if !paths.is_empty() {
                s.parts.entry(0).or_default().paths = Some(paths);
            }
        }
        let Some(p) = kid(e, "PDFOptions") else {
            // Records being browsed: a step always has a source (PRN-02
            // §2.1a).
            s.param = s.param.max(1);
            return;
        };
        let source = p.attr("source").unwrap_or_default();
        s.param = scripts::pdf_source_param(source, p.attr("appearance"));
        let Some(pages) = kid(p, "Document").and_then(|d| kid(d, "Pages")) else {
            return;
        };
        let all = is_true(Some(pages), "AllPages");
        s.parts.entry(scripts::PDF_ALL_PAGES).or_default().k03 = Some(vec![u8::from(all)]);
        let range = kid(pages, "PageRange");
        for (n, el) in [
            (scripts::PDF_NUMBER_FROM, kid(pages, "NumberFrom")),
            (scripts::PDF_FROM, range.and_then(|r| kid(r, "From"))),
            (scripts::PDF_TO, range.and_then(|r| kid(r, "To"))),
        ] {
            let Some(text) = el.and_then(|x| kid(x, "Calculation")).map(Element::text) else {
                continue;
            };
            if let Some(c) = self.compile(&text, CalcSite::Step, what) {
                s.parts.entry(n).or_default().calc = Some(c);
            }
        }
    }
    /// SCR-21 v1.1 §2.3.1: Show Custom Dialog's `<Title>`, `<Message>`,
    /// `<Buttons>`, `<InputFields>` into `s` (a target field not found is
    /// skipped, with its input field).
    fn pasted_dialog(&mut self, e: &Element, s: &mut Step, what: &str) -> Result<(), ClipError> {
        use scripts::{CustomDialog, DialogButton, DialogInput, InputTarget};
        let tags = ["Title", "Message", "Buttons", "InputFields"];
        if tags.iter().all(|t| kid(e, t).is_none()) {
            return Ok(());
        }
        let calc = |me: &mut Self, el: Option<&Element>| {
            let f = el.and_then(|x| kid(x, "Calculation"))?.text();
            Some((me.compile(&f, CalcSite::Step, what), f))
        };
        let mut d = CustomDialog {
            title: calc(self, kid(e, "Title")).and_then(|c| c.0),
            message: calc(self, kid(e, "Message")).and_then(|c| c.0),
            ..CustomDialog::default()
        };
        let buttons = kid(e, "Buttons")
            .into_iter()
            .flat_map(|b| kids(b, "Button"));
        for (i, b) in buttons.take(3).enumerate() {
            if let Some((label, f)) = calc(self, Some(b)) {
                // Key `01`: the label as plain text when it is a literal.
                let f = f.trim();
                let text = f
                    .strip_prefix('"')
                    .and_then(|t| t.strip_suffix('"'))
                    .filter(|t| !t.contains('"'))
                    .unwrap_or_default();
                d.buttons[i] = Some(DialogButton {
                    text: text.to_string(),
                    label,
                    commit: is_true(Some(b), "CommitState"),
                });
            }
        }
        let inputs: Vec<&Element> = kid(e, "InputFields")
            .into_iter()
            .flat_map(|x| kids(x, "InputField"))
            .take(3)
            .collect();
        for (i, x) in inputs.into_iter().enumerate() {
            let Some(f) = kid(x, "Field") else { continue };
            let target = if f.attr("table").is_none() && f.text().trim().starts_with('$') {
                InputTarget::Variable(f.text().trim().to_string())
            } else {
                match self.field_ref(f)? {
                    Some(r) => InputTarget::Field(r),
                    None => {
                        self.out.skipped.push(format!("{what}: unknown field"));
                        continue;
                    }
                }
            };
            let label = calc(self, kid(x, "Label")).and_then(|c| c.0);
            d.inputs[i] = Some(DialogInput {
                target,
                label,
                password: is_true(Some(x), "UsePasswordCharacter"),
            });
        }
        let made = scripts::show_custom_dialog(d);
        s.parts = made.parts;
        s.reference = made.reference;
        s.repetition = made.repetition;
        Ok(())
    }

    fn scripts(&mut self, list: &[&Element]) -> Result<(), ClipError> {
        let mut taken: Vec<String> = scripts::read_scripts(self.file)
            .map_err(file_err)?
            .into_values()
            .map(|s| s.name)
            .collect();
        let mut made = vec![];
        // Created empty first, so steps can name any of them.
        for e in list {
            let given = e.attr("name").unwrap_or_default();
            let name = unique(given, &mut taken);
            let def = ScriptDef {
                name: name.clone(),
                in_menu: e.attr("includeInMenu") != Some("False"),
                full_access: is_true(Some(e), "runFullAccess"),
                steps: vec![],
            };
            let id = scripts::create_script(self.file, &def, None, self.who, self.storage)
                .map_err(|e| ClipError::File(e.to_string()))?;
            self.scripts.entry(given.to_string()).or_insert(id);
            self.out.created.push(("Script".into(), id, name));
            made.push(id);
        }
        for (e, id) in list.iter().zip(made) {
            let list: Vec<&Element> = kids(e, "Step").collect();
            let mut steps = self.read_steps(&list)?;
            if !steps.is_empty() {
                scripts::link_branches(&mut steps);
                scripts::replace_steps(self.file, id, &steps, self.who, self.storage)
                    .map_err(file_err)?;
            }
        }
        Ok(())
    }

    /// The steps of `list` that are of a known kind.
    fn read_steps(&mut self, list: &[&Element]) -> Result<Vec<Step>, ClipError> {
        let mut out = vec![];
        for e in list {
            if !self.unknown_step(e) {
                out.push(self.step(e)?);
            }
        }
        Ok(out)
    }

    fn steps(
        &mut self,
        list: &[&Element],
        script: u32,
        after: Option<usize>,
    ) -> Result<(), ClipError> {
        let new = self.read_steps(list)?;
        let mut steps = scripts::read_scripts(self.file)
            .map_err(file_err)?
            .remove(&script)
            .ok_or(ClipError::NotFound("script", script))?
            .steps;
        let at = after.map_or(steps.len(), |a| (a + 1).min(steps.len()));
        steps.splice(at..at, new);
        scripts::link_branches(&mut steps);
        scripts::replace_steps(self.file, script, &steps, self.who, self.storage).map_err(file_err)
    }

    /// Pastes the `Object`s of `holder` (`Layout`, `PopoverObj`,
    /// `ButtonBarObj`) at `place`, into `pasted`. A popover with no button
    /// is skipped.
    fn objects(
        &mut self,
        layout: u32,
        holder: &Element,
        place: Place,
        pasted: &mut Vec<PastedObject>,
    ) -> Result<(), ClipError> {
        // Popovers in popovers: a hand-made snippet could exhaust the stack.
        if self.nested >= 8 {
            self.out.skipped.push("objects nested too deep".into());
            return Ok(());
        }
        self.nested += 1;
        let segments = holder.name == "ButtonBarObj";
        for o in kids(holder, "Object") {
            let t = o.attr("type").unwrap_or_default();
            // A segment is a button or a popover button.
            let fits = !segments || matches!(t, "Button" | "PopoverButton");
            if kid(o, "PopoverObj").is_some() || !fits {
                self.out.skipped.push(format!("layout object {t}"));
                continue;
            }
            self.object(layout, o, place, segments, pasted)?;
        }
        self.nested -= 1;
        Ok(())
    }

    /// Pastes `o` and what it holds at `place` (`segment`: a button bar's),
    /// adding to `pasted` its XML `key`, its new id and its non-zero
    /// `LabelKey` ([`PastedObject`]). Its new id, unless skipped.
    pub(crate) fn object(
        &mut self,
        layout: u32,
        o: &Element,
        place: Place,
        segment: bool,
        pasted: &mut Vec<PastedObject>,
    ) -> Result<Option<u32>, ClipError> {
        let b = bounds(o);
        let mut popover = None;
        let t = o.attr("type").unwrap_or_default();
        // What has a `PopoverObj` is a popover, whatever it says: taken for a
        // button, it would go down its own popovers without [`Self::objects`].
        let is_popover = kid(o, "PopoverObj").is_some();
        let kind = num(o, "kind").filter(|_| !is_popover);
        let kind: u64 = kind.unwrap_or(match t {
            _ if is_popover => layouts::OBJ_POPOVER,
            "Text" => layouts::OBJ_TEXT,
            "Line" => layouts::OBJ_LINE,
            "Rectangle" => layouts::OBJ_RECTANGLE,
            "Button" => layouts::OBJ_BUTTON,
            "Popover Button" | "PopoverButton" => layouts::OBJ_POPOVER_BUTTON,
            "ButtonBar" => layouts::OBJ_BUTTON_BAR,
            _ if kid(o, "Field").is_some() || kid(o, "FieldObj").is_some() => layouts::OBJ_FIELD,
            _ => 0,
        });
        let mut obj: NewObject = match kind {
            layouts::OBJ_TEXT => {
                let runs = kid(o, "TextObj").and_then(|t| kid(t, "CharacterStyleVector"));
                let runs: Vec<&Element> = runs.iter().flat_map(|v| kids(v, "Style")).collect();
                let data = |s: &&Element| kid(s, "Data").map(Element::text).unwrap_or_default();
                let text = kid(o, "Text")
                    .and_then(|t| kid(t, "StyledText"))
                    .and_then(|s| kid(s, "Data"))
                    .map(Element::text)
                    .unwrap_or_else(|| runs.iter().map(data).collect());
                // LAY-09 v1.5 §2.5 (P06): `<TextObj flags>` is 7.1; with
                // bit 08 the text is converted as typed text, without it
                // (or with no `TextObj`) it stays literal.
                let flags = kid(o, "TextObj").and_then(|t| num(t, "flags")).unwrap_or(0);
                let own = layouts::read_layouts(self.file)
                    .map_err(file_err)?
                    .get(&layout)
                    .and_then(layouts::LayoutEntry::occurrence);
                let mut record = layouts::text_record(b);
                layouts::set_text_flags(&mut record, flags);
                let text = crate::merge::pasted(self.file, own, flags, &text);
                let runs = (runs.iter())
                    .map(|s| (crate::merge::pasted(self.file, own, flags, &data(s)), *s))
                    .collect::<Vec<_>>();
                NewObject {
                    styled: self.pasted_runs(&text, &runs)?,
                    text: Some(text),
                    ..record.into()
                }
            }
            layouts::OBJ_LINE | layouts::OBJ_RECTANGLE => layouts::shape_record(b, kind).into(),
            layouts::OBJ_BUTTON => self.button(o, b)?,
            // APP-09 v1.4 §2.8: 21.1, the orientation.
            layouts::OBJ_BUTTON_BAR if kid(o, "ButtonBarObj").is_some() => {
                let flags = kid(o, "ButtonBarObj").and_then(|x| num::<u64>(x, "flags"));
                layouts::button_bar_record(b, flags.unwrap_or(0)).into()
            }
            // v1.3 §2.7 the side, v1.4 §2.9 the options and the title.
            layouts::OBJ_POPOVER => {
                let n = |k| kid(o, "PopoverObj").and_then(|x| num::<u64>(x, k));
                let side = n("position").filter(|s| *s <= 3).unwrap_or(0);
                let title = kid(o, "TitleCalc").and_then(|t| kid(t, "Calculation"));
                let label = match title.map(Element::text) {
                    None => Some(layouts::text_calc("Popover").map_err(file_err)?),
                    Some(t) if t.is_empty() => None,
                    Some(t) => self.compile(&t, CalcSite::Step, "popover title"),
                };
                NewObject {
                    label,
                    ..layouts::popover_record(b, n("flags").unwrap_or(0), side).into()
                }
            }
            layouts::OBJ_POPOVER_BUTTON => {
                let Some(p) = popover_in(o) else {
                    self.out
                        .skipped
                        .push(format!("layout object {t}: no popover"));
                    return Ok(None);
                };
                // The popover first (LAY-02 v1.4 §2.9), in layout coordinates.
                let Some(p) = self.object(layout, p, Place::Auto, false, pasted)? else {
                    return Ok(None);
                };
                popover = Some(p);
                NewObject {
                    text: label_text(o),
                    ..layouts::popover_button_record(b, p).into()
                }
            }
            layouts::OBJ_FIELD => {
                let fe = kid(o, "Field");
                let r = fe.and_then(|f| kid(f, "FieldReference"));
                let named = r.map(|r| Element {
                    attrs: vec![
                        (
                            "table".into(),
                            kid(r, "TableOccurrenceReference")
                                .and_then(|t| t.attr("name"))
                                .unwrap_or_default()
                                .into(),
                        ),
                        ("name".into(), r.attr("name").unwrap_or_default().into()),
                    ],
                    ..Element::default()
                });
                // LAY-02 v1.15 §2.11.1: `FieldObj` › `DDRInfo` › `Field`
                // names it with `table` and `name`.
                let fo = kid(o, "FieldObj");
                let named = named.or_else(|| {
                    fo.and_then(|f| kid(f, "DDRInfo"))
                        .and_then(|d| kid(d, "Field"))
                        .cloned()
                });
                let Some(f) = named.map(|n| self.field_ref(&n)).transpose()?.flatten() else {
                    self.out
                        .skipped
                        .push(format!("layout object {t}: unknown field"));
                    return Ok(None);
                };
                let display = fe
                    .and_then(|f| kid(f, "Display"))
                    .and_then(|d| num(d, "Style"))
                    .or_else(|| fo.and_then(|f| num(f, "displayType")))
                    .unwrap_or(0);
                // v1.17 §2.11.2: the value list by name, from `DDRInfo` ›
                // `ValueList` (or the older `ValueListReference`).
                let vl_name = fo
                    .and_then(|f| kid(f, "DDRInfo"))
                    .and_then(|d| kid(d, "ValueList"))
                    .or_else(|| fe.and_then(|f| kid(f, "ValueListReference")))
                    .and_then(|v| v.attr("name"));
                let vl = match vl_name {
                    Some(n) => read_value_lists(self.file)
                        .map_err(file_err)?
                        .into_values()
                        .find(|l| l.name == n)
                        .map(|l| l.id),
                    None => None,
                };
                layouts::field_record(b, f, display, vl).into()
            }
            k => {
                self.out.skipped.push(format!("layout object {t} ({k})"));
                return Ok(None);
            }
        };
        if kind == layouts::OBJ_FIELD {
            self.field_options(o, &mut obj);
        }
        if segment {
            let style = ObjectStyle::default_for(crate::themes::CLASS_SEGMENT);
            obj.record
                .set(5, layouts::Value::Bytes(style.encode().encode()));
            obj.text = label_text(o);
        }
        let id = self.add(layout, o, place, kind, obj, pasted)?;
        if let Some(p) = popover {
            layouts::set_popover_button(self.file, layout, (id, p), self.who, self.storage)
                .map_err(file_err)?;
        }
        // v1.4 §2.8–2.9: the objects of a popover and a bar's segments.
        let holder = match kind {
            layouts::OBJ_POPOVER => kid(o, "PopoverObj"),
            layouts::OBJ_BUTTON_BAR => kid(o, "ButtonBarObj"),
            _ => None,
        };
        if let Some(h) = holder {
            self.objects(layout, h, Place::Container(id), pasted)?;
        }
        Ok(Some(id))
    }

    /// Adds `obj`, made from `o`, with what every kind of object has: its
    /// accessibility texts, flags, rotation, style and name.
    pub(crate) fn add(
        &mut self,
        layout: u32,
        o: &Element,
        place: Place,
        kind: u64,
        mut obj: NewObject,
        pasted: &mut Vec<PastedObject>,
    ) -> Result<u32, ClipError> {
        // APP-13 v1.3 §2.6: the accessibility title and help.
        let mut acc = |name: &str| {
            let t = kid(o, name).and_then(|e| kid(e, "Calculation"))?.text();
            (!t.is_empty()).then(|| self.compile(&t, CalcSite::Step, name))?
        };
        obj.acc_title = acc("AccTitle");
        obj.acc_help = acc("AccHelp");
        // LAY-06 v1.3 §2.5: the XML `flags` give field 3; v1.5: written
        // as a signed 32-bit decimal (an unsigned one is read too).
        // v1.7: the « selected at saving » bit is dropped either way.
        let f = num::<i64>(o, "flags")
            .map(|f| layouts::flags_from_xml(u64::from(f as u32)))
            .or(obj.record.int(3))
            .unwrap_or(layouts::OBJ_FLAGS);
        obj.record
            .set(3, layouts::Value::Int(f & !layouts::SELECTED_AT_SAVE));
        // LAY-06 v1.6 §2.5: `rotation` goes to the style's entry 613; v1.7
        // (V23): a `LabelKey` (a field's, or a text's: APP-13 v1.3.1
        // §2.6.1) is resolved after the whole paste.
        let label = num::<u64>(o, "LabelKey").filter(|&k| k != 0);
        if let Some(r) = num::<u64>(o, "rotation").filter(|&r| r != 0)
            && let Some(mut s) = ObjectStyle::of(&obj.record)
        {
            s.local.insert(PROP_ROTATION, layouts::Prop::Int(r));
            obj.record
                .set(5, layouts::Value::Bytes(s.encode().encode()));
        }
        // LAY-02 v1.15 §2.11.1: a field's `LocalCSS` is in `FieldObj` ›
        // `Styles` (LAY-04 v1.2 §2.6; `FullCSS` is not read); APP-09 v1.4
        // §2.9: a popover's in its own `Styles`.
        let css = kid(o, "LocalCSS").or_else(|| {
            kid(o, "Styles")
                .filter(|_| kind == layouts::OBJ_POPOVER)
                .or_else(|| kid(o, "FieldObj").and_then(|f| kid(f, "Styles")))
                .and_then(|s| kid(s, "LocalCSS"))
        });
        if let Some(css) = css.map(Element::text).filter(|c| !c.trim().is_empty()) {
            let mut s = ObjectStyle::of(&obj.record)
                .unwrap_or_else(|| ObjectStyle::default_for(style_class(kind).unwrap_or_default()));
            self.local_css(&css, &mut s)?;
            obj.record
                .set(5, layouts::Value::Bytes(s.encode().encode()));
        }
        let id =
            add_object(self.file, layout, obj, place, self.who, self.storage).map_err(file_err)?;
        let given = o.attr("name").unwrap_or_default();
        if !given.is_empty() {
            let mut taken: Vec<String> = layouts::read_objects(self.file, layout)
                .map_err(file_err)?
                .objects
                .into_iter()
                .filter(|x| x.id != id)
                .filter_map(|x| x.name)
                .collect();
            let name = unique(given, &mut taken);
            set_object_name(self.file, layout, id, Some(&name), self.who, self.storage)
                .map_err(file_err)?;
        }
        self.out.created.push(("Object".into(), id, given.into()));
        pasted.push((num(o, "key"), id, label));
        Ok(id)
    }

    /// LAY-06 v1.7 (V23): a `LabelKey` naming an object pasted with it
    /// becomes that object's new id; any other is dropped.
    pub(crate) fn labels(&mut self, layout: u32, pasted: &[PastedObject]) -> Result<(), ClipError> {
        for (_, field, label) in pasted {
            let new = pasted
                .iter()
                .find(|(key, ..)| key.is_some() && *key == *label)
                .map(|(_, id, _)| *id);
            if let Some(new) = new.filter(|_| label.is_some()) {
                layouts::set_label_key(self.file, layout, *field, new, self.who, self.storage)
                    .map_err(file_err)?;
            }
        }
        Ok(())
    }

    /// LAY-04 v1.7 §2.12: the runs of a pasted text: its `Style`s (`runs`,
    /// each with its text; not used when they are not all of `text`).
    fn pasted_runs(
        &mut self,
        text: &str,
        runs: &[(String, &Element)],
    ) -> Result<Option<layouts::StyledText>, ClipError> {
        use crate::styled::{CharStyle, Styled, mask};
        let mut st = Styled::plain(text);
        if runs.iter().map(|r| r.0.as_str()).collect::<String>() == text {
            let mut at = 0;
            for (t, s) in runs {
                let start = at;
                at += u32::try_from(t.chars().count()).unwrap_or(u32::MAX);
                let Some(c) = kid(s, "CharacterStyle").filter(|_| !t.is_empty()) else {
                    continue;
                };
                let get = |n: &str| kid(c, n).map(Element::text);
                let n = |k: &str| get(k).and_then(|v| v.trim().parse::<u16>().ok());
                let mut m = num::<u16>(c, "mask").unwrap_or(0);
                let mut font = 0;
                if m & mask::FONT != 0 {
                    match get("font-family").filter(|f| !f.is_empty()) {
                        Some(f) => font = self.pasted_font(&f)?,
                        None => m &= !mask::FONT,
                    }
                }
                let color = get("Color").and_then(|v| xmlcopy::parse_css_color(v.trim().get(..7)?));
                let color = color.map(|c| c.map(|v| (v * 255.0).round() as u8));
                // A bit without its value sets nothing.
                let size = n("Font-size").filter(|s| (1..=500).contains(s));
                for (bit, given) in [(mask::SIZE, size.is_some()), (mask::COLOR, color.is_some())] {
                    m &= if given { u16::MAX } else { !bit };
                }
                let color = color.unwrap_or([0, 0, 0, 255]);
                let face = n("Face").unwrap_or(0);
                let c = CharStyle::new(m, font, face, size.unwrap_or(12), color);
                st.chars.push((start, c));
            }
        }
        Ok(layouts::StyledText::of(&st))
    }

    /// The font a run names: by its face or its name, added when missing.
    fn pasted_font(&mut self, name: &str) -> Result<u16, ClipError> {
        let fonts = crate::themes::read_fonts(self.file).map_err(file_err)?;
        let by_face = fonts.values().find(|f| f.face.as_deref() == Some(name));
        match by_face.or_else(|| fonts.values().find(|f| f.name == name)) {
            Some(f) => Ok(f.id),
            None => ensure_font(self.file, name, None, self.storage).map_err(file_err),
        }
    }

    /// LAY-04 v1.2 §2.6: `LocalCSS` rules into `s`'s override blocks:
    /// the [`xmlcopy::CSS_COLORS`], the [`xmlcopy::CSS_TEXT`], sizes,
    /// the [`xmlcopy::CSS_SHADOWS`] and
    /// `-fm-font-family(name,face)` (64, the face added to `19`); other
    /// declarations are left out. (1, 1) keeps 613.
    fn local_css(&mut self, css: &str, s: &mut ObjectStyle) -> Result<(), ClipError> {
        use layouts::Prop;
        let mut lost: Vec<String> = vec![];
        for (at, decls) in xmlcopy::parse_local_css(css) {
            let mut props = BTreeMap::new();
            for (k, v) in decls {
                if let Some(&(n, _)) = xmlcopy::CSS_COLORS.iter().find(|c| c.1 == k) {
                    if let Some(c) = xmlcopy::parse_css_color(&v) {
                        props.insert(n, Prop::Color(c));
                    }
                } else if let Some(t) = (xmlcopy::CSS_TEXT.iter()).find(|t| t.2 == k && t.3 == v) {
                    props.insert(t.0, Prop::Int(t.1));
                } else if let Some(&(n, _)) = xmlcopy::CSS_LENGTHS.iter().find(|c| c.1 == k) {
                    props.extend(xmlcopy::css_length(n, &v).map(|p| (n, p)));
                } else if let Some(&(n, _)) = xmlcopy::CSS_SHADOWS.iter().find(|c| c.1 == k) {
                    props.extend(xmlcopy::parse_css_shadow(n, &v).map(|p| (n, p)));
                } else if k == "font-family"
                    && let Some(f) = v
                        .strip_prefix("-fm-font-family(")
                        .and_then(|f| f.strip_suffix(')'))
                {
                    let (name, face) = match f.split_once(',') {
                        Some((a, b)) => (a.trim(), Some(b.trim())),
                        None => (f.trim(), None),
                    };
                    let id = ensure_font(self.file, name, face, self.storage).map_err(file_err)?;
                    props.insert(PROP_FONT, Prop::Int(u64::from(id)));
                } else if !lost.contains(&k) && lost.len() < 50 {
                    lost.push(k);
                }
            }
            match at {
                (1, 1) => s.local.extend(props),
                _ if props.is_empty() => {}
                _ => s.states.entry(at).or_default().extend(props),
            }
        }
        s.local.entry(PROP_ROTATION).or_insert(Prop::Int(0));
        if !lost.is_empty() {
            let why = format!("styles not pasted: {}", lost.join(", "));
            if !self.out.skipped.contains(&why) {
                self.out.skipped.push(why);
            }
        }
        Ok(())
    }

    /// LAY-02 v1.13 §2.11, v1.15 §2.11.1: `FieldObj`'s `flags` (8.1, kept
    /// whole, Quick Find bit included: X40 over FND-07's older rule that a
    /// pasted field is always in Quick Find), `inputMode` (8.4)
    /// and `keyboardType` (8.7), 32, 0 and 1 when absent (X42); the scroll
    /// bar's style 68 on an edit box only (X43); `PlaceholderText` (`06`),
    /// which alone gives the bits `0x20000` and `0x10000` (X41); v1.19
    /// `CanEntryCalc` (`92`, the bits as `flags` gave them; v1.22 the last).
    fn field_options(&mut self, o: &Element, obj: &mut NewObject) {
        let fo = kid(o, "FieldObj");
        // Inside `FieldObj` (v1.15); v1.13's copies put it beside.
        let ph = fo
            .and_then(|f| kid(f, "PlaceholderText"))
            .or_else(|| kid(o, "PlaceholderText"));
        let Some(mut f) = obj.record.block(8) else {
            return;
        };
        let text = ph.and_then(|p| kid(p, "Calculation")).map(Element::text);
        if let Some(t) = text.filter(|t| !t.is_empty()) {
            obj.placeholder = self.compile(&t, CalcSite::Step, "placeholder text");
        }
        // v1.19 §2.11.1: `CanEntryCalc`, after `FieldObj`; v1.22 E11: one
        // calculation per object, the last element kept.
        let entry = (o.all("CanEntryCalc").last())
            .and_then(|e| kid(e, "Calculation"))
            .map(Element::text);
        if let Some(t) = entry.filter(|t| !t.is_empty()) {
            obj.entry_calc = self.compile(&t, CalcSite::Step, "entry calculation");
        }
        let flags = fo
            .and_then(|e| num::<u64>(e, "flags"))
            .unwrap_or(layouts::FO_DEFAULT);
        let find = ph
            .filter(|_| obj.placeholder.is_some())
            .map(|p| p.attr("findMode") != Some("False"));
        let flags = layouts::with_placeholder(flags, find);
        f.set(1, layouts::Value::Int(flags));
        for (n, attr, default) in [(4, "inputMode", 0), (7, "keyboardType", 1)] {
            let v = fo.and_then(|e| num::<u64>(e, attr)).unwrap_or(default);
            f.set(n, layouts::Value::Int(v));
        }
        // IO-07: the repetitions shown, and the first of them.
        let fe = kid(o, "Field");
        let shown = fe
            .and_then(|f| kid(f, "Display"))
            .and_then(|d| num::<u16>(d, "show"));
        if let Some(n) = shown.filter(|n| (1..=32_000).contains(n)) {
            f.set(3, layouts::Value::Int(n.into()));
        }
        let first = fe
            .and_then(|f| kid(f, "FieldReference"))
            .and_then(|r| num::<u16>(r, "repetition"));
        if let (Some(n), Some(mut r)) = (first.filter(|n| *n > 0), f.block(2)) {
            r.set(3, layouts::Value::Int(n.into()));
            f.set(2, layouts::Value::Bytes(r.encode()));
        }
        let style = layouts::field_style(f.int(5).unwrap_or(0), flags);
        obj.record.set(8, layouts::Value::Bytes(f.encode()));
        if style == layouts::STYLE_FIELD_SCROLL
            && let Some(mut st) = obj.record.block(5)
        {
            st.set(3, layouts::Value::Int(style));
            obj.record.set(5, layouts::Value::Bytes(st.encode()));
        }
    }

    fn run(&mut self, root: &Element, target: Target) -> Result<(), ClipError> {
        for t in kids(root, "BaseTable") {
            self.table(t)?;
        }
        let fields: Vec<&Element> = kids(root, "Field").collect();
        if !fields.is_empty() {
            let Target::Table(table) = target else {
                return Err(ClipError::Target("a table"));
            };
            let occ = self.own_occurrence(table)?;
            for f in fields {
                self.field(f, table, occ)?;
            }
        }
        let functions: Vec<&Element> = kids(root, "CustomFunction").collect();
        self.custom_functions(&functions)?;
        for l in kids(root, "ValueList") {
            self.value_list(l)?;
        }
        let list: Vec<&Element> = kids(root, "Script").collect();
        self.scripts(&list)?;
        let steps: Vec<&Element> = kids(root, "Step").collect();
        if !steps.is_empty() {
            let Target::Script { id, after } = target else {
                return Err(ClipError::Target("a script"));
            };
            self.steps(&steps, id, after)?;
        }
        for l in kids(root, "Layout") {
            let Target::Layout(layout) = target else {
                return Err(ClipError::Target("a layout"));
            };
            let mut pasted = vec![];
            self.objects(layout, l, Place::Auto, &mut pasted)?;
            self.labels(layout, &pasted)?;
        }
        Ok(())
    }
}

/// Paste (§2.4) the snippet `xml` (from [`decode`], or written by hand)
/// at `target`. On error `file` is unchanged.
pub fn paste(
    file: &mut Vec<u8>,
    xml: &str,
    target: Target,
    compile: Option<Compiler<'_>>,
    who: Author<'_>,
    storage: Storage,
) -> Result<Pasted, ClipError> {
    let root = parse(xml).map_err(ClipError::Xml)?;
    if root.name != "fmxmlsnippet" {
        return Err(ClipError::Root(root.name));
    }
    let original = file.clone();
    let mut p = Paster::new(file, compile, who, storage);
    let done = p.run(&root, target);
    let out = p.out;
    match done {
        Ok(()) => Ok(out),
        Err(e) => {
            *file = original;
            Err(e)
        }
    }
}

/// Clipboard data (`bytes`) straight to [`paste`].
pub fn paste_bytes(
    file: &mut Vec<u8>,
    bytes: &[u8],
    target: Target,
    compile: Option<Compiler<'_>>,
    who: Author<'_>,
    storage: Storage,
) -> Result<Pasted, ClipError> {
    let (_, xml) = decode(bytes)?;
    paste(file, &xml, target, compile, who, storage)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn envelope() {
        let b = encode(Kind::CustomFunctions, "");
        assert_eq!(&b[..4], &(b.len() as u32 - 4).to_le_bytes());
        assert!(decode(&b).is_ok());
        assert_eq!(decode(&b[..3]), Err(ClipError::Short));
        let mut bad = b.clone();
        bad[0] ^= 1;
        assert!(matches!(decode(&bad), Err(ClipError::Length { .. })));
    }
}
