//! The fonts a file asks for, in egui. Each font catalog family list
//! (theme and local styles, styled-text runs) becomes an egui font family
//! named after it, filled on first use with the installed face
//! ([`print::fonts::find`], which substitutes the default sans-serif font
//! like FileMaker), then egui's own fonts for characters that face lacks.
//! The web build has no system fonts and keeps egui's.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontInsert};

const PREFIX: &str = "basecraft-font:";

/// Set once [`install`] has run: the named families can be used.
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Lets `ctx` draw the files' fonts (from its next pass on).
pub fn install(ctx: &egui::Context) {
    ctx.add_font_provider(Arc::new(Provider));
    INSTALLED.store(true, Ordering::Relaxed);
}

/// The app's own chrome (menus, dialogs, toolbars) in FileMaker's Windows
/// font: the installed Segoe UI (never bundled) at 9 pt, 12 px at 96 dpi.
/// On a Mac in its Helvetica Neue, as wide as egui's font, which the
/// dialogs' text fits, but not as thin. Elsewhere, or without the font,
/// egui's fonts stay, as the sizes do.
pub fn install_ui_font(ctx: &egui::Context) {
    #[cfg(windows)]
    {
        // The Script Workspace's step text (Consolas) and the WPF windows'
        // bold titles, its pane titles (Semibold), the relationships
        // graph's text (Tahoma, VIS-23): installed fonts read at run time,
        // never bundled.
        for (name, file) in [
            (MONO, "consola.ttf"),
            (TAHOMA, "tahoma.ttf"),
            (BOLD, "segoeuib.ttf"),
            (SEMIBOLD, "seguisb.ttf"),
            // Chart Setup's preview texts (VIS-48).
            (GEORGIA, "georgia.ttf"),
        ] {
            if let Ok(data) = std::fs::read(fonts_dir().join(file)) {
                ctx.add_font(FontInsert::new(
                    name,
                    FontData::from_owned(data),
                    vec![egui::epaint::text::InsertFontFamily {
                        family: FontFamily::Name(name.into()),
                        priority: egui::FontPriority::Highest,
                    }],
                ));
                ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with(name), true));
            }
        }
        let Ok(data) = std::fs::read(segoe_ui()) else {
            return;
        };
        ctx.add_font(FontInsert::new(
            "Segoe UI",
            FontData::from_owned(data),
            vec![egui::epaint::text::InsertFontFamily {
                family: FontFamily::Proportional,
                priority: egui::FontPriority::Highest,
            }],
        ));
        ctx.all_styles_mut(|s| {
            for st in [egui::TextStyle::Body, egui::TextStyle::Button] {
                if let Some(f) = s.text_styles.get_mut(&st) {
                    f.size = 12.0;
                }
            }
        });
    }
    #[cfg(target_os = "macos")]
    for bold in [false, true] {
        let face = print::fonts::find(HELVETICA, bold, false);
        let Some(f) = face.filter(|f| f.family == HELVETICA) else {
            continue;
        };
        let (name, family) = match bold {
            true => (BOLD, FontFamily::Name(BOLD.into())),
            false => (HELVETICA, FontFamily::Proportional),
        };
        ctx.add_font(FontInsert::new(
            name,
            FontData::from_blob(f.data, f.index),
            vec![egui::epaint::text::InsertFontFamily {
                family,
                priority: egui::FontPriority::Highest,
            }],
        ));
        ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with(name), true));
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = ctx;
}

#[cfg(windows)]
fn fonts_dir() -> std::path::PathBuf {
    let dir = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    std::path::Path::new(&dir).join("Fonts")
}

#[cfg(windows)]
fn segoe_ui() -> std::path::PathBuf {
    fonts_dir().join("segoeui.ttf")
}

#[cfg(target_os = "macos")]
const HELVETICA: &str = "Helvetica Neue";
const MONO: &str = "Consolas";
const BOLD: &str = "Segoe UI Bold";
pub const SEMIBOLD: &str = "Segoe UI Semibold";
pub const TAHOMA: &str = "Tahoma";
pub const GEORGIA: &str = "Georgia";

/// The installed Georgia (Chart Setup's preview, VIS-48), else the
/// chrome's font.
pub fn georgia(ctx: &egui::Context, px: f32) -> egui::FontId {
    installed(ctx, GEORGIA, px, FontFamily::Proportional)
}

/// `name`'s font at `px` where [`install_ui_font`] found it, else `or`.
fn installed(ctx: &egui::Context, name: &'static str, px: f32, or: FontFamily) -> egui::FontId {
    let on = ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::NULL.with(name))
            .unwrap_or(false)
    });
    egui::FontId::new(
        px,
        if on {
            FontFamily::Name(name.into())
        } else {
            or
        },
    )
}

/// FileMaker's script text font: the installed Consolas, else egui's
/// monospace font.
pub fn mono(ctx: &egui::Context, px: f32) -> egui::FontId {
    installed(ctx, MONO, px, FontFamily::Monospace)
}

/// The chrome's bold font: the installed Segoe UI Bold (on a Mac, Helvetica
/// Neue's), else the regular one.
pub fn bold(ctx: &egui::Context, px: f32) -> egui::FontId {
    installed(ctx, BOLD, px, FontFamily::Proportional)
}

/// The installed Segoe UI Semibold (VIS-07's pane titles), else the bold.
pub fn semibold(ctx: &egui::Context, px: f32) -> egui::FontId {
    installed(ctx, SEMIBOLD, px, bold(ctx, px).family)
}

/// The installed Tahoma (the relationships graph, VIS-23), else the
/// chrome's font.
pub fn tahoma(ctx: &egui::Context, px: f32) -> egui::FontId {
    installed(ctx, TAHOMA, px, FontFamily::Proportional)
}

/// The chrome's font family, for the visual reports.
#[cfg(test)]
pub fn ui_font_name() -> &'static str {
    #[cfg(windows)]
    if segoe_ui().exists() {
        return "Segoe UI";
    }
    "egui default"
}

/// The visual tests' record of the font each widget was drawn with:
/// widget id → (family, size in points). Nothing outside the tests.
#[cfg(test)]
pub fn note(ctx: &egui::Context, id: egui::Id, family: &str, size: f32) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Notes>(egui::Id::NULL.with("bc_font_notes"))
            .0
            .insert(id, (family.to_string(), size));
    });
}

#[cfg(not(test))]
#[inline]
pub fn note(_: &egui::Context, _: egui::Id, _: &str, _: f32) {}

#[cfg(test)]
#[derive(Clone, Default)]
pub struct Notes(pub std::collections::HashMap<egui::Id, (String, f32)>);

/// What [`note`] recorded.
#[cfg(test)]
pub fn notes(ctx: &egui::Context) -> Notes {
    ctx.data(|d| d.get_temp(egui::Id::NULL.with("bc_font_notes")))
        .unwrap_or_default()
}

/// The egui family for font family list `family` in the given weight and
/// slant, and whether bold and italic must still be faked (the family has
/// no such face, or the text falls back to egui's font).
pub fn family(family: Option<&str>, bold: bool, italic: bool) -> (FontFamily, bool, bool) {
    if !INSTALLED.load(Ordering::Relaxed) {
        return (FontFamily::Proportional, bold, italic);
    }
    named(family, bold, italic)
}

fn named(family: Option<&str>, bold: bool, italic: bool) -> (FontFamily, bool, bool) {
    let Some((list, face)) = family.and_then(|l| Some((l, print::fonts::find(l, bold, italic)?)))
    else {
        return (FontFamily::Proportional, bold, italic);
    };
    let name = format!("{PREFIX}{}{}{list}", u8::from(bold), u8::from(italic));
    (
        FontFamily::Name(name.into()),
        face.fake_bold,
        face.fake_italic,
    )
}

/// APP-11 §2.3: the installed face of family list `families` in this
/// weight and slant, as the file's font table names it: its family and
/// its PostScript name (the font's `name` table, id 6: `Arial-BoldMT`).
/// `None` when that face is not installed (drawn synthesized).
pub fn postscript(families: &str, bold: bool, italic: bool) -> Option<(String, String)> {
    let f = print::fonts::find(families, bold, italic)?;
    if (bold && f.fake_bold) || (italic && f.fake_italic) {
        return None;
    }
    let ps = ps_name(f.data.as_ref().as_ref(), f.index)?;
    Some((f.family, ps))
}

/// Name id 6 of face `index` of a TrueType / OpenType file or collection.
fn ps_name(data: &[u8], index: u32) -> Option<String> {
    let u16_at = |i: usize| Some(u16::from_be_bytes(data.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?));
    let font = match data.get(..4) {
        Some(b"ttcf") => u32_at(12 + 4 * index as usize)? as usize,
        _ => 0,
    };
    let tables = usize::from(u16_at(font + 4)?);
    let name = (0..tables)
        .map(|i| font + 12 + 16 * i)
        .find(|&r| data.get(r..r + 4) == Some(b"name"))?;
    let base = u32_at(name + 8)? as usize;
    let strings = base + usize::from(u16_at(base + 4)?);
    for i in 0..usize::from(u16_at(base + 2)?) {
        let r = base + 6 + 12 * i;
        if u16_at(r + 6)? != 6 {
            continue;
        }
        let (len, off) = (usize::from(u16_at(r + 8)?), usize::from(u16_at(r + 10)?));
        let b = data.get(strings + off..strings + off + len)?;
        return Some(match u16_at(r)? {
            // Unicode and Windows: UTF-16BE.
            0 | 3 => {
                let units: Vec<u16> = b
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_be_bytes(*c))
                    .collect();
                String::from_utf16_lossy(&units)
            }
            _ => b.iter().map(|&c| char::from(c)).collect(),
        });
    }
    None
}

/// Fills the families named by [`family`].
struct Provider;

impl egui::FontProvider for Provider {
    fn fonts_for_family(&self, family: &FontFamily) -> Vec<FontInsert> {
        let FontFamily::Name(name) = family else {
            return Vec::new();
        };
        let Some(rest) = name.strip_prefix(PREFIX) else {
            return Vec::new();
        };
        let (Some(flags), Some(list)) = (rest.get(..2), rest.get(2..)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let (bold, italic) = (flags.starts_with('1'), flags.ends_with('1'));
        if let Some(f) = print::fonts::find(list, bold, italic) {
            out.push(FontInsert {
                name: name.to_string(),
                data: FontData::from_blob(f.data, f.index),
                families: Vec::new(),
            });
        }
        // egui's own fonts for the characters the face lacks.
        let defs = FontDefinitions::default();
        for n in defs
            .families
            .get(&FontFamily::Proportional)
            .into_iter()
            .flatten()
        {
            if let Some(d) = defs.font_data.get(n) {
                out.push(FontInsert {
                    name: n.clone(),
                    data: (**d).clone(),
                    families: Vec::new(),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::FontProvider as _;

    /// APP-11: Arial's bold face is `Arial-BoldMT` in the font table, as
    /// FileMaker named it. Skipped where Arial is not installed.
    #[test]
    fn postscript_names() {
        if !std::path::Path::new("C:/Windows/Fonts/arialbd.ttf").exists() {
            return;
        }
        let (family, ps) = postscript("arial,sans-serif", true, false).unwrap();
        assert_eq!((family.as_str(), ps.as_str()), ("Arial", "Arial-BoldMT"));
        let (_, ps) = postscript("arial", false, true).unwrap();
        assert_eq!(ps, "Arial-ItalicMT");
    }

    /// On a Mac the app's own text is in its Helvetica Neue: H is 722/1000 em
    /// wide, 741 in bold (`hmtx`). In egui's font it is 692.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_own_font() {
        let ctx = egui::Context::default();
        install_ui_font(&ctx);
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let regular = egui::FontId::proportional(10.0);
        for (font, em) in [(regular, 7.22), (bold(&ctx, 10.0), 7.41)] {
            let w = ctx.fonts_mut(|f| f.glyph_width(&font, 'H'));
            assert!((w - em).abs() < 0.05, "{w}, not {em}");
        }
    }

    /// Arial (shipped with Windows) gets its own egui family with a real
    /// bold face, drawn in Arial; no family list keeps egui's font.
    /// Skipped where Arial is not installed.
    #[test]
    fn families_for_installed_fonts() {
        assert_eq!(
            named(None, true, false),
            (FontFamily::Proportional, true, false)
        );
        if !std::path::Path::new("C:/Windows/Fonts/arial.ttf").exists() {
            return;
        }
        let (f, fake_bold, _) = named(Some("arial"), true, false);
        assert_eq!(f, FontFamily::Name("basecraft-font:10arial".into()));
        assert!(!fake_bold);
        assert!(Provider.fonts_for_family(&f).len() > 1);
        let ctx = egui::Context::default();
        ctx.add_font_provider(Arc::new(Provider));
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        // Arial Bold's H is 722/1000 em.
        let w = ctx.fonts_mut(|fonts| fonts.glyph_width(&egui::FontId::new(10.0, f), 'H'));
        assert!((w - 7.22).abs() < 0.05, "{w}");
    }
}
