//! Fields and layout objects of `template.xml` (IO-07) as the clipboard's
//! elements (IO-08), which [`crate::clipboard::Paster`] reads.

use super::install::{Installer, elements, find, formula, id_of, kid, num, text_options};
use crate::fields::read_fields;
use crate::layouts;
use crate::occurrences::OccDef;
use crate::scripts::FieldRef;
use crate::tables;
use crate::xmlimport::{Element, Node};

fn el(name: &str, attrs: &[(&str, &str)], children: Vec<Element>) -> Element {
    Element {
        name: name.into(),
        attrs: attrs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect(),
        children: children.into_iter().map(Node::El).collect(),
    }
}

fn text_el(name: &str, text: String) -> Element {
    Element {
        name: name.into(),
        children: vec![Node::Text(text)],
        ..Element::default()
    }
}

fn tf(on: bool) -> &'static str {
    if on { "True" } else { "False" }
}

fn get(e: Option<&Element>, k: &str) -> String {
    (e.and_then(|e| e.attr(k))).unwrap_or_default().to_string()
}

fn on(e: Option<&Element>, k: &str) -> bool {
    e.and_then(|e| e.attr(k)) == Some("True")
}

/// The children of `e` named otherwise than `known`.
fn others<'a>(e: Option<&'a Element>, known: &'a [&str]) -> impl Iterator<Item = &'a str> {
    (e.into_iter().flat_map(elements))
        .map(|e| e.name.as_str())
        .filter(|n| !known.contains(n))
}

impl Installer<'_> {
    /// Template field `f` as the clipboard's `<Field>`, with BaseCraft's
    /// own element for what FileMaker's has no form for.
    pub(super) fn clip_field(&mut self, f: &Element) -> Element {
        let name = self.name(f, "name");
        let (auto, check) = (kid(f, "AutoEnter"), kid(f, "Validation"));
        let store = kid(f, "Storage");
        let mut own: Vec<(&str, String)> = vec![];
        let mut lost: Vec<String> = vec![];

        let given = |tag: &str| auto.and_then(|a| kid(a, tag));
        let mut parts = vec![];
        let mut value = "";
        match auto.and_then(|a| a.attr("type")).unwrap_or_default() {
            "" | "Calculated" | "SerialNumber" | "ConstantData" => {}
            "LastVisited" => value = "PreviousRecord",
            stamp => own.push(("value", stamp.into())),
        }
        if let Some(n) = given("SerialNumber") {
            // 🔸 BaseCraft leaves it empty for « on commit ».
            let when = match n.attr("generate") {
                Some("OnCreation") => "OnCreation",
                _ => "OnCommit",
            };
            let (by, next) = (get(Some(n), "increment"), get(Some(n), "nextvalue"));
            let a = [
                ("increment", &*by),
                ("nextValue", &next),
                ("generate", when),
            ];
            parts.push(el("Serial", &a, vec![]));
        }
        let constant = given("ConstantData");
        parts.extend(constant.map(|c| text_el("ConstantData", c.text())));
        let calc = given("Calculated").and_then(formula);
        let calculated = calc.is_some();
        parts.extend(calc.map(|c| text_el("Calculation", c)));
        let known = ["SerialNumber", "ConstantData", "Calculated"];
        lost.extend(others(auto, &known).map(|n| format!("auto-enter {n}")));
        let auto = el(
            "AutoEnter",
            &[
                ("allowEditing", tf(!on(auto, "prohibitModification"))),
                ("constant", tf(constant.is_some())),
                ("calculation", tf(calculated)),
                ("overwriteExistingValue", tf(on(auto, "overwriteExisting"))),
                ("alwaysEvaluate", tf(on(auto, "alwaysEvaluate"))),
                ("value", value),
            ],
            parts,
        );

        let rule = |tag: &str| check.and_then(|v| kid(v, tag));
        let flag = |tag: &str, on: bool| el(tag, &[("value", tf(on))], vec![]);
        let most = rule("MaximumSize").map(Element::text).unwrap_or_default();
        let strict = check.and_then(|v| v.attr("allowOverride")) == Some("False");
        let mut rules = vec![
            flag("NotEmpty", on(check, "notEmpty")),
            flag("Unique", on(check, "unique")),
            flag("Existing", on(check, "existing")),
            flag("StrictValidation", strict),
        ];
        rules.extend(rule("Strict").map(|s| text_el("StrictDataType", s.text())));
        if let Some(r) = rule("Range") {
            own.push(("from", get(Some(r), "from")));
            own.push(("to", get(Some(r), "to")));
        }
        let known = ["Strict", "Range", "MaximumSize"];
        lost.extend(others(check, &known).map(|n| format!("validation {n}")));
        let when = get(check, "type");
        let a = [("type", &*when), ("maxLength", most.trim())];
        let check = el("Validation", &a, rules);

        let lang = get(store.and_then(|s| kid(s, "LanguageReference")), "name");
        let rep = store.and_then(|s| num::<u32>(s, "maxRepetitions"));
        let rep = rep.unwrap_or(1).clamp(1, 32_000).to_string();
        for (k, name) in [
            ("autoIndex", "autoIndex"),
            ("storeCalculationResults", "stored"),
        ] {
            if store.and_then(|s| s.attr(k)) == Some("False") {
                own.push((name, "False".into()));
            }
        }
        let index = get(store, "index");
        let a = [
            ("index", &*index),
            ("indexLanguage", &lang),
            ("global", tf(on(store, "global"))),
            ("maxRepetition", &rep),
        ];
        let store = el("Storage", &a, vec![]);

        let own: Vec<(&str, &str)> = own.iter().map(|(k, v)| (*k, &**v)).collect();
        let mut children = vec![
            text_el("Comment", self.name(f, "comment")),
            auto,
            check,
            store,
            el("BaseCraft", &own, vec![]),
        ];
        children.extend(formula(f).map(|c| text_el("Calculation", c)));
        for l in lost {
            self.skip(format!("field {name}: {l}"));
        }
        let (ty, kind) = (get(Some(f), "datatype"), get(Some(f), "fieldtype"));
        let attrs = [("name", &*name), ("dataType", &ty), ("fieldType", &kind)];
        el("Field", &attrs, children)
    }

    /// Template object `o` as the clipboard's `<Object>`, moved by `by`
    /// (left, top), its references by the names the file has now.
    pub(super) fn clip_object(&mut self, o: &Element, kind: u64, by: (f64, f64)) -> Element {
        let ty = o.attr("type").unwrap_or_default();
        let name = self.name(o, "name");
        let what = match name.as_str() {
            "" => format!("object {ty} {}", o.attr("id").unwrap_or_default()),
            n => format!("object {ty} “{n}”"),
        };
        let known = [
            "UUID",
            "Bounds",
            "Options",
            "Text",
            "Field",
            "Button",
            "Portal",
            "ObjectList",
            "LocalCSS",
            "Accessibility",
            "TagList",
        ];
        for n in others(Some(o), &known) {
            self.skip(format!("{what}: {n}"));
        }
        let acc = kid(o, "Accessibility");
        let acc_text = |k: &str| acc.and_then(|a| kid(a, k)).and_then(|e| kid(e, "Text"));
        let label = acc.and_then(|a| kid(a, "Label")).map(Element::text);
        // Field 3, in the form `Paster` turns back into it.
        let flags = kid(o, "Options").and_then(|e| e.text().trim().parse::<u64>().ok());
        let flags = flags.map(|f| (layouts::flags_from_xml(f) as u32).to_string());
        let mut attrs = vec![
            ("type", ty),
            ("kind", o.attr("kind").unwrap_or_default()),
            ("key", o.attr("id").unwrap_or_default()),
            ("name", &*name),
        ];
        attrs.extend(label.as_deref().map(|l| ("LabelKey", l.trim())));
        attrs.extend(flags.as_deref().map(|f| ("flags", f)));
        let b = kid(o, "Bounds");
        let side = |k: &str, by: f64| {
            let v = b.and_then(|b| num::<f64>(b, k)).unwrap_or(0.0);
            (v + by).to_string()
        };
        let bounds = [
            ("top", &*side("top", by.1)),
            ("left", &side("left", by.0)),
            ("bottom", &side("bottom", by.1)),
            ("right", &side("right", by.0)),
        ];
        let mut children = vec![el("Bounds", &bounds, vec![])];
        for (from, to) in [("Title", "AccTitle"), ("Description", "AccHelp")] {
            if let Some(t) = acc_text(from) {
                children.push(el(to, &[], vec![text_el("Calculation", t.text())]));
            }
        }
        children.extend(kid(o, "LocalCSS").cloned());
        match kind {
            // ADD-01 v1.3 §2.4.1 (T03–T05, T07): `<Text><Options>` is 7.1,
            // kept as read; with bit 08 the text is converted as pasted
            // with `flags="8"`, by name in the target as it is now.
            layouts::OBJ_TEXT => {
                let text = kid(o, "Text").and_then(|t| find(t, "Data"));
                let text = text.map(Element::text).unwrap_or_default();
                let text = match self.strings.get(&text) {
                    Some(s) => s.1.clone(),
                    None => text,
                };
                let styled = el("StyledText", &[], vec![text_el("Data", text)]);
                children.push(el("Text", &[], vec![styled]));
                let flags = text_options(o).to_string();
                children.push(el("TextObj", &[("flags", &flags)], vec![]));
            }
            layouts::OBJ_FIELD => children.extend(self.clip_field_object(o, &what)),
            layouts::OBJ_BUTTON => children.extend(self.clip_button(o, &what)),
            _ => {}
        }
        el("Object", &attrs, children)
    }

    /// The names `f` has in the file: its occurrence's and its own.
    fn field_names(&self, f: FieldRef) -> Option<(String, String)> {
        let occs = tables::read_catalog(self.p.file, &tables::OCCURRENCES).ok()?;
        let o = occs.entries.get(&f.occurrence)?;
        let d = o.link.as_deref().and_then(OccDef::parse)?;
        let all = read_fields(self.p.file, d.table).ok()?;
        Some((o.name.clone(), all.fields.get(&f.field)?.name.clone()))
    }

    /// The `Field` and `FieldObj` of a field object; the reader lists one
    /// whose field was not installed.
    fn clip_field_object(&mut self, o: &Element, what: &str) -> Vec<Element> {
        let Some(f) = kid(o, "Field") else {
            return vec![];
        };
        let r = kid(f, "FieldReference");
        let names = r.and_then(|r| self.field_names(self.map.field(r)?));
        let (occ, name) = names.unwrap_or_default();
        let first = get(r, "repetition");
        let reference = el(
            "FieldReference",
            &[("name", &name), ("repetition", &first)],
            vec![el("TableOccurrenceReference", &[("name", &occ)], vec![])],
        );
        let flags = kid(f, "Options").and_then(|e| e.text().trim().parse::<u64>().ok());
        let flags = flags.unwrap_or(layouts::FO_DEFAULT).to_string();
        // Value lists are not in a package (ADD-01 §2.4): one of the file
        // with the same name is used.
        let list = kid(f, "ValueListReference");
        if let Some(n) = list.and_then(|l| l.attr("name")) {
            let all = crate::valuelists::read_value_lists(self.p.file).unwrap_or_default();
            if !all.values().any(|v| v.name == n) {
                self.skip(format!("{what}: unknown value list {n}"));
            }
        }
        let mut field = vec![reference];
        field.extend(kid(f, "Display").cloned());
        field.extend(list.cloned());
        vec![
            el("Field", &[], field),
            el("FieldObj", &[("flags", &flags)], vec![]),
        ]
    }

    /// The `Button` of a button: Perform Script with its parameter.
    fn clip_button(&mut self, o: &Element, what: &str) -> Option<Element> {
        let action = kid(kid(o, "Button")?, "action")?;
        for n in others(Some(action), &["ScriptReference", "Calculation"]) {
            self.skip(format!("{what}: action {n}"));
        }
        let Some(r) = kid(action, "ScriptReference") else {
            if kid(action, "Calculation").is_some() {
                self.skip(format!("{what}: its action"));
            }
            return None;
        };
        let id = self.map.scripts.get(&id_of(Some(r)));
        let name = id.and_then(|id| self.man.scripts.iter().find(|s| s.0 == *id));
        let Some((_, name)) = name.cloned() else {
            self.skip(format!("{what}: unknown script"));
            return None;
        };
        let mut a = vec![el("ScriptReference", &[("name", &name)], vec![])];
        a.extend(formula(action).map(|c| text_el("Calculation", c)));
        Some(el("Button", &[], vec![el("action", &[], a)]))
    }
}
