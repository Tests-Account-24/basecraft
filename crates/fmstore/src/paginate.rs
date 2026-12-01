//! PRN-01 v1.1: a list report split into pages (preview and print).
//!
//! [`paginate`] stacks the parts from the top of the printable area: on
//! each page the header, then, in found-set order, each record's leading
//! sub-summaries (at a group's first record, only when the found set is
//! sorted by their field) and its body (§2.4). A part is placed only when
//! it fits entirely; it may end exactly on the bottom limit. A part that
//! does not fit starts the next page, after its header.
//!
//! [`report_parts`] reads a layout's parts (LAY-01): a sub-summary above
//! the body is leading. 🔸 PRN-01 v1.2: footers, title header and footer,
//! grand summaries, trailing sub-summaries (a sub-summary below the body),
//! page breaks, sliding and « Masquer à l'impression » are not laid out;
//! they map to [`PartKind::Other`], the extension point, and are skipped.

use fmfind::sort::FoundSet;
use fmfind::summary::{groups, sort_keys};
use fmfind::{RecordId, Table};

use crate::layouts::{PART_BODY, PART_HEADER, Part};
use crate::scripts::FieldRef;

/// A part as the paginator sees it.
#[derive(Debug, Clone, PartialEq)]
pub enum PartKind {
    Header,
    Body,
    /// A sub-summary printed before its group, by this field.
    LeadingSubSummary(String),
    /// Any other part (🔸 v1.2): not printed yet.
    Other(u64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct ReportPart {
    pub kind: PartKind,
    pub height: f64,
}

/// The page and its printable area, in points (y going down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSetup {
    pub width: f64,
    pub height: f64,
    pub margin: f64,
}

impl Default for PageSetup {
    /// §2.3–2.4: A4 portrait, 12 points of margin on every side.
    fn default() -> Self {
        Self {
            width: 595.0,
            height: 842.0,
            margin: 12.0,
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
    Header,
    Body(RecordId),
    /// A leading sub-summary by `field`, at its group's first record.
    SubSummary {
        field: String,
        record: RecordId,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlacedPart {
    pub placed: Placed,
    /// Its top, from the top of the page.
    pub y: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// From 1 (`{{NuméroPage}}`, `Get ( PageNumber )`).
    pub number: usize,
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

/// A layout's parts, top to bottom, for [`paginate`]. `field` names a
/// sub-summary's sort field; a part with a sort field above the body is
/// leading (🔸 its type number is not known, LAY-01 §2.3).
pub fn report_parts(parts: &[Part], field: impl Fn(FieldRef) -> Option<String>) -> Vec<ReportPart> {
    let mut seen_body = false;
    parts
        .iter()
        .map(|p| {
            let kind = match (p.kind(), p.sort_field()) {
                (Some(PART_HEADER), _) => PartKind::Header,
                (Some(PART_BODY), _) => {
                    seen_body = true;
                    PartKind::Body
                }
                (_, Some(f)) if !seen_body => match field(f) {
                    Some(name) => PartKind::LeadingSubSummary(name),
                    None => PartKind::Other(p.kind().unwrap_or(0)),
                },
                (k, _) => PartKind::Other(k.unwrap_or(0)),
            };
            ReportPart {
                kind,
                height: p.height().unwrap_or(0.0),
            }
        })
        .collect()
}

/// Splits `found` into pages (module notes). An empty found set gives one
/// page with its header (🔸).
pub fn paginate<T: Table + ?Sized>(
    parts: &[ReportPart],
    table: &T,
    found: &FoundSet,
    setup: &PageSetup,
) -> Vec<Page> {
    let records = &found.records;
    let height = |k: &PartKind| parts.iter().find(|p| &p.kind == k).map(|p| p.height);
    let header = height(&PartKind::Header);
    let body = height(&PartKind::Body);
    // Each leading sub-summary with the indexes where its groups start;
    // none when the found set is not sorted by its field.
    let keys = sort_keys(found);
    let subs: Vec<(&str, f64, Vec<usize>)> = parts
        .iter()
        .filter_map(|p| match &p.kind {
            PartKind::LeadingSubSummary(f) => {
                let starts = groups(table, records, keys, f)?
                    .into_iter()
                    .map(|g| g.start)
                    .collect();
                Some((f.as_str(), p.height, starts))
            }
            _ => None,
        })
        .collect();

    let mut pages = vec![new_page(1, header, setup)];
    let mut place = |placed, h: f64| {
        let fits = pages.last().is_some_and(|p| {
            // ponytail: a part taller than the printable area is placed
            // alone and overflows, instead of looping (🔸).
            let alone = p.parts.iter().all(|x| x.placed == Placed::Header);
            next_y(p, setup) + h <= setup.bottom() || alone
        });
        if !fits {
            pages.push(new_page(pages.len() + 1, header, setup));
        }
        let Some(page) = pages.last_mut() else {
            return;
        };
        let y = next_y(page, setup);
        page.parts.push(PlacedPart {
            placed,
            y,
            height: h,
        });
    };
    for (i, &r) in records.iter().enumerate() {
        for (field, h, starts) in &subs {
            if starts.binary_search(&i).is_ok() {
                let record = r;
                place(
                    Placed::SubSummary {
                        field: field.to_string(),
                        record,
                    },
                    *h,
                );
            }
        }
        if let Some(h) = body {
            place(Placed::Body(r), h);
        }
    }
    pages
}

fn new_page(number: usize, header: Option<f64>, setup: &PageSetup) -> Page {
    let parts = header
        .map(|h| PlacedPart {
            placed: Placed::Header,
            y: setup.top(),
            height: h,
        })
        .into_iter()
        .collect();
    Page { number, parts }
}

/// Where the next part goes: below the last one.
fn next_y(page: &Page, setup: &PageSetup) -> f64 {
    page.parts.last().map_or(setup.top(), |p| p.y + p.height)
}
