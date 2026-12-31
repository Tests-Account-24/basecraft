//! Random Layout mode edits (group, ungroup, drag into and out of
//! containers, delete, add, arrange, Specify Field), saved and read back
//! after each few: the file holds the layout as edited, and its lists and
//! indexes agree with it (LAY-02 §2.1, §2.6, §2.8, §2.10, LAY-14 §2.3).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use fmp12::File;
use fmp12::layouts::{Bounds, Layout, LayoutObject, anchor, kind, layouts};
use fmp12::save::save_layouts;

/// xorshift: the same run every time.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn pick(&mut self, v: &[u64]) -> Option<u64> {
        (!v.is_empty()).then(|| v[self.below(v.len())])
    }
}

const GROUP: u64 = 8;

fn shifted(b: &Bounds, y: f64, x: f64) -> Bounds {
    Bounds {
        top: b.top + y,
        left: b.left + x,
        bottom: b.bottom + y,
        right: b.right + x,
    }
}

struct Model {
    l: Layout,
    last: u64,
}

impl Model {
    fn get(&self, id: u64) -> &LayoutObject {
        self.l.objects.iter().find(|o| o.id == id).unwrap()
    }
    fn at(&mut self, id: u64) -> &mut LayoutObject {
        self.l.objects.iter_mut().find(|o| o.id == id).unwrap()
    }
    fn above(&self, id: u64) -> Vec<u64> {
        std::iter::successors(self.get(id).parent, |p| self.get(*p).parent).collect()
    }
    fn corner(&self, id: Option<u64>) -> (f64, f64) {
        id.map_or((0.0, 0.0), |id| {
            let (b, up) = (&self.get(id).bounds, self.corner(self.get(id).parent));
            (up.0 + b.top, up.1 + b.left)
        })
    }
    fn of(&self, kinds: &[u64]) -> Vec<u64> {
        let of = self.l.objects.iter().filter(|o| kinds.contains(&o.kind));
        of.map(|o| o.id).collect()
    }
    fn in_portal(&self, id: u64) -> bool {
        let mut up = self.above(id).into_iter();
        up.any(|p| self.get(p).kind == kind::PORTAL)
    }
    /// To `parent`, at the same place on the layout.
    fn reparent(&mut self, id: u64, parent: Option<u64>) {
        let (was, to) = (self.corner(self.get(id).parent), self.corner(parent));
        let o = self.at(id);
        o.bounds = shifted(&o.bounds, was.0 - to.0, was.1 - to.1);
        o.parent = parent;
    }
    fn remove(&mut self, id: u64) {
        let gone: BTreeSet<u64> = (self.l.objects.iter().map(|o| o.id))
            .filter(|o| *o == id || self.above(*o).contains(&id))
            .collect();
        self.l.objects.retain(|o| !gone.contains(&o.id));
    }
    fn add(&mut self, rng: &mut Rng, kind: u64, parent: Option<u64>, size: (f64, f64)) -> u64 {
        self.last += 1;
        let (top, left) = (rng.below(300) as f64, rng.below(300) as f64);
        let place = rng.below(self.l.objects.len() + 1);
        let class = [61, 70][usize::from(kind != kind::FIELD)];
        let to = self.l.table_occurrence;
        self.l.objects.insert(
            place,
            LayoutObject {
                id: self.last,
                kind,
                parent,
                options: [anchor::LEFT | anchor::TOP, 0][rng.below(2)],
                bounds: Bounds {
                    top,
                    left,
                    bottom: top + size.0,
                    right: left + size.1,
                },
                field: (kind == kind::FIELD).then_some((to, 1 + rng.below(4) as u64, 1)),
                repetitions: u64::from(kind == kind::FIELD) * (1 + rng.below(3) as u64),
                portal: (kind == kind::PORTAL).then_some((to, 2, 1)),
                text: (kind == kind::TEXT).then(|| format!("text {}", self.last)),
                name: [String::new(), format!("n{}", self.last)][rng.below(2)].clone(),
                style_raw: fmp12::theme::with_object_type(&[], class),
                ..Default::default()
            },
        );
        self.last
    }
    /// The containers `id` may go into; the top level first.
    fn homes(&self, id: Option<u64>) -> Vec<Option<u64>> {
        let ok = |p: &u64| {
            id.is_none_or(|id| {
                let portal = self.get(*p).kind == kind::PORTAL || self.in_portal(*p);
                let holds = |o: &LayoutObject| {
                    [kind::PORTAL, kind::TAB_CONTROL].contains(&o.kind)
                        && (o.id == id || self.above(o.id).contains(&id))
                };
                *p != id
                    && !self.above(*p).contains(&id)
                    && !(portal && self.l.objects.iter().any(holds))
            })
        };
        let homes = self.of(&[kind::PORTAL, kind::TAB_PANEL, GROUP]);
        std::iter::once(None)
            .chain(homes.into_iter().filter(ok).map(Some))
            .collect()
    }
    fn step(&mut self, rng: &mut Rng) {
        let free: Vec<u64> = (self.l.objects.iter())
            .filter(|o| o.kind != kind::TAB_PANEL)
            .map(|o| o.id)
            .collect();
        match rng.below(10) {
            0 | 1 => {
                let homes = self.homes(None);
                let home = homes[rng.below(homes.len())];
                let kind = [kind::FIELD, kind::FIELD, kind::TEXT][rng.below(3)];
                self.add(rng, kind, home, (20.0, 90.0));
            }
            2 if self.l.objects.len() < 40 => {
                if rng.below(2) == 0 {
                    self.add(rng, kind::PORTAL, None, (100.0, 200.0));
                } else {
                    let c = self.add(rng, kind::TAB_CONTROL, None, (150.0, 250.0));
                    let n = 2 + rng.below(3);
                    let panels: Vec<u64> = (0..n)
                        .map(|_| self.add(rng, kind::TAB_PANEL, Some(c), (0.0, 0.0)))
                        .collect();
                    // Added at random places: the tabs follow the list.
                    let listed = self.of(&[kind::TAB_PANEL]);
                    let listed = listed.into_iter().filter(|p| panels.contains(p));
                    for (i, p) in listed.enumerate() {
                        let o = self.at(p);
                        o.tab = Some((i as u32 * 60, 60));
                        o.text = Some(format!("tab {p}"));
                        o.name = String::new();
                        o.bounds = Bounds {
                            top: 0.0,
                            left: 0.0,
                            bottom: 150.0,
                            right: 250.0,
                        };
                    }
                    self.at(c).active_child = rng.pick(&panels);
                }
            }
            3 => {
                // Group siblings.
                let Some(a) = rng.pick(&free) else { return };
                let parent = self.get(a).parent;
                let mut with: Vec<u64> = free;
                with.retain(|o| self.get(*o).parent == parent && (*o == a || rng.below(3) == 0));
                let g = self.add(rng, GROUP, parent, (200.0, 200.0));
                for o in with {
                    self.reparent(o, Some(g));
                }
            }
            4 => {
                let Some(g) = rng.pick(&self.of(&[GROUP])) else {
                    return;
                };
                let parent = self.get(g).parent;
                for o in free.into_iter().filter(|o| *o != g) {
                    if self.get(o).parent == Some(g) {
                        self.reparent(o, parent);
                    }
                }
                self.l.objects.retain(|o| o.id != g);
            }
            5 | 6 => {
                let Some(o) = rng.pick(&free) else { return };
                let homes = self.homes(Some(o));
                self.reparent(o, homes[rng.below(homes.len())]);
                let (y, x) = (rng.below(40) as f64, rng.below(40) as f64);
                let o = self.at(o);
                o.bounds = shifted(&o.bounds, y - 20.0, x - 20.0);
            }
            7 if rng.below(2) == 0 => {
                if let Some(o) = rng.pick(&free) {
                    self.remove(o);
                }
            }
            8 => {
                // Arrange, or Specify Field.
                let n = self.l.objects.len();
                if n > 1 {
                    let (a, b) = (rng.below(n), rng.below(n));
                    let panel = |i: usize| self.l.objects[i].kind == kind::TAB_PANEL;
                    if !panel(a) && !panel(b) {
                        self.l.objects.swap(a, b);
                    }
                }
                if let Some(f) = rng.pick(&self.of(&[kind::FIELD])) {
                    self.at(f).field.as_mut().unwrap().1 = 1 + rng.below(4) as u64;
                    self.at(f).repetitions = 1 + rng.below(3) as u64;
                }
            }
            _ => {
                if let Some(t) = rng.pick(&self.of(&[kind::TAB_CONTROL])) {
                    let panels = self.of(&[kind::TAB_PANEL]);
                    let own = panels
                        .into_iter()
                        .filter(|p| self.get(*p).parent == Some(t));
                    let own: Vec<u64> = own.collect();
                    self.at(t).active_child = rng.pick(&own);
                }
            }
        }
    }
    /// Asserts that `file` holds this layout.
    fn check(&self, file: &File, who: &str) {
        let read = layouts(file).unwrap();
        let read = read.iter().find(|l| l.id == self.l.id).unwrap();
        type Seen<'a> = (u64, Option<u64>, [i64; 4], &'a str, Option<&'a str>);
        let seen = |l: &'_ Layout| -> BTreeMap<u64, String> {
            let one = |o: &LayoutObject| {
                let b = &o.bounds;
                let b = [b.top, b.left, b.bottom, b.right].map(|v| (v * 100.0).round() as i64);
                let main: Seen = (o.kind, o.parent, b, &o.name, o.text.as_deref());
                let front = o.active_child.filter(|_| o.kind == kind::TAB_CONTROL);
                let options = o.options & !fmstore::layouts::IN_PORTAL;
                format!(
                    "{main:?} {:?} {} {front:?} {options:x}",
                    o.field, o.repetitions
                )
            };
            l.objects.iter().map(|o| (o.id, one(o))).collect()
        };
        assert_eq!(seen(read), seen(&self.l), "{who}");
        // Siblings in their order.
        let order = |l: &Layout| {
            let mut m: BTreeMap<Option<u64>, Vec<u64>> = BTreeMap::new();
            for o in &l.objects {
                m.entry(o.parent).or_default().push(o.id);
            }
            m
        };
        assert_eq!(order(read), order(&self.l), "{who}");

        let l = self.l.id;
        let objs = fmstore::layouts::read_objects(file.bytes(), l).unwrap();
        for o in &objs.objects {
            let portal = self.get(u64::from(o.id)).parent;
            let portal = portal.is_some_and(|p| self.get(p).kind == kind::PORTAL);
            let bit = o.flags & fmstore::layouts::IN_PORTAL != 0;
            assert_eq!(bit, portal, "{who}: {}", o.id);
        }
        let front: Vec<u64> = order(&self.l).remove(&None).unwrap_or_default();
        let stacked: Vec<u64> = objs.stacking.iter().rev().map(|i| u64::from(*i)).collect();
        assert_eq!(stacked, front, "{who}");
        let store = fmstore::layouts::read_layouts(file.bytes()).unwrap()[&l].clone();
        let listed = store.parts.iter().flatten().flat_map(|p| p.objects.clone());
        let mut listed: Vec<u64> = listed.map(u64::from).collect();
        let mut top = front;
        listed.sort_unstable();
        top.sort_unstable();
        assert_eq!(listed, top, "{who}");

        let fields = self.of(&[kind::FIELD]);
        let mut tabs: Vec<u64> = objs.tab_order.iter().map(|i| u64::from(*i)).collect();
        tabs.sort_unstable();
        let mut sorted = fields.clone();
        sorted.sort_unstable();
        assert_eq!(tabs, sorted, "{who}");
        let index = objs.field_index.iter().filter(|e| e.field != 0);
        let index: BTreeSet<(u64, u64)> = index
            .map(|e| (u64::from(e.object), u64::from(e.field)))
            .collect();
        let shown = |id: &u64| (*id, self.get(*id).field.unwrap().1);
        assert_eq!(index, fields.iter().map(shown).collect(), "{who}");
        let same: BTreeSet<u32> = objs.field_index.iter().map(|e| e.occurrence).collect();
        assert!(same.len() <= 1, "{who}: {same:?}");

        // `0A`.
        let w = |v: f64| (v.round().clamp(0.0, 65535.0) as u16).to_be_bytes();
        let want: BTreeSet<Vec<u8>> = self
            .of(&[kind::FIELD, kind::TAB_CONTROL])
            .into_iter()
            .filter(|id| !self.in_portal(*id))
            .map(|id| {
                let (y, x) = self.corner(Some(id));
                [w(y), w(x), (id as u16 - 1).to_be_bytes()].concat()
            })
            .collect();
        let items = fmstore::tree::scan_items(file.bytes()).unwrap();
        let got = items.iter().map(|(k, _)| &k.full).filter(|p| {
            p.len() == 5 && (&p[0][..], &p[1][..], &p[3][..]) == (&[4][..], &[5][..], &[10][..])
        });
        let got = got.filter(|p| p[2] == [l as u8]);
        assert_eq!(
            got.map(|p| p[4].clone()).collect::<BTreeSet<_>>(),
            want,
            "{who}"
        );
    }
}

#[test]
fn random_edits_are_saved_as_made() {
    let blank = include_bytes!("../assets/blank.fmp12").to_vec();
    let blank = File::from_bytes(blank).unwrap();
    let rounds: u64 = std::env::var("ROUNDS").map_or(12, |r| r.parse().unwrap());
    for seed in 1..=rounds {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut ls = layouts(&blank).unwrap();
        let i = ls.iter().position(|l| !l.parts.is_empty()).unwrap();
        assert!(ls[i].id < 128);
        ls[i].objects.clear();
        ls[i].tab_order.clear();
        ls[i].parts.retain(|p| p.kind == 4);
        (ls[i].parts[0].top, ls[i].parts[0].height) = (0.0, 900.0);
        let mut file = File::from_bytes(save_layouts(&blank, &ls).unwrap()).unwrap();
        let mut m = Model {
            l: layouts(&file).unwrap()[i].clone(),
            last: 1000,
        };
        for round in 0..25 {
            for _ in 0..=rng.below(4) {
                m.step(&mut rng);
            }
            let mut ls = layouts(&file).unwrap();
            // As the app saves: the tab order as last read.
            m.l.tab_order = ls[i].tab_order.clone();
            m.l.parts = ls[i].parts.clone();
            ls[i] = m.l.clone();
            let who = format!("seed {seed}, save {round}");
            let bytes = save_layouts(&file, &ls).unwrap_or_else(|e| panic!("{who}: {e}"));
            assert_eq!(fmstore::update::check_layout(&bytes).unwrap(), [], "{who}");
            file = File::from_bytes(bytes).unwrap();
            m.check(&file, &who);
            // Saved again unchanged: the same layout.
            m.l = layouts(&file).unwrap()[i].clone();
        }
    }
}
