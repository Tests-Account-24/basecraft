//! Layout objects copied in one file and pasted in another. A
//! [`LayoutObject`] names occurrences, fields, scripts, layouts, value
//! lists, custom functions, fonts and pictures by numbers of its own file:
//! [`Names`] keeps what they were called there, and [`carry`] looks the
//! same names up in the other file (IO-08 §2.4: the identifiers of the
//! copied file do not count, the target gives its own).
//!
//! What the target does not have, as `fmstore::clipboard` treats it: a
//! field object or a portal is left out, a formula is kept as a comment, a
//! merge field stays as `<<Occurrence::Field>>`; a button loses its action,
//! a field its value list, a trigger goes (🔸 FileMaker's own result). All
//! are named in the message shown.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use fmp12::calc::{FileNames, Names as _};
use fmp12::containers::Stored;
use fmp12::layouts::LayoutObject;
use fmp12::pb::{Field, MsgBuf};
use fmp12::scripts::{Calc, FieldRef};
use fmp12::scripts_save::Renumber;
use fmp12::theme::{self, ObjectStyle, Value, prop};

use crate::Doc;
use crate::design::Designer;

/// A list of (id, name).
type List = Vec<(u32, String)>;

/// What the numbers in a file's layout objects are called.
pub struct Names {
    /// The file: its path, and its name while it has none.
    file: (Option<PathBuf>, String),
    fields: FileNames,
    scripts: List,
    layouts: List,
    lists: List,
    fonts: BTreeMap<u16, fmstore::themes::Font>,
    /// The pictures of the objects copied, by store id.
    pictures: BTreeMap<u32, Stored>,
}

impl Names {
    /// The names of `d`'s file, and the pictures `objs` show.
    pub fn of(d: &Doc, ds: &Designer, objs: &[LayoutObject]) -> Option<Names> {
        let b = d.file.bytes();
        let ids = objs
            .iter()
            .flat_map(|o| [o.picture, o.icon.map(|i| i.picture)]);
        Some(Names {
            file: (d.path.clone(), d.name.clone()),
            fields: FileNames::load(&d.file).ok()?,
            scripts: (fmstore::scripts::read_scripts(b).ok()?.into_values())
                .map(|s| (s.id, s.name))
                .collect(),
            layouts: (d.db.layouts.iter())
                .map(|l| (l.id, l.name.clone()))
                .collect(),
            lists: (d.db.value_lists.iter())
                .map(|l| (l.id, l.name.clone()))
                .collect(),
            fonts: fmstore::themes::read_fonts(b).ok()?,
            pictures: ids
                .flatten()
                .filter_map(|id| Some((id, ds.stored_picture(d, id)?)))
                .collect(),
        })
    }

    /// These are the names of `d`: its objects need no change.
    pub fn same_file(&self, d: &Doc) -> bool {
        self.file.0 == d.path && self.file.1 == d.name
    }
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// The entry of `to` called as entry `id` of `from`: the one with the same
/// number first (names of scripts and value lists can repeat). `Err`: the
/// name that `to` has not.
fn find(from: &[(u32, String)], to: &[(u32, String)], id: u32) -> Result<u32, String> {
    let name = from.iter().find(|x| x.0 == id).map(|x| &x.1);
    let name = name.ok_or_else(|| format!("#{id}"))?;
    (to.iter().find(|x| x.0 == id && same(&x.1, name)))
        .or_else(|| to.iter().find(|x| same(&x.1, name)))
        .map(|x| x.0)
        .ok_or_else(|| name.clone())
}

/// One paste: from the names of a file to those of another.
struct Carry<'a> {
    from: &'a Names,
    to: &'a Names,
    /// What the target does not have.
    missing: RefCell<BTreeSet<String>>,
}

impl Carry<'_> {
    fn found<T>(&self, r: Result<T, String>) -> Option<T> {
        r.map_err(|n| self.missing.borrow_mut().insert(n)).ok()
    }

    fn occurrence(&self, id: u32) -> Option<u32> {
        use fmp12::calc::Resolve as _;
        let (a, b) = (&self.from.fields, &self.to.fields);
        self.found(find(&a.occurrences(), &b.occurrences(), id))
    }

    fn field_of(&self, to: u32, field: u32) -> Option<(u32, u32)> {
        use fmp12::calc::Resolve as _;
        let (a, b) = (&self.from.fields, &self.to.fields);
        let occ = self.occurrence(to)?;
        let f = find(&a.fields(to), &b.fields(occ), field)
            .map_err(|n| format!("{}::{n}", a.occurrence(to).unwrap_or_default()));
        Some((occ, self.found(f)?))
    }

    /// A stored formula; one naming what is missing, as a comment. So is a
    /// renumbered one whose executable form cannot be derived (a plug-in's
    /// function): no file has that form, and the save would be refused.
    fn tokens(&self, t: &[u8]) -> Vec<u8> {
        let function = |id| {
            let list = |n: &FileNames| -> List {
                let f = n.custom_functions.iter();
                f.map(|f| (f.0, f.1.clone())).collect()
            };
            self.found(find(&list(&self.from.fields), &list(&self.to.fields), id))
        };
        if let Some(new) = fmp12::calc::renumber(t, &|o, f| self.field_of(o, f), &function)
            && (new == t || fmp12::calc::compiled(&new).is_ok())
        {
            return new;
        }
        let mut text = script::xmlcopy::calc_text(t, &self.from.fields)
            .replace("*/", "* /")
            .replace("/*", "/ *");
        // No text to keep (a plug-in's function): the message says so.
        if text.is_empty() {
            text.push('?');
            self.missing.borrow_mut().insert(text.clone());
        }
        // Not to open a comment with the `*/` that follows.
        if text.ends_with('/') {
            text.push(' ');
        }
        let comment = |s: &str| fmp12::calc::compile(&format!("/*{s}*/"), 0, &self.to.fields);
        // Too long for a comment (32,767 units): `?`, never `t` itself,
        // whose numbers are the other file's.
        (comment(&text).or_else(|_| comment("?"))).map_or_else(|_| Vec::new(), |c| c.tokens)
    }

    /// `o`'s merge fields; its style runs follow the text.
    fn merge_fields(&self, o: &mut LayoutObject) {
        use fmp12::layouts::{merge_ref, merge_ref_text};
        let mut at = 0;
        while let Some(t) = o.text.as_deref()
            && let Some(a) = t[at..].find("<<").map(|a| at + a + 2)
            && let Some(b) = t[a..].find(">>").map(|b| a + b)
        {
            let inner = &t[a..b];
            let Some((to, f)) = merge_ref(inner) else {
                at = a;
                continue;
            };
            let qualified = inner == merge_ref_text(to, f, true);
            let new = match self.field_of(to, f) {
                Some((to, f)) => merge_ref_text(to, f, qualified),
                None => {
                    let n = &self.from.fields;
                    let name = |n: Option<String>| n.unwrap_or_else(|| "?".into());
                    format!("{}::{}", name(n.occurrence(to)), name(n.field(to, f)))
                }
            };
            let text = format!("{}{new}{}", &t[..a], &t[b..]);
            at = a + new.len();
            crate::design::retype(o, text);
        }
    }

    /// An object style: its fonts, and its named style when the target
    /// layout's theme has it (else the theme's default, 🔸).
    fn style(&self, raw: &[u8], fonts: &BTreeMap<u16, u16>, names: &BTreeSet<String>) -> Vec<u8> {
        let st = ObjectStyle::parse(raw);
        let mut out = raw.to_vec();
        for (&(element, state), props) in &st.local {
            if let Some(Value::Enum(f)) = props.get(&prop::FONT_FAMILY) {
                let new = u16::try_from(*f).ok().and_then(|f| fonts.get(&f));
                let new = new.map(|f| Value::Enum(i64::from(*f)));
                out = theme::with_local_prop(&out, element, state, prop::FONT_FAMILY, new.as_ref());
            }
        }
        if !st.name.is_empty() && !names.contains(&st.name) {
            out = theme::with_style_name(&out, "", "");
        }
        out
    }

    /// `o` in the target file; false when it cannot be there.
    fn object(&self, o: &mut LayoutObject) -> bool {
        // An occurrence is stored as `0x104000 | id`.
        let occ = |old: u64, new: u32| old & !0xFFF | u64::from(new);
        if let Some((to, f, _)) = &mut o.field {
            let Some((t, n)) = self.field_of((*to & 0xFFF) as u32, *f as u32) else {
                return false;
            };
            (*to, *f) = (occ(*to, t), u64::from(n));
        }
        if let Some((to, ..)) = &mut o.portal {
            let Some(t) = self.occurrence((*to & 0xFFF) as u32) else {
                return false;
            };
            *to = occ(*to, t);
        }
        o.portal_sort.retain_mut(|k| {
            use fmp12::scripts::SortOrder;
            k.summary = k.summary.and_then(|(to, f)| self.field_of(to, f));
            // A key whose value list is missing is left out, as one whose
            // field is.
            if let SortOrder::Custom(v) | SortOrder::CustomReversed(v) = &mut k.order {
                match self.value_list(*v) {
                    Some(new) => *v = new,
                    None => return false,
                }
            }
            let new = self.field_of(k.to, k.field);
            new.map(|f| (k.to, k.field) = f).is_some()
        });
        let calcs = [
            &mut o.label,
            &mut o.portal_filter,
            &mut o.tooltip,
            &mut o.acc_title,
            &mut o.acc_help,
            &mut o.placeholder,
            &mut o.entry_calc,
            &mut o.hide,
            &mut o.url,
        ];
        let conditions = o.conditions.iter_mut().filter_map(|c| c.calc.as_mut());
        (calcs.into_iter().flatten())
            .chain(conditions)
            .chain(&mut o.text_calcs)
            .for_each(|c| *c = self.tokens(c));
        self.merge_fields(o);
        o.value_list =
            (o.value_list).and_then(|v| self.found(find(&self.from.lists, &self.to.lists, v)));
        if let Some(s) = o.button.take() {
            o.button_raw = None;
            o.button = s.renumbered(self);
            if o.button.is_none() {
                let name = s.name().unwrap_or("?").to_string();
                self.missing.borrow_mut().insert(name);
            }
        }
        o.triggers.retain_mut(|t| {
            if let Some(p) = &mut t.parameter {
                *p = self.calc(p);
            }
            self.script(t.script).map(|s| t.script = s).is_some()
        });
        if let Some(c) = &mut o.chart {
            for (_, c) in &mut c.calcs {
                c.source = self.tokens(&c.source);
                if let Ok(x) = fmp12::calc::compiled(&c.source) {
                    c.exec = x;
                }
            }
            let sort_kept = c.settings.as_mut().is_none_or(|s| {
                let table = s.related_table();
                let old = s.related_sort().unwrap_or_default();
                let id = |o: u32| o & 0xFFF;
                let mut sort = old.clone();
                sort.retain_mut(|k| {
                    let new = self.field_of(id(k.occ), k.field).filter(|_| {
                        // By a summary field or a value list: left out.
                        k.summary.is_none() && k.value_list.is_none()
                    });
                    new.map(|(t, f)| (k.occ, k.field) = (k.occ & !0xFFF | t, f))
                        .is_some()
                });
                if let Some(t) = table {
                    let new = self.occurrence(id(t)).map(|n| t & !0xFFF | n);
                    let _ = s.set_related_table(new);
                }
                let _ = s.set_related_sort(&sort);
                sort == old
            });
            if !sort_kept {
                c.sort_index = None;
            }
        }
        true
    }
}

impl Renumber for Carry<'_> {
    fn calc(&self, c: &Calc) -> Calc {
        Calc(self.tokens(&c.0))
    }
    fn field(&self, f: FieldRef) -> Option<FieldRef> {
        let (to, field) = self.field_of(f.to, f.field)?;
        Some(FieldRef { to, field, ..f })
    }
    fn script(&self, id: u32) -> Option<u32> {
        self.found(find(&self.from.scripts, &self.to.scripts, id))
    }
    fn layout(&self, id: u32) -> Option<u32> {
        self.found(find(&self.from.layouts, &self.to.layouts, id))
    }
    fn value_list(&self, id: u32) -> Option<u32> {
        self.found(find(&self.from.lists, &self.to.lists, id))
    }
}

/// What the layouts and scripts of `before` but `own` (« Layout » or
/// « Script », and the id) name that `after`, the same file with less in
/// it, has no more: « Layout L: name » lines. So for the file's options.
pub fn uses(
    before: &fmp12::File,
    after: &fmp12::File,
    own: &dyn Fn(&str, u32) -> bool,
) -> Result<Vec<String>, fmp12::Error> {
    // Marks a name of `before` whose item is gone: another item can have it.
    const GONE: char = '\u{200B}';
    let layouts = fmp12::layouts::layouts(before)?;
    let names = |f: &fmp12::File| -> Result<Names, fmp12::Error> {
        let b = f.bytes();
        let scripts = fmp12::scripts::scripts(f)?.into_iter();
        let lists = fmstore::valuelists::read_value_lists(b)?.into_values();
        let layouts = fmp12::layouts::layouts(f)?.into_iter();
        Ok(Names {
            file: (None, String::new()),
            fields: FileNames::load(f)?,
            scripts: scripts.map(|s| (s.id, s.name)).collect(),
            layouts: layouts.map(|l| (l.id, l.name)).collect(),
            lists: lists.map(|l| (l.id, l.name)).collect(),
            fonts: BTreeMap::new(),
            pictures: BTreeMap::new(),
        })
    };
    let (mut from, to) = (names(before)?, names(after)?);
    for (a, b) in [
        (&mut from.scripts, &to.scripts),
        (&mut from.layouts, &to.layouts),
    ] {
        for x in a.iter_mut().filter(|x| b.iter().all(|y| y.0 != x.0)) {
            x.1.push(GONE);
        }
    }
    // What the file had not before either does not count.
    let lost = |f: &dyn Fn(&Carry)| -> BTreeSet<String> {
        let run = |to| {
            let c = Carry {
                from: &from,
                to,
                missing: RefCell::default(),
            };
            f(&c);
            c.missing.into_inner()
        };
        &run(&to) - &run(&from)
    };
    let triggers = fmp12::triggers::triggers(before)?;
    let fired = |c: &Carry, ts: &[fmp12::triggers::Trigger]| {
        for t in ts {
            c.script(t.script);
            t.parameter.iter().for_each(|p| drop(c.calc(p)));
        }
    };
    let mut out = vec![];
    let mut say = |what: &str, names: BTreeSet<String>| {
        let names = names.iter().map(|n| n.trim_end_matches(GONE));
        out.extend(names.map(|n| format!("{what}: {n}")));
    };
    for l in layouts.iter().filter(|l| !own("Layout", l.id)) {
        let found = lost(&|c| {
            // Folders have none.
            if l.table_occurrence != 0 {
                c.occurrence((l.table_occurrence & 0xFFF) as u32);
            }
            for o in &l.objects {
                c.object(&mut o.clone());
            }
            let on = (triggers.objects.iter()).filter(|t| t.0.0 == l.id);
            on.map(|t| t.1)
                .chain(triggers.layouts.get(&l.id))
                .for_each(|t| fired(c, t));
        });
        say(&format!("{} {}", crate::i18n::tr("Layout"), l.name), found);
    }
    for s in fmp12::scripts::scripts(before)? {
        if !own("Script", s.id) {
            let found = lost(&|c| {
                for step in &s.steps {
                    step.renumbered(c);
                }
            });
            say(&format!("Script {}", s.name), found);
        }
    }
    let found = lost(&|c| {
        fired(c, &triggers.file);
        triggers.open_layout.map(|l| c.layout(l));
    });
    say(
        crate::addons_ui::l("Options de fichier", "File Options"),
        found,
    );
    Ok(out)
}

/// The fonts `o` names, in its style, its conditions and its text runs.
fn fonts_of(o: &LayoutObject) -> BTreeSet<u16> {
    let conditions = o
        .conditions
        .iter()
        .filter_map(|c| condition_style(&c.format));
    let mut out = BTreeSet::new();
    for raw in std::iter::once(o.style_raw.clone()).chain(conditions) {
        for p in ObjectStyle::parse(&raw).local.values() {
            if let Some(Value::Enum(f)) = p.get(&prop::FONT_FAMILY) {
                out.extend(u16::try_from(*f));
            }
        }
    }
    out.extend(crate::design::run_fonts(o));
    out
}

/// A condition's object style (its effects' field 2).
fn condition_style(format: &[u8]) -> Option<Vec<u8>> {
    MsgBuf::parse(format)?.bytes(2).map(<[u8]>::to_vec)
}

/// `objs`, copied in the file `from` names, as `d`'s layout `ds` can have
/// them; `d` gets the fonts it lacks, `ds` the pictures. Returns them with
/// the names of what `d` has not.
pub fn carry(
    mut objs: Vec<LayoutObject>,
    from: &Names,
    ds: &mut Designer,
    d: &mut Doc,
) -> Option<(Vec<LayoutObject>, Vec<String>)> {
    let to = Names::of(d, ds, &[])?;
    let c = Carry {
        from,
        to: &to,
        missing: Default::default(),
    };
    let mut gone = BTreeSet::new();
    for o in &mut objs {
        if !c.object(o) {
            gone.insert(o.id);
        }
    }
    // What a portal left out held goes with it.
    loop {
        let n = gone.len();
        let inside = |o: &&LayoutObject| o.parent.is_some_and(|p| gone.contains(&p));
        let more: Vec<u64> = objs.iter().filter(inside).map(|o| o.id).collect();
        gone.extend(more);
        if gone.len() == n {
            break;
        }
    }
    objs.retain(|o| !gone.contains(&o.id));
    let fonts: BTreeSet<u16> = objs.iter().flat_map(fonts_of).collect();
    let fonts: BTreeMap<u16, u16> = fonts
        .into_iter()
        .filter_map(|id| {
            let f = from.fonts.get(&id)?;
            Some((id, ds.ensure_font(d, &f.name, f.face.as_deref())?))
        })
        .collect();
    let styles: BTreeSet<String> = theme::of_layout(&d.db.themes, &ds.layout)
        .map(|t| t.styles.keys().map(|k| k.1.clone()).collect())
        .unwrap_or_default();
    let mut pictures = BTreeMap::new();
    let mut picture = |ds: &mut Designer, id: u32| -> Option<u32> {
        if let Some(new) = pictures.get(&id) {
            return Some(*new);
        }
        let new = ds.add_picture(d, from.pictures.get(&id)?);
        pictures.insert(id, new);
        Some(new)
    };
    for o in &mut objs {
        o.style_raw = c.style(&o.style_raw, &fonts, &styles);
        for x in &mut o.conditions {
            let (Some(s), Some(mut m)) = (condition_style(&x.format), MsgBuf::parse(&x.format))
            else {
                continue;
            };
            m.set(2, Field::Bytes(c.style(&s, &fonts, &styles)));
            x.format = m.encode();
        }
        crate::design::set_run_fonts(o, &fonts);
        o.picture = o.picture.and_then(|id| picture(ds, id));
        o.icon = o.icon.and_then(|i| {
            let picture = picture(ds, i.picture)?;
            Some(fmp12::layouts::Icon { picture, ..i })
        });
    }
    Some((objs, c.missing.into_inner().into_iter().collect()))
}
