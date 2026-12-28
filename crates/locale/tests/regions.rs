//! The usual formats of a region, for the systems that name only it.

use fmlocale::DateOrder::{Dmy, Mdy, Ymd};
use fmlocale::from_tag;

#[test]
fn regions() {
    for (tag, order, date, decimal, twelve) in [
        ("en-US", Mdy, '/', '.', true),
        ("en-Latn-US", Mdy, '/', '.', true),
        ("en_GB.UTF-8", Dmy, '/', '.', false),
        ("en-IE", Dmy, '/', '.', false),
        ("en-AU", Dmy, '/', '.', true),
        ("en-NZ", Dmy, '/', '.', true),
        ("en-CA", Ymd, '-', '.', true),
        ("en-IN", Dmy, '/', '.', true),
        ("fr-FR", Dmy, '/', ',', false),
        ("fr-BE", Dmy, '/', ',', false),
        ("fr_CA@euro", Ymd, '-', ',', false),
        ("de", Dmy, '.', ',', false),
        ("de_AT.UTF-8", Dmy, '.', ',', false),
        ("de-Latn-CH", Dmy, '.', '.', false),
        ("de-LI", Dmy, '.', '.', false),
        ("es-ES", Dmy, '/', ',', false),
        ("es-MX", Dmy, '/', '.', false),
        ("es-AR", Dmy, '/', ',', false),
        ("es-CL", Dmy, '-', ',', false),
        ("it", Dmy, '/', ',', false),
        ("nl-NL", Dmy, '-', ',', false),
        ("nl-BE", Dmy, '/', ',', false),
        ("pt-BR", Dmy, '/', ',', false),
        ("pt-PT", Dmy, '/', ',', false),
        ("sv-SE", Ymd, '-', ',', false),
        ("da-DK", Dmy, '-', ',', false),
        ("no", Dmy, '.', ',', false),
        ("fi-FI", Dmy, '.', ',', false),
        ("pl-PL", Dmy, '.', ',', false),
        ("cs", Dmy, '.', ',', false),
        ("zh-Hans-CN", Ymd, '/', '.', false),
        ("zh-TW", Ymd, '/', '.', false),
        ("ko-KR", Ymd, '-', '.', false),
        ("ja", Ymd, '/', '.', false),
    ] {
        let l = from_tag(tag).map(|l| (l.date_order, l.date_sep, l.decimal_sep, l.twelve_hour));
        assert_eq!(l, Some((order, date, decimal, twelve)), "{tag}");
        // What it writes reads back: no separator stands for two things.
        let l = from_tag(tag).unwrap_or_else(|| fmlocale::iso().clone());
        assert_ne!(l.time_sep, l.decimal_sep, "{tag}");
        assert_ne!(l.thousands_sep, l.decimal_sep.to_string(), "{tag}");
    }
    for unknown in [
        "en", "es", "fr", "nl", "pt", "sv", "zh", "en-ZA", "fr-CH", "it-CH", "den", "C", "C.UTF-8",
        "POSIX", "",
    ] {
        assert_eq!(from_tag(unknown), None, "{unknown}");
    }
}
