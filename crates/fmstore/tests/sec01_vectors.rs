//! SEC-01 v1.0 §3: the password transform and hash (P01–P08), key `0A`
//! (T01–T07), the matching rules (L01–L05) and the forced change (L08);
//! RFC 2202 / RFC 6070 vectors for HMAC-SHA1 and PBKDF2-HMAC-SHA1; the
//! v1.1–v1.4 writer, tag, numbering (L22), expiry (L24) and state (L25)
//! vectors.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use fmstore::accounts::{
    self, Account, CHANGE_REQUIRED, ChangeRefusal, INACTIVE, MASK, Refusal, SetTime,
};

fn hex(s: &str) -> Vec<u8> {
    let s: String = s.split_whitespace().collect();
    (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect()
}

fn verifier(salt: &str, hash: &str) -> Vec<u8> {
    [vec![1], hex(salt), hex(hash)].concat()
}

#[test]
fn rfc_vectors() {
    let h = |b: &[u8]| hex(&b.iter().map(|x| format!("{x:02x}")).collect::<String>());
    assert_eq!(
        h(&accounts::hmac_sha1(&[0x0b; 20], b"Hi There")),
        hex("b617318655057264e28bc0b6fb378c8ef146be00")
    );
    assert_eq!(
        h(&accounts::hmac_sha1(
            b"Jefe",
            b"what do ya want for nothing?"
        )),
        hex("effcdf6ae5eb2fa2d27416d5f184df9c259a7c79")
    );
    assert_eq!(
        h(&accounts::hmac_sha1(
            &[0xaa; 80],
            b"Test Using Larger Than Block-Size Key - Hash Key First"
        )),
        hex("aa4ae5e15272d00e95705637ce8a3b55ed402112")
    );
    for (c, len, p, s, out) in [
        (
            1,
            20,
            &b"password"[..],
            &b"salt"[..],
            "0c60c80f961f0e71f3a9b524af6012062fe037a6",
        ),
        (
            2,
            20,
            b"password",
            b"salt",
            "ea6c014dc72d6f8ccd1ed92ace1d41f0d8de8957",
        ),
        (
            4096,
            20,
            b"password",
            b"salt",
            "4b007901b765489abead49d926f721d065a429c1",
        ),
        (
            4096,
            25,
            b"passwordPASSWORDpassword",
            b"saltSALTsaltSALTsaltSALTsaltSALTsalt",
            "3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038",
        ),
    ] {
        assert_eq!(accounts::pbkdf2_sha1(p, s, c, len), hex(out), "c={c}");
    }
}

#[test]
fn p01_p07_transform_and_hash() {
    for (id, pw, p, salt, hash) in [
        (
            "P01",
            "pw1",
            "46196C124D50",
            "C5BE1483125C6B06C6C4",
            "1745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1",
        ),
        (
            "P02",
            "pw1",
            "46196C124D50",
            "77DBC3FDDCEEDCCD9271",
            "29EE88A84A8650BF934FD64F0F44835E4E02F3DB",
        ),
        (
            "P03",
            "pw2",
            "46196C124D53",
            "C5BE1483125C6B06C6C4",
            "634DC5B3B20CD7390ADE7346CF0AC9B8DB85D66C",
        ),
        (
            "P04",
            "Zz9",
            "46336C1F4D58",
            "34FAA0AF5C0CD2992ED1",
            "CB2A77CC84771C7B927AD4D678F6BDAA9ED49F83",
        ),
        (
            "P05",
            "é€😀",
            "460C6F646DCDB358AC2C",
            "3CFE0DD67D5E425F9D56",
            "FC0DAA2DE55A8FFD5E5F85460BA40655527F50A1",
        ),
        (
            "P06",
            "",
            "",
            "951E5E881D2E0B4C48E1",
            "B94C43B7DF3660B87AFD71695D98129DEF1AD5D6",
        ),
        (
            "P07",
            "Xq7#mZ2$vL9@Pw4&",
            "46316C144D566B46724120136E512E24CA4A23DCA5627134B64DF5C56D34464F",
            "375EF441159692DF858A",
            "D6C341A458FE5074FDB8B9BCD6FC16E26C19D7C2",
        ),
    ] {
        assert_eq!(accounts::password_bytes(pw), hex(p), "{id} P");
        assert_eq!(
            accounts::password_hash(pw, &hex(salt)),
            hex(hash),
            "{id} hash"
        );
    }
    // P03: pw2 against P01's verifier is refused.
    let p01 = verifier(
        "C5BE1483125C6B06C6C4",
        "1745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1",
    );
    assert!(accounts::check_verifier(&p01, "pw1"));
    assert!(!accounts::check_verifier(&p01, "pw2"));
    // P05 typed decomposed gives the same P (NFD).
    assert_eq!(
        accounts::password_bytes("e\u{301}€😀"),
        accounts::password_bytes("é€😀")
    );
}

#[test]
fn p08_mask_repeats() {
    let pw: String = ('a'..='z')
        .chain('A'..='Z')
        .chain('0'..='9')
        .chain('a'..='j')
        .collect();
    assert_eq!(pw.chars().count(), 72);
    let p = accounts::password_bytes(&pw);
    assert_eq!(p.len(), 144);
    let plain: Vec<u8> = pw.encode_utf16().flat_map(u16::to_be_bytes).collect();
    for (i, (a, b)) in p.iter().zip(&plain).enumerate() {
        assert_eq!(a ^ b, MASK[i % 30], "byte {i}");
    }
}

#[test]
fn p01_full_verifier() {
    let v = hex("01 C5BE1483125C6B06C6C4 1745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1 D2FBA447FB");
    let a = Account {
        id: 3,
        name: "k1".into(),
        verifier: v,
        ..Default::default()
    };
    assert!(accounts::verify(&a, "pw1"));
    assert!(!accounts::verify(&a, "Pw1"));
    assert!(!accounts::verify(&a, "pw1 "));
    assert!(!accounts::verify(&a, ""));
    // Not format 01, or too short: never matches.
    let mut bad = a.clone();
    bad.verifier[0] = 2;
    assert!(!accounts::verify(&bad, "pw1"));
    bad.verifier = vec![1; 20];
    assert!(!accounts::verify(&bad, "pw1"));
}

#[test]
fn t01_t07_set_time() {
    let t = |s: &str| SetTime::decode(&hex(s)).unwrap();
    let t01 = t("08 9FAB06 80 05 95 64 50");
    assert_eq!(
        (t01.year, t01.month, t01.day, t01.seconds, t01.micros),
        (2026, 12, 6, 84_534, 0)
    );
    let t02 = t("0B 9FAB06 80 05 95 64 56 35 39 90");
    assert_eq!((t02.seconds, t02.micros), (84_534, INACTIVE));
    let t03 = t("0B 9FAB06 80 05 95 65 93 73 25 50");
    assert_eq!((t03.seconds, t03.micros), (84_548, CHANGE_REQUIRED));
    let t04 = t("08 900041 80 00 63 53 99");
    assert_eq!(
        (t04.year, t04.month, t04.day, t04.seconds, t04.micros),
        (1024, 1, 1, 0, INACTIVE)
    );
    let t05 = t("05 900041 80 00");
    assert_eq!((t05.year, t05.seconds, t05.micros), (1024, 0, 0));
    let t06 = t("07 9FAADE 80 04 86 25");
    assert_eq!(
        (t06.year, t06.month, t06.day, t06.seconds),
        (2026, 11, 30, 7_514)
    );
    // T07: back to T01 exactly; same date and seconds as T02 without the flag.
    assert_eq!(SetTime { micros: 0, ..t02 }, t01);

    let acc = |s: &str| Account {
        set_time: Some(t(s)),
        ..Default::default()
    };
    assert!(acc("08 9FAB06 80 05 95 64 50").active());
    assert!(!acc("0B 9FAB06 80 05 95 64 56 35 39 90").active());
    let c = acc("0B 9FAB06 80 05 95 65 93 73 25 50");
    assert!(c.active() && c.change_required());
    assert!(!acc("08 900041 80 00 63 53 99").active());
}

fn k(id: u32, name: &str, salt: &str, hash: &str) -> Account {
    Account {
        id,
        name: name.into(),
        verifier: verifier(salt, hash),
        privilege_set: 3,
        set_time: SetTime::decode(&hex("08 9FAB06 80 05 95 64 50")),
        ..Default::default()
    }
}

fn file_accounts() -> Vec<Account> {
    vec![
        Account {
            id: 1,
            name: "[Invité]".into(),
            ..Default::default()
        },
        k(
            2,
            "Admin",
            "951E5E881D2E0B4C48E1",
            "B94C43B7DF3660B87AFD71695D98129DEF1AD5D6",
        ),
        k(
            3,
            "k1",
            "C5BE1483125C6B06C6C4",
            "1745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1",
        ),
        k(
            4,
            "k3",
            "34FAA0AF5C0CD2992ED1",
            "CB2A77CC84771C7B927AD4D678F6BDAA9ED49F83",
        ),
        k(
            5,
            "k4",
            "3CFE0DD67D5E425F9D56",
            "FC0DAA2DE55A8FFD5E5F85460BA40655527F50A1",
        ),
        // k5 has no password (P06's salt and hash).
        k(
            6,
            "k5",
            "951E5E881D2E0B4C48E1",
            "B94C43B7DF3660B87AFD71695D98129DEF1AD5D6",
        ),
    ]
}

#[test]
fn l01_l05_matching_rules() {
    let a = file_accounts();
    assert_eq!(accounts::login(&a, "K1", "pw1").unwrap().name, "k1"); // L01
    assert_eq!(accounts::login(&a, "k1", "Pw1"), Err(Refusal::Invalid)); // L02
    assert_eq!(accounts::login(&a, " k1", "pw1"), Err(Refusal::Invalid)); // L03
    assert_eq!(accounts::login(&a, "k3", "Zz9 "), Err(Refusal::Invalid)); // L04
    assert!(accounts::login(&a, "k3", "Zz9").is_ok());
    assert!(accounts::login(&a, "k5", "").is_ok()); // L05
    assert!(accounts::login(&a, "k4", "é€😀").is_ok());
    // The guest is never looked up by name.
    assert!(accounts::find(&a, "[Invité]").is_none());
    // An inactive account is refused, even with its password.
    let mut b = a.clone();
    b[2].set_time = SetTime::decode(&hex("0B 9FAB06 80 05 95 64 56 35 39 90"));
    assert_eq!(accounts::login(&b, "k1", "pw1"), Err(Refusal::Inactive));
    assert_eq!(accounts::login(&b, "k1", "nope"), Err(Refusal::Inactive));
}

#[test]
fn l08_forced_change() {
    let a = &file_accounts()[2]; // k1 / pw1
    let r = |old, new, confirm| accounts::check_change(a, old, new, confirm);
    assert_eq!(r("pw2", "x", "x"), Err(ChangeRefusal::WrongOld));
    assert_eq!(r("pw1", "pw1", "pw1"), Err(ChangeRefusal::Same));
    assert_eq!(r("pw1", "new", "other"), Err(ChangeRefusal::Mismatch));
    assert_eq!(r("pw1", "", ""), Ok(()));
    assert!(ChangeRefusal::WrongOld.back_to_login());
    assert!(ChangeRefusal::Same.back_to_login());
    assert!(!ChangeRefusal::Mismatch.back_to_login());
    assert_eq!(ChangeRefusal::WrongOld.message(), accounts::REFUSED);
}

// ---------------------------------------------------------------- v1.1

use fmstore::accounts::{AccountChange, AccountError, TagParts};
use fmstore::tables::Author;

const P01_VERIFIER: &str =
    "01 C5BE1483125C6B06C6C4 1745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1 D2FBA447FB";
const I01_SEED: &str = "D828B3B39B37884A808A4742CF95B675 6B0CCBCA";

fn i01_tag(v: &[u8]) -> [u8; 16] {
    let (t, s) = (hex("08 9FAB06 80 05 95 64 50"), hex("01 03"));
    accounts::tag(
        &hex(I01_SEED),
        &TagParts {
            id: 3,
            name: "k1",
            verifier: v,
            set_time: Some(&t),
            privilege_set: Some(&s),
            ..Default::default()
        },
    )
    .unwrap()
}

#[test]
fn i01_k1_tag() {
    let (v, t, s) = (
        hex(P01_VERIFIER),
        hex("08 9FAB06 80 05 95 64 50"),
        hex("01 03"),
    );
    let p = TagParts {
        id: 3,
        name: "k1",
        verifier: &v,
        set_time: Some(&t),
        privilege_set: Some(&s),
        ..Default::default()
    };
    let input = accounts::tag_input(&hex(I01_SEED), &p).unwrap();
    assert_eq!(
        input,
        hex(
            "D828B3B39B37884A808A4742CF95B675 6B0CCBCA 020103 00 006B0031
             01C5BE1483125C6B06C6C41745B0C4E9166D3453B3BD53FD59BAA0EE9DCBA1
             09089FAB068005956450 020103"
        )
    );
    assert_eq!(input.len(), 72);
    assert_eq!(
        i01_tag(&v).to_vec(),
        hex("E28FF7CF2D2456305C05FF0DAF0F929A")
    );
}

#[test]
fn i02_guest_name_part() {
    let p = TagParts {
        id: 1,
        name: "[Invité]",
        ..Default::default()
    };
    // 02 01 01, type 00, the guest name, no verifier, absent 0A / 0B.
    assert_eq!(
        accounts::tag_input(&[], &p).unwrap(),
        hex("020101 00 005BE002005D 06059000418000 020100")
    );
}

#[test]
fn i03_i04_tail() {
    let v = hex(P01_VERIFIER);
    assert_eq!(v[12] & 0x1F, 5);
    assert_eq!(accounts::verifier_tail(&v).unwrap(), hex("D2FBA447FB"));
    assert_eq!(v[31], 0x17 ^ 0xC5);
    assert!(accounts::verifier_valid(&v));
    assert!(accounts::verifier_valid(&v[..31])); // no tail: valid (deduced)
    assert!(!accounts::verifier_valid(&v[..30]));
    assert!(!accounts::verifier_valid(&v[..35]));
    let mut b = v.clone();
    b[0] = 2;
    assert!(!accounts::verifier_valid(&b));
    // I04: any tail byte changed → invalid → part 5 dropped → mismatch.
    for i in 31..36 {
        let mut bad = v.clone();
        bad[i] ^= 1;
        assert!(!accounts::verifier_valid(&bad));
        assert_ne!(i01_tag(&bad), i01_tag(&v));
        assert_eq!(i01_tag(&bad), i01_tag(&[]));
    }
}

#[test]
fn verifier_made_with_tail() {
    let salt: [u8; 10] = hex("C5BE1483125C6B06C6C4").try_into().unwrap();
    assert_eq!(accounts::make_verifier("pw1", &salt), hex(P01_VERIFIER));
    let n = accounts::new_verifier("pw1");
    assert!(accounts::verifier_valid(&n) && accounts::check_verifier(&n, "pw1"));
    assert_ne!(n[1..11], accounts::new_verifier("pw1")[1..11]);
}

#[test]
fn record_key_128_refused() {
    let p = TagParts {
        id: 128,
        ..Default::default()
    };
    assert!(matches!(
        accounts::tag_input(&[], &p),
        Err(AccountError::Unsupported(_))
    ));
}

#[test]
fn t01_t06_encode() {
    for s in [
        "08 9FAB06 80 05 95 64 50",
        "0B 9FAB06 80 05 95 64 56 35 39 90",
        "0B 9FAB06 80 05 95 65 93 73 25 50",
        "08 900041 80 00 63 53 99",
        "05 900041 80 00",
        "07 9FAADE 80 04 86 25",
    ] {
        assert_eq!(SetTime::decode(&hex(s)).unwrap().encode(), hex(s), "{s}");
    }
    assert_eq!(
        SetTime::guest(INACTIVE).encode(),
        hex("08 900041 80 00 63 53 99")
    );
}

fn blank() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../fmp12/assets/blank.fmp12"
    ))
    .unwrap()
}

/// I06 on the repo's FileMaker-made file: every stored `04` recomputes.
#[test]
fn i06_blank_file_tags() {
    let f = blank();
    assert!(accounts::file_seed(&f).unwrap().is_some());
    assert_eq!(accounts::check_tags(&f).unwrap(), Vec::<u32>::new());
    let a = accounts::read_accounts(&f).unwrap();
    assert!(a.iter().all(|a| accounts::verifier_valid(&a.verifier)));
}

fn change(f: &mut Vec<u8>, id: u32, c: AccountChange) -> Result<(), AccountError> {
    let who = Author {
        user: "tester",
        account: "Admin",
    };
    accounts::change_account(f, id, &c, now(), who)
}

fn now() -> SetTime {
    SetTime::decode(&hex("08 9FAB06 80 05 95 64 50")).unwrap()
}

/// I05-like round trip in a temp copy: create, change, delete, reopen,
/// recompute every tag, check the passwords set here.
#[test]
fn i05_round_trip() {
    let dir = std::env::temp_dir().join(format!("sec01_rt_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rt.fmp12");
    std::fs::write(&path, blank()).unwrap();
    let who = Author {
        user: "tester",
        account: "Admin",
    };
    let mut f = std::fs::read(&path).unwrap();
    let add = |f: &mut Vec<u8>, n: &str, p: &str, s: u32| {
        accounts::create_account(f, n, &accounts::new_verifier(p), s, 0, now(), who)
    };
    assert_eq!(add(&mut f, "k1", "pw1", 3), Ok(3));
    assert_eq!(add(&mut f, "k2", "é€😀", 2), Ok(4));
    assert_eq!(add(&mut f, "k3", "", 3), Ok(5));
    assert_eq!(add(&mut f, "K1", "x", 3), Err(AccountError::Duplicate));
    assert_eq!(add(&mut f, "", "x", 3), Err(AccountError::EmptyName));
    // v1.2 (L17): a verifier without its tail is written as it is.
    let short = &hex(P01_VERIFIER)[..31]; // N = 5, tail cut
    let k9 = accounts::create_account(&mut f, "k9", short, 3, 0, now(), who).unwrap();
    let a9 = accounts::read_accounts(&f).unwrap();
    assert_eq!(accounts::find(&a9, "k9").unwrap().verifier, short);
    assert_eq!(accounts::check_tags(&f).unwrap(), Vec::<u32>::new());
    accounts::delete_account(&mut f, k9, who).unwrap();
    let bad = [&[2u8][..], &short[1..]].concat();
    assert!(matches!(
        accounts::create_account(&mut f, "k8", &bad, 3, 0, now(), who),
        Err(AccountError::Unsupported(_))
    ));
    let guest_before = accounts::read_accounts(&f).unwrap()[0].clone();
    assert!(!guest_before.active());
    // N = 0: 31 bytes is the whole verifier; written, then deleted.
    let zero = (0u8..=255)
        .map(|i| accounts::make_verifier("z", &[i; 10]))
        .find(|v| v.len() == 31)
        .unwrap();
    let kz = accounts::create_account(&mut f, "kz", &zero, 3, 0, now(), who).unwrap();
    accounts::delete_account(&mut f, kz, who).unwrap();
    change(
        &mut f,
        3,
        AccountChange {
            privilege_set: Some(2),
            description: Some("desc é".into()),
            change_required: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    change(
        &mut f,
        4,
        AccountChange {
            verifier: Some(accounts::new_verifier("pw9")),
            name: Some("k2b".into()),
            active: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    let on = AccountChange {
        active: Some(true),
        ..Default::default()
    };
    change(&mut f, 1, on).unwrap();
    let pw = AccountChange {
        verifier: Some(accounts::new_verifier("x")),
        ..Default::default()
    };
    assert_eq!(change(&mut f, 1, pw), Err(AccountError::Guest));
    accounts::delete_account(&mut f, 5, who).unwrap();
    assert_eq!(
        accounts::delete_account(&mut f, 1, who),
        Err(AccountError::Guest)
    );
    std::fs::write(&path, &f).unwrap();

    let f = std::fs::read(&path).unwrap();
    assert_eq!(accounts::check_tags(&f).unwrap(), Vec::<u32>::new());
    let a = accounts::read_accounts(&f).unwrap();
    let names: Vec<&str> = a.iter().skip(1).map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Admin", "k1", "k2b"]);
    assert!(a[0].active());
    // v1.2 (L21): activated, the guest has its own name's verifier, a new
    // salt, and keeps its 1024-01-01 `0A` (T05).
    assert!(accounts::verify(&a[0], accounts::GUEST_NAME_TEXT));
    assert_ne!(a[0].verifier[1..11], guest_before.verifier[1..11]);
    assert_eq!(a[0].set_time, Some(SetTime::guest(0)));
    let k1 = accounts::login(&a, "K1", "pw1").unwrap();
    assert!(k1.change_required() && k1.privilege_set == 2);
    assert_eq!(k1.description, "desc é");
    assert_eq!(accounts::login(&a, "k2b", "pw9"), Err(Refusal::Inactive));
    let k2 = accounts::find(&a, "k2b").unwrap();
    assert!(accounts::verify(k2, "pw9") && !accounts::verify(k2, "é€😀"));
    assert!(accounts::find(&a, "k3").is_none());
    assert!(a.iter().all(|a| accounts::verifier_valid(&a.verifier)));
    // Clearing the flag restores 0A exactly (T07).
    let mut f2 = f.clone();
    let off = AccountChange {
        change_required: Some(false),
        ..Default::default()
    };
    change(&mut f2, 3, off).unwrap();
    let a2 = accounts::read_accounts(&f2).unwrap();
    assert_eq!(a2[2].set_time, Some(now()));
    assert_eq!(accounts::check_tags(&f2).unwrap(), Vec::<u32>::new());
    std::fs::remove_dir_all(&dir).ok();
}

// ---------------------------------------------------------------- v1.2

/// The guest's name node (§2.5): `10/00` = `00000005 00000003`, `10/01` =
/// SCSU `[`, define window 3 at U+E000, `82`, `]` (XOR `5A`), read as
/// `[` U+E002 `]`; L21: its PBKDF2 input.
#[test]
fn v12_guest_name_and_verifier() {
    let a = accounts::read_accounts(&blank()).unwrap();
    assert_eq!(a[0].name, accounts::GUEST_NAME_TEXT);
    assert_eq!(
        accounts::password_bytes(accounts::GUEST_NAME_TEXT),
        hex("46328C674D3C")
    );
    let g = accounts::guest_verifier();
    assert!(accounts::verifier_valid(&g));
    assert!(accounts::check_verifier(&g, accounts::GUEST_NAME_TEXT));
}

/// L17: k1's verifier cut to 31 bytes is valid; `pw2` refused, `pw1`
/// accepted.
#[test]
fn l17_verifier_without_tail() {
    let v = &hex(P01_VERIFIER)[..31];
    assert!(accounts::verifier_valid(v));
    assert!(accounts::check_verifier(v, "pw1"));
    assert!(!accounts::check_verifier(v, "pw2"));
    // Its tag is the full verifier's: the tail is not part of it.
    assert_eq!(i01_tag(v), i01_tag(&hex(P01_VERIFIER)));
}

/// L16, L18: inactive + change required is +786 432 µs; an inactive
/// account is refused with the right password.
#[test]
fn l16_l18_inactive_and_change_required() {
    let raw = hex("0B 9FAB068005956A68975430");
    let t = SetTime::decode(&raw).unwrap();
    assert_eq!((t.seconds, t.micros), (84_595, INACTIVE + CHANGE_REQUIRED));
    assert_eq!(t.micros, 786_432);
    assert_eq!(t.encode(), raw);
    let mut a = file_accounts();
    a[2].set_time = Some(t);
    assert!(!a[2].active() && a[2].change_required());
    assert_eq!(accounts::login(&a, "k1", "pw1"), Err(Refusal::Inactive));
}

/// L19: new = old after NFD (`é` precomposed, then `e` + U+0301).
#[test]
fn l19_same_after_nfd() {
    let a = &file_accounts()[4]; // k4 / é€😀
    let new = "e\u{301}€😀";
    assert_eq!(
        accounts::check_change(a, "é€😀", new, new),
        Err(ChangeRefusal::Same)
    );
}

// ---------------------------------------------------------------- v1.3–v1.4

/// L22: accounts 1–9, delete 8 and 9 (count 7), then two new accounts
/// get `0A` and `0B` (numbers are not reused); header `00` = `01 0B`,
/// count 9.
#[test]
fn l22_account_numbers() {
    let who = Author {
        user: "tester",
        account: "Admin",
    };
    let mut f = blank();
    let add = |f: &mut Vec<u8>, n: &str| {
        accounts::create_account(f, n, &accounts::new_verifier("x"), 3, 0, now(), who).unwrap()
    };
    for i in 3..=9 {
        assert_eq!(add(&mut f, &format!("k{i}")), i);
    }
    let header = |f: &[u8], k: u8| {
        fmstore::tree::lookup(f, &[vec![0x17], vec![0x01], vec![0x01]], &[k]).unwrap()
    };
    assert_eq!(header(&f, 0x00), Some(hex("01 09")));
    accounts::delete_account(&mut f, 8, who).unwrap();
    accounts::delete_account(&mut f, 9, who).unwrap();
    assert_eq!(header(&f, 0x04), Some(hex("00000007")));
    assert_eq!(add(&mut f, "kA"), 0x0A);
    assert_eq!(add(&mut f, "kB"), 0x0B);
    assert_eq!(header(&f, 0x00), Some(hex("01 0B")));
    assert_eq!(header(&f, 0x04), Some(hex("00000009")));
    assert_eq!(accounts::check_tags(&f).unwrap(), Vec::<u32>::new());
}

/// L24 (§2.6a): with 30 days, at local 2026-12-07 ~04:40, a password set
/// 2026-11-08 05:00 is accepted (29 calendar days); 2026-11-07 05:00,
/// 2026-11-07 03:00 and 2026-11-06 23:00 are refused (211), though less
/// than 30 × 24 h passed for the first. No expiry when the set has none.
#[test]
fn l24_password_expiry_by_calendar_days() {
    let at = |m: u8, d: u8, h: u32| SetTime {
        year: 2026,
        month: m,
        day: d,
        seconds: h * 3600,
        micros: 0,
    };
    let today = (2026, 12, 7);
    let expired = |t: SetTime| accounts::password_expired(&t, today, 30);
    assert!(!expired(at(11, 8, 5)));
    assert!(expired(at(11, 7, 5)));
    assert!(expired(at(11, 7, 3)));
    assert!(expired(at(11, 6, 23)));
    assert!(!accounts::password_expired(&at(1, 1, 0), today, 0));
}

/// L25: the account's state is checked before the password: an inactive
/// account is refused as inactive with its right or a wrong password; an
/// active account with a wrong password, or an unknown name, is refused
/// as invalid.
#[test]
fn l25_inactive_before_password() {
    let mut a = file_accounts();
    a[2].set_time = SetTime::decode(&hex("0B 9FAB06 80 05 95 64 56 35 39 90")); // k1 inactive
    assert_eq!(accounts::login(&a, "k1", "pw1"), Err(Refusal::Inactive));
    assert_eq!(accounts::login(&a, "k1", "wrong"), Err(Refusal::Inactive));
    let a = file_accounts();
    assert_eq!(accounts::login(&a, "k1", "wrong"), Err(Refusal::Invalid));
    assert_eq!(accounts::login(&a, "nobody", "pw1"), Err(Refusal::Invalid));
    assert!(accounts::login(&a, "k1", "pw1").is_ok());
}
