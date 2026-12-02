//! CAL-38 v1.0 §3: the network and server `Get` functions for a local,
//! unshared file. The machine's addresses are replaced by synthetic ones
//! (192.0.2.x, 198.51.100.x; never the machine's), given by the host in an
//! unsorted adapter order with a loopback and IPv6 addresses mixed in.
//! N7 and N10 are machine-dependent (§3): they check the rules here. Run
//! with `--nocapture` for the summary.

use cal01::{MemoryContext, Value, evaluate};

fn host(ips: &str) -> MemoryContext {
    MemoryContext {
        gets: vec![("SystemIPAddress".into(), Value::Text(ips.into()))],
        current_year: 2026,
        ..MemoryContext::default()
    }
}

const HOST_IPS: &str =
    "198.51.100.20\rfe80::1\r127.0.0.1\r192.0.2.7\r2001:db8::5\r198.51.100.3\r::1\r192.0.2.40";

const VECTORS: &[(&str, &str, &str)] = &[
    ("N1", "Get ( ConnectionState )", "0"),
    (
        "N1-type",
        "GetAsNumber ( Get ( ConnectionState ) ) + 1",
        "1",
    ),
    (
        "N2",
        "\"[\" & Get ( ConnectionAttributes ) & \"] \" & Length ( Get ( ConnectionAttributes ) )",
        "[] 0",
    ),
    ("N3", "\"[\" & Get ( HostApplicationVersion ) & \"]\"", "[]"),
    ("N4", "\"[\" & Get ( HostIPAddress ) & \"]\"", "[]"),
    (
        "N5",
        "\"[\" & Get ( NetworkType ) & \"] \" & Length ( Get ( NetworkType ) )",
        "[] 0",
    ),
    (
        "N6",
        "IsEmpty ( Get ( HostApplicationVersion ) ) & IsEmpty ( Get ( HostIPAddress ) ) & IsEmpty ( Get ( NetworkType ) )",
        "111",
    ),
    ("N7", "ValueCount ( Get ( SystemIPAddress ) )", "4"),
    (
        "N8",
        "PatternCount ( Get ( SystemIPAddress ) ; \":\" )",
        "0",
    ),
    ("N9", "Right ( Get ( SystemIPAddress ) ; 1 ) = ¶", "0"),
    // N10, as rules: no loopback, the host's addresses in the host's order.
    (
        "N10",
        "PatternCount ( Get ( SystemIPAddress ) ; \"127.\" ) & \";\" & Substitute ( Get ( SystemIPAddress ) ; ¶ ; \",\" )",
        "0;198.51.100.20,192.0.2.7,198.51.100.3,192.0.2.40",
    ),
    (
        "N11",
        "Let ( L = Get ( SystemIPAddress ) ; L = SortValues ( L ) )",
        "0",
    ),
    (
        "N12",
        "Get ( MultiUserState ) & \" \" & Get ( NetworkProtocol ) & \" \" & Get ( UserCount )",
        "0 TCP/IP 1",
    ),
];

/// Without a host: a local file with no address known.
const DEFAULTS: &[(&str, &str)] = &[
    ("ConnectionState", "0"),
    ("ConnectionAttributes", ""),
    ("HostApplicationVersion", ""),
    ("HostIPAddress", ""),
    ("NetworkType", ""),
    ("SystemIPAddress", ""),
];

#[test]
fn cal38_network() {
    let loc = fmlocale::fr_fr();
    let mut fail = vec![];
    for (id, src, want) in VECTORS {
        let out = evaluate(src, loc, &mut host(HOST_IPS));
        let got = out.text(loc);
        if got != *want || out.error != 0 {
            fail.push(format!(
                "{id}: {src} = {got:?} #{}, want {want:?}",
                out.error
            ));
        }
    }
    for (p, want) in DEFAULTS {
        let mut c = MemoryContext {
            current_year: 2026,
            ..MemoryContext::default()
        };
        let out = evaluate(&format!("Get ( {p} )"), loc, &mut c);
        let got = out.text(loc);
        if got != *want || out.error != 0 {
            fail.push(format!("default {p}: {got:?} #{}", out.error));
        }
    }
    // An IPv6/loopback-only host lists nothing (🔸 §4).
    let out = evaluate("Get ( SystemIPAddress )", loc, &mut host("::1\r127.0.0.1"));
    if !out.text(loc).is_empty() {
        fail.push(format!("ipv6-only: {:?}", out.text(loc)));
    }
    let total = VECTORS.len() + DEFAULTS.len() + 1;
    println!(
        "CAL-38 vectors: {} passed, {} failed, 0 skipped",
        total - fail.len(),
        fail.len()
    );
    for f in &fail {
        println!("  FAILED: {f}");
    }
    assert!(fail.is_empty());
}
