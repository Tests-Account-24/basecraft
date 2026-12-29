//! The Data API client against a mock server that replays replies
//! recorded from FileMaker Server 26 (the BCRemote test file of the VM,
//! tools/oracle/README.md) and checks the requests it gets.

#![cfg(not(target_arch = "wasm32"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use remote::{Client, FindRequest, Kind, Options, Query, Target};

#[derive(Debug, Clone)]
struct Seen {
    method: String,
    path: String,
    auth: String,
    body: String,
}

type Route = (&'static str, &'static str, u16, String);

/// Serves `routes` (method, path prefix, status, body, extra headers) on
/// 127.0.0.1; returns its URL and the requests it got.
fn serve(routes: Vec<Route>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    serve_live(Arc::new(Mutex::new(routes)))
}

/// [`serve`], with routes the test may change. The reply `CUT`: the
/// connection closes without an answer.
fn serve_live(routes: Arc<Mutex<Vec<Route>>>) -> (String, Arc<Mutex<Vec<Seen>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut line = String::new();
            r.read_line(&mut line).unwrap();
            let mut parts = line.split_whitespace();
            let method = parts.next().unwrap_or("").to_string();
            let path = parts.next().unwrap_or("").to_string();
            let (mut len, mut auth) = (0, String::new());
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if h.trim().is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                match k.to_ascii_lowercase().as_str() {
                    "content-length" => len = v.trim().parse().unwrap(),
                    "authorization" => auth = v.trim().to_string(),
                    _ => {}
                }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            log.lock().unwrap().push(Seen {
                method: method.clone(),
                path: path.clone(),
                auth,
                body: String::from_utf8(body).unwrap(),
            });
            let (status, reply) = routes
                .lock()
                .unwrap()
                .iter()
                .find(|(m, p, _, _)| *m == method && path.starts_with(p))
                .map_or((404, "{}".to_string()), |(_, _, s, b)| (*s, b.clone()));
            if reply == "CUT" {
                continue;
            }
            let head = if let Some(to) = reply.strip_prefix("REDIRECT ") {
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {to}\r\nSet-Cookie: X-FMS-Session-Key=abc; Path=/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
            } else {
                format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                )
            };
            s.write_all(head.as_bytes()).unwrap();
        }
    });
    (url, seen)
}

fn ok(response: &str) -> String {
    format!(r#"{{"response":{response},"messages":[{{"code":"0","message":"OK"}}]}}"#)
}

fn error(code: u32, message: &str) -> String {
    format!(r#"{{"messages":[{{"code":"{code}","message":"{message}"}}],"response":{{}}}}"#)
}

fn login_route() -> (&'static str, &'static str, u16, String) {
    (
        "POST",
        "/fmi/data/vLatest/databases/BC%20Remote/sessions",
        200,
        ok(r#"{"token":"tok123"}"#),
    )
}

fn target(url: &str) -> Target {
    Target::parse(&format!("{url}/BC%20Remote")).unwrap()
}

#[test]
fn login_layouts_records_portals() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records",
            200,
            ok(
                r#"{"dataInfo":{"database":"BCRemote","layout":"Contacts","table":"Contacts","totalRecordCount":3,"foundCount":3,"returnedCount":2},"data":[{"fieldData":{"Age":85,"City":"Arlington","Name":"Grace"},"portalData":{"Pets":[{"recordId":"7","Pets::Name":"Rex","modId":"2"}]},"recordId":"2","modId":"0"},{"fieldData":{"Age":29,"City":"Helsinki","Name":"Linus"},"portalData":{},"recordId":"3","modId":"4"}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts",
            200,
            ok(
                r#"{"fieldMetaData":[{"name":"Age","type":"normal","displayType":"editText","result":"number","global":false,"autoEnter":false,"fourDigitYear":false,"maxRepeat":1,"maxCharacters":0,"notEmpty":false,"numeric":false,"timeOfDay":false,"repetitionStart":1,"repetitionEnd":1},{"name":"Size","type":"normal","result":"text","global":false,"maxRepeat":1,"valueList":"Sizes"}],"portalMetaData":{"Pets":[{"name":"Pets::Name","type":"normal","result":"text","global":false,"maxRepeat":1}]},"valueLists":[{"name":"Sizes","type":"customList","values":[{"value":"S","displayValue":"S"},{"value":"M","displayValue":"M"}]}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts",
            200,
            ok(
                r#"{"layouts":[{"name":"Contacts","table":"Contacts"},{"name":"Folder","isFolder":true,"folderLayoutNames":[{"name":"Inner","table":"T"}]}]}"#,
            ),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/sessions/tok123",
            200,
            ok("{}"),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    assert_eq!(c.layouts().unwrap(), ["Contacts", "Inner"]);
    let meta = c.layout("Contacts").unwrap();
    assert_eq!(meta.fields[0].result, "number");
    assert_eq!(meta.fields[1].value_list.as_deref(), Some("Sizes"));
    assert_eq!(meta.portals["Pets"][0].name, "Pets::Name");
    assert_eq!(meta.value_lists["Sizes"], ["S", "M"]);
    let page = c
        .records(
            "Contacts",
            &Query {
                offset: 2,
                limit: Some(2),
                sort: vec![("Age".into(), true)],
                portals: vec!["Pets".into()],
            },
        )
        .unwrap();
    assert_eq!((page.total, page.found, page.records.len()), (3, 3, 2));
    let g = &page.records[0];
    assert_eq!((g.id, g.mod_id), (2, 0));
    assert_eq!(g.fields["Age"], "85");
    assert_eq!(g.fields["Name"], "Grace");
    let pet = &g.portals["Pets"][0];
    assert_eq!((pet.id, pet.mod_id), (7, 2));
    assert_eq!(pet.fields["Pets::Name"], "Rex");
    assert!(!pet.fields.contains_key("recordId"));
    c.logout().unwrap();

    let seen = seen.lock().unwrap().clone();
    // Basic auth for the login only ("api:test123"), the token after.
    assert_eq!(seen[0].auth, "Basic YXBpOnRlc3QxMjM=");
    assert!(
        seen[1..].iter().all(|s| s.auth == "Bearer tok123"),
        "{seen:?}"
    );
    let rec = seen.iter().find(|s| s.path.contains("/records")).unwrap();
    assert!(rec.path.ends_with(
        "?_offset=2&_limit=2&_sort=%5B%7B%22fieldName%22%3A%22Age%22%2C%22sortOrder%22%3A%22descend%22%7D%5D&portal=%5B%22Pets%22%5D"
    ), "{}", rec.path);
    assert_eq!(seen.last().unwrap().method, "DELETE");
}

#[test]
fn find_edit_delete_scripts_errors() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/_find",
            200,
            ok(
                r#"{"dataInfo":{"database":"BCRemote","layout":"Contacts","table":"Contacts","totalRecordCount":3,"foundCount":1,"returnedCount":1},"data":[{"fieldData":{"Age":36,"City":"London","Name":"Ada"},"portalData":{},"recordId":"1","modId":"0"}]}"#,
            ),
        ),
        (
            "PATCH",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records/1",
            200,
            ok(r#"{"modId":"1"}"#),
        ),
        (
            "PATCH",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records/2",
            500,
            error(306, "Record modification ID does not match"),
        ),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records",
            200,
            ok(r#"{"recordId":"4","modId":"0"}"#),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records/99",
            500,
            error(101, "Record is missing"),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/script/Echo",
            200,
            ok(r#"{"scriptResult":"echo:hi there","scriptError":"0"}"#),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Nope",
            500,
            error(105, "Layout is missing"),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/sessions/",
            200,
            ok("{}"),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let page = c
        .find(
            "Contacts",
            &[
                FindRequest {
                    criteria: vec![("City".into(), "L*".into()), ("Age".into(), "<50".into())],
                    omit: false,
                },
                FindRequest {
                    criteria: vec![("Name".into(), "==Linus".into())],
                    omit: true,
                },
            ],
            &Query::default(),
        )
        .unwrap();
    assert_eq!(page.records[0].fields["Name"], "Ada");
    assert_eq!(
        c.edit("Contacts", 1, &[("City".into(), "Paris".into())], Some(0))
            .unwrap(),
        1
    );
    let e = c
        .edit("Contacts", 2, &[("City".into(), "Paris".into())], Some(0))
        .unwrap_err();
    assert_eq!((e.code(), e.kind()), (Some(306), Kind::Conflict));
    assert_eq!(
        c.create("Contacts", &[("Name".into(), "Alan".into())])
            .unwrap(),
        (4, 0)
    );
    let e = c.delete("Contacts", 99).unwrap_err();
    assert_eq!(e.kind(), Kind::Missing);
    let r = c.run_script("Contacts", "Echo", Some("hi there")).unwrap();
    assert_eq!((r.error, r.result.as_deref()), (0, Some("echo:hi there")));
    assert_eq!(c.layout("Nope").unwrap_err().code(), Some(105));
    drop(c); // logs out

    let seen = seen.lock().unwrap().clone();
    let find = seen.iter().find(|s| s.path.ends_with("/_find")).unwrap();
    let body: serde_json::Value = serde_json::from_str(&find.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({"query": [{"City": "L*", "Age": "<50"}, {"Name": "==Linus", "omit": "true"}]})
    );
    let patch = seen.iter().find(|s| s.method == "PATCH").unwrap();
    let body: serde_json::Value = serde_json::from_str(&patch.body).unwrap();
    assert_eq!(
        body,
        serde_json::json!({"fieldData": {"City": "Paris"}, "modId": "0"})
    );
    let script = seen.iter().find(|s| s.path.contains("/script/")).unwrap();
    assert!(
        script
            .path
            .ends_with("/script/Echo?script.param=hi%20there")
    );
    assert_eq!(seen.last().unwrap().method, "DELETE");
    assert!(seen.last().unwrap().path.ends_with("/sessions/tok123"));
}

#[test]
fn no_match_login_and_no_access() {
    let (url, _) = serve(vec![
        login_route(),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/_find",
            500,
            r#"{"response":{"dataInfo":{"database":"BCRemote","layout":"Contacts","table":"Contacts","totalRecordCount":3,"foundCount":0,"returnedCount":0},"data":[]},"messages":[{"code":"401","message":"No records match the request"}]}"#.into(),
        ),
        ("DELETE", "/fmi/data/vLatest/databases/BC%20Remote/sessions/", 200, ok("{}")),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let found = c
        .find(
            "Contacts",
            &[FindRequest {
                criteria: vec![("Age".into(), ">100".into())],
                omit: false,
            }],
            &Query::default(),
        )
        .unwrap();
    assert!(found.records.is_empty());

    // Replies FileMaker Server 26 gave: a wrong password, an account whose
    // set lacks fmrest, a file no set of which has fmrest.
    for (code, msg, kind) in [
        (
            212,
            "Invalid user account and/or password; please try again",
            Kind::Login,
        ),
        (9, "Insufficient privileges", Kind::Denied),
        (802, "Unable to open file", Kind::Missing),
    ] {
        let (url, _) = serve(vec![(
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/sessions",
            401,
            error(code, msg),
        )]);
        let e = Client::login(&target(&url), "api", "nope", Options::default()).unwrap_err();
        assert_eq!((e.code(), e.kind()), (Some(code), kind));
        // The message never echoes the password.
        assert!(!e.to_string().contains("nope"));
    }
}

#[test]
fn container_follows_the_cookie_redirect() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "GET",
            "/Streaming_SSL/MainDB/ABC.png?RCType=EmbeddedRCFileProcessor",
            200,
            "PNGDATA".into(),
        ),
        (
            "GET",
            "/Streaming_SSL/MainDB/ABC.png",
            302,
            "REDIRECT /Streaming_SSL/MainDB/ABC.png?RCType=EmbeddedRCFileProcessor".into(),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/sessions/",
            200,
            ok("{}"),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let data = c
        .container("https://127.0.0.1:443/Streaming_SSL/MainDB/ABC.png")
        .unwrap();
    assert_eq!(data, b"PNGDATA");
    assert!(c.container("https://elsewhere.example/x.png").is_err());
    drop(c);
    assert_eq!(seen.lock().unwrap().len(), 4);
}

/// The engine view of a hosted file: Browse/Find/sort work on the loaded
/// records, and `sync` sends creates, edits (with modId) and deletes.
#[test]
fn source_loads_and_syncs() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records",
            200,
            ok(
                r#"{"dataInfo":{"database":"BCRemote","layout":"Contacts","table":"Contacts","totalRecordCount":3,"foundCount":3,"returnedCount":3},"data":[{"fieldData":{"Age":36,"City":"London","Name":"Ada","Total":1},"portalData":{},"recordId":"1","modId":"0"},{"fieldData":{"Age":85,"City":"Arlington","Name":"Grace","Total":1},"portalData":{},"recordId":"2","modId":"3"},{"fieldData":{"Age":29,"City":"Helsinki","Name":"Linus","Total":1},"portalData":{},"recordId":"3","modId":"0"}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts",
            200,
            ok(
                r#"{"fieldMetaData":[{"name":"Age","type":"normal","result":"number","global":false,"maxRepeat":1},{"name":"City","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Name","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Total","type":"calculation","result":"number","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts",
            200,
            ok(r#"{"layouts":[{"name":"Contacts","table":"Contacts"}]}"#),
        ),
        (
            "PATCH",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records/2",
            200,
            ok(r#"{"modId":"4"}"#),
        ),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records",
            200,
            ok(r#"{"recordId":"9","modId":"0"}"#),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Contacts/records/3",
            200,
            ok("{}"),
        ),
        (
            "DELETE",
            "/fmi/data/vLatest/databases/BC%20Remote/sessions/",
            200,
            ok("{}"),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let (mut remote, mut db) = remote::source::Remote::open(c).unwrap();
    let t = db.tables[0].id;
    assert_eq!(db.tables[0].records.len(), 3);
    assert_eq!(db.layouts[0].name, "Contacts");
    // Find and sort run on the engine, with FileMaker's semantics.
    let age = db.tables[0].field_by_name("Age").unwrap().id;
    let city = db.tables[0].field_by_name("City").unwrap().id;
    let found = engine::find(
        &db,
        t,
        &[engine::Request {
            criteria: vec![(age, "<50".into())],
            omit: false,
        }],
    )
    .unwrap();
    assert_eq!(found.len(), 2);
    let mut all: Vec<usize> = (0..3).collect();
    engine::sort(&db, t, &mut all, &[(age, engine::Order::Descending)]);
    assert_eq!(db.value(t, all[0], age).to_text(), "85");

    // Edit Grace, add Alan, delete Linus; the calculation is not sent.
    db.set_values(t, 1, &[(city, "Washington".into())]);
    let total = db.tables[0].field_by_name("Total").unwrap().id;
    db.tables[0].records[1].values.insert(total, "7".into());
    let r = db.new_record(t).unwrap();
    db.set_values(
        t,
        r,
        &[(
            db.tables[0].field_by_name("Name").unwrap().id,
            "Alan".into(),
        )],
    );
    db.delete_record(t, 2);
    let not_sent = [remote::Error::NotSendable("Total".into())];
    assert_eq!(remote.sync(&mut db), not_sent);
    // Nothing more to send.
    assert_eq!(remote.sync(&mut db), not_sent);
    drop(remote);

    let seen = seen.lock().unwrap().clone();
    let writes: Vec<(String, String, String)> = seen
        .iter()
        .filter(|s| s.method != "GET" && !s.path.contains("/sessions"))
        .map(|s| {
            (
                s.method.clone(),
                s.path.rsplit('/').next().unwrap().to_string(),
                s.body.clone(),
            )
        })
        .collect();
    assert_eq!(
        writes,
        [
            ("DELETE".into(), "3".into(), String::new()),
            (
                "PATCH".into(),
                "2".into(),
                r#"{"fieldData":{"City":"Washington"},"modId":"3"}"#.into()
            ),
            (
                "POST".into(),
                "records".into(),
                r#"{"fieldData":{"Name":"Alan"}}"#.into()
            ),
        ]
    );
}

/// A layout with a related field, a value list and a portal, in the Data
/// API's format: the related field is read-only, the value list goes on
/// its field as a pop-up menu, the portal rows become related records.
#[test]
fn source_portals_related_fields_value_lists() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records",
            200,
            ok(
                r#"{"dataInfo":{"totalRecordCount":2,"foundCount":2,"returnedCount":2},"data":[{"fieldData":{"Name":"Ada","City":"London","Orders::Total":12},"portalData":{"Orders":[{"recordId":"7","Orders::Item":"Pen","Orders::Total":12,"modId":"0"},{"recordId":"8","Orders::Item":"Ink","Orders::Total":5,"modId":"0"}]},"recordId":"1","modId":"0"},{"fieldData":{"Name":"Grace","City":"Paris","Orders::Total":""},"portalData":{"Orders":[]},"recordId":"2","modId":"0"}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients",
            200,
            ok(
                r#"{"fieldMetaData":[{"name":"Name","type":"normal","displayType":"editText","result":"text","global":false,"maxRepeat":1},{"name":"City","type":"normal","displayType":"popupMenu","result":"text","valueList":"Cities","global":false,"maxRepeat":1},{"name":"Orders::Total","type":"normal","displayType":"editText","result":"number","global":false,"maxRepeat":1}],"portalMetaData":{"Orders":[{"name":"Orders::Item","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Orders::Total","type":"normal","result":"number","global":false,"maxRepeat":1}]},"valueLists":[{"name":"Cities","type":"customList","values":[{"displayValue":"London","value":"London"},{"displayValue":"Paris","value":"Paris"}]}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts",
            200,
            ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let loaded = std::sync::atomic::AtomicUsize::new(0);
    let (mut remote, mut db) = remote::source::Remote::open_counting(c, &loaded).unwrap();
    assert_eq!(loaded.load(std::sync::atomic::Ordering::Relaxed), 2);
    let t = db.tables[0].id;
    let field = |db: &engine::Database, n: &str| db.tables[0].field_by_name(n).unwrap().id;
    // The related field: Ada's first order.
    assert_eq!(db.value(t, 0, field(&db, "Orders::Total")).to_text(), "12");
    // The value list, on City as a pop-up menu.
    let vl = db
        .value_lists
        .iter()
        .find(|v| v.name == "Cities")
        .unwrap()
        .id;
    assert_eq!(db.value_list_values(vl), ["London", "Paris"]);
    let city = field(&db, "City") as u64;
    let o = db.layouts[0]
        .objects
        .iter()
        .find(|o| o.field.is_some_and(|f| f.1 == city))
        .unwrap();
    assert_eq!((o.value_list, o.display), (Some(vl), 2));
    // The portal: Ada's two rows, none for Grace.
    let portal = db.layouts[0].objects.iter().find(|o| o.kind == 9).unwrap();
    let pto = portal.portal.unwrap().0 as u32;
    let lto = db.layouts[0].table_occurrence as u32;
    let pt = db.table_of(pto).unwrap().id;
    let rows = db.related(lto, 0, pto);
    let item = db
        .table(pt)
        .unwrap()
        .field_by_name("Orders::Item")
        .unwrap()
        .id;
    let items: Vec<String> = rows
        .iter()
        .map(|r| db.value(pt, *r, item).to_text())
        .collect();
    assert_eq!(items, ["Pen", "Ink"]);
    assert!(db.related(lto, 1, pto).is_empty());
    // The related field and the portal's are read-only in the form; an edit
    // that reaches one all the same is not sent, and said so.
    let total = field(&db, "Orders::Total");
    let selectable = |f: (u32, u32)| {
        let mut all = db.layouts[0].objects.iter();
        let o = all.find(|o| o.field.is_some_and(|x| (x.0 as u32, x.1 as u32) == f));
        o.unwrap().field_flags & fmp12::layouts::field_flags::FO_BROWSE_SELECT != 0
    };
    assert!(selectable((lto, total)) && selectable((pto, item)));
    assert!(!selectable((lto, field(&db, "Name"))));
    db.set_values(t, 0, &[(total, "99".into())]);
    let e = remote.sync(&mut db);
    assert_eq!(e, [remote::Error::NotSendable("Orders::Total".into())]);
    assert!(seen.lock().unwrap().iter().all(|s| s.method != "PATCH"));
}

/// Containers: downloaded when a record is shown (and not sent back),
/// uploaded when a file is put in them.
#[test]
fn source_containers_fetch_and_upload() {
    let (url, seen) = serve(vec![
        login_route(),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records/2/containers/Photo/1",
            200,
            ok(r#"{"modId":"5"}"#),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records",
            200,
            ok(
                r#"{"dataInfo":{"totalRecordCount":2,"foundCount":2,"returnedCount":2},"data":[{"fieldData":{"Name":"Ada","Photo":"https://fms.example.com/Streaming_SSL/MainDB/A1B2.txt?RCType=EmbeddedRCFileProcessor"},"portalData":{},"recordId":"1","modId":"0"},{"fieldData":{"Name":"Grace","Photo":""},"portalData":{},"recordId":"2","modId":"0"}]}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients",
            200,
            ok(
                r#"{"fieldMetaData":[{"name":"Name","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Photo","type":"normal","result":"container","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts",
            200,
            ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
        ),
        ("GET", "/Streaming_SSL/MainDB/A1B2.txt", 200, "hello".into()),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let (mut remote, mut db) = remote::source::Remote::open(c).unwrap();
    let t = db.tables[0].id;
    let photo = db.tables[0].field_by_name("Photo").unwrap().id;
    assert_eq!(remote.fetch_containers(&mut db, t, 0).unwrap(), 1);
    match db.value(t, 0, photo) {
        calc::Value::Container(c) => {
            assert_eq!(c.name, "A1B2.txt");
            assert_eq!(c.data, b"hello");
        }
        v => panic!("{v:?}"),
    }
    // Downloaded: nothing to send.
    assert!(remote.sync(&mut db).is_empty());
    assert!(
        seen.lock()
            .unwrap()
            .iter()
            .all(|s| s.method == "GET" || s.path.contains("/sessions"))
    );
    // A file put in Grace's Photo is uploaded.
    db.insert_file(t, 1, photo, 1, "new.txt", b"abc".to_vec());
    assert!(remote.sync(&mut db).is_empty());
    let up = seen
        .lock()
        .unwrap()
        .iter()
        .find(|s| s.path.contains("/containers/"))
        .cloned()
        .unwrap();
    assert_eq!(up.method, "POST");
    assert!(up.body.contains("filename=\"new.txt\"") && up.body.contains("\r\n\r\nabc\r\n"));
    assert!(remote.sync(&mut db).is_empty());
}

/// A file that does not go up leaves its record on the server: the next
/// syncs send the file again, not the record, with the last modification
/// id.
#[test]
fn failed_upload_does_not_create_the_record_again() {
    let records = "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records";
    let (url, seen) = serve(vec![
        login_route(),
        (
            "POST",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records/7/containers/Photo/1",
            500,
            error(1631, "upload"),
        ),
        (
            "PATCH",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients/records/7",
            200,
            ok(r#"{"modId":"4"}"#),
        ),
        ("POST", records, 200, ok(r#"{"recordId":"7","modId":"3"}"#)),
        (
            "GET",
            records,
            200,
            ok(r#"{"dataInfo":{"totalRecordCount":0,"foundCount":0,"returnedCount":0},"data":[]}"#),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients",
            200,
            ok(
                r#"{"fieldMetaData":[{"name":"Name","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Photo","type":"normal","result":"container","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
            ),
        ),
        (
            "GET",
            "/fmi/data/vLatest/databases/BC%20Remote/layouts",
            200,
            ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let (mut remote, mut db) = remote::source::Remote::open(c).unwrap();
    let t = db.tables[0].id;
    let field = |n: &str| db.tables[0].field_by_name(n).unwrap().id;
    let (name, photo) = (field("Name"), field("Photo"));
    let r = db.new_record(t).unwrap();
    db.set_values(t, r, &[(name, "Ada".into())]);
    db.insert_file(t, r, photo, 1, "a.pdf", b"abc".to_vec());
    assert_eq!(remote.sync(&mut db).len(), 1);
    // Showing the record downloads nothing: the file still has to go.
    assert_eq!(remote.fetch_containers(&mut db, t, r).unwrap(), 0);
    assert_eq!(remote.sync(&mut db).len(), 1);
    db.set_values(t, r, &[(name, "Ada L".into())]);
    assert_eq!(remote.sync(&mut db).len(), 1);
    let sent = |method: &str, end: &str| -> Vec<Seen> {
        let all = seen.lock().unwrap();
        (all.iter())
            .filter(|s| s.method == method && s.path.ends_with(end))
            .cloned()
            .collect()
    };
    assert_eq!(sent("POST", "/records").len(), 1);
    assert_eq!(sent("POST", "/records/7/containers/Photo/1").len(), 3);
    let edits = sent("PATCH", "/records/7");
    assert_eq!(edits.len(), 1);
    assert!(
        edits[0].body.contains(r#""modId":"3""#),
        "{}",
        edits[0].body
    );
}

/// Two layouts on the same table (a list and a detail layout): a record
/// edited through one shows its new value on the other, and an edit made
/// there next carries the modification id the server gave for the first
/// (with the older one FileMaker Server answers 306).
#[test]
fn two_layouts_of_one_table_share_an_edit() {
    let base = "/fmi/data/vLatest/databases/BC%20Remote/layouts";
    let records = |layout: &str| {
        ok(&format!(
            r#"{{"dataInfo":{{"database":"BCRemote","layout":"{layout}","table":"Contacts","totalRecordCount":1,"foundCount":1,"returnedCount":1}},"data":[{{"fieldData":{{"City":"London","Name":"Ada"}},"portalData":{{}},"recordId":"1","modId":"0"}}]}}"#
        ))
    };
    let meta = ok(
        r#"{"fieldMetaData":[{"name":"City","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Name","type":"normal","result":"text","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
    );
    let path = |tail: &str| -> &'static str { format!("{base}/{tail}").leak() };
    let (url, seen) = serve(vec![
        login_route(),
        // Once edited through the list.
        (
            "GET",
            path("Detail/records/1"),
            200,
            records("Detail")
                .replace("London", "Paris")
                .replace(r#""modId":"0""#, r#""modId":"1""#),
        ),
        ("GET", path("List/records"), 200, records("List")),
        ("GET", path("Detail/records"), 200, records("Detail")),
        ("GET", path("List"), 200, meta.clone()),
        ("GET", path("Detail"), 200, meta),
        (
            "GET",
            base,
            200,
            ok(
                r#"{"layouts":[{"name":"List","table":"Contacts"},{"name":"Detail","table":"Contacts"}]}"#,
            ),
        ),
        // The server's modification id after each edit of record 1.
        ("PATCH", path("List/records/1"), 200, ok(r#"{"modId":"1"}"#)),
        (
            "PATCH",
            path("Detail/records/1"),
            200,
            ok(r#"{"modId":"2"}"#),
        ),
    ]);
    let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
    let (mut remote, mut db) = remote::source::Remote::open(c).unwrap();
    let table = |db: &engine::Database, layout: &str| {
        let l = db.layouts.iter().find(|l| l.name == layout).unwrap();
        let to = (l.table_occurrence & 0xFFF) as u32;
        db.occurrences
            .iter()
            .find(|o| o.id == to)
            .unwrap()
            .base_table
    };
    let (list, detail) = (table(&db, "List"), table(&db, "Detail"));
    let field =
        |db: &engine::Database, t: u32, n: &str| db.table(t).unwrap().field_by_name(n).unwrap().id;
    // The list layout: Ada moves to Paris.
    db.set_values(list, 0, &[(field(&db, list, "City"), "Paris".into())]);
    assert!(remote.sync(&mut db).is_empty());
    // The detail layout, with no Refresh in between: shown, it reads the
    // record again.
    remote.freshen(&mut db, detail).unwrap();
    let city = field(&db, detail, "City");
    let on_detail = db.value(detail, 0, city).to_text();
    db.set_values(detail, 0, &[(field(&db, detail, "Name"), "Ada L.".into())]);
    assert!(remote.sync(&mut db).is_empty());
    drop(remote);
    let seen = seen.lock().unwrap().clone();
    let patches: Vec<String> = (seen.iter().filter(|s| s.method == "PATCH"))
        .map(|s| s.body.clone())
        .collect();
    assert_eq!(patches.len(), 2, "{patches:?}");
    assert_eq!(
        (on_detail.as_str(), patches[1].as_str()),
        ("Paris", r#"{"fieldData":{"Name":"Ada L."},"modId":"1"}"#),
        "City on the detail layout after the list's edit; the detail layout's edit as sent"
    );
}

const DB: &str = "/fmi/data/vLatest/databases/BC%20Remote/layouts/Clients";

/// Reply with these records of Clients: (id, modification id, Name, No).
fn clients(records: &[(u32, u32, &str, &str)]) -> String {
    let n = records.len();
    let data: Vec<String> = (records.iter())
        .map(|(id, m, name, no)| {
            format!(
                r#"{{"fieldData":{{"Name":"{name}","No":"{no}","Photo":""}},"portalData":{{}},"recordId":"{id}","modId":"{m}"}}"#
            )
        })
        .collect();
    ok(&format!(
        r#"{{"dataInfo":{{"totalRecordCount":{n},"foundCount":{n},"returnedCount":{n}}},"data":[{}]}}"#,
        data.join(",")
    ))
}

struct Shop {
    remote: remote::source::Remote,
    db: engine::Database,
    t: u32,
    name: u32,
    no: u32,
    routes: Arc<Mutex<Vec<Route>>>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Shop {
    /// The layout Clients (Name, No, Photo) with Ada, record 1, open.
    fn open() -> Shop {
        let routes = Arc::new(Mutex::new(vec![
            login_route(),
            (
                "GET",
                leak("/records?"),
                200,
                clients(&[(1, 0, "Ada", "A1")]),
            ),
            (
                "GET",
                DB,
                200,
                ok(
                    r#"{"fieldMetaData":[{"name":"Name","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"No","type":"normal","result":"text","global":false,"maxRepeat":1},{"name":"Photo","type":"normal","result":"container","global":false,"maxRepeat":1}],"portalMetaData":{}}"#,
                ),
            ),
            (
                "GET",
                "/fmi/data/vLatest/databases/BC%20Remote/layouts",
                200,
                ok(r#"{"layouts":[{"name":"Clients","table":"Clients"}]}"#),
            ),
        ]));
        let (url, seen) = serve_live(routes.clone());
        let c = Client::login(&target(&url), "api", "test123", Options::default()).unwrap();
        let (remote, db) = remote::source::Remote::open(c).unwrap();
        let t = &db.tables[0];
        let field = |n: &str| t.field_by_name(n).unwrap().id;
        let (t, name, no) = (t.id, field("Name"), field("No"));
        Shop {
            remote,
            db,
            t,
            name,
            no,
            routes,
            seen,
        }
    }

    /// From now on `method` on `DB` + `tail` gets this reply.
    fn answer(&self, method: &'static str, tail: &str, status: u16, reply: String) {
        let mut all = self.routes.lock().unwrap();
        all.insert(0, (method, leak(tail), status, reply));
    }

    fn sync(&mut self) -> Vec<remote::Error> {
        self.remote.sync(&mut self.db)
    }

    /// The writes the server got since the last call.
    fn writes(&self) -> Vec<String> {
        let mut seen = self.seen.lock().unwrap();
        let all = std::mem::take(&mut *seen).into_iter();
        all.filter(|s| s.method != "GET" && !s.path.ends_with("/sessions"))
            .map(|s| format!("{} {} {}", s.method, &s.path[DB.len()..], s.body))
            .collect()
    }

    fn value(&self, r: usize, f: u32) -> String {
        self.db.value(self.t, r, f).to_text()
    }

    fn add(&mut self, name: &str) -> usize {
        let r = self.db.new_record(self.t).unwrap();
        self.db.set_values(self.t, r, &[(self.name, name.into())]);
        r
    }
}

fn leak(tail: &str) -> &'static str {
    format!("{DB}{tail}").leak()
}

/// The reply to a creation is lost and nothing was added on the server:
/// the record is created by the next sync, then shows what the server
/// filled in.
#[test]
fn a_creation_that_did_not_happen_is_sent_again() {
    let mut s = Shop::open();
    s.answer("POST", "/records", 200, "CUT".into());
    s.add("Bea");
    let e = s.sync();
    assert!(matches!(e[..], [remote::Error::Lost(_)]), "{e:?}");
    assert_eq!(s.writes().len(), 1);
    s.answer(
        "POST",
        "/records",
        200,
        ok(r#"{"recordId":"2","modId":"0"}"#),
    );
    s.answer("GET", "/records/2", 200, clients(&[(2, 0, "Bea", "A2")]));
    assert!(s.sync().is_empty());
    assert_eq!(
        s.writes(),
        [r#"POST /records {"fieldData":{"Name":"Bea"}}"#]
    );
    s.remote.freshen(&mut s.db, s.t).unwrap();
    assert_eq!(
        (s.value(1, s.name), s.value(1, s.no)),
        ("Bea".into(), "A2".into())
    );
    assert!(s.sync().is_empty() && s.writes().is_empty());
}

/// The reply to a creation is lost and the server has a record more: not
/// sent again before the user says which it is.
#[test]
fn a_creation_that_may_have_happened_is_asked_about() {
    for mine in [true, false] {
        let mut s = Shop::open();
        s.answer("POST", "/records", 200, "CUT".into());
        let r = s.add("Bea");
        assert_eq!(s.sync().len(), 1);
        let now = clients(&[(1, 0, "Ada", "A1"), (2, 0, "Bea", "A2")]);
        s.answer("GET", "/records?", 200, now);
        s.answer(
            "POST",
            "/records",
            200,
            ok(r#"{"recordId":"3","modId":"0"}"#),
        );
        s.answer("PATCH", "/records/2", 200, ok(r#"{"modId":"1"}"#));
        s.writes();
        assert_eq!(s.sync(), [remote::Error::Unconfirmed]);
        assert_eq!(s.sync(), [remote::Error::Unconfirmed]);
        assert_eq!(s.writes(), [""; 0], "nothing before the answer");
        let asked: Vec<_> = (s.remote.doubts())
            .map(|(t, id, found)| (t, id, found.iter().map(|r| r.id).collect::<Vec<_>>()))
            .collect();
        let id = s.db.table(s.t).unwrap().records[r].id;
        assert_eq!(asked, [(s.t, id, vec![2])]);
        // Typed since: sent once the answer is given.
        s.db.set_values(s.t, r, &[(s.name, "Bea B".into())]);
        s.remote.settle(&mut s.db, s.t, id, mine.then_some(2));
        assert!(s.sync().is_empty());
        let sent = match mine {
            true => r#"PATCH /records/2 {"fieldData":{"Name":"Bea B"},"modId":"0"}"#,
            false => r#"POST /records {"fieldData":{"Name":"Bea B"}}"#,
        };
        assert_eq!(s.writes(), [sent]);
    }
}

/// The reply to an edit is lost: the record is read before anything more
/// is sent. Done, it is not sent again; not done, it is; changed by
/// someone else, it goes with the old modification id (306).
#[test]
fn an_edit_whose_reply_was_lost_is_checked() {
    let edit =
        |m: u32| format!(r#"PATCH /records/1 {{"fieldData":{{"Name":"Bea"}},"modId":"{m}"}}"#);
    for (now, sent, name) in [
        ((1, 1, "Bea", "A1"), None, "Bea"),
        ((1, 3, "Ada", "A9"), Some(edit(3)), "Bea"),
        ((1, 3, "Cy", "A1"), Some(edit(0)), "Bea"),
    ] {
        let mut s = Shop::open();
        s.answer("PATCH", "/records/1", 200, "CUT".into());
        s.db.set_values(s.t, 0, &[(s.name, "Bea".into())]);
        assert_eq!(s.sync().len(), 1);
        s.writes();
        s.answer("PATCH", "/records/1", 200, ok(r#"{"modId":"4"}"#));
        s.answer("GET", "/records/1", 200, clients(&[now]));
        assert!(s.sync().is_empty());
        assert_eq!(s.writes(), sent.into_iter().collect::<Vec<_>>());
        assert_eq!(s.value(0, s.name), name);
    }
}

/// A delete the server refuses is sent again; a record no longer there is
/// deleted.
#[test]
fn a_refused_delete_is_sent_again() {
    let mut s = Shop::open();
    s.db.delete_record(s.t, 0);
    s.answer("DELETE", "/records/1", 500, error(301, "Record is in use"));
    assert_eq!(s.sync()[0].code(), Some(301));
    assert_eq!(s.sync()[0].code(), Some(301));
    s.answer("DELETE", "/records/1", 500, error(101, "Record is missing"));
    assert!(s.sync().is_empty());
    assert_eq!(s.writes().len(), 3);
    assert!(s.sync().is_empty() && s.writes().is_empty());
}

/// A container emptied here is emptied on the server; one that holds a
/// file's path only is refused with a message.
#[test]
fn an_emptied_container_is_sent() {
    let mut s = Shop::open();
    let photo = s.db.tables[0].field_by_name("Photo").unwrap().id;
    s.answer(
        "POST",
        "/records/1/containers/Photo/1",
        200,
        ok(r#"{"modId":"1"}"#),
    );
    s.db.insert_file(s.t, 0, photo, 1, "a.txt", b"abc".to_vec());
    assert!(s.sync().is_empty());
    s.writes();
    s.db.set_values(s.t, 0, &[(photo, String::new())]);
    s.answer("PATCH", "/records/1", 500, error(9, "refused"));
    assert_eq!(s.sync().len(), 1, "refused: said");
    s.answer("PATCH", "/records/1", 200, ok(r#"{"modId":"2"}"#));
    assert!(s.sync().is_empty());
    let clear = r#"PATCH /records/1 {"fieldData":{"Photo":""},"modId":"1"}"#;
    assert_eq!(s.writes(), [clear, clear]);
    s.db.set_values(s.t, 0, &[(photo, "file:a.txt".into())]);
    assert_eq!(s.sync(), [remote::Error::NotSendable("Photo".into())]);
    assert_eq!(s.sync().len(), 1, "still said");
}

/// A refresh that fails leaves the records, and what waits to be sent.
#[test]
fn a_failed_refresh_keeps_the_records() {
    let mut s = Shop::open();
    s.db.set_values(s.t, 0, &[(s.name, "Bea".into())]);
    s.answer("GET", "/records?", 401, error(952, "Invalid token"));
    let e = s.remote.refresh(&mut s.db, s.t).unwrap_err();
    assert_eq!(e.kind(), Kind::Expired);
    assert_eq!(s.value(0, s.name), "Bea");
    s.answer("PATCH", "/records/1", 200, ok(r#"{"modId":"1"}"#));
    assert!(s.sync().is_empty());
    assert_eq!(s.writes().len(), 1);
}
