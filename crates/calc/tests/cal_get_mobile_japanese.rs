//! The spec vectors of CAL-22 (Mobile functions, desktop), CAL-23
//! (Japanese functions) and the `Get` functions of CAL-31, 33, 35, 36, 38
//! and 39, run through `calc` (BaseCraft's path: calc's bridge onto cal01,
//! the host's values from calc's context). Machine-dependent values are
//! checked by their form only; Windows-only ones under `cfg!(windows)`.

use calc::{MemoryContext, Value};

/// `src`'s text and its `EvaluationError` code.
fn run(src: &str, ctx: &mut MemoryContext) -> (String, u32) {
    match calc::evaluate_with_code(src, ctx) {
        Ok((v, code)) => (v.to_text(), code),
        Err(e) => ("?".into(), e.code),
    }
}

fn check(ctx: &mut MemoryContext, rows: &[(&str, &str, u32)]) {
    let bad: Vec<String> = rows
        .iter()
        .filter_map(|&(src, want, code)| {
            let got = run(src, ctx);
            (got != (want.to_string(), code))
                .then(|| format!("{src}\n    want {want:?} ({code})\n    got  {got:?}"))
        })
        .collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn cal22_mobile_functions_on_desktop() {
    let uuid = "\"E2C56DB5-DFFB-48D2-B060-D0F5A71096E0\"";
    check(
        &mut MemoryContext::default(),
        &[
            // M01, M02.
            ("Location ( 100 ; 5 )", "", 0),
            ("IsEmpty ( Location ( 100 ; 5 ) )", "1", 0),
            ("EvaluationError ( Location ( 100 ; 5 ) )", "0", 0),
            ("ValueCount ( LocationValues ( 100 ; 5 ) )", "0", 0),
            // §2: numeric arguments are not checked.
            ("EvaluationError ( Location ( -1 ; -1 ) )", "0", 0),
            ("Location ( \"\" ; \"\" )", "", 0),
            // M03, M07: an unknown sensor is `?`, 1208.
            ("GetSensor ( \"battery\" )", "?", 1208),
            ("GetSensor ( \"zzz\" )", "?", 1208),
            ("GetSensor ( \"\" )", "?", 1208),
            ("GetSensor ( \"battery\" ; \"x\" )", "?", 1208),
            ("EvaluationError ( GetSensor ( \"battery\" ) )", "1208", 0),
            // M04, M05, N18, N21, P01.
            ("GetSensor ( \"batteryLevel\" )", "", 0),
            ("GetSensor ( \"location\" ; 100 )", "", 0),
            ("GetSensor ( \"BATTERYLEVEL\" )", "", 0),
            ("GetSensor ( \" attitude\" )", "", 0),
            ("GetSensor ( \"heading\" )", "", 0),
            ("GetSensor ( \"stepCount\" ; 1 )", "", 0),
            // M08.
            (&format!("RangeBeacons ( {uuid} ; 2 )"), "", 0),
            ("EvaluationError ( RangeBeacons ( \"zz\" ) )", "0", 0),
            // M09, M10.
            ("GetAVPlayerAttribute ( \"playbackState\" )", "", 0),
            (
                "EvaluationError ( GetAVPlayerAttribute ( \"zzz\" ) )",
                "0",
                0,
            ),
        ],
    );
}

#[test]
fn cal23_japanese_functions() {
    check(
        &mut MemoryContext::default(),
        &[
            // J01–J05, J15.
            ("DayNameJ ( Date ( 2 ; 1 ; 2021 ) )", "月曜日", 0),
            ("MonthNameJ ( Date ( 12 ; 1 ; 2021 ) )", "12月", 0),
            ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 0 )", "令和元", 0),
            ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 1 )", "(令)元", 0),
            ("YearName ( Date ( 5 ; 1 ; 2019 ) ; 2 )", "R1", 0),
            ("YearName ( Date ( 1 ; 7 ; 1989 ) ; 0 )", "昭和64", 0),
            ("YearName ( Date ( 1 ; 8 ; 1989 ) ; 0 )", "平成元", 0),
            ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 0 )", "西暦1800", 0),
            ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 1 )", "(西)1800", 0),
            ("YearName ( Date ( 1 ; 1 ; 1800 ) ; 2 )", "1800 CE", 0),
            ("YearName ( Date ( 12 ; 31 ; 4000 ) ; 0 )", "令和1982", 0),
            // §2.1: empty stays empty, a number is a day number.
            ("DayNameJ ( 1 )", "月曜日", 0),
            ("YearName ( 1 ; 0 )", "西暦1", 0),
            ("MonthNameJ ( Date ( 13 ; 1 ; 2021 ) )", "1月", 0),
            ("MonthNameJ ( \"\" )", "", 0),
            // J06–J09.
            (
                "Hiragana ( \"カタカナ ｶﾀｶﾅ abc\" )",
                "かたかな かたかな abc",
                0,
            ),
            (
                "KanaZenkaku ( \"ｶﾀｶﾅ ｶﾞﾊﾟ ABC 123\" )",
                "カタカナ ガパ ABC 123",
                0,
            ),
            (
                "RomanZenkaku ( \"ABC abc 123!\" )",
                "ＡＢＣ　ａｂｃ　１２３！",
                0,
            ),
            ("RomanHankaku ( \"ＡＢＣ　１２３\" )", "ABC 123", 0),
            ("Katakana ( \"ひらがな\" )", "ヒラガナ", 0),
            ("KanaHankaku ( \"ガパー\" )", "ｶﾞﾊﾟｰ", 0),
            (
                "KanjiNumeral ( \"123 4567 2026年\" )",
                "一二三 四五六七 二〇二六年",
                0,
            ),
            // J10–J13.
            ("NumToJText ( 12345 ; 0 ; 0 )", "12345", 0),
            ("NumToJText ( 12345 ; 1 ; 0 )", "12,345", 0),
            ("NumToJText ( 12345 ; 2 ; 0 )", "1万2345", 0),
            ("NumToJText ( 12345 ; 3 ; 0 )", "1万2千3百4十5", 0),
            ("NumToJText ( 12345 ; 3 ; 3 )", "壱萬弐阡参陌四拾伍", 0),
            ("NumToJText ( 10 ; 3 ; 2 )", "十", 0),
            ("NumToJText ( 10 ; 3 ; 3 )", "壱拾", 0),
            ("NumToJText ( -12 ; 0 ; 1 )", "－１２", 0),
            // J14.
            ("Furigana ( \"東京\" ; 0 )", "", 0),
            ("EvaluationError ( Furigana ( \"東京\" ) )", "0", 0),
        ],
    );
}

/// CAL-33 / CAL-36 DV: outside any script the script values are cal01's
/// defaults, the record and window ones the host's (here text, which
/// cal01 makes numbers where the result is one).
#[test]
fn cal33_36_record_and_script_gets() {
    let mut ctx = MemoryContext::default();
    for (k, v) in [
        ("lastmessagechoice", "2"),
        ("recordnumber", "2"),
        ("recordid", "4"),
        ("foundcount", "69"),
        ("totalrecordcount", "69"),
        ("recordopenstate", "0"),
        ("recordopencount", "0"),
        ("recordmodificationcount", "2"),
        ("layoutname", "fnd"),
        ("layoutnumber", "1"),
        ("layouttablename", "fnd"),
        ("windowname", "gt"),
        ("windowmode", "0"),
    ] {
        ctx.flags.insert(k.into(), Value::text(v));
    }
    let formula = [
        ("SP", "ScriptParameter"),
        ("SN", "ScriptName"),
        ("SR", "ScriptResult"),
        ("LE", "LastError"),
        ("LMC", "LastMessageChoice"),
        ("SAS", "ScriptAnimationState"),
        ("TOS", "TransactionOpenState"),
        ("AAS", "AllowAbortState"),
        ("ECS", "ErrorCaptureState"),
        ("RN", "RecordNumber"),
        ("RID", "RecordID"),
        ("FC", "FoundCount"),
        ("TRC", "TotalRecordCount"),
        ("ROS", "RecordOpenState"),
        ("ROC", "RecordOpenCount"),
        ("RMC", "RecordModificationCount"),
        ("LN", "LayoutName"),
        ("LNo", "LayoutNumber"),
        ("LTN", "LayoutTableName"),
        ("WN", "WindowName"),
        ("WM", "WindowMode"),
    ]
    .iter()
    .map(|(k, p)| format!("\"{k}=\" & Get ( {p} )"))
    .collect::<Vec<_>>()
    .join(" & \"|\" & ");
    let dv = "SP=|SN=|SR=|LE=0|LMC=2|SAS=0|TOS=0|AAS=1|ECS=0|RN=2|RID=4|FC=69|TRC=69|ROS=0|ROC=0|RMC=2|LN=fnd|LNo=1|LTN=fnd|WN=gt|WM=0";
    check(&mut ctx, &[(&formula, dv, 0)]);
    // CAL-33 v1.1 §5: RecordNumber and RecordID are numbers (9 < 10).
    ctx.flags.insert("recordnumber".into(), Value::text("9"));
    ctx.flags.insert("recordid".into(), Value::text("9"));
    check(
        &mut ctx,
        &[
            ("Get ( RecordNumber ) < 10", "1", 0),
            ("Get ( RecordID ) < 10", "1", 0),
        ],
    );
}

#[test]
fn cal31_file_and_system_gets() {
    let mut ctx = MemoryContext::default();
    ctx.flags.insert("filename".into(), Value::text("gs"));
    ctx.flags
        .insert("filepath".into(), Value::text("file:/C:/Users/u/gs.fmp12"));
    ctx.flags.insert("filesize".into(), Value::text("450560"));
    check(
        &mut ctx,
        &[
            // F01, F02, the host's file; FileSize a number.
            ("Get ( FileName )", "gs", 0),
            ("Left ( Get ( FilePath ) ; 6 )", "file:/", 0),
            (
                "Get ( FileSize ) < 10 ^ Length ( Get ( FileSize ) )",
                "1",
                0,
            ),
            // F03: folders start and end with `/`.
            ("Left ( Get ( DocumentsPath ) ; 1 )", "/", 0),
            ("Right ( Get ( DocumentsPath ) ; 1 )", "/", 0),
            ("Right ( Get ( DesktopPath ) ; 1 )", "/", 0),
            ("Right ( Get ( TemporaryPath ) ; 1 )", "/", 0),
            // F05: text.
            ("Get ( ApplicationVersion )", "Pro 26.0.1", 0),
            // §2.1: empty without a plug-in, a data file or a cache file.
            ("Get ( InstalledFMPlugins )", "", 0),
            ("Get ( OpenDataFileInfo )", "", 0),
        ],
    );
    calc::functions::remove_temporary_folder();
    if cfg!(windows) {
        check(
            &mut ctx,
            &[
                // F04, F06, F07, F08.
                ("Get ( SystemDrive )", "/C:/", 0),
                ("Get ( SystemPlatform )", "-2", 0),
                ("Get ( SystemPlatform ) < -1.5", "1", 0),
                ("Get ( Device )", "2", 0),
                ("Get ( Device ) < 10", "0", 0),
                ("PatternCount ( Get ( SystemVersion ) ; \".\" )", "1", 0),
                ("Get ( SystemAppearance )", "", 0),
            ],
        );
    }
}

#[test]
fn cal35_clock_gets() {
    let mut ctx = MemoryContext::default();
    let off = calc::functions::utc_offset_secs() * 1000;
    let d04 = "Let ( [ ts = Get ( CurrentTimestamp ) ; ms = Get ( CurrentTimeUTCMilliseconds ) ] ; GetAsNumber ( ts ) * 1000 - ms )";
    let (got, _) = run(d04, &mut ctx);
    let diff: i64 = got.parse().unwrap();
    // D04: the offset, less the milliseconds the whole seconds drop.
    assert!(diff <= off && diff > off - 2000, "{diff} vs {off}");
    check(
        &mut ctx,
        &[
            // D01, D02: a date and a time keep their type.
            (
                "Let ( d = Get ( CurrentDate ) ; GetAsNumber ( d + 1 ) - GetAsNumber ( d ) )",
                "1",
                0,
            ),
            (
                "Let ( t = Get ( CurrentTime ) ; GetAsNumber ( t ) = Int ( GetAsNumber ( t ) ) )",
                "1",
                0,
            ),
            (
                "Let ( t = Get ( CurrentTime ) ; GetAsNumber ( t + .75 ) - GetAsNumber ( t ) )",
                ".75",
                0,
            ),
            // D05, a local file: the host's clock is this one.
            (
                "Abs ( GetAsNumber ( Get ( CurrentTimestamp ) - Get ( CurrentHostTimestamp ) ) ) <= 1",
                "1",
                0,
            ),
            // §2.1: the UTC counts are numbers.
            (
                "Let ( n = Get ( CurrentTimeUTCMicroseconds ) ; n < 10 ^ Length ( n ) )",
                "1",
                0,
            ),
        ],
    );
}

#[test]
fn cal38_39_network_and_other_gets() {
    let mut ctx = MemoryContext {
        locale: fmlocale::fr_fr(),
        ..Default::default()
    };
    check(
        &mut ctx,
        &[
            // CAL-38 N1–N6, N8, N9, N12.
            ("Get ( ConnectionState )", "0", 0),
            ("GetAsNumber ( Get ( ConnectionState ) ) + 1", "1", 0),
            (
                "\"[\" & Get ( ConnectionAttributes ) & \"] \" & Length ( Get ( ConnectionAttributes ) )",
                "[] 0",
                0,
            ),
            ("\"[\" & Get ( HostApplicationVersion ) & \"]\"", "[]", 0),
            ("\"[\" & Get ( HostIPAddress ) & \"]\"", "[]", 0),
            (
                "\"[\" & Get ( NetworkType ) & \"] \" & Length ( Get ( NetworkType ) )",
                "[] 0",
                0,
            ),
            (
                "IsEmpty ( Get ( HostApplicationVersion ) ) & IsEmpty ( Get ( HostIPAddress ) ) & IsEmpty ( Get ( NetworkType ) )",
                "111",
                0,
            ),
            ("PatternCount ( Get ( SystemIPAddress ) ; \":\" )", "0", 0),
            ("Right ( Get ( SystemIPAddress ) ; 1 ) = ¶", "0", 0),
            (
                "PatternCount ( ¶ & Get ( SystemIPAddress ) & ¶ ; ¶ & \"127.0.0.1\" & ¶ )",
                "0",
                0,
            ),
            (
                "Get ( MultiUserState ) & \" \" & Get ( NetworkProtocol ) & \" \" & Get ( UserCount )",
                "0 TCP/IP 1",
                0,
            ),
            // CAL-31 §2.1: in a French file `+ 0` keeps a text's digits.
            ("Get ( ApplicationVersion ) + 0", "2601", 0),
            // CAL-39 O01–O03, O05, O06 (a file in Français).
            ("Get ( NetworkProtocol )", "TCP/IP", 0),
            ("Get ( MultiUserState ) < 0,5", "1", 0),
            ("Get ( TextRulerVisible ) < 0,5", "1", 0),
            ("Length ( Get ( UUID ) )", "36", 0),
            // At most 58 digits (CAL-37 Annex A: no leading zero).
            ("Length ( Get ( UUIDNumber ) ) ≤ 58", "1", 0),
            ("Length ( Get ( UUIDNumber ) ) > 50", "1", 0),
            (
                "Let ( n = Get ( UUIDNumber ) ; n < 10 ^ Length ( n ) )",
                "1",
                0,
            ),
            (
                "JSONGetElement ( Get ( FileLocaleElements ) ; \"LocaleID.IDNum\" )",
                "24",
                0,
            ),
            (
                "JSONGetElement ( Get ( FileLocaleElements ) ; \"Misc.Active\" )",
                "0",
                0,
            ),
        ],
    );
    if cfg!(windows) {
        check(&mut ctx, &[("Length ( Get ( HostName ) ) > 0", "1", 0)]);
    }
    // Two UUIDs differ.
    let (a, _) = run("Get ( UUID ) = Get ( UUID )", &mut ctx);
    assert_eq!(a, "0");
}
