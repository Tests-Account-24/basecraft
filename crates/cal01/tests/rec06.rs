//! REC-06 v1.0 §3 N13, U01, U02: `Get ( UUID )` and `Get ( UUIDNumber )`.
//! The samples are random, so each is checked for its format and marks
//! only, and so is every value cal01 generates; and `GetNextSerialValue`
//! reaches the context. `rec06_summary` prints them (`--nocapture`).
#![allow(clippy::panic, clippy::type_complexity)]

use cal01::{Context, LocaleElements, MemoryContext, Value, evaluate};

fn loc() -> &'static LocaleElements {
    fmlocale::fr_fr()
}

/// 8-4-4-4-12 uppercase hex, the third character of the third group `4`,
/// the first of the fourth `8`–`B`.
fn uuid_ok(u: &str) -> bool {
    let groups: Vec<&str> = u.split('-').collect();
    u.len() == 36
        && groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|g| g.chars().all(|c| matches!(c, '0'..='9' | 'A'..='F')))
        && groups[2].as_bytes()[2] == b'4'
        && matches!(groups[3].as_bytes()[0], b'8' | b'9' | b'A' | b'B')
}

/// A decimal below 2^192 without leading zero, whose 48 hex digits have a
/// `4` at digit 31 and `8`–`B` at digit 33.
fn number_ok(n: &str) -> bool {
    if n.is_empty() || n.starts_with('0') || !n.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let mut bytes = [0u8; 24];
    for d in n.bytes() {
        let mut carry = u32::from(d - b'0');
        for x in bytes.iter_mut().rev() {
            let v = u32::from(*x) * 10 + carry;
            *x = v as u8;
            carry = v >> 8;
        }
        if carry != 0 {
            return false;
        }
    }
    let hex: Vec<u8> = bytes
        .iter()
        .flat_map(|b| format!("{b:02X}").into_bytes())
        .collect();
    hex[30] == b'4' && matches!(hex[32], b'8' | b'9' | b'A' | b'B')
}

const N13: &str = "4860DC24-120B-7040-8000-52ACE0BB6E96|B72A79DC-DD5D-C54C-8BBA-ACC5E9C495AE|36|1204341603047688095118312646138462023946002948319699983453|5546324281443341557503496272046211842557308701284998161865|58|D91F2D8C-CC76-224C-9D7B-3C33360CFBF3";

const U01: &[&str] = &[
    "3F08CBAB-D0EB-5344-9B47-C6342BB74BB9 2119604102786599020285040379005759554553234220191125935632",
    "C8E1CB5A-BC53-B84B-87B8-90E030708E12 6211069125350512752361330811866972389185882402119351130958",
    "77ECA5AE-8CFC-6447-8C15-EC7FD984AA54 5596526431776268864321527164786172025861839817642952172910",
    "540E152A-BE1D-8A43-AA13-10828361356F 658408172726510436328663828936282987830146076674101419297",
    "5F9633F9-2908-A24D-A5A0-0313135771FE 2177921534373419491906547717910144916882900822593367629149",
    "F4B6812C-0E78-7245-B6FD-51C6C19E74EC 3200240060092427593853750536041131507022550472038704087249",
    "26DE486A-CB18-A44F-84F2-8571E33FF375 775161504336416050052639186020533547267584293613252068954",
    "56836B0F-CFBA-A544-86D3-3C4B5B7B538D 2708251991561995445879600311167150674754235137291817566912",
    "517083F0-119F-DF40-8ACC-8A9A8C847EF8 3258369044980918261271897169058685918015838978190880271039",
    "70C828B2-5AEB-3C42-9B4E-FDE5ECD51AFC 2011024054815606465795560981437075301684675508683984804864",
    "E1CCC348-E35B-D048-8A89-6919B3D14646 4315811164714207432749540532192265792024541453799487422912",
    "BE2A1C88-CFE1-0643-BEE0-27EC01F90C63 1798527224567194726140441691156100457985846220526649412768",
];

const U02: &[&str] = &[
    "1F857F60-4121-204B-9CD8-B3348F133D3E 3671996190481718944508020599124022225743237424026009924594",
    "8A1A683D-3BAB-2B41-B28F-FD6FDEF82094 5746502623630612722164345108774982447505278783404408810979",
    "0F06F2C7-2465-9641-9E9E-1826E36E3F04 4200638676869139620206299567585937016844941441762898128368",
    "4BB65CBA-E920-174A-A134-4D6223E4DC41 4610452854707652260658525105512957147998570999477760039420",
    "CEAA0B43-2F93-9348-81C7-B7CC9C62B0F2 254883870318843293625556031396160233089272784190002822576",
    "38150300-7BDB-5B4B-8A17-3ECA0A7DA25C 1492673242162176404493997441129961165494376198414436744017",
    "4ED66F03-D156-744D-85AB-A3CE567CA2D3 503431586357949539938528566261890812724669274259003340855",
    "3D522CD5-FC22-C64A-AD75-6CB63AA21872 2609846536831904721214402484223653107112768213131460465896",
    "BB32707D-BECC-3944-B840-3A76A647DBCE 2678826336588864774409465138473776551573440250409071977792",
    "B2306155-9265-D449-A9A0-97FEC2125AC5 4156660812066666806014763205313100311126509591350850811443",
    "D6B03FA3-ADFB-1B4F-8CBD-D1C57CDF9FF7 1967724619400608187670855835809425514282616086348188221520",
    "3D140607-6384-9C4E-AE17-C0F521737ED0 595489591878320825779294738160235380730870336099840781210",
];

/// `uuid number` pairs, each well formed.
fn pairs_ok(pairs: &[String]) -> Result<(), String> {
    for p in pairs {
        match p.split_once(' ') {
            Some((u, n)) if uuid_ok(u) && number_ok(n) => {}
            _ => return Err(format!("bad pair {p:?}")),
        }
    }
    Ok(())
}

/// N13's seven parts: two UUIDs, 36, two numbers, their length, a UUID.
fn n13_ok(s: &str) -> Result<(), String> {
    let p: Vec<&str> = s.split('|').collect();
    let ok = p.len() == 7
        && uuid_ok(p[0])
        && uuid_ok(p[1])
        && p[0] != p[1]
        && p[2] == "36"
        && number_ok(p[3])
        && number_ok(p[4])
        && p[3] != p[4]
        && (p[5] == "57" || p[5] == "58")
        && p[5] == p[4].len().to_string()
        && uuid_ok(p[6]);
    if ok { Ok(()) } else { Err(format!("{s:?}")) }
}

fn ctx(seed: u64) -> MemoryContext {
    MemoryContext {
        table: "fnd".into(),
        seed: Some(seed),
        ..MemoryContext::default()
    }
}

/// N13 evaluated; `fnd::Clé primaire` is a stored `Get ( UUID )`.
fn n13_generated(seed: u64) -> String {
    let mut c = ctx(seed);
    let key = evaluate("Get ( UUID )", loc(), &mut c).text(loc());
    c.fields
        .push(("fnd".into(), "Clé primaire".into(), Value::Text(key)));
    evaluate(
        "Get ( UUID ) & \"|\" & Get ( UUID ) & \"|\" & Length ( Get ( UUID ) ) & \"|\" & Get ( UUIDNumber ) & \"|\" & Get ( UUIDNumber ) & \"|\" & Length ( Get ( UUIDNumber ) ) & \"|\" & fnd::Clé primaire",
        loc(),
        &mut c,
    )
    .text(loc())
}

/// 12 × `Get ( UUID ) & " " & Get ( UUIDNumber )`.
fn u_generated(seed: u64) -> Vec<String> {
    let mut c = ctx(seed);
    (0..12)
        .map(|_| evaluate("Get ( UUID ) & \" \" & Get ( UUIDNumber )", loc(), &mut c).text(loc()))
        .collect()
}

type R = Result<(), String>;

fn t_n13() -> R {
    n13_ok(N13)?;
    n13_ok(&n13_generated(13))
}

fn t_u01() -> R {
    pairs_ok(&U01.iter().map(|s| s.to_string()).collect::<Vec<_>>())?;
    pairs_ok(&u_generated(1))
}

fn t_u02() -> R {
    pairs_ok(&U02.iter().map(|s| s.to_string()).collect::<Vec<_>>())?;
    let (a, b) = (u_generated(2), u_generated(3));
    pairs_ok(&b)?;
    match a == b {
        true => Err("two runs gave the same values".into()),
        false => Ok(()),
    }
}

const ALL: &[(&str, fn() -> R)] = &[("N13", t_n13), ("U01", t_u01), ("U02", t_u02)];

fn check(id: &str) {
    match ALL.iter().find(|a| a.0 == id).map(|a| a.1()) {
        Some(Ok(())) => {}
        Some(Err(m)) => panic!("{id}: {m}"),
        None => panic!("no vector {id}"),
    }
}

#[test]
fn n13() {
    check("N13");
}
#[test]
fn u01() {
    check("U01");
}
#[test]
fn u02() {
    check("U02");
}

#[test]
fn rec06_summary() {
    let fail: Vec<String> = ALL
        .iter()
        .filter_map(|(id, f)| f().err().map(|m| format!("{id}: {m}")))
        .collect();
    println!(
        "REC-06 UUID vectors: {} passed, {} failed",
        ALL.len() - fail.len(),
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}

// ------------------------------------------------ beyond the vectors

/// A fixed source gives fixed values; the text order swaps the third
/// group's bytes; the number is the 8 prefix bytes then the text bytes.
#[test]
fn fixed_source() {
    let mut next = 0u64;
    let mut rng = || {
        next += 1;
        0x0123_4567_89AB_CDEF_u64.wrapping_mul(next)
    };
    let b = cal01::uuid_bytes(&mut rng);
    assert_eq!(b[6] >> 4, 4);
    assert_eq!(b[8] >> 6, 2);
    let t = cal01::uuid_text(&b);
    assert!(uuid_ok(&t), "{t}");
    assert_eq!(&t[14..18], &format!("{:02X}{:02X}", b[7], b[6]));
    let n = cal01::uuid_number([0; 8], &b);
    let want = u128::from_str_radix(&t.replace('-', ""), 16).map(|x| x.to_string());
    assert_eq!(Ok(n), want);
    assert_eq!(cal01::uuid_number([0; 8], &[0; 16]), "0");
    let a = evaluate("Get ( UUID )", loc(), &mut ctx(7)).text(loc());
    assert_eq!(a, evaluate("Get ( UUID )", loc(), &mut ctx(7)).text(loc()));
}

/// `GetNextSerialValue` evaluates its arguments and asks the context.
#[test]
fn get_next_serial_value() {
    struct C(MemoryContext);
    impl Context for C {
        fn field(&self, t: Option<&str>, n: &str) -> Result<Value, u32> {
            self.0.field(t, n)
        }
        fn variable(&self, n: &str, r: i64) -> Value {
            self.0.variable(n, r)
        }
        fn set_variable(&mut self, n: &str, r: i64, v: Value) {
            self.0.set_variable(n, r, v);
        }
        fn get(&self, p: &str) -> Value {
            self.0.get(p)
        }
        fn current_year(&self) -> i32 {
            2026
        }
        fn next_serial_value(&self, file: &str, field: &str) -> Value {
            Value::Text(match field.to_lowercase().as_str() {
                "sn" | "fnd::sn" | "c::sn" if file.is_empty() || file == "ser" => "5".into(),
                _ => String::new(),
            })
        }
    }
    let mut c = C(ctx(0));
    let r = evaluate(
        "GetNextSerialValue ( \"ser\" ; \"sN\" ) & \"|\" & GetNextSerialValue ( \"\" ; \"fnd::sN\" ) & \"|\" & GetNextSerialValue ( \"ser\" ; \"fnd::t\" ) & \"|\" & GetNextSerialValue ( \"ser\" ; \"fnd::nope\" ) & \"|\" & GetNextSerialValue ( \"ser\" ; \"C::sN\" ) & \"|\" & GetNextSerialValue ( \"ser\" ; \"FND::SN\" )",
        loc(),
        &mut c,
    );
    assert_eq!(r.text(loc()), "5|5|||5|5");
}
