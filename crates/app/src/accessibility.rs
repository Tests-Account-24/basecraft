//! The Accessibility Inspector's values (APP-13 v1.4 §2.6.2) given to
//! screen readers in Browse and Find mode: an object's label's text, else
//! its title, as its name (never its field's name); its help as its
//! description. Nothing is drawn, and no area takes the pointer.

use eframe::egui::{self, Id, Rect, accesskit};
use fmp12::layouts::{Layout, LayoutObject, kind};

use crate::{Doc, GlobalsEnv, chrome, container, controls, objects};

/// An object drawn whose title, help or label is to be told.
pub struct Spoken<'a> {
    pub o: &'a LayoutObject,
    pub rect: Rect,
    /// Table, occurrence and record its calculations see.
    pub calc: (u32, u32, Option<usize>),
    /// The same for objects out of its portal.
    pub outer: (u32, u32, Option<usize>),
    /// Table and record of its field.
    pub owner: Option<(u32, Option<usize>)>,
    /// Its widget, when [`widgets`] does not know it.
    pub widget: Option<Id>,
}

pub fn speaks(o: &LayoutObject) -> bool {
    o.acc_title.is_some() || o.acc_help.is_some() || o.label_key.is_some()
}

/// What `o`'s drawing names its widgets for record `rec`.
fn widgets(ui: &mut egui::Ui, doc: &Doc, s: &Spoken) -> Vec<Id> {
    let (o, scope) = (s.o, ui.scope_id());
    let mut ids = vec![
        scope.with(("button", o.id, s.calc.2)),
        scope.with(("popover_button", o.id)),
    ];
    ids.extend(s.widget);
    let (Some((to, field, _)), Some((t, rec))) = (o.field, s.owner) else {
        return ids;
    };
    let (to, field) = ((to & 0xFFF) as u32, field as u32);
    ids.push(scope.with(("find", o.id, field)));
    ids.push(crate::controls::pop_button(ids[ids.len() - 1]));
    ids.push(scope.with(("find", o.id, engine::related_key(to, field))));
    let def = doc.db.table(t).and_then(|x| x.field(field));
    let row = crate::row_key(s.outer.2, s.outer.1, s.calc);
    for rep in 1..=def.map_or(1, engine::repetitions) {
        let Some(rec) = rec else { break };
        let edit = crate::field_id(scope, o.id, row, rep);
        ids.extend([edit, edit.with("formatted")]);
        ids.push(crate::controls::pop_button(edit));
        // As in `ui.push_id((o.id, row), …)`.
        ids.push(container::id_in(
            scope.with((o.id, row)),
            (t, rec, field, rep),
        ));
    }
    ids
}

/// The portal `o` is in.
fn portal_of(l: &Layout, o: &LayoutObject) -> Option<u64> {
    let mut up = o.parent;
    while let Some(p) = up.and_then(|id| l.objects.iter().find(|x| x.id == id)) {
        if p.kind == kind::PORTAL {
            return Some(p.id);
        }
        up = p.parent;
    }
    None
}

/// Tells screen readers about `s`, once every widget is drawn. `words`:
/// what a text object shows for an occurrence and record.
#[allow(clippy::too_many_arguments)]
pub fn speak(
    ui: &mut egui::Ui,
    doc: &Doc,
    layout: &Layout,
    s: &Spoken,
    find: bool,
    globals: &crate::Globals,
    found: engine::FoundSet,
    words: &dyn Fn(&LayoutObject, u32, Option<usize>) -> String,
) {
    let o = s.o;
    let context = |(t, to, rec): (u32, u32, Option<usize>)| {
        // In Find mode no record is behind the request (LAY-05 v1.2).
        (t, to, rec.filter(|_| !find))
    };
    let (t, to, rec) = context(s.calc);
    // A field the layout conceals is not told through a formula.
    // ponytail: fields named in the formula itself; not one read by a
    // calculation field it names, nor by GetField.
    let tells = |calc: &[u8]| {
        let base = |to: u32| doc.db.table_of(to).map(|t| t.id);
        fmp12::calc::fields(calc).is_ok_and(|named| {
            !(layout.objects.iter().filter(|x| controls::concealed(x)))
                .filter_map(|x| x.field)
                .any(|(xt, xf, _)| {
                    let x = (base((xt & 0xFFF) as u32), xf as u32);
                    named.iter().any(|&(to, f)| (base(to), f) == x)
                })
        })
    };
    let eval = |calc: &Option<Vec<u8>>| {
        let calc = calc.as_ref().filter(|c| tells(c))?;
        let mut env = GlobalsEnv(globals, Some(&layout.name));
        let scope = engine::Scope {
            found: (t == found.table).then_some(found),
            self_value: None,
        };
        let v = (doc.db).eval_tokens_scoped(calc, t, to, rec, &scope, Some(&mut env));
        Some(v.ok()?.to_text()).filter(|s| !s.trim().is_empty())
    };
    let label = || {
        let l = layout.objects.iter().find(|x| Some(x.id) == o.label_key)?;
        let same = portal_of(layout, l) == portal_of(layout, o);
        let (t, to, rec) = context(if same { s.calc } else { s.outer });
        let c = objects::context(t, to, rec, (t == found.table).then_some(found));
        let hidden = if find {
            objects::hidden_in_find(&doc.db, layout, l, c)
        } else {
            // Or with what holds it.
            let up = |x: &&LayoutObject| layout.objects.iter().find(|p| Some(p.id) == x.parent);
            std::iter::successors(Some(l), up).any(|x| print::objects::hidden(&doc.db, x, c))
        };
        let text = (!hidden).then(|| words(l, to, rec))?;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        Some(text).filter(|s| !s.is_empty())
    };
    let name = label().or_else(|| eval(&o.acc_title));
    let help = eval(&o.acc_help);
    if name.is_none() && help.is_none() {
        return;
    }
    let ctx = ui.ctx().clone();
    let mut ids = widgets(ui, doc, s);
    ids.retain(|id| ctx.has_accesskit_node(*id));
    let own = chrome::object_id(ui, o, s.rect);
    // Without a widget, its own node ([`chrome::object_node`]'s): a group,
    // as AccessKit leaves a generic container out of what is told.
    let alone = ids.is_empty();
    let made = alone && !ctx.has_accesskit_node(own);
    if alone {
        ids.push(own);
    }
    for id in ids {
        ctx.accesskit_node_builder(id, |n| {
            // (A text without a name of its own stays a text.)
            if alone && (made || name.is_some() || o.kind != kind::TEXT) {
                n.set_role(accesskit::Role::Group);
            }
            if alone && o.kind == kind::FIELD {
                n.clear_label();
            }
            if made {
                n.set_bounds(accesskit::Rect {
                    x0: s.rect.min.x.into(),
                    y0: s.rect.min.y.into(),
                    x1: s.rect.max.x.into(),
                    y1: s.rect.max.y.into(),
                });
            }
            if let Some(name) = &name {
                n.set_label(name.as_str());
            }
            if let Some(help) = &help {
                n.set_description(help.as_str());
            }
        });
    }
}
