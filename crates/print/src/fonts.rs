//! Installed fonts by family name, for the desktop app and PDF output.
//!
//! The font catalog (`[25].[5]`, FORMAT.md §12) names families as CSS
//! lists ("arial,sans-serif", "Helvetica Neue"). [`find`] looks each one
//! up among the system fonts through fontique (DirectWrite on Windows,
//! CoreText on macOS, fontconfig on Linux, which cover the system and
//! user font folders), then, as FileMaker does on a Mac, among the faces'
//! PostScript names ("HelveticaNeue-Light"), and, like FileMaker,
//! substitutes the system's default sans-serif font when none is
//! installed. The web build has no
//! access to system fonts: [`find`] returns `None` there, and PDF text
//! uses egui's bundled font ([`fallback`]).

use std::sync::Arc;

/// A font face found for a family.
#[derive(Clone)]
pub struct Face {
    /// Family name as installed, e.g. "Arial".
    pub family: String,
    /// Its PostScript name, when it was asked for by that one.
    pub postscript: Option<String>,
    /// The font file (memory-mapped) and the face's index in it (collections).
    pub data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    pub index: u32,
    /// The family has no bold (italic) face: draw this one emboldened (slanted).
    pub fake_bold: bool,
    pub fake_italic: bool,
}

impl std::fmt::Debug for Face {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Face")
            .field("family", &self.family)
            .field("index", &self.index)
            .field("fake_bold", &self.fake_bold)
            .field("fake_italic", &self.fake_italic)
            .finish()
    }
}

/// The names of family list `families`.
fn names(families: &str) -> impl Iterator<Item = &str> {
    families
        .split(',')
        .map(|n| n.trim().trim_matches(['"', '\'']))
        .filter(|n| !n.is_empty())
}

/// The installed face for family list `families` in the given weight and
/// slant, or the default sans-serif font's. A name that is no family may be
/// a face's PostScript name. Results are cached.
#[cfg(target_arch = "wasm32")]
pub fn find(_families: &str, _bold: bool, _italic: bool) -> Option<Face> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub fn find(families: &str, bold: bool, italic: bool) -> Option<Face> {
    let mut fonts = system::fonts();
    let key = (families.to_string(), bold, italic);
    if let Some(f) = fonts.found.get(&key) {
        return f.clone();
    }
    let mut one = |n: &str| {
        let family = fonts.search(n, None, bold, italic, None);
        family.or_else(|| fonts.face(n, bold, italic))
    };
    let face = names(families).find_map(&mut one);
    let face = face.or_else(|| one("sans-serif"));
    fonts.found.insert(key, face.clone());
    face
}

/// Whether one of the family list `families` is installed, by its name or
/// a face's.
pub fn installed(families: &str) -> bool {
    let named = |f: &Face| names(families).any(|n| n.eq_ignore_ascii_case(&f.family));
    find(families, false, false).is_some_and(|f| f.postscript.is_some() || named(&f))
}

/// Whether `face`, the PostScript name a font's entry gives beside its
/// family list `families`, is an installed face other than the one the list
/// gives.
pub fn other_face(families: &str, face: &str) -> bool {
    let is = |f: Face| postscript_name(&f).is_some_and(|n| n.eq_ignore_ascii_case(face));
    !find(families, false, false).is_some_and(is) && find(face, false, false).is_some_and(is)
}

/// The PostScript name of `face` (`name` table, id 6: `Arial-BoldMT`).
pub fn postscript_name(face: &Face) -> Option<String> {
    name_6(face.data.as_ref().as_ref(), face.index)
}

/// Name id 6 of face `index` of a TrueType / OpenType file or collection.
fn name_6(data: &[u8], index: u32) -> Option<String> {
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

/// The installed family that draws `c` where a text's own font has no
/// such character: a TrueType one ([`pdf_font`]), so that the screen and
/// the PDF show the same. `None`: no installed font has it, the text's
/// font draws its missing-character box. Results are cached.
#[cfg(target_arch = "wasm32")]
pub fn covering(_c: char, _bold: bool, _italic: bool) -> Option<String> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
pub fn covering(c: char, bold: bool, italic: bool) -> Option<String> {
    let mut fonts = system::fonts();
    if let Some(f) = fonts.covering.get(&(c, bold, italic)) {
        return f.clone();
    }
    // The families of the system's own choice for East Asian text first
    // (a symbol font may hold a few of its characters), last for the rest.
    let general = [(system::GENERAL, None)];
    let east = system::EAST_ASIAN.map(|s| ("", Some(fontique::Script::from_bytes(s))));
    let other = system::scripts_of(c).map(|s| ("", Some(s)));
    let tries: Vec<_> = if fmstore::pdf::wide(c) && u32::from(c) < 0x1_F000 {
        east.into_iter().chain(general).chain(other).collect()
    } else {
        general.into_iter().chain(other).chain(east).collect()
    };
    let family = tries
        .into_iter()
        .find_map(|(list, script)| fonts.search(list, script, bold, italic, Some(c)))
        .map(|f| f.family);
    fonts.covering.insert((c, bold, italic), family.clone());
    family
}

/// `text` cut by the font that draws it: `None` for its own, where `has`
/// says which characters are, else a [`covering`] family's name.
pub fn pieces(
    text: &str,
    has: impl Fn(char) -> bool,
    bold: bool,
    italic: bool,
) -> Vec<(Option<String>, String)> {
    let mut out: Vec<(Option<String>, String)> = vec![];
    for c in text.chars() {
        let last = out.last().map(|p| &p.0);
        let family = match last {
            Some(f) if fmstore::pdf::ignorable(c) => f.clone(),
            _ if c.is_control() || fmstore::pdf::ignorable(c) || has(c) => None,
            _ => covering(c, bold, italic),
        };
        match out.last_mut() {
            Some(p) if p.0 == family => p.1.push(c),
            _ => out.push((family, c.into())),
        }
    }
    out
}

/// The system's fonts, through fontique.
#[cfg(not(target_arch = "wasm32"))]
mod system {
    use super::Face;
    use fontique::{
        Attributes, Collection, CollectionOptions, FamilyId, FontStyle, FontWeight, FontWidth,
        GenericFamily, QueryFamily, QueryStatus, Script, ScriptExt as _, SourceCache,
    };
    use std::collections::{HashMap, HashSet};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    /// Families with symbols and many scripts.
    pub const GENERAL: &str = "sans-serif,system-ui,Segoe UI Symbol,Apple Symbols,DejaVu Sans,\
         Noto Sans Symbols,emoji,math,serif,monospace";
    pub const EAST_ASIAN: [[u8; 4]; 3] = [*b"Hani", *b"Hira", *b"Hang"];

    /// The scripts with letters near `c`, by fontique's samples of them.
    pub fn scripts_of(c: char) -> impl Iterator<Item = Script> {
        let near = move |x: char| u32::from(x) / 0x80 == u32::from(c) / 0x80;
        (Script::all_samples().iter())
            .filter(move |s| s.1.chars().any(near))
            .map(|s| s.0)
    }

    pub struct Fonts {
        collection: Collection,
        sources: SourceCache,
        /// Faces by their PostScript name, in lower case: their family and
        /// their place in it. Of the families in `read`.
        faces: HashMap<String, (FamilyId, usize)>,
        read: HashSet<FamilyId>,
        pub found: HashMap<(String, bool, bool), Option<Face>>,
        pub covering: HashMap<(char, bool, bool), Option<String>>,
    }

    pub fn fonts() -> MutexGuard<'static, Fonts> {
        static FONTS: OnceLock<Mutex<Fonts>> = OnceLock::new();
        let fonts = FONTS.get_or_init(|| {
            Mutex::new(Fonts {
                collection: Collection::new(CollectionOptions {
                    shared: false,
                    system_fonts: true,
                }),
                sources: SourceCache::default(),
                faces: HashMap::new(),
                read: HashSet::new(),
                found: HashMap::new(),
                covering: HashMap::new(),
            })
        });
        fonts.lock().unwrap_or_else(|e| e.into_inner())
    }

    impl Fonts {
        /// The face with PostScript name `name`. Where the text is bold or
        /// italic and the face is not, its family's bold or italic one
        /// instead (FileMaker Pro 26 on a Mac).
        pub fn face(&mut self, name: &str, bold: bool, italic: bool) -> Option<Face> {
            let name = name.to_lowercase();
            let (id, at) = self.place(&name)?;
            let family = self.collection.family(id)?;
            let f = family.fonts().get(at)?;
            let is_bold = f.weight() >= FontWeight::SEMI_BOLD;
            // (Of HelveticaNeue-MediumItalic, only the name says so.)
            let is_italic = f.style() != FontStyle::Normal
                || ["italic", "oblique"].iter().any(|s| name.contains(s));
            if bold && !is_bold || italic && !is_italic {
                return self.search(family.name(), None, bold, italic, None);
            }
            let (data, _) = f.load(Some(&mut self.sources))?.into_raw_parts();
            Some(Face {
                family: family.name().to_string(),
                postscript: super::name_6(data.as_ref().as_ref(), f.index()),
                data,
                index: f.index(),
                fake_bold: false,
                fake_italic: false,
            })
        }

        /// Where the face with PostScript name `name` (in lower case) is. The
        /// names are read once, those of the families whose name it begins
        /// with first ("Helvetica Neue" for "helveticaneue-light"), then all.
        fn place(&mut self, name: &str) -> Option<(FamilyId, usize)> {
            for all in [false, true] {
                if self.faces.contains_key(name) {
                    break;
                }
                let begins = |f: &str| name.starts_with(&f.to_lowercase().replace(' ', ""));
                let families = self.collection.family_names();
                let some = families.filter(|f| all || begins(f)).map(str::to_string);
                for f in some.collect::<Vec<_>>() {
                    self.read(&f);
                }
            }
            self.faces.get(name).copied()
        }

        /// Reads the PostScript names of the faces of `family`, once.
        fn read(&mut self, family: &str) {
            let family = self.collection.family_by_name(family);
            let Some(family) = family.filter(|f| self.read.insert(f.id())) else {
                return;
            };
            for (at, f) in family.fonts().iter().enumerate() {
                // (Not kept in `sources`: most are never drawn.)
                let file = f.load(None);
                if let Some(n) = file.and_then(|d| super::name_6(d.as_ref(), f.index())) {
                    let place = (family.id(), at);
                    self.faces.entry(n.to_lowercase()).or_insert(place);
                }
            }
        }

        /// The first face of `families` (then of those the system draws
        /// `script` with) in this weight and slant; with `c`, the first
        /// TrueType one that has that character.
        pub fn search(
            &mut self,
            families: &str,
            script: Option<Script>,
            bold: bool,
            italic: bool,
            c: Option<char>,
        ) -> Option<Face> {
            let mut query = self.collection.query(&mut self.sources);
            query.set_families(super::names(families).map(|n| {
                GenericFamily::parse(n).map_or(QueryFamily::Named(n), QueryFamily::Generic)
            }));
            if let Some(s) = script {
                query.set_fallbacks(s);
            }
            query.set_attributes(Attributes {
                width: FontWidth::NORMAL,
                style: if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                },
                weight: if bold {
                    FontWeight::BOLD
                } else {
                    FontWeight::NORMAL
                },
            });
            let mut found = None;
            query.matches_with(|f| {
                let serves = c.is_none_or(|c| {
                    super::has_glyf(f.blob.as_ref(), f.index)
                        && (f.charmap()).is_some_and(|m| m.map(c).is_some_and(|g| g != 0))
                });
                if !serves {
                    return QueryStatus::Continue;
                }
                found = Some(f.clone());
                QueryStatus::Stop
            });
            drop(query);
            let f = found?;
            let s = f.synthesis;
            // A variable font's default instance is its regular face.
            let vars = !s.variation_settings().is_empty();
            let (fake_bold, fake_italic) = (
                bold && (s.embolden() || vars),
                italic && (s.skew().is_some() || vars),
            );
            let (data, _) = f.blob.into_raw_parts();
            Some(Face {
                family: (self.collection)
                    .family_name(f.family.0)
                    .unwrap_or("Font")
                    .to_string(),
                postscript: None,
                data,
                index: f.index,
                fake_bold,
                fake_italic,
            })
        }
    }
}

/// A face as a standalone TrueType (`glyf`) font file for
/// `fmstore::pdf`, with its PostScript-style name ("Arial-Bold"), its own
/// where a text asked for it by that: the
/// face itself, or the face taken out of its collection. `None` for other
/// outlines (CFF), which `fmstore::pdf` cannot subset.
pub fn pdf_font(face: &Face, bold: bool, italic: bool) -> Option<(String, Vec<u8>)> {
    let file = sfnt(face.data.as_ref().as_ref(), face.index)?;
    if !has_glyf(&file, 0) || fmstore::pdf::TrueType::parse(&file).is_none() {
        return None;
    }
    if let Some(name) = &face.postscript {
        let plain = |c: &char| c.is_ascii_alphanumeric() || *c == '-';
        return Some((name.chars().filter(plain).collect(), file));
    }
    let style = match (bold && !face.fake_bold, italic && !face.fake_italic) {
        (true, true) => "-BoldItalic",
        (true, false) => "-Bold",
        (false, true) => "-Italic",
        _ => "",
    };
    let name: String = face
        .family
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    Some((format!("{name}{style}"), file))
}

/// The TrueType font egui bundles, for PDF text where no installed face
/// serves (the web build, no TrueType face installed): Hack (egui's
/// monospace font) for monospaced families, Ubuntu Light (its
/// proportional font) for the rest. Same tuple as [`pdf_font`] plus the
/// family name. Regular only: bold and italic come out regular.
pub fn fallback(families: &str) -> (String, String, Vec<u8>) {
    let l = families.to_ascii_lowercase();
    let (name, family, data) = if l.contains("mono") || l.contains("courier") {
        ("Hack-Regular", "Hack", epaint_default_fonts::HACK_REGULAR)
    } else {
        ("Ubuntu-Light", "Ubuntu", epaint_default_fonts::UBUNTU_LIGHT)
    };
    (name.to_string(), family.to_string(), data.to_vec())
}

/// Whether face `index` of `data` has TrueType outlines.
fn has_glyf(data: &[u8], index: u32) -> bool {
    let be32 = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    let at = match data.starts_with(b"ttcf") {
        true => be32(12 + 4 * index as usize),
        false => Some(0),
    };
    let tag = |at: usize| data.get(at..at + 4) == Some(b"glyf");
    at.and_then(|at| Some((at, be32(at + 4)? >> 16)))
        .is_some_and(|(at, n)| (0..n).any(|i| tag(at + 12 + 16 * i)))
}

/// The font file of face `index` of `data`: the file itself, or the face
/// rebuilt as a standalone file when `data` is a collection (`ttcf`).
fn sfnt(data: &[u8], index: u32) -> Option<Vec<u8>> {
    let be32 = |i: usize| Some(u32::from_be_bytes(data.get(i..i + 4)?.try_into().ok()?) as usize);
    if !data.starts_with(b"ttcf") {
        return Some(data.to_vec());
    }
    let off = be32(12 + 4 * index as usize)?;
    let n = u16::from_be_bytes(data.get(off + 4..off + 6)?.try_into().ok()?) as usize;
    let mut head = data.get(off..off + 12 + 16 * n)?.to_vec();
    let mut body = Vec::new();
    for i in 0..n {
        let r = off + 12 + 16 * i;
        let (at, len) = (be32(r + 8)?, be32(r + 12)?);
        let new = (12 + 16 * n + body.len()) as u32;
        head.get_mut(12 + 16 * i + 8..12 + 16 * i + 12)?
            .copy_from_slice(&new.to_be_bytes());
        body.extend_from_slice(data.get(at..at + len)?);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    head.extend(body);
    Some(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A face is found by its PostScript name, in capital letters too. A bold
    /// one is not made bold once more.
    #[test]
    fn finds_a_face_by_its_postscript_name() {
        // This computer's default font.
        let Some(bold) = find("sans-serif", true, false).filter(|f| !f.fake_bold) else {
            return;
        };
        let name = postscript_name(&bold).unwrap();
        for asked in [name.clone(), name.to_uppercase()] {
            for more in [false, true] {
                let f = find(&asked, more, false).unwrap();
                assert_eq!(postscript_name(&f).as_ref(), Some(&name));
                assert_eq!((&f.family, f.fake_bold), (&bold.family, false));
                assert_eq!(
                    pdf_font(&f, more, false).map(|p| p.0),
                    pdf_font(&f, false, false).map(|p| p.0)
                );
            }
        }
        assert!(installed(&name) && other_face(&bold.family, &name));
        let regular = postscript_name(&find(&bold.family, false, false).unwrap()).unwrap();
        assert!(!other_face(&bold.family, &regular));
        for none in ["NoSuchFont-Bold", ""] {
            assert!(!installed(none) && !other_face(&bold.family, none));
        }
    }

    /// Arial ships with Windows: found by its lower-case catalog name,
    /// with a real bold face. Skipped where it is not installed.
    #[test]
    fn finds_installed_families() {
        if !std::path::Path::new("C:/Windows/Fonts/arial.ttf").exists() {
            return;
        }
        let f = find("arial,sans-serif", false, false).unwrap();
        assert_eq!(f.family, "Arial");
        assert!(!f.fake_bold);
        let b = find("arial,sans-serif", true, false).unwrap();
        assert!(!b.fake_bold);
        assert_ne!(f.data.as_ref().as_ref().len(), 0);
        // A family that is not installed gets the default sans-serif font.
        let d = find("No Such Font Family", false, false).unwrap();
        assert!(!d.family.is_empty());
    }

    /// A face of a collection comes out as a standalone font file.
    #[test]
    fn takes_faces_out_of_collections() {
        let mut ttc = b"ttcf\0\x01\0\0\0\0\0\x01\0\0\0\x10".to_vec();
        ttc.extend(b"\0\x01\0\0\0\x01\0\0\0\0\0\0");
        ttc.extend(b"abcd\0\0\0\0\0\0\0\x2C\0\0\0\x03xyz");
        let f = sfnt(&ttc, 0).unwrap();
        assert_eq!(&f[..12], b"\0\x01\0\0\0\x01\0\0\0\0\0\0");
        assert_eq!(&f[12..], b"abcd\0\0\0\0\0\0\0\x1C\0\0\0\x03xyz\0");
        assert!(sfnt(&ttc, 1).is_none());
        assert_eq!(sfnt(b"\0\x01\0\0", 0).unwrap(), b"\0\x01\0\0");
    }
}
