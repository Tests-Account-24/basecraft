//! NET-03 v1.1: *Insérer depuis URL* (160). No network code: this module
//! builds the request from the step and stores the reply; the host sends
//! it (or reads the `file:` URL's file).
//!
//! - §2.1 [`InsertFromUrl`]: the step as its clipboard XML (target field
//!   or variable, `DontEncodeURL`, `VerifySSLCertificates`, the URL and
//!   cURL options calculations); [`InsertFromUrl::set_options`] reads the
//!   stored option bits (🔸 the spec gives no binary form: bytes 24–27 as
//!   the other insert steps, `0x100` do not encode, `0x1000_0000` verify).
//! - §2.1 [`encode_url`]: spaces, non-ASCII and ``|{}"<>\^` `` as UTF-8
//!   `%XX`; with the option off, a space is [`BAD_URL`] and nothing is
//!   sent ([`request`]), the other characters go as typed.
//! - §2.2 / §2.4 [`parse`] and [`request`]: the default headers
//!   ([`DEFAULT_HEADERS`]), the supported cURL options (curl's short
//!   aliases too); an unknown option is ignored ([`CurlOptions::rest`]).
//! - §2.3 [`store`]: text in the reply's charset (else UTF-8, an invalid
//!   byte U+FFFD); any reply into a container, named by
//!   `Content-Disposition`, else [`last_segment`]; binary into text
//!   or a variable is [`NOT_TEXT`], by the type first, then the content
//!   ([`text_of`], v1.1 N23).
//! - §2.5 [`status_error`] / [`status_detail`]: 401 is [`AUTH_FAILED`]
//!   and `--show-error` makes an HTTP error [`CONNECTION_FAILED`], both
//!   with the body stored; `--fail` is [`CONNECTION_FAILED`] with nothing
//!   stored; a redirect not followed and an empty body are [`NO_DATA`].
//! - §2.5 v1.1 other schemes: [`request`].
//! - §2.6 `file:` URLs: [`Source::File`], the three forms.

use crate::fmpurl::decode_bytes;
use crate::pdfsteps::parse_xml;
use crate::textio::xml_escape;

pub const INSERT_FROM_URL: u16 = 160;

/// §2.5: unknown scheme (`htp://`, `filewin:`).
pub const COMMAND_INVALID: u16 = 5;
/// §2.5: 302 without `--location`, 200 with an empty body.
pub const NO_DATA: u16 = 10;
/// §2.3 v1.1: a `text/…` body that cannot be decoded (PNG bytes).
pub const NOT_DECODABLE: u16 = 17;
/// §2.5 v1.1: HTTP 401 without `--fail`.
pub const AUTH_FAILED: u16 = 1627;
/// §2.3: a binary reply into a text field or a variable.
pub const NOT_TEXT: u16 = 507;
/// §2.5: `--max-time` reached.
pub const TIMEOUT: u16 = 1629;
/// §2.1: a URL with a space and `DontEncodeURL` on.
pub const BAD_URL: u16 = 1630;
/// §2.5: refused connection, `--fail` on an HTTP error, `file:` missing.
pub const CONNECTION_FAILED: u16 = 1631;

/// Option bits (bytes 24–27; module notes).
pub const NO_INTERACT: u32 = 0x0080;
pub const DONT_ENCODE_URL: u32 = 0x0100;
pub const SELECT_ALL: u32 = 0x1000;
pub const VERIFY_SSL: u32 = 0x1000_0000;

/// §2.2: sent without options (plus `Host`).
pub const DEFAULT_HEADERS: [(&str, &str); 3] = [
    ("User-Agent", "FileMaker/26.0"),
    ("Accept", "*/*"),
    ("Accept-Encoding", "deflate, gzip"),
];

// ---------------------------------------------------------------- §2.1

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// `<Field table="…" id="…" name="…"/>`.
    Field {
        table: String,
        id: u32,
        name: String,
    },
    /// `<Text/><Field>$name</Field>`.
    Variable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertFromUrl {
    pub enabled: bool,
    pub no_interact: bool,
    pub dont_encode: bool,
    pub select_all: bool,
    pub collapsed: bool,
    pub verify_ssl: bool,
    /// The cURL options calculation (empty: none).
    pub curl: String,
    /// The URL calculation.
    pub url: String,
    pub target: Target,
}

fn tf(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

impl InsertFromUrl {
    /// The option bits of a stored step.
    pub fn set_options(&mut self, bits: u32) {
        self.no_interact = bits & NO_INTERACT != 0;
        self.dont_encode = bits & DONT_ENCODE_URL != 0;
        self.select_all = bits & SELECT_ALL != 0;
        self.verify_ssl = bits & VERIFY_SSL != 0;
    }

    pub fn to_xml(&self) -> String {
        let st = |n: &str, b: bool| format!("<{n} state=\"{}\"/>", tf(b));
        let calc = |c: &str| format!("<Calculation><![CDATA[{c}]]></Calculation>");
        let curl = if self.curl.is_empty() {
            String::new()
        } else {
            format!("<CURLOptions>{}</CURLOptions>", calc(&self.curl))
        };
        let target = match &self.target {
            Target::Variable(v) => format!("<Text/><Field>{}</Field>", xml_escape(v)),
            Target::Field { table, id, name } => format!(
                "<Field table=\"{}\" id=\"{id}\" name=\"{}\"/>",
                xml_escape(table),
                xml_escape(name)
            ),
        };
        format!(
            "<Step enable=\"{}\" id=\"160\" name=\"Insérer depuis URL\">{}{}{}{}{}{curl}{}{target}</Step>",
            tf(self.enabled),
            st("NoInteract", self.no_interact),
            st("DontEncodeURL", self.dont_encode),
            st("SelectAll", self.select_all),
            st("DisableStepCollapsed", self.collapsed),
            st("VerifySSLCertificates", self.verify_ssl),
            calc(&self.url),
        )
    }

    /// The first step 160 of `xml`.
    pub fn from_xml(xml: &str) -> Option<Self> {
        let root = parse_xml(xml)?;
        let st = root.find("Step").filter(|s| s.attr("id") == Some("160"))?;
        let on = |n: &str| st.child(n).and_then(|n| n.attr("state")) == Some("True");
        let calc = |n: Option<&crate::pdfsteps::Node>| {
            n.and_then(|n| n.child("Calculation"))
                .map_or(String::new(), |c| c.text.clone())
        };
        let field = st.child("Field")?;
        let target = match field.attr("name") {
            Some(name) => Target::Field {
                table: field.attr("table").unwrap_or("").into(),
                id: field.attr("id").and_then(|i| i.parse().ok()).unwrap_or(0),
                name: name.into(),
            },
            None => Target::Variable(field.text.trim().into()),
        };
        Some(Self {
            enabled: st.attr("enable") != Some("False"),
            no_interact: on("NoInteract"),
            dont_encode: on("DontEncodeURL"),
            select_all: on("SelectAll"),
            collapsed: on("DisableStepCollapsed"),
            verify_ssl: on("VerifySSLCertificates"),
            curl: calc(st.child("CURLOptions")),
            url: calc(Some(st)),
            target,
        })
    }
}

/// Spaces and non-ASCII characters as `%XX` of their UTF-8 bytes.
pub fn encode_url(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        if c == ' ' || !c.is_ascii() || "|{}\"<>\\^`".contains(c) {
            let mut b = [0; 4];
            for x in c.encode_utf8(&mut b).bytes() {
                out.push_str(&format!("%{x:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------- §2.4

/// The cURL options of §2.4.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CurlOptions {
    /// `-X` / `--request`.
    pub method: Option<String>,
    /// `-H` / `--header`, in order.
    pub headers: Vec<(String, String)>,
    /// `-d` / `--data` and `--data-urlencode`, joined with `&`.
    pub data: Vec<Data>,
    /// `-F` / `--form` (`name=value`).
    pub form: Vec<String>,
    /// `-u` / `--user` (`user:password`).
    pub user: Option<String>,
    /// `-A` / `--user-agent`.
    pub user_agent: Option<String>,
    /// `-I` / `--head`.
    pub head: bool,
    /// `-D` / `--dump-header $var`.
    pub dump_header: Option<String>,
    /// `-L` / `--location`.
    pub follow: bool,
    /// `-m` / `--max-time`, in seconds.
    pub max_time: Option<f64>,
    /// `-f` / `--fail`.
    pub fail: bool,
    /// `-S` / `--show-error`.
    pub show_error: bool,
    /// Unknown options and stray words, in order (ignored here).
    pub rest: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Data {
    /// `--data`: `@$var` sends the variable's value without its CR and LF.
    Plain(String),
    /// `--data-binary`: `@$var` sends the value as is.
    Binary(String),
    /// `--data-raw`: the text as typed.
    Raw(String),
    /// `--data-urlencode`: `name=value`, the value percent-encoded.
    UrlEncode(String),
}

/// Splits the options: blanks separate, `"…"` and `'…'` group, `\"` and
/// `\\` inside `"…"` are `"` and `\`; any other `\` is itself.
pub fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut any = false;
    let mut quote: Option<char> = None;
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (Some(q), c) if c == q => quote = None,
            (Some('\''), c) => cur.push(c),
            // URL-D1 R9: only `\"` and `\\` inside `"…"` are special. Outside,
            // a `"` after a `\` opens nothing.
            (Some(_), '\\') => cur.push(it.next_if(|n| matches!(n, '"' | '\\')).unwrap_or(c)),
            (None, '\\') => {
                cur.push(c);
                cur.extend(it.next_if_eq(&'"'));
                any = true;
            }
            (_, c) => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// The options of `words` ([`words`]); `-Xvalue` is `-X value`.
pub fn parse(words: Vec<String>) -> CurlOptions {
    let mut o = CurlOptions::default();
    let mut it = words.into_iter();
    while let Some(w) = it.next() {
        let (name, inline) = match w.get(..2) {
            Some(n) if !w.starts_with("--") && w.len() > 2 && n.starts_with('-') => {
                (n.to_string(), Some(w[2..].to_string()))
            }
            _ => (w.clone(), None),
        };
        let mut val = || inline.clone().or_else(|| it.next());
        match name.as_str() {
            "-X" | "--request" => o.method = val(),
            "-H" | "--header" => {
                if let Some((k, v)) = val().as_deref().and_then(|h| h.split_once(':'))
                    && !v.trim().is_empty()
                {
                    o.headers.push((k.trim().into(), v.trim().into()));
                }
            }
            "-d" | "--data" => o.data.extend(val().map(Data::Plain)),
            "--data-binary" => o.data.extend(val().map(Data::Binary)),
            "--data-raw" => o.data.extend(val().map(Data::Raw)),
            "--data-urlencode" => o.data.extend(val().map(Data::UrlEncode)),
            "-F" | "--form" => o.form.extend(val()),
            "-u" | "--user" => o.user = val(),
            "-A" | "--user-agent" => o.user_agent = val(),
            "-I" | "--head" => o.head = true,
            "-D" | "--dump-header" => o.dump_header = val().filter(|v| v.starts_with('$')),
            "-L" | "--location" => o.follow = true,
            "-m" | "--max-time" => o.max_time = val().and_then(|v| v.parse().ok()),
            "-f" | "--fail" => o.fail = true,
            "-S" | "--show-error" => o.show_error = true,
            _ => o.rest.push(w),
        }
    }
    o
}

/// What the step reads: an HTTP request, or a `file:` URL's file.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Http(Request),
    /// The platform path (`C:/…` or `/…`).
    File(String),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    pub method: String,
    /// Encoded (unless `DontEncodeURL`).
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// `None`: no body.
    pub body: Option<Vec<u8>>,
}

/// The source of `url` with options `o`, or the error with nothing sent.
/// `read` gives a `$variable`'s bytes (`--data @$var`), `named` its file
/// name (a container's, else empty).
pub fn request(
    url: &str,
    dont_encode: bool,
    o: &CurlOptions,
    read: &dyn Fn(&str) -> Vec<u8>,
    named: &dyn Fn(&str) -> String,
) -> Result<Source, u16> {
    let Some((scheme, rest)) = url.split_once(':') else {
        return Err(BAD_URL);
    };
    let scheme = scheme.to_ascii_lowercase();
    match scheme.as_str() {
        "http" | "https" | "file" => {}
        // v1.1 N30, to a closed port; 🔸 no transport here for these, so
        // an open port fails the same way.
        "ftp" | "sftp" | "ldap" => return Err(CONNECTION_FAILED),
        "smb" => return Err(BAD_URL),
        _ => return Err(COMMAND_INVALID),
    }
    if dont_encode && url.contains(' ') {
        return Err(BAD_URL);
    }
    if scheme == "file" {
        // §2.6: `file:/C:/…`, `file://C:/…`, `file:///C:/…`.
        let p = String::from_utf8_lossy(&decode_bytes(rest.trim_start_matches('/'))).into_owned();
        let drive = p.as_bytes().get(1) == Some(&b':');
        return Ok(Source::File(if drive { p } else { format!("/{p}") }));
    }
    match rest.strip_prefix("//") {
        Some(h) if !h.is_empty() && !h.starts_with('/') => {}
        _ => return Err(BAD_URL),
    }
    let url = if dont_encode {
        url.to_string()
    } else {
        encode_url(url)
    };
    let mut headers: Vec<(String, String)> = DEFAULT_HEADERS
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let set = |h: &mut Vec<(String, String)>, k: &str, v: String| {
        h.retain(|(x, _)| !x.eq_ignore_ascii_case(k));
        h.push((k.to_string(), v));
    };
    if let Some(ua) = &o.user_agent {
        set(&mut headers, "User-Agent", ua.clone());
    }
    if let Some(u) = &o.user {
        set(
            &mut headers,
            "Authorization",
            format!("Basic {}", base64(u.as_bytes())),
        );
    }
    let mut body = None;
    let mut content_type = None;
    if !o.data.is_empty() {
        let mut b = Vec::new();
        for (i, d) in o.data.iter().enumerate() {
            if i > 0 {
                b.push(b'&');
            }
            match d {
                Data::Plain(v) | Data::Binary(v) => {
                    match v.strip_prefix('@').filter(|n| n.starts_with('$')) {
                        Some(var) if matches!(d, Data::Plain(_)) => {
                            b.extend(read(var).into_iter().filter(|c| !b"\r\n".contains(c)))
                        }
                        Some(var) => b.extend(read(var)),
                        None => b.extend(v.as_bytes()),
                    }
                }
                Data::Raw(v) => b.extend(v.as_bytes()),
                Data::UrlEncode(v) => b.extend(url_encoded(v, read).into_bytes()),
            }
        }
        body = Some(b);
        content_type = Some("application/x-www-form-urlencoded".to_string());
    } else if !o.form.is_empty() {
        let boundary = format!("------------------------{:016x}", random());
        let mut b = Vec::new();
        for f in &o.form {
            let (n, v) = f.split_once('=').unwrap_or((f, ""));
            let (more, value) = form_part(v, read, named);
            b.extend(
                format!(
                    "--{boundary}\r\nContent-Disposition: form-data; name=\"{n}\"{more}\r\n\r\n"
                )
                .into_bytes(),
            );
            b.extend(value);
            b.extend(b"\r\n");
        }
        b.extend(format!("--{boundary}--\r\n").into_bytes());
        body = Some(b);
        content_type = Some(format!("multipart/form-data; boundary={boundary}"));
    }
    if let Some(ct) = content_type {
        set(&mut headers, "Content-Type", ct);
    }
    // `--header` replaces a header of the same name.
    headers.retain(|(k, _)| !o.headers.iter().any(|(x, _)| x.eq_ignore_ascii_case(k)));
    headers.extend(o.headers.iter().cloned());
    let method = match (&o.method, o.head, &body) {
        (Some(m), ..) => m.clone(),
        (None, true, _) => "HEAD".into(),
        (None, _, Some(_)) => "POST".into(),
        _ => "GET".into(),
    };
    Ok(Source::Http(Request {
        method,
        url,
        headers,
        body,
    }))
}

/// The value of a `--form` part, and what its headers add: `@$var` sends the
/// variable as a file and `<$var` as text, with curl's `;type=` and
/// `;filename=`. 🔸 A file without them: the container's name, or the
/// variable's, and `application/octet-stream`.
fn form_part(
    v: &str,
    read: &dyn Fn(&str) -> Vec<u8>,
    named: &dyn Fn(&str) -> String,
) -> (String, Vec<u8>) {
    let file = v.starts_with('@');
    let Some(rest) = v.strip_prefix(['@', '<']).filter(|r| r.starts_with('$')) else {
        return (String::new(), v.as_bytes().to_vec());
    };
    let mut words = rest.split(';');
    let var = words.next().unwrap_or_default().trim();
    let (mut kind, mut name) = (None, None);
    for w in words {
        // No line break or quote: they would end the header.
        let clean = |s: &str| s.replace(['"', '\r', '\n'], "");
        match w.trim().split_once('=') {
            Some(("type", t)) => kind = Some(clean(t)),
            Some(("filename", f)) => name = Some(clean(f)),
            _ => {}
        }
    }
    let mut more = String::new();
    if file {
        let own = || named(var).replace(['"', '\r', '\n'], "");
        let name = name
            .or_else(|| Some(own()).filter(|n| !n.is_empty()))
            .unwrap_or_else(|| var.trim_start_matches('$').to_string());
        more = format!("; filename=\"{name}\"");
        kind.get_or_insert_with(|| "application/octet-stream".into());
    }
    if let Some(k) = kind {
        more.push_str(&format!("\r\nContent-Type: {k}"));
    }
    (more, read(var))
}

/// `--data-urlencode`: `name=content`, `=content`, `content`,
/// `name@$var` / `@$var` (the variable's text).
fn url_encoded(v: &str, read: &dyn Fn(&str) -> Vec<u8>) -> String {
    let enc = |b: &[u8]| {
        b.iter()
            .map(|&c| match c {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (c as char).to_string()
                }
                c => format!("%{c:02X}"),
            })
            .collect::<String>()
    };
    match (v.find('='), v.find('@')) {
        (Some(i), at) if at.is_none_or(|a| i < a) => {
            let (n, c) = (&v[..i], &v[i + 1..]);
            let sep = if n.is_empty() { "" } else { "=" };
            format!("{n}{sep}{}", enc(c.as_bytes()))
        }
        (_, Some(a)) if v[a + 1..].starts_with('$') => {
            let n = &v[..a];
            let sep = if n.is_empty() { "" } else { "=" };
            format!("{n}{sep}{}", enc(&read(&v[a + 1..])))
        }
        _ => enc(v.as_bytes()),
    }
}

fn random() -> u64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    u64::from_le_bytes(b)
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |a, &b| a << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for i in 0..4 {
            out.push(if i <= c.len() {
                T[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

// ---------------------------------------------------------------- §2.5

/// The error of a reply with HTTP `status` (§2.5) and whether the body is
/// stored: `--fail` and a status of 400 or more is [`CONNECTION_FAILED`],
/// nothing stored; a redirect not followed or an empty body (not `-I`) is
/// [`NO_DATA`], nothing stored; 401 is [`AUTH_FAILED`] and, with
/// `--show-error`, another status of 400 or more [`CONNECTION_FAILED`],
/// both stored (v1.1 N24, N26); else 0.
pub fn status_error(status: u16, o: &CurlOptions, body_empty: bool) -> (u16, bool) {
    if o.fail && status >= 400 {
        (CONNECTION_FAILED, false)
    } else if o.head {
        (0, true)
    } else if ((300..400).contains(&status) && !o.follow) || body_empty {
        (NO_DATA, false)
    } else if status == 401 {
        (AUTH_FAILED, true)
    } else if o.show_error && status >= 400 {
        (CONNECTION_FAILED, true)
    } else {
        (0, true)
    }
}

/// `Get ( LastErrorDetail )` of an HTTP error (v1.1 N26): only with
/// `--show-error`; curl's message with `--fail`, else `Response code: n`.
pub fn status_detail(status: u16, o: &CurlOptions) -> String {
    match (o.show_error && status >= 400 && status != 401, o.fail) {
        (true, true) => format!("The requested URL returned error: {status}"),
        (true, false) => format!("Response code: {status}"),
        _ => String::new(),
    }
}

/// `Get ( LastErrorDetail )` of a refused connection with `--show-error`.
pub fn connect_detail(host: &str, port: u16, ms: u128) -> String {
    format!("Failed to connect to {host} port {port} after {ms} ms: Could not connect to server")
}

/// `-D $var`: the header block with one break per line.
pub fn dumped_headers(raw: &str) -> String {
    raw.replace("\r\n", "\r")
}

// ---------------------------------------------------------------- §2.3

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stored {
    Text(String),
    /// Container data, embedded.
    File {
        name: String,
        data: Vec<u8>,
    },
}

/// The reply as stored: into a container ([`Stored::File`]) or as text;
/// [`NOT_TEXT`] for a binary reply into text. `content_type` and
/// `disposition` are the reply's headers (none for `file:`).
pub fn store(
    url: &str,
    content_type: Option<&str>,
    disposition: Option<&str>,
    body: &[u8],
    container: bool,
) -> Result<Stored, u16> {
    if container {
        let name = disposition
            .and_then(disposition_name)
            .unwrap_or_else(|| last_segment(url));
        return Ok(Stored::File {
            name,
            data: body.to_vec(),
        });
    }
    text_of(content_type, body).map(Stored::Text)
}

/// A reply as text (v1.1 N23): the type decides first. `image/…` is
/// [`NOT_TEXT`]; `text/…` and JSON are text, NUL kept, unless the body is
/// not UTF-8 and has NUL bytes ([`NOT_DECODABLE`], 🔸 the boundary with
/// U+FFFD). Otherwise (`application/octet-stream`, no type, 🔸 any other
/// type) the content decides: a NUL byte is [`NOT_TEXT`] (🔸 NUL only).
/// 🔸 XML and JavaScript types count as text.
pub fn text_of(content_type: Option<&str>, body: &[u8]) -> Result<String, u16> {
    let m = content_type
        .and_then(|c| c.split(';').next())
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let nul = body.contains(&0);
    if m.starts_with("image/") {
        Err(NOT_TEXT)
    } else if m.starts_with("text/")
        || m.contains("json")
        || m.contains("xml")
        || m.contains("javascript")
    {
        if nul
            && matches!(charset(content_type, body), Charset::Utf8)
            && std::str::from_utf8(body).is_err()
        {
            return Err(NOT_DECODABLE);
        }
        Ok(decode_text(content_type, body))
    } else if nul {
        Err(NOT_TEXT)
    } else {
        Ok(decode_text(content_type, body))
    }
}

enum Charset {
    Utf8,
    /// A character per byte, from this table.
    Byte(fn(u8) -> char),
    Utf16 {
        big: bool,
    },
}

/// The body's character set: a UTF-16 byte order mark, else the type's
/// `charset`; UTF-8 for none and (🔸) for one not listed.
fn charset(content_type: Option<&str>, body: &[u8]) -> Charset {
    fn cp1252(b: u8) -> char {
        match b {
            0x80..=0x9F => {
                char::from_u32(crate::textio::CP1252[usize::from(b - 0x80)].into()).unwrap_or('?')
            }
            b => b.into(),
        }
    }
    // ISO-8859-1 but for eight characters.
    fn latin9(b: u8) -> char {
        match b {
            0xA4 => '€',
            0xA6 => 'Š',
            0xA8 => 'š',
            0xB4 => 'Ž',
            0xB8 => 'ž',
            0xBC => 'Œ',
            0xBD => 'œ',
            0xBE => 'Ÿ',
            b => b.into(),
        }
    }
    let cs = content_type
        .into_iter()
        .flat_map(|c| c.split(';'))
        .find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim()
                .eq_ignore_ascii_case("charset")
                .then(|| v.trim().trim_matches('"').to_ascii_lowercase())
        })
        .unwrap_or_default();
    match cs.as_str() {
        "iso-8859-1" | "iso8859-1" | "latin1" | "us-ascii" => Charset::Byte(char::from),
        "windows-1252" | "cp1252" | "x-cp1252" => Charset::Byte(cp1252),
        "iso-8859-15" | "iso8859-15" | "latin9" | "latin-9" => Charset::Byte(latin9),
        "utf-16" | "utf-16le" | "utf-16be" => Charset::Utf16 {
            big: match body {
                [0xFE, 0xFF, ..] => true,
                [0xFF, 0xFE, ..] => false,
                // RFC 2781: big-endian without a mark.
                _ => cs != "utf-16le",
            },
        },
        _ => Charset::Utf8,
    }
}

/// The body in the type's [`charset`], an invalid byte as U+FFFD.
pub fn decode_text(content_type: Option<&str>, body: &[u8]) -> String {
    match charset(content_type, body) {
        Charset::Byte(of) => body.iter().map(|&b| of(b)).collect(),
        Charset::Utf16 { big } => {
            let units: Vec<u16> = body
                .as_chunks()
                .0
                .iter()
                .map(|&c| match big {
                    true => u16::from_be_bytes(c),
                    false => u16::from_le_bytes(c),
                })
                .collect();
            let t = String::from_utf16_lossy(&units);
            t.strip_prefix('\u{FEFF}').unwrap_or(&t).to_string()
        }
        Charset::Utf8 => String::from_utf8_lossy(body).into_owned(),
    }
}

/// `filename` of a `Content-Disposition` header.
fn disposition_name(h: &str) -> Option<String> {
    h.split(';').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        let v = v.trim().trim_matches('"');
        (k.trim().eq_ignore_ascii_case("filename") && !v.is_empty()).then(|| v.to_string())
    })
}

/// The container name from the URL (§2.3, v1.1 N29): the path's last
/// segment, `%XX`-decoded, no extension added; a path ending in `/` gives
/// its last non-empty segment, or an empty name when a query follows; no
/// path gives the text after the authority's last `:` (the port; 🔸 the
/// host when there is none).
pub fn last_segment(url: &str) -> String {
    let url = url.split('#').next().unwrap_or("");
    let (path, query) = url.split_once('?').map_or((url, false), |x| (x.0, true));
    let (auth, path) = match path.split_once("://") {
        Some((_, r)) => r.split_once('/').unwrap_or((r, "")),
        None => ("", path.split_once(':').map_or(path, |x| x.1)),
    };
    let auth = auth.rsplit_once('@').map_or(auth, |x| x.1);
    let seg = if path.ends_with('/') && query {
        ""
    } else {
        match path.split('/').rfind(|s| !s.is_empty()) {
            Some(s) => s,
            None => auth.rsplit_once(':').map_or(auth, |x| x.1),
        }
    };
    String::from_utf8_lossy(&decode_bytes(seg)).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unnamed(_: &str) -> String {
        String::new()
    }

    fn req(url: &str, opts: &str) -> Request {
        let read = |n: &str| format!("<{n}>").into_bytes();
        match request(url, false, &parse(words(opts)), &read, &unnamed) {
            Ok(Source::Http(r)) => r,
            r => panic!("{r:?}"),
        }
    }

    fn header<'a>(r: &'a Request, k: &str) -> Vec<&'a str> {
        r.headers
            .iter()
            .filter(|(x, _)| x.eq_ignore_ascii_case(k))
            .map(|(_, v)| v.as_str())
            .collect()
    }

    /// §2.1's clipboard XML, read and written back.
    #[test]
    fn step_xml_round_trip() {
        let xml = r#"<fmxmlsnippet type="FMObjectList"><Step enable="True" id="160" name="Insérer depuis URL"><NoInteract state="True"/><DontEncodeURL state="False"/><SelectAll state="True"/><DisableStepCollapsed state="False"/><VerifySSLCertificates state="False"/><CURLOptions><Calculation><![CDATA["--header \"X-A: 1\""]]></Calculation></CURLOptions><Calculation><![CDATA["http://127.0.0.1:8765/echo"]]></Calculation><Text/><Field>$r</Field></Step></fmxmlsnippet>"#;
        let s = InsertFromUrl::from_xml(xml).unwrap();
        assert_eq!(s.target, Target::Variable("$r".into()));
        assert_eq!(s.curl, r#""--header \"X-A: 1\"""#);
        assert_eq!(s.url, r#""http://127.0.0.1:8765/echo""#);
        assert!(s.no_interact && s.select_all && !s.dont_encode && !s.verify_ssl);
        assert_eq!(InsertFromUrl::from_xml(&s.to_xml()), Some(s.clone()));
        let mut f = s;
        f.target = Target::Field {
            table: "ct".into(),
            id: 2,
            name: "t".into(),
        };
        f.set_options(DONT_ENCODE_URL | VERIFY_SSL);
        assert!(f.dont_encode && f.verify_ssl && !f.select_all);
        assert_eq!(InsertFromUrl::from_xml(&f.to_xml()), Some(f));
    }

    /// §2.2, N19, N17, N22, §2.6.
    #[test]
    fn urls_and_default_request() {
        let r = req("http://127.0.0.1:8765/echo?q=a b é", "");
        assert_eq!(r.url, "http://127.0.0.1:8765/echo?q=a%20b%20%C3%A9");
        assert_eq!(r.method, "GET");
        assert_eq!(r.body, None);
        assert_eq!(header(&r, "User-Agent"), ["FileMaker/26.0"]);
        assert_eq!(header(&r, "Accept"), ["*/*"]);
        assert_eq!(header(&r, "Accept-Encoding"), ["deflate, gzip"]);
        let o = CurlOptions::default();
        let none = |_: &str| Vec::new();
        assert_eq!(
            request("http://h/a b", true, &o, &none, &unnamed),
            Err(BAD_URL)
        );
        assert_eq!(
            request("htp://h/x", false, &o, &none, &unnamed),
            Err(COMMAND_INVALID)
        );
        assert_eq!(
            request("filewin:/C:/x", false, &o, &none, &unnamed),
            Err(COMMAND_INVALID)
        );
        for u in [
            "file:/C:/d/f.txt",
            "file://C:/d/f.txt",
            "file:///C:/d/f.txt",
        ] {
            assert_eq!(
                request(u, false, &o, &none, &unnamed),
                Ok(Source::File("C:/d/f.txt".into()))
            );
        }
        assert_eq!(
            request("file:///tmp/a%20b.txt", false, &o, &none, &unnamed),
            Ok(Source::File("/tmp/a b.txt".into()))
        );
    }

    /// §2.4, N13, N14.
    #[test]
    fn curl_options() {
        let r = req("http://h/", r#"--data "a=1&b=é""#);
        assert_eq!(r.method, "POST");
        assert_eq!(r.body.as_deref(), Some("a=1&b=é".as_bytes()));
        assert_eq!(
            header(&r, "Content-Type"),
            ["application/x-www-form-urlencoded"]
        );
        // v1.1 N27: `--data @$d` drops CR and LF, `--data-binary` keeps
        // them, `--data-raw` sends the text.
        let crlf = |_: &str| b"a\r\nb\rc\nd".to_vec();
        let body =
            |opts: &str| match request("http://h/", false, &parse(words(opts)), &crlf, &unnamed) {
                Ok(Source::Http(r)) => r.body.unwrap(),
                r => panic!("{r:?}"),
            };
        assert_eq!(body("--data @$d"), b"abcd");
        assert_eq!(body("--data-binary @$d"), b"a\r\nb\rc\nd");
        assert_eq!(body("--data-raw $d"), b"$d");
        // v1.1 N28.
        assert_eq!(
            req("http://h/echo?q=|{}\"<>\\^`x", "").url,
            "http://h/echo?q=%7C%7B%7D%22%3C%3E%5C%5E%60x"
        );
        let r = req("http://h/", r#"--data-urlencode "q=a b""#);
        assert_eq!(r.body.as_deref(), Some(&b"q=a%20b"[..]));
        let r = req("http://h/", r#"--form "f=1""#);
        let ct = header(&r, "Content-Type")[0].to_string();
        let b = ct.strip_prefix("multipart/form-data; boundary=").unwrap();
        let body = String::from_utf8(r.body.unwrap()).unwrap();
        assert_eq!(
            body,
            format!("--{b}\r\nContent-Disposition: form-data; name=\"f\"\r\n\r\n1\r\n--{b}--\r\n")
        );
        assert_eq!(req("http://h/", "-X PUT --data x").method, "PUT");
        assert_eq!(req("http://h/", "--request DELETE").method, "DELETE");
        let r = req("http://h/", r#"--header "X-A: 1" --header "X-B: 2""#);
        assert_eq!(
            (header(&r, "X-A"), header(&r, "X-B")),
            (vec!["1"], vec!["2"])
        );
        let r = req("http://h/", "--user u1:p1 --user-agent UA1");
        assert_eq!(header(&r, "Authorization"), ["Basic dTE6cDE="]);
        assert_eq!(header(&r, "User-Agent"), ["UA1"]);
        assert_eq!(req("http://h/", "-I").method, "HEAD");
        let o = parse(words(
            "-D $hd --location --max-time 2 --fail --show-error --foobar",
        ));
        assert_eq!(o.dump_header.as_deref(), Some("$hd"));
        assert!(o.follow && o.fail && o.show_error);
        assert_eq!(o.max_time, Some(2.0));
        assert_eq!(o.rest, ["--foobar"]);
        assert_eq!(words(r#"a "b c" 'd\e'"#), ["a", "b c", "d\\e"]);
        // URL-D1 R9: the JSON of `--data` keeps its own escapes.
        assert_eq!(
            words(r#"-d "{\"n\":\"a\nbé \\ c\"}" {\"k\":1} f\g"#),
            ["-d", r#"{"n":"a\nbé \ c"}"#, r#"{\"k\":1}"#, r"f\g"]
        );
    }

    /// §2.5, §2.3 (N03–N07, N08–N12).
    #[test]
    fn errors_and_storage() {
        let o = CurlOptions::default();
        let fail = parse(words("--fail"));
        let follow = parse(words("--location"));
        let show = parse(words("--show-error"));
        let both = parse(words("--fail --show-error"));
        assert_eq!(status_error(404, &o, false), (0, true));
        assert_eq!(status_error(500, &o, false), (0, true));
        assert_eq!(status_error(404, &fail, false), (CONNECTION_FAILED, false));
        assert_eq!(status_error(302, &o, false), (NO_DATA, false));
        assert_eq!(status_error(200, &follow, false), (0, true));
        assert_eq!(status_error(200, &o, true), (NO_DATA, false));
        // v1.1 N24, N26.
        assert_eq!(status_error(401, &o, false), (AUTH_FAILED, true));
        assert_eq!(status_error(401, &fail, false), (CONNECTION_FAILED, false));
        assert_eq!(status_error(404, &show, false), (CONNECTION_FAILED, true));
        assert_eq!(status_detail(404, &show), "Response code: 404");
        assert_eq!(
            status_detail(404, &both),
            "The requested URL returned error: 404"
        );
        assert_eq!(status_detail(404, &fail), "");
        assert_eq!(status_detail(200, &show), "");
        // v1.1 N23.
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
        let all: Vec<u8> = (0..=255).collect();
        for (ct, body, want) in [
            (Some("text/plain"), &b"ab\0cd"[..], Ok("ab\0cd".to_string())),
            (Some("text/plain"), png, Err(NOT_DECODABLE)),
            (Some("image/png"), b"hello", Err(NOT_TEXT)),
            (Some("image/png"), png, Err(NOT_TEXT)),
            (
                Some("application/octet-stream"),
                b"hello",
                Ok("hello".into()),
            ),
            (Some("application/octet-stream"), &all, Err(NOT_TEXT)),
            (None, b"hello", Ok("hello".into())),
            (None, b"ab\0cd", Err(NOT_TEXT)),
        ] {
            assert_eq!(text_of(ct, body), want, "{ct:?} {body:?}");
        }
        // v1.1 N29.
        for (url, name) in [
            ("http://127.0.0.1:8765/dir/", "dir"),
            ("http://127.0.0.1:8765/dir/?a=1", ""),
            ("http://127.0.0.1:8765/dir/x.png", "x.png"),
            ("http://127.0.0.1:8765", "8765"),
        ] {
            assert_eq!(last_segment(url), name, "{url}");
        }
        // v1.1 N30.
        let none = |_: &str| Vec::new();
        for (scheme, code) in [
            ("ftp", CONNECTION_FAILED),
            ("sftp", CONNECTION_FAILED),
            ("ldap", CONNECTION_FAILED),
            ("smb", BAD_URL),
            ("gopher", COMMAND_INVALID),
            ("dict", COMMAND_INVALID),
            ("tftp", COMMAND_INVALID),
            ("telnet", COMMAND_INVALID),
            ("scp", COMMAND_INVALID),
            ("foo", COMMAND_INVALID),
        ] {
            let u = format!("{scheme}://127.0.0.1:1/x");
            assert_eq!(request(&u, false, &o, &none, &unnamed), Err(code), "{u}");
        }
        let t = |ct, b: &[u8]| store("http://h/x", ct, None, b, false);
        assert_eq!(
            t(Some("text/plain; charset=ISO-8859-1"), b"\xE9"),
            Ok(Stored::Text("é".into()))
        );
        assert_eq!(
            t(Some("text/plain"), b"\xE9"),
            Ok(Stored::Text("\u{FFFD}".into()))
        );
        assert_eq!(
            t(Some("application/json"), b"{}"),
            Ok(Stored::Text("{}".into()))
        );
        assert_eq!(t(Some("image/png"), b"\x89PNG"), Err(NOT_TEXT));
        let f = |url, cd| store(url, Some("image/png"), cd, b"x", true);
        let file = |n: &str| {
            Ok(Stored::File {
                name: n.into(),
                data: b"x".to_vec(),
            })
        };
        assert_eq!(f("http://h/png", None), file("png"));
        assert_eq!(
            f("http://h/cd", Some("attachment; filename=\"named.txt\"")),
            file("named.txt")
        );
        assert_eq!(f("file:/C:/d/f.txt", None), file("f.txt"));
        assert_eq!(
            dumped_headers("HTTP/1.1 200 OK\r\nX-Test: abc\r\n"),
            "HTTP/1.1 200 OK\rX-Test: abc\r"
        );
        assert_eq!(
            connect_detail("127.0.0.1", 1, 2049),
            "Failed to connect to 127.0.0.1 port 1 after 2049 ms: Could not connect to server"
        );
    }
}
