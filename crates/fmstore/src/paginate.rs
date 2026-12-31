//! PRN-01 v1.2–1.4: a list report split into pages (preview and print).
//!
//! [`paginate`] stacks the parts from the top of the printable area: on
//! each page the header (page 1: the title header in its place when the
//! layout has one, v1.3 §2.6), then on page 1 the leading grand summary
//! once; then, in found-set order, each record's leading sub-summaries
//! (at a group's first record, only when the found set is sorted by their
//! field), its body, and its trailing sub-summaries (at a group's last
//! record); after the last record, the trailing grand summary once
//! (§2.4–2.6). Several leading sub-summaries print in sort order, not
//! layout order (v1.3); several trailing ones in reverse sort order, the
//! innermost first (v1.4 §2.7). A part is placed only when it fits
//! entirely above the footer (or the bottom of the printable area); it
//! may end exactly on that limit. A part that does not fit starts the
//! next page, after its header, unless it may break (below). The leading
//! sub-summary right before a body goes there too when the body doesn't fit
//! under it, even a body that may break, unless nothing is printed above the
//! sub-summary or it may break itself (v1.5 PR11). The footer
//! sits at the bottom of every page (page 1: the title footer in its
//! place, even an empty one).
//!
//! Part options (field 2, v1.3 §2.6):
//! - « Saut de page avant chaque occurrence »: a new page for each
//!   occurrence of the part, whatever its kind, unless nothing but the
//!   header is on the page yet;
//! - « Saut de page après *n* occurrence(s) »: after every *n*-th
//!   occurrence of the part, counted through the whole report, the next
//!   part starts a new page. The trailing grand summary doesn't: it stays
//!   on the last page. A part with both options breaks before only;
//! - « N° de page initial après chaque occurrence »: the page after a page
//!   holding an occurrence of the part is printed as page 1
//!   ([`Page::printed`]), and so is the page that the part starts with its
//!   own « Saut de page avant »;
//! - « Autoriser le chevauchement sur deux pages » (64, v1.4 §2.7): a
//!   part that does not fit is cut at the limit and continues at the top
//!   of the next page, after its header ([`PlacedPart::from`]); with
//!   « Ne pas placer le reste sur la page suivante » (256) the rest is not
//!   placed at all. A part with no room left on the page is not cut. Any
//!   part with the option is cut, sub-summaries included (v1.5 PR11; 🔸
//!   grand summaries, never seen cut, are treated the same). Each piece
//!   draws the whole part moved up by [`PlacedPart::from`], clipped to the
//!   piece (v1.6 PR13): an object crossing the cut is drawn on both pages
//!   ([`PlacedPart::meets`]). No text line is split between two pages
//!   (v1.7 PR14): the cut is raised to the top of the highest line that
//!   crosses the limit, across the part's texts ([`paginate_lines`] gives
//!   them); a line is drawn on the page that holds its top, wholly: the
//!   first piece is clipped at the limit ([`PlacedPart::clip`]), not at
//!   the raised cut, and the next piece starts at the raised cut, so the
//!   band between them is drawn on both pages (v1.8 PR17: boxes show
//!   there twice; each text line is written once, on the page holding
//!   its top). 🔸 Lines of different heights follow the same rule.
//! - A part that can never fit (v1.8 PR18), without option 64: it first
//!   moves whole to a new page, then is cut there at the limit as if it
//!   had the option, the rest under the next page's header; nothing is
//!   placed past the limit (🔸 a part taller than the whole printable
//!   area, header included, likewise).
//!
//! **Columns** (LAY-11 §2.2, §4: « Imprimer sur n colonne(s) »,
//! [`PageSetup::columns`], [`PlacedPart::column`]), as FileMaker Pro 26.0.1
//! prints them:
//! - Down first, every part but the headers and footers goes into the
//!   columns, below the last one in its column. A part that doesn't fit, or
//!   that starts a new page by its options, goes to the next column, and to
//!   a new page after the last. None is cut, « Autoriser le chevauchement »
//!   or not, unless it is too tall for any column (🔸 FileMaker prints no
//!   page of such a report).
//! - Across first, the bodies fill rows of cells, and the other parts keep
//!   the page's width, below the lowest cell. A body that starts a new page
//!   doesn't in the first row of a page. One that may break is cut in the
//!   first cell of a row, with nothing beside it.
//!
//! [`report_parts`] maps a layout's parts (LAY-01 v1.4 §2.6) by type.
//! Navigation parts map to [`PartKind::Other`] and are skipped.
//!
//! [`print_objects`] is the object pass for one placed part: « Masquer à
//! l'impression » and « Glisser vers la gauche » (§2.5). [`slide_left`] and
//! [`slide_up`] say where its objects print when they slide, and
//! [`paginate_slid`] takes the parts' heights that this leaves
//! (docs/SLIDING.md).

use std::ops::Range;

use fmfind::sort::FoundSet;
use fmfind::summary::{groups, sort_keys};
use fmfind::{RecordId, Table};

use crate::layouts::{
    Bounds, OBJ_RESIZE_PART, OBJ_SLIDE_DIRECTLY_ABOVE, OBJ_SLIDE_LEFT, OBJ_SLIDE_UP, Object,
    PART_ALLOW_BREAK, PART_BODY, PART_DISCARD_REMAINDER, PART_FOOTER, PART_HEADER,
    PART_LEADING_SUMMARY, PART_PAGE_BREAK_AFTER, PART_PAGE_BREAK_BEFORE, PART_RESTART_PAGE_NUMBERS,
    PART_SUB_SUMMARY_ABOVE, PART_SUB_SUMMARY_BELOW, PART_TITLE_FOOTER, PART_TITLE_HEADER,
    PART_TRAILING_SUMMARY, Part,
};
use crate::scripts::FieldRef;

/// A part as the paginator sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum PartKind {
    /// Type 0: the header of page 1.
    TitleHeader,
    Header,
    /// Type 2: once, after page 1's header.
    LeadingGrandSummary,
    Body,
    /// A sub-summary printed before its group, by this field (type 3).
    LeadingSubSummary(String),
    /// A sub-summary printed after its group, by this field (type 5).
    TrailingSubSummary(String),
    /// The trailing grand summary (type 6).
    GrandSummary,
    Footer,
    /// Type 8: the footer of page 1.
    TitleFooter,
    /// Any other part: not printed.
    Other(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportPart {
    pub kind: PartKind,
    pub height: f64,
    /// Field 2 (module notes).
    pub options: u64,
    /// Field 3: the *n* of « Saut de page après *n* occurrence(s) ».
    pub every: u64,
}

impl ReportPart {
    /// A part without options.
    pub fn new(kind: PartKind, height: f64) -> Self {
        Self {
            kind,
            height,
            options: 0,
            every: 0,
        }
    }

    /// « Saut de page avant chaque occurrence ».
    pub fn page_break_before(&self) -> bool {
        self.options & PART_PAGE_BREAK_BEFORE != 0
    }

    /// « Saut de page après *n* occurrence(s) »: *n*.
    pub fn break_after(&self) -> Option<u64> {
        (self.options & PART_PAGE_BREAK_AFTER != 0 && self.every > 0).then_some(self.every)
    }

    /// « N° de page initial après chaque occurrence ».
    pub fn restarts_page_numbers(&self) -> bool {
        self.options & PART_RESTART_PAGE_NUMBERS != 0
    }

    /// « Autoriser le chevauchement sur deux pages » (v1.4 §2.7).
    pub fn allows_break(&self) -> bool {
        self.options & PART_ALLOW_BREAK != 0
    }

    /// « Ne pas placer le reste sur la page suivante », with 64 (v1.4).
    pub fn discards_remainder(&self) -> bool {
        self.allows_break() && self.options & PART_DISCARD_REMAINDER != 0
    }
}

/// The page and its printable area, in points (y going down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
    /// LAY-11 §2.4: the columns the bodies print in (0 and 1: one).
    pub columns: usize,
    /// *Sens vertical*: down a column first, else across.
    pub down: bool,
    /// The printable area when `margin` does not say it: what the PDF's
    /// pages are clipped to (PRN-02 §2.3).
    pub printable: Option<Bounds>,
}

impl Default for PageSetup {
    /// §2.3–2.4: A4 portrait, 12 points of margin on every side.
    fn default() -> Self {
        Self {
            width: 595.0,
            height: 842.0,
            margin: 12.0,
            columns: 1,
            down: false,
            printable: None,
        }
    }
}

impl PageSetup {
    pub fn top(&self) -> f64 {
        self.margin
    }
    pub fn bottom(&self) -> f64 {
        self.height - self.margin
    }
}

/// What a placed part shows.
#[derive(Debug, Clone, PartialEq)]
pub enum Placed {
    TitleHeader,
    Header,
    /// The leading grand summary (its fields show the found set's first
    /// record, v1.3).
    LeadingGrandSummary,
    Body(RecordId),
    /// A sub-summary by `field`, showing `record`: leading at its group's
    /// first record, trailing at its last (v1.3).
    SubSummary {
        field: String,
        record: RecordId,
        leading: bool,
    },
    GrandSummary,
    Footer,
    TitleFooter,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPart {
    pub placed: Placed,
    /// Its top, from the top of the page.
    pub y: f64,
    /// The height printed: the part's, or a cut piece's (v1.4 §2.7).
    pub height: f64,
    /// Where the piece starts in the part, from its top: 0 unless it is
    /// the rest of a part cut on the page before.
    pub from: f64,
    /// The height of its clip: [`PlacedPart::height`], or down to the
    /// page's limit for a piece whose cut was raised to a line's top
    /// (v1.7 PR14), so that lines above the cut are drawn whole.
    pub clip: f64,
    /// Its column, from 0 ([`PageSetup::columns`]).
    pub column: usize,
}

impl PlacedPart {
    /// Whether an object whose top is `top` points below the top of a
    /// part `part_height` tall prints in this piece (module notes).
    pub fn holds(&self, top: f64, part_height: f64) -> bool {
        let whole = self.from == 0.0 && self.height >= part_height;
        whole || (self.from..self.from + self.height).contains(&top)
    }

    /// Whether an object from `top` to `bottom` (part coordinates)
    /// reaches into this piece.
    pub fn meets(&self, top: f64, bottom: f64, part_height: f64) -> bool {
        self.holds(top, part_height) || (top < self.from + self.height && bottom > self.from)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// From 1, the page's place (`Get ( PageNumber )` in preview).
    pub number: usize,
    /// The number printed on it (`{{NuméroPage}}`): [`Page::number`]
    /// unless « N° de page initial après chaque occurrence » restarted it.
    pub printed: usize,
    pub parts: Vec<PlacedPart>,
}

impl Page {
    /// The records whose body is on this page.
    pub fn records(&self) -> Vec<RecordId> {
        self.parts
            .iter()
            .filter_map(|p| match p.placed {
                Placed::Body(r) => Some(r),
                _ => None,
            })
            .collect()
    }
}

/// A layout's parts, top to bottom, for [`paginate`], by type (LAY-01
/// v1.4 §2.6). `field` names a sub-summary's sort field; a sub-summary
/// without one is [`PartKind::Other`].
pub fn report_parts(parts: &[Part], field: impl Fn(FieldRef) -> Option<String>) -> Vec<ReportPart> {
    parts
        .iter()
        .map(|p| {
            let k = p.kind().unwrap_or(0);
            let sub = || p.sort_field().and_then(&field);
            let kind = match k {
                PART_TITLE_HEADER => PartKind::TitleHeader,
                PART_HEADER => PartKind::Header,
                PART_LEADING_SUMMARY => PartKind::LeadingGrandSummary,
                PART_BODY => PartKind::Body,
                PART_FOOTER => PartKind::Footer,
                PART_TITLE_FOOTER => PartKind::TitleFooter,
                PART_TRAILING_SUMMARY => PartKind::GrandSummary,
                PART_SUB_SUMMARY_ABOVE => {
                    sub().map_or(PartKind::Other(k), PartKind::LeadingSubSummary)
                }
                PART_SUB_SUMMARY_BELOW => {
                    sub().map_or(PartKind::Other(k), PartKind::TrailingSubSummary)
                }
                _ => PartKind::Other(k),
            };
            ReportPart {
                kind,
                height: p.height().unwrap_or(0.0),
                options: p.options(),
                every: p.every(),
            }
        })
        .collect()
}

/// A sub-summary to print, with the found set's groups by its field.
struct Sub<'a> {
    /// Its index in the parts.
    part: usize,
    field: &'a str,
    leading: bool,
    /// Its sort key's position.
    level: usize,
    groups: Vec<Range<usize>>,
}

/// The most pages one part is cut on, and all parts of a report together;
/// then the rest overflows. A damaged file gives heights without end, or no
/// room on a page. A layout is 32 000 points at most.
const MAX_CUTS: usize = 2_000;
const MAX_ALL_CUTS: usize = 1 << 20;

/// The row of cells being filled on the last page, across first.
#[derive(Clone, Copy)]
struct Cells {
    /// Where the next body goes: its column and its top.
    column: usize,
    y: f64,
    /// The end of the lowest body.
    bottom: f64,
}

/// Whether `x` is the header of its page.
fn heads(x: &PlacedPart) -> bool {
    matches!(x.placed, Placed::Header | Placed::TitleHeader)
}

/// The pages being filled.
struct Pages<'a> {
    parts: &'a [ReportPart],
    setup: &'a PageSetup,
    pages: Vec<Page>,
    /// Occurrences placed, by part index.
    count: Vec<u64>,
    /// « Saut de page après *n* »: the next part starts a page, except the
    /// trailing grand summary.
    pending: bool,
    /// The page is full: the rest of its last part was discarded (PR09).
    full: bool,
    /// Pages started inside a part ([`MAX_ALL_CUTS`]).
    cuts: usize,
    /// Pages after which the numbering restarts.
    restart: Vec<bool>,
    /// The column being filled on the last page, down first; else 0.
    column: usize,
    /// `None`: no body in a cell since the last part across the page.
    cells: Option<Cells>,
    /// The text lines of a placed part ([`paginate_lines`]).
    lines: &'a dyn Fn(&Placed) -> Vec<(f64, f64)>,
    /// The height of a placed part that got shorter ([`paginate_slid`]).
    heights: &'a dyn Fn(&Placed) -> Option<f64>,
}

impl Pages<'_> {
    fn part(&self, k: &PartKind) -> Option<usize> {
        self.parts.iter().position(|p| &p.kind == k)
    }

    /// How tall part `i` prints for `placed`.
    fn height(&self, placed: &Placed, i: usize) -> f64 {
        (self.heights)(placed).unwrap_or(self.parts[i].height)
    }

    /// The header of page `n`: page 1 has the title header when there is one.
    fn header(&self, n: usize) -> Option<(Placed, &ReportPart)> {
        let (placed, i) = match self.part(&PartKind::TitleHeader).filter(|_| n == 1) {
            Some(i) => (Placed::TitleHeader, i),
            None => (Placed::Header, self.part(&PartKind::Header)?),
        };
        Some((placed, &self.parts[i]))
    }

    /// The footer of page `n`, likewise.
    fn footer(&self, n: usize) -> Option<(Placed, &ReportPart)> {
        let (placed, i) = match self.part(&PartKind::TitleFooter).filter(|_| n == 1) {
            Some(i) => (Placed::TitleFooter, i),
            None => (Placed::Footer, self.part(&PartKind::Footer)?),
        };
        Some((placed, &self.parts[i]))
    }

    /// Where records stop on page `n`: above its footer.
    fn limit(&self, n: usize) -> f64 {
        self.setup.bottom() - self.footer(n).map_or(0.0, |f| f.1.height)
    }

    fn new_page(&mut self) {
        let number = self.pages.len() + 1;
        let header = self.header(number);
        let restart = header.as_ref().is_some_and(|h| h.1.restarts_page_numbers());
        let parts = header
            .map(|(placed, p)| PlacedPart {
                placed,
                y: self.setup.top(),
                height: p.height,
                from: 0.0,
                clip: p.height,
                column: 0,
            })
            .into_iter()
            .collect();
        self.column = 0;
        self.cells = None;
        self.pages.push(Page {
            number,
            printed: number,
            parts,
        });
        self.restart.push(restart);
    }

    /// Whether the parts fill the columns down first.
    fn down(&self) -> bool {
        self.setup.down && self.setup.columns > 1
    }

    /// Whether what starts a page starts one now, not the next column.
    fn last_column(&self) -> bool {
        !self.down() || self.column + 1 >= self.setup.columns
    }

    fn next_column(&mut self) {
        if self.last_column() {
            self.new_page();
        } else {
            self.column += 1;
        }
    }

    /// Where the next part goes on the last page: below the last one in its
    /// column, or below the lowest of the cells.
    fn next_y(&self) -> f64 {
        let above = |x: &&PlacedPart| x.column == self.column || heads(x);
        let last = self.pages.last().and_then(|p| p.parts.iter().rfind(above));
        let below = last.map_or(self.setup.top(), |p| p.y + p.height);
        self.cells.map_or(below, |c| c.bottom)
    }

    /// Whether the last page holds no part but its header in the column being
    /// filled.
    fn alone(&self) -> bool {
        let other = |x: &PlacedPart| x.column != self.column || heads(x);
        self.pages.last().is_some_and(|p| p.parts.iter().all(other))
    }

    /// Whether page 1 is a title page: its title header and title footer
    /// leave no room, and page 2 has some. FileMaker Pro 26.0.1 then starts
    /// the first part on page 2; it cuts the part where a little room is left.
    fn title_page(&self) -> bool {
        let room =
            |n| self.limit(n) - self.setup.top() - self.header(n).map_or(0.0, |h| h.1.height);
        self.pages.len() == 1 && self.alone() && room(1) <= 0.0 && room(2) > 0.0
    }

    /// Places a body, part `i`, in the next cell across the page.
    fn place_across(&mut self, placed: Placed, i: usize) {
        let h = self.height(&placed, i);
        let header = self.header(self.pages.len());
        let top = self.setup.top() + header.map_or(0.0, |h| h.1.height);
        let first_row = self.cells.map_or(self.next_y(), |c| c.y) <= top;
        if self.breaks(i, first_row) {
            self.new_page();
        }
        let cells = loop {
            let y = self.next_y();
            let c = self.cells.unwrap_or(Cells {
                column: 0,
                y,
                bottom: y,
            });
            let room = self.limit(self.pages.len()) - c.y;
            if h <= room {
                break c;
            }
            let cut = self.parts[i].allows_break() && c.column == 0 && room > 0.0;
            if (cut || self.alone()) && !self.title_page() {
                return self.place(placed, i, 0.0);
            }
            self.new_page();
        };
        if let Some(page) = self.pages.last_mut() {
            page.parts.push(PlacedPart {
                placed,
                y: cells.y,
                height: h,
                from: 0.0,
                clip: h,
                column: cells.column,
            });
        }
        let mut next = Cells {
            column: cells.column + 1,
            bottom: cells.bottom.max(cells.y + h),
            ..cells
        };
        if next.column >= self.setup.columns {
            (next.column, next.y) = (0, next.bottom);
        }
        self.cells = Some(next);
        self.occurred(i);
    }

    /// Counts an occurrence of part `i`, placed on the last page.
    fn occurred(&mut self, i: usize) {
        let p = &self.parts[i];
        self.count[i] += 1;
        if !p.page_break_before()
            && p.break_after()
                .is_some_and(|n| self.count[i].is_multiple_of(n))
        {
            self.pending = true;
        }
        if p.restarts_page_numbers()
            && let Some(r) = self.restart.last_mut()
        {
            *r = true;
        }
    }

    /// Whether part `i` is to start a new page or column: a part broke after
    /// its own occurrence, the page is full, or part `i` breaks before each of
    /// its occurrences and isn't `first` there. A page that the part starts
    /// itself is page 1 if the part restarts the numbers.
    fn breaks(&mut self, i: usize, first: bool) -> bool {
        let after = std::mem::take(&mut self.pending);
        let full = std::mem::take(&mut self.full);
        if after || full {
            return !self.alone();
        }
        let p = &self.parts[i];
        let before = p.page_break_before() && !first;
        if before
            && p.restarts_page_numbers()
            && self.last_column()
            && let Some(r) = self.restart.last_mut()
        {
            *r = true;
        }
        before
    }

    /// Places an occurrence of part `i`, on a new page or column if it is to
    /// start one ([`Self::breaks`]), or if the `next` points that belong under
    /// it don't fit there. A part allowed to break is cut at the limit (v1.4
    /// §2.7), raised to the top of a line crossing it (v1.7).
    fn place(&mut self, placed: Placed, i: usize, next: f64) {
        let p = &self.parts[i];
        let tall = self.height(&placed, i);
        let may_break = p.allows_break() && !self.down();
        if self.breaks(i, self.alone()) {
            self.next_column();
        }
        let mut from = 0.0;
        let mut lines = None;
        for turn in 0.. {
            let Some(page) = self.pages.last() else {
                return;
            };
            if self.title_page() {
                self.new_page();
                continue;
            }
            let alone = self.alone();
            let rest = tall - from;
            let y = self.next_y();
            let room = self.limit(page.number) - y;
            if next > 0.0 && !p.allows_break() && !alone && tall + next > room {
                self.next_column();
                continue;
            }
            // v1.8 PR18: a part that does not fit on a page holding only
            // its header is cut anyway, option 64 or not. A header that
            // leaves no room at all lets the part overflow instead of
            // looping (🔸).
            self.cuts += usize::from(turn > 1);
            let endless = turn > MAX_CUTS || self.cuts > MAX_ALL_CUTS;
            let height = if rest <= room || (alone && room <= 0.0) || endless {
                rest
            } else if (may_break || alone) && room > 0.0 {
                let cut = from + room;
                lines
                    .get_or_insert_with(|| (self.lines)(&placed))
                    .iter()
                    .filter(|&&(top, bottom)| top > from && top < cut && bottom > cut)
                    .fold(cut, |c, l| c.min(l.0))
                    - from
            } else {
                self.next_column();
                continue;
            };
            let Some(page) = self.pages.last_mut() else {
                return;
            };
            page.parts.push(PlacedPart {
                placed: placed.clone(),
                y,
                height,
                from,
                clip: if height < rest { room } else { height },
                column: self.column,
            });
            self.cells = None;
            from += height;
            if from >= tall || endless {
                break;
            }
            if p.discards_remainder() {
                // PR09: the page is full, even where the cut was raised
                // above its limit.
                self.full = true;
                break;
            }
            self.next_column();
        }
        self.occurred(i);
    }

    /// The footers, and the printed numbers.
    fn finish(mut self) -> Vec<Page> {
        let footers: Vec<_> = self
            .pages
            .iter()
            .map(|p| self.footer(p.number))
            .map(|f| f.map(|(placed, p)| (placed, p.height, p.restarts_page_numbers())))
            .collect();
        for ((p, f), restart) in self.pages.iter_mut().zip(footers).zip(&mut self.restart) {
            if let Some((placed, height, again)) = f {
                *restart |= again;
                p.parts.push(PlacedPart {
                    placed,
                    y: self.setup.bottom() - height,
                    height,
                    from: 0.0,
                    clip: height,
                    column: 0,
                });
            }
        }
        for k in 1..self.pages.len() {
            self.pages[k].printed = if self.restart[k - 1] {
                1
            } else {
                self.pages[k - 1].printed + 1
            };
        }
        self.pages
    }
}

/// Splits `found` into pages (module notes). An empty found set gives one
/// page with its headers, grand summaries and footer (🔸). No text line
/// is known: a cut is never raised ([`paginate_lines`]).
pub fn paginate<T: Table + ?Sized>(
    parts: &[ReportPart],
    table: &T,
    found: &FoundSet,
    setup: &PageSetup,
) -> Vec<Page> {
    paginate_lines(parts, table, found, setup, &|_| Vec::new())
}

/// [`paginate`], `lines` giving the text lines (top, bottom) of a placed
/// part, from the part's top, as its texts are laid out (v1.7 PR14): a
/// cut is raised to the top of the highest line crossing it.
pub fn paginate_lines<T: Table + ?Sized>(
    parts: &[ReportPart],
    table: &T,
    found: &FoundSet,
    setup: &PageSetup,
    lines: &dyn Fn(&Placed) -> Vec<(f64, f64)>,
) -> Vec<Page> {
    paginate_slid(parts, table, found, setup, lines, &|_| None)
}

/// [`paginate_lines`], `heights` giving the height of a placed part that
/// its objects made shorter as they slid up ([`slide_up`]). Headers and
/// footers keep theirs, as in FileMaker.
pub fn paginate_slid<T: Table + ?Sized>(
    parts: &[ReportPart],
    table: &T,
    found: &FoundSet,
    setup: &PageSetup,
    lines: &dyn Fn(&Placed) -> Vec<(f64, f64)>,
    heights: &dyn Fn(&Placed) -> Option<f64>,
) -> Vec<Page> {
    let records = &found.records;
    // Sub-summaries with their groups; none when the found set is not
    // sorted by their field. In sort order (v1.3 §2.6).
    let keys = sort_keys(found);
    let mut subs: Vec<Sub> = parts
        .iter()
        .enumerate()
        .filter_map(|(part, p)| {
            let (field, leading) = match &p.kind {
                PartKind::LeadingSubSummary(f) => (f.as_str(), true),
                PartKind::TrailingSubSummary(f) => (f.as_str(), false),
                _ => return None,
            };
            Some(Sub {
                part,
                field,
                leading,
                level: keys.iter().position(|k| k.field == field)?,
                groups: groups(table, records, keys, field)?,
            })
        })
        .collect();
    subs.sort_by_key(|s| s.level);

    let mut pages = Pages {
        parts,
        setup,
        pages: Vec::new(),
        count: vec![0; parts.len()],
        pending: false,
        full: false,
        cuts: 0,
        restart: Vec::new(),
        column: 0,
        cells: None,
        lines,
        heights,
    };
    pages.new_page();
    if let Some(i) = pages.part(&PartKind::LeadingGrandSummary) {
        pages.place(Placed::LeadingGrandSummary, i, 0.0);
    }
    let body = pages.part(&PartKind::Body);
    // The sub-summaries on one side of record `i`.
    let place_subs = |i: usize, r: RecordId, leading: bool, pages: &mut Pages| {
        let at = |g: &Range<usize>| if leading { g.start } else { g.end - 1 };
        let here = |s: &&Sub| s.leading == leading && s.groups.binary_search_by_key(&i, at).is_ok();
        let mut order: Vec<&Sub> = subs.iter().filter(here).collect();
        if !leading {
            // v1.4 §2.7: trailing ones innermost first.
            order.reverse();
        }
        let under = body.filter(|_| leading);
        let under = under.map_or(0.0, |b| pages.height(&Placed::Body(r), b));
        for (k, s) in order.iter().enumerate() {
            let placed = Placed::SubSummary {
                field: s.field.to_string(),
                record: r,
                leading,
            };
            let last = k + 1 == order.len();
            pages.place(placed, s.part, if last { under } else { 0.0 });
        }
    };
    for (i, &r) in records.iter().enumerate() {
        place_subs(i, r, true, &mut pages);
        if let Some(b) = body {
            if setup.columns > 1 && !setup.down {
                pages.place_across(Placed::Body(r), b);
            } else {
                pages.place(Placed::Body(r), b, 0.0);
            }
        }
        place_subs(i, r, false, &mut pages);
    }
    if let Some(i) = pages.part(&PartKind::GrandSummary) {
        pages.pending = false;
        pages.place(Placed::GrandSummary, i, 0.0);
    }
    pages.finish()
}

/// Text widths for sliding: fonts are out of scope, so the caller
/// measures. Any `Fn(&str) -> f64` is one.
pub trait Measure {
    fn width(&self, text: &str) -> f64;
}

impl<F: Fn(&str) -> f64> Measure for F {
    fn width(&self, text: &str) -> f64 {
        self(text)
    }
}

/// An object as printed: its id and bounds, in layout coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drawn {
    pub id: u32,
    pub bounds: Bounds,
}

/// The objects of one placed part as printed (§2.5), in input order: one
/// hidden when printing is not drawn; one that slides left ([`slide_left`])
/// is as wide as its content (`content`, measured by `measure`, never wider
/// than it was; unchanged when `content` gives `None`).
///
/// Objects without bounds are skipped.
pub fn print_objects<'a>(
    objects: impl IntoIterator<Item = &'a Object>,
    content: impl Fn(&Object) -> Option<String>,
    measure: &dyn Measure,
) -> Vec<Drawn> {
    let mut there = Vec::new();
    for o in objects {
        let Some(bounds) = o.bounds else { continue };
        let own = bounds.right - bounds.left;
        let size = match (o.slides_left(), o.hidden_when_printing()) {
            // It is not in the way of the others.
            (false, true) => continue,
            (false, false) => own,
            (true, true) => 0.0,
            (true, false) => content(o).map_or(own, |t| measure.width(&t).min(own)),
        };
        let options = o.flags;
        there.push((
            o,
            Sliding {
                bounds,
                size,
                options,
            },
        ));
    }
    let places: Vec<Sliding> = there.iter().map(|x| x.1).collect();
    there
        .iter()
        .zip(slide_left(&places))
        .filter(|((o, _), _)| !o.hidden_when_printing())
        .map(|((o, p), by)| {
            let left = p.bounds.left - by;
            let bounds = Bounds {
                left,
                right: left + p.size,
                ..p.bounds
            };
            Drawn { id: o.id, bounds }
        })
        .collect()
}

/// How close two objects come and still slide as if they did not touch, and
/// how much of the page's width they share before one is above the other.
const CLOSE: f64 = 4.0;

/// How far an object reaches into the one it slides after and is still
/// beside it, and how much of the page's height the two share then.
const INTO: f64 = 7.0;
const BESIDE: f64 = 8.0;

/// An object of a part whose objects slide ([`slide_left`], [`slide_up`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sliding {
    pub bounds: Bounds,
    /// How wide ([`slide_left`]) or how tall ([`slide_up`]) it prints: as
    /// its bounds, or as its content when it shrinks.
    pub size: f64,
    pub options: u64,
}

/// How far each of a part's `objects` moves left on paper:
/// - an object that slides left keeps its distance to the rightmost object
///   beside it, whatever that one's options: in the layout from where that
///   one ends, on paper from the rightmost place where any of the objects
///   beside it now ends. With nothing beside it, it stays;
/// - when nothing prints of that rightmost one, the distance goes too. An
///   object that overlapped it still overlaps the others as much, but does
///   not go past where the empty one begins;
/// - of several that end at the same place, the lowest is the rightmost;
/// - an object that does not slide stays, and holds those right of it.
///
/// As FileMaker Pro 26.0.1 prints: an object is beside another that ends up
/// to 7 points right of where it begins (not 8), and they share height from
/// 8 points on (not 7).
pub fn slide_left(objects: &[Sliding]) -> Vec<f64> {
    let mut order: Vec<usize> = (0..objects.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (objects[a].bounds, objects[b].bounds);
        (a.left.total_cmp(&b.left)).then(a.right.total_cmp(&b.right))
    });
    let mut moved = vec![0.0; objects.len()];
    // Where each begins and ends on paper.
    let place = |o: &Sliding| (o.bounds.left, o.bounds.right);
    let mut places: Vec<(f64, f64)> = objects.iter().map(place).collect();
    // ponytail: O(n²) scan; a part holds a few objects.
    for (k, &i) in order.iter().enumerate() {
        let (o, b) = (&objects[i], objects[i].bounds);
        if o.options & OBJ_SLIDE_LEFT == 0 {
            continue;
        }
        let beside = |j: &usize| {
            let a = objects[*j].bounds;
            a.right <= b.left + INTO && a.bottom.min(b.bottom) - a.top.max(b.top) >= BESIDE
        };
        let beside = || order[..k].iter().copied().filter(beside);
        let last = beside().max_by(|&x, &y| {
            let (x, y) = (objects[x].bounds, objects[y].bounds);
            (x.right.total_cmp(&y.right)).then(x.top.total_cmp(&y.top))
        });
        let mut left = b.left;
        if let Some(last) = last {
            let end = beside().map(|j| places[j].1).fold(f64::MIN, f64::max);
            let was = objects[last].bounds;
            let gap = b.left - was.right;
            left = if objects[last].size <= 0.0 && was.right > was.left {
                (end + gap.min(0.0)).max(places[last].0)
            } else {
                end + gap
            };
        }
        moved[i] = b.left - left;
        places[i] = (left, left + o.size.min(b.right - b.left));
    }
    moved
}

/// How far each of a part's `objects` moves up on paper, and how much
/// shorter the part gets, whose lower edge is at `bottom`:
/// - an object that slides up keeps its gap to the lowest object above it,
///   whatever that one's options; with “Only objects directly above”, to
///   the lowest of those that share some of its width. With nothing above
///   it, it stays;
/// - an object that does not slide stays, and holds those below it;
/// - the part's edge keeps its gap to the lowest object, when that one
///   slides and has “Also resize enclosing part” (each of them, when
///   several end there).
///
/// As FileMaker Pro 26.0.1 prints: an object is above another that begins
/// up to 4 points higher than it ends (not 4.25), and they share width from
/// 4 points on (not 3.5).
pub fn slide_up(bottom: f64, objects: &[Sliding]) -> (Vec<f64>, f64) {
    let on = |o: &Sliding, option| o.options & option != 0;
    let mut order: Vec<usize> = (0..objects.len()).collect();
    order.sort_by(|&a, &b| {
        let (a, b) = (objects[a].bounds, objects[b].bounds);
        (a.top.total_cmp(&b.top)).then(a.bottom.total_cmp(&b.bottom))
    });
    let mut moved = vec![0.0; objects.len()];
    let mut ends: Vec<f64> = objects.iter().map(|o| o.bounds.bottom).collect();
    // ponytail: O(n²) scan; a part holds a few objects.
    for (k, &i) in order.iter().enumerate() {
        let o = &objects[i];
        if !on(o, OBJ_SLIDE_UP) {
            continue;
        }
        let above = |j: &&usize| {
            let (a, b) = (objects[**j].bounds, o.bounds);
            let shared = a.right.min(b.right) - a.left.max(b.left);
            a.bottom <= b.top + CLOSE && (!on(o, OBJ_SLIDE_DIRECTLY_ABOVE) || shared >= CLOSE)
        };
        let above = order[..k].iter().filter(above);
        let lowest = above.fold(None, |low: Option<(f64, f64)>, &j| {
            let (was, now) = low.unwrap_or((f64::MIN, f64::MIN));
            Some((was.max(objects[j].bounds.bottom), now.max(ends[j])))
        });
        moved[i] = lowest.map_or(0.0, |(was, now)| was - now);
        ends[i] = o.bounds.top - moved[i] + o.size.min(o.bounds.bottom - o.bounds.top);
    }
    let low = objects
        .iter()
        .map(|o| o.bounds.bottom)
        .fold(f64::MIN, f64::max);
    let mut lowest = objects.iter().filter(|o| o.bounds.bottom > low - 1e-6);
    let shorter = if lowest.all(|o| on(o, OBJ_SLIDE_UP) && on(o, OBJ_RESIZE_PART)) {
        // (An object that sticks out of its part is not cut any shorter.)
        low.min(bottom) - ends.iter().copied().fold(f64::MIN, f64::max)
    } else {
        0.0
    };
    (moved, shorter.max(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: u64 = OBJ_SLIDE_UP | OBJ_RESIZE_PART;
    const NEAR: u64 = UP | OBJ_SLIDE_DIRECTLY_ABOVE;
    /// Across the page: a field on the left, and another beside it.
    const LEFT: [f64; 2] = [10.0, 130.0];
    const RIGHT: [f64; 2] = [150.0, 300.0];

    /// An object from `top` down, `high` in the layout and `size` on paper.
    fn at(top: f64, high: f64, across: [f64; 2], size: f64, options: u64) -> Sliding {
        let bounds = Bounds {
            top,
            left: across[0],
            bottom: top + high,
            right: across[1],
        };
        Sliding {
            bounds,
            size,
            options,
        }
    }

    /// What Preview of FileMaker Pro 26.0.1 showed (docs/SLIDING.md). « a one »
    /// is 33 points wide with what stays free beside it, and a field without
    /// a value 0.
    #[test]
    fn slide_left_as_filemaker() {
        const LEFT: u64 = OBJ_SLIDE_LEFT;
        const FULL: f64 = 33.0;
        /// An object `wide` in the layout and `size` on paper.
        fn o(left: f64, wide: f64, top: f64, high: f64, size: f64, options: u64) -> Sliding {
            let (right, bottom) = (left + wide, top + high);
            Sliding {
                bounds: Bounds {
                    top,
                    left,
                    bottom,
                    right,
                },
                size,
                options,
            }
        }
        let seen = |name: &str, objects: &[Sliding], left: f64| {
            // Whatever lies behind the other.
            let mut objects = objects.to_vec();
            for _ in 0..2 {
                let moved = slide_left(&objects);
                let x = |o: &Sliding| o.bounds.right - o.bounds.left == 20.0;
                let last = objects.iter().position(x).unwrap();
                assert_eq!(objects[last].bounds.left - moved[last], left, "{name}");
                objects.reverse();
            }
        };
        // The object after the others, 20 points wide.
        let x = |left, high| o(left, 20.0, 0.0, high, 20.0, LEFT);
        let field = |size| o(10.0, 100.0, 0.0, 17.0, size, LEFT);
        seen("after a filled one", &[field(FULL), x(120.0, 17.0)], 53.0);
        seen("after an empty one", &[field(0.0), x(120.0, 17.0)], 10.0);
        let fixed = o(10.0, 100.0, 0.0, 17.0, 100.0, 0);
        seen("after one that stays", &[fixed, x(120.0, 17.0)], 120.0);
        seen("nothing beside it", &[x(120.0, 17.0)], 120.0);

        // Two that end at the same place, one below the other.
        let two = |above, below| {
            let field = |top, size| o(10.0, 100.0, top, 17.0, size, LEFT);
            [field(0.0, above), field(18.0, below), x(120.0, 35.0)]
        };
        seen("an empty one over a filled one", &two(0.0, FULL), 53.0);
        seen("a filled one over an empty one", &two(FULL, 0.0), 43.0);

        // It begins 6 points before the end of the one beside it.
        let near = |size| o(10.0, 97.0, 0.0, 17.0, size, LEFT);
        seen("over a filled one", &[near(FULL), x(101.0, 17.0)], 37.0);
        seen("over an empty one", &[near(0.0), x(101.0, 17.0)], 10.0);
        let stays = o(10.0, 96.0, 0.0, 20.0, 96.0, 0);
        let empty = o(10.0, 97.0, 22.0, 20.0, 0.0, LEFT);
        seen(
            "over an empty one and one that stays",
            &[stays, empty, x(101.0, 42.0)],
            100.0,
        );

        // Two beside each other before it.
        let row = |first, second| {
            [
                o(10.0, 50.0, 0.0, 17.0, first, LEFT),
                o(70.0, 50.0, 0.0, 17.0, second, LEFT),
                x(130.0, 17.0),
            ]
        };
        seen("empty, empty", &row(0.0, 0.0), 10.0);
        seen("filled, empty", &row(FULL, 0.0), 53.0);
        let mut held = row(50.0, 0.0);
        held[0].options = 0;
        seen("one that stays, empty", &held, 70.0);

        // How far into the other one, and how much height they share.
        for (into, slides) in [(7.0, true), (8.0, false)] {
            let left = 110.0 - into;
            let to = if slides { 43.0 - into } else { left };
            seen("into it", &[field(FULL), x(left, 40.0)], to);
        }
        for (shared, slides) in [(8.0, true), (7.0, false)] {
            let mut low = x(120.0, 17.0);
            (low.bounds.top, low.bounds.bottom) = (17.0 - shared, 34.0 - shared);
            let to = if slides { 53.0 } else { 120.0 };
            seen("shared height", &[field(FULL), low], to);
        }
    }

    /// What Preview of FileMaker Pro 26.0.1 showed (docs/SLIDING.md): a field
    /// 22 points high with one line prints 16 high, an empty one 0.
    #[test]
    fn slide_up_as_filemaker() {
        let seen = |name: &str, part: f64, objects: &[Sliding], tops: &[f64], height: f64| {
            let (moved, shorter) = slide_up(part, objects);
            let new = objects.iter().zip(moved).map(|(o, by)| o.bounds.top - by);
            assert_eq!(new.collect::<Vec<_>>(), tops, "{name}: tops");
            assert_eq!(part - shorter, height, "{name}: the part");
        };
        let one = 16.0;
        // Fields one below the other, under two objects that stay.
        for (a, b, tops, height) in [
            (one, one, [34.0, 58.0, 82.0], 108.0),
            (0.0, one, [34.0, 42.0, 66.0], 92.0),
            (one, 0.0, [34.0, 58.0, 66.0], 92.0),
            (22.0, one, [34.0, 64.0, 88.0], 114.0),
            (0.0, 0.0, [34.0, 42.0, 50.0], 76.0),
        ] {
            let objects = [
                at(4.0, 22.0, LEFT, 22.0, 0),
                at(4.0, 22.0, RIGHT, 22.0, 0),
                at(34.0, 22.0, RIGHT, a, UP),
                at(64.0, 22.0, RIGHT, b, UP),
                at(94.0, 16.0, RIGHT, one, UP),
            ];
            let tops = [4.0, 4.0, tops[0], tops[1], tops[2]];
            seen("a list", 120.0, &objects, &tops, height);
        }
        // Beside a taller field: only what begins below its end follows it.
        let objects = [
            at(4.0, 22.0, LEFT, one, UP),
            at(4.0, 60.0, [320.0, 470.0], one, UP),
            at(40.0, 16.0, [150.0, 230.0], one, UP),
            at(74.0, 16.0, [150.0, 230.0], one, UP),
        ];
        seen("taller", 100.0, &objects, &[4.0, 4.0, 34.0, 60.0], 86.0);
        // Directly above: each step of a staircase follows the one before.
        for (a, b, c, tops, height) in [
            (one, one, one, [28.0, 52.0, 76.0], 112.0),
            (0.0, one, one, [12.0, 36.0, 60.0], 96.0),
            (one, 0.0, one, [28.0, 36.0, 60.0], 96.0),
            (22.0, one, one, [34.0, 58.0, 82.0], 118.0),
            (0.0, 0.0, 0.0, [12.0, 20.0, 28.0], 64.0),
        ] {
            let objects = [
                at(4.0, 22.0, LEFT, one, NEAR),
                at(4.0, 22.0, [150.0, 250.0], a, NEAR),
                at(34.0, 22.0, [200.0, 350.0], b, NEAR),
                at(64.0, 22.0, [300.0, 450.0], c, NEAR),
                at(94.0, 16.0, [400.0, 480.0], one, NEAR),
            ];
            let tops = [4.0, 4.0, tops[0], tops[1], tops[2]];
            seen("a staircase", 130.0, &objects, &tops, height);
        }
        // An object that stays holds what is below it.
        for (a, c, height) in [(one, one, 84.0), (0.0, one, 84.0), (0.0, 0.0, 68.0)] {
            let objects = [
                at(4.0, 22.0, LEFT, one, UP),
                at(4.0, 22.0, RIGHT, a, UP),
                at(34.0, 16.0, RIGHT, one, 0),
                at(58.0, 22.0, RIGHT, c, UP),
            ];
            let tops = [4.0, 4.0, 34.0, 58.0];
            seen("one that stays", 90.0, &objects, &tops, height);
        }
        // The part's edge follows the lowest object, by that one's option.
        for (short, tall, lines, height) in [
            (UP, OBJ_SLIDE_UP, one, 80.0),
            (OBJ_SLIDE_UP, UP, one, 36.0),
            (OBJ_SLIDE_UP, UP, 44.0, 64.0),
        ] {
            let objects = [
                at(4.0, 22.0, LEFT, one, OBJ_SLIDE_UP),
                at(4.0, 22.0, [150.0, 240.0], one, short),
                at(4.0, 60.0, [250.0, 400.0], lines, tall),
            ];
            seen("the edge", 80.0, &objects, &[4.0, 4.0, 4.0], height);
        }
        // How far an object may begin before the end of the one above it, and
        // how much of the width they share.
        for (into, width, follows) in [
            (4.0, 50.0, true),
            (4.25, 50.0, false),
            (0.0, 4.0, true),
            (0.0, 3.5, false),
        ] {
            let objects = [
                at(4.0, 22.0, [150.0, 200.0], one, NEAR),
                at(26.0 - into, 16.0, [200.0 - width, 250.0], one, NEAR),
            ];
            let by = if follows { 6.0 } else { 0.0 };
            assert_eq!(slide_up(60.0, &objects).0, [0.0, by], "{into} {width}");
        }
    }
}
