//! LAY-14 v1.4 §2.10: Dynamic Guides, what a dragged box lines up with,
//! where it jumps to and what is drawn meanwhile.

use super::*;

/// An edge or centre this near an alignment jumps onto it.
/// 🔸 Points, not screen pixels (measured at 100 % zoom only).
pub(super) const REACH: f64 = 6.0;
/// A press moved this far (screen pixels) or less is not a drag yet.
/// 🔸 Measured in a straight line.
pub(super) const DRAG_START: f32 = 9.0;
/// Coordinates this close are the same.
const SAME: f64 = 0.01;
const BLUE: Color32 = Color32::from_rgb(30, 56, 246);

/// What the drag moves, by axis (x, y): the near edge (left, top), the
/// centre and the far edge.
pub(super) type Moved = [[bool; 3]; 2];
pub(super) const WHOLE: Moved = [[true; 3]; 2];

/// What handle `h` of a selected object moves.
pub(super) fn handle_moves(h: usize) -> Moved {
    [
        [matches!(h, 0 | 6 | 7), false, matches!(h, 2..=4)],
        [matches!(h, 0..=2), false, matches!(h, 4..=6)],
    ]
}

/// One line drawn, in layout points: `at` across, `from`–`to` along.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Mark {
    pub vertical: bool,
    pub at: f64,
    pub from: f64,
    pub to: f64,
    /// An equal gap's double arrow: where the extension lines of its two
    /// ends start.
    pub feet: Option<[f64; 2]>,
}

/// The near and far edges of `b` on `axis` (0: x, 1: y).
fn span(b: &Bounds, axis: usize) -> (f64, f64) {
    if axis == 0 {
        (b.left, b.right)
    } else {
        (b.top, b.bottom)
    }
}

/// Near edge, centre, far edge.
fn stops(b: &Bounds, axis: usize) -> [f64; 3] {
    let (lo, hi) = span(b, axis);
    [lo, (lo + hi) / 2.0, hi]
}

/// The gaps of `others` that a gap beside `b` could equal: how far `b` is
/// from it, and the arrows of the two gaps.
/// 🔸 Compared: `b`'s nearest neighbour on each side, and the objects next
/// to each other among those that share some of `b`'s width (height).
fn equal_gaps(b: &Bounds, others: &[Bounds], axis: usize) -> Vec<(f64, [Mark; 2])> {
    let ((lo, hi), mid) = (span(b, axis), stops(b, axis)[1]);
    let across = span(b, 1 - axis);
    let mut line: Vec<&Bounds> = others
        .iter()
        .filter(|o| {
            let (s, e) = span(o, 1 - axis);
            let (p, q) = span(o, axis);
            // Not what holds `b` (its portal, its tab control).
            s < across.1 && e > across.0 && !(p <= lo && q >= hi && s <= across.0 && e >= across.1)
        })
        .collect();
    line.sort_by(|x, y| span(x, axis).0.total_cmp(&span(y, axis).0));
    let arrow = |p: &Bounds, q: &Bounds| {
        let feet = [span(p, 1 - axis).1, span(q, 1 - axis).1];
        Mark {
            vertical: axis == 1,
            at: feet[0].max(feet[1]) + 10.0,
            from: span(p, axis).1,
            to: span(q, axis).0,
            feet: Some(feet),
        }
    };
    let before = (line.iter().filter(|o| span(o, axis).1 <= mid))
        .max_by(|x, y| span(x, axis).1.total_cmp(&span(y, axis).1));
    let after = line.iter().find(|o| span(o, axis).0 >= mid);
    let mut out = vec![];
    for w in line.windows(2) {
        let (from, to) = (span(w[0], axis).1, span(w[1], axis).0);
        if to - from < SAME || (from <= mid && mid <= to) {
            continue;
        }
        if let Some(o) = before {
            let by = span(o, axis).1 + (to - from) - lo;
            out.push((by, [arrow(w[0], w[1]), arrow(o, b)]));
        }
        if let Some(o) = after {
            let by = span(o, axis).0 - (to - from) - hi;
            out.push((by, [arrow(w[0], w[1]), arrow(b, o)]));
        }
    }
    out
}

/// §2.10 for box `b` dragged among `others`: the (dx, dy) that put what
/// `moved` names on the nearest alignment or equal gap within `reach` (by
/// axis), and the lines to draw once it is there.
pub(super) fn dynamic_guides(
    b: &Bounds,
    others: &[Bounds],
    moved: Moved,
    reach: [f64; 2],
) -> (f64, f64, Vec<Mark>) {
    let mut by = [0.0; 2];
    for axis in 0..2 {
        let (own, moved) = (stops(b, axis), moved[axis]);
        // 🔸 Equally near: the opposite edge wins (the one case seen), then
        // the same edge or the centre, then an equal gap.
        let mut near: Vec<(f64, u8)> = vec![];
        for o in others {
            let at = stops(o, axis);
            for i in (0..3).filter(|&i| moved[i]) {
                near.push((at[i] - own[i], 1));
                if i != 1 {
                    near.push((at[2 - i] - own[i], 0));
                }
            }
        }
        // 🔸 Equal gaps have the same reach; a resize shows none.
        if moved[1] {
            near.extend(equal_gaps(b, others, axis).iter().map(|g| (g.0, 2)));
        }
        by[axis] = near
            .into_iter()
            .filter(|(d, _)| d.abs() <= reach[axis])
            .min_by(|x, y| x.0.abs().total_cmp(&y.0.abs()).then(x.1.cmp(&y.1)))
            .map_or(0.0, |(d, _)| d);
    }
    let mut b = b.clone();
    let on = |m: bool, d: f64| if m { d } else { 0.0 };
    b.left += on(moved[0][0], by[0]);
    b.right += on(moved[0][2], by[0]);
    b.top += on(moved[1][0], by[1]);
    b.bottom += on(moved[1][2], by[1]);

    let mut marks: Vec<Mark> = vec![];
    for (axis, moved) in moved.iter().enumerate() {
        let own = stops(&b, axis);
        let same = |x: f64, y: f64| (x - y).abs() < SAME;
        let centred = |o: &Bounds| moved[1] && same(stops(o, axis)[1], own[1]);
        for i in (0..3).filter(|&i| moved[i]) {
            let on_line = |o: &&Bounds| {
                let at = stops(o, axis);
                same(at[i], own[i]) || (i != 1 && same(at[2 - i], own[i]))
            };
            let on_line: Vec<&Bounds> = others.iter().filter(on_line).collect();
            // G18: boxes of one size, centred, show the centre line alone.
            if on_line.is_empty() || (i != 1 && on_line.iter().all(|o| centred(o))) {
                continue;
            }
            // 9 pt before the farthest object, 10 pt past the dragged one
            // (🔸 on whichever side each is).
            let (s, e) = span(&b, 1 - axis);
            let ends = on_line.iter().map(|o| span(o, 1 - axis));
            let (from, to) = ends.fold((s - 10.0, e + 10.0), |(f, t), (s, e)| {
                (f.min(s - 9.0), t.max(e + 9.0))
            });
            marks.push(Mark {
                vertical: axis == 0,
                at: own[i],
                from,
                to,
                feet: None,
            });
        }
        if moved[1] {
            let equal = equal_gaps(&b, others, axis);
            marks.extend(
                equal
                    .into_iter()
                    .filter(|g| same(g.0, 0.0))
                    .flat_map(|g| g.1),
            );
        }
    }
    let mut once: Vec<Mark> = vec![];
    for m in marks {
        if !once.contains(&m) {
            once.push(m);
        }
    }
    (by[0], by[1], once)
}

/// The boxes (layout coordinates) of the objects a drag of `ids` can line
/// up with. 🔸 Every object shown but what is dragged and its contents:
/// groups and their members, text objects, a portal around `ids` included;
/// not the group a member is dragged in, whose box is the member's own.
pub(super) fn targets(l: &Layout, fronts: &BTreeMap<u64, u64>, ids: &BTreeSet<u64>) -> Vec<Bounds> {
    let mut own = with_contents(l, ids.iter().copied());
    let dragged = l.objects.iter().filter(|o| ids.contains(&o.id));
    let around: BTreeSet<u64> = dragged.flat_map(|o| ancestors(l, o)).collect();
    let groups = l.objects.iter().filter(|o| o.kind == kind::GROUP);
    own.extend(groups.map(|o| o.id).filter(|id| around.contains(id)));
    l.objects
        .iter()
        .filter(|o| !own.contains(&o.id) && visible(l, fronts, o))
        .filter(|o| !matches!(o.kind, kind::TAB_PANEL | kind::SLIDE_PANEL))
        .map(|o| l.absolute(o))
        .collect()
}

/// The tooltip's lines: the corner of the box while it moves, its size
/// while a handle is dragged; whole points.
pub(super) fn tip(b: &Bounds, resize: bool) -> String {
    let (k, v) = if resize {
        (
            ["w:", "h:"],
            [b.right - b.left, b.bottom - b.top].map(f64::round),
        )
    } else {
        // 🔸 Halves as seen: x 214.5 shows 215, y 357.5 shows 357.
        (["x:", "y:"], [b.left.round(), (b.top - 0.5).ceil()])
    };
    let line = |i: usize| format!("{} {} pt", panes::t(k[i]), v[i] as i64);
    format!("{}\n{}", line(0), line(1))
}

impl Designer {
    /// How far box `b`, already on the grid and the ruler guides, goes on
    /// to an alignment. 🔸 The grid and a ruler guide that hold it win.
    pub(super) fn dynamic_snap(&self, b: &Bounds, others: &[Bounds], moved: Moved) -> (f64, f64) {
        if !self.dynamic_guides || self.snap_grid {
            return (0.0, 0.0);
        }
        let (xs, ys) = self.snap_lines();
        let reach = [(0, xs), (1, ys)].map(|(axis, lines)| {
            let at = stops(b, axis);
            let held = [0, 2]
                .into_iter()
                .any(|i| moved[axis][i] && snap_to(at[i], &lines).is_some());
            if held { 0.0 } else { REACH }
        });
        let (dx, dy, _) = dynamic_guides(b, others, moved, reach);
        (dx, dy)
    }

    /// The guides and the tooltip of the drag under way.
    pub(super) fn paint_drag(&self, ui: &egui::Ui, painter: &egui::Painter, l: &Layout) {
        let (ids, moved) = match &self.drag {
            Some(Drag::Move { .. }) if self.dragging => (self.movable(), WHOLE),
            Some(Drag::Resize { id, handle, .. }) if self.dragging => {
                (BTreeSet::from([*id]), handle_moves(*handle))
            }
            _ => return,
        };
        let dragged = l.objects.iter().filter(|o| ids.contains(&o.id));
        let Some(b) = union(dragged.map(|o| l.absolute(o))) else {
            return;
        };
        let o0 = self.canvas_origin;
        let stroke = Stroke::new(1.0, BLUE);
        let marks = if self.dynamic_guides {
            // What the drag snaps to: nothing on a back tab.
            let others = targets(l, &self.fronts, &(&ids | &self.controls.hidden));
            dynamic_guides(&b, &others, moved, [0.0; 2]).2
        } else {
            vec![]
        };
        for m in marks {
            // A point `along` the mark's line and `at` across it.
            let p = |at: f64, along: f64| {
                let (x, y) = if m.vertical { (at, along) } else { (along, at) };
                o0 + Vec2::new(x as f32, y as f32)
            };
            let line = |a: Pos2, b: Pos2| {
                painter.line_segment([a, b], stroke);
            };
            line(p(m.at, m.from), p(m.at, m.to));
            let Some(feet) = m.feet else { continue };
            for (end, foot, inward) in [(m.from, feet[0], 4.0), (m.to, feet[1], -4.0)] {
                line(p(foot, end), p(m.at + 4.0, end));
                line(p(m.at, end), p(m.at - 3.0, end + inward));
                line(p(m.at, end), p(m.at + 3.0, end + inward));
            }
        }
        // 🔸 The tooltip's look and height; kept inside the view.
        let text = tip(&b, moved != WHOLE);
        let font = egui::FontId::proportional(11.0);
        let g = painter.layout_no_wrap(text.clone(), font, Color32::BLACK);
        let size = g.size() + Vec2::splat(6.0);
        let at = o0 + Vec2::new(b.right as f32 + 8.0, b.top as f32);
        let view = painter.clip_rect();
        let at = at.min(view.max - size).max(view.min);
        let r = Rect::from_min_size(at, size);
        painter.rect_filled(r, 0.0, Color32::WHITE);
        let frame = Stroke::new(1.0, Color32::from_gray(120));
        painter.rect_stroke(r, 0.0, frame, StrokeKind::Inside);
        painter.galley(at + Vec2::splat(3.0), g, Color32::BLACK);
        let r = ui.interact(r, ui.scope_id().with("drag_tip"), egui::Sense::hover());
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tooltip, true, &text));
    }
}
