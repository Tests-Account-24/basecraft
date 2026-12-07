//! Insert from URL's host side: sends the request `fmstore::urlfetch`
//! builds (NET-03) and maps transport failures to its codes.
//!
//! Kept from before, outside NET-03 (🔸): `--data-ascii` (read as
//! `--data`), `-b`/`--cookie`, `-e`/`--referer`,
//! `-k`/`--insecure`, `--connect-timeout`, `-o`/`--output` (the
//! container's name), `-T`/`--upload-file $var` (PUT),
//! `--location-trusted`, `--FM-return-container-variable`; a gzip or
//! deflate reply is decoded.

use std::time::{Duration, Instant};

use fmstore::urlfetch::{self as uf, CurlOptions};
use remote::http::{Failure, Request, Response};

pub const CONNECTION_FAILED: u32 = uf::CONNECTION_FAILED as u32;

/// The options NET-03 does not cover (module notes).
#[derive(Debug, Default, Clone)]
pub struct Extra {
    pub cookie: Option<String>,
    pub referer: Option<String>,
    pub insecure: bool,
    pub connect_timeout: Option<f64>,
    pub output: Option<String>,
    pub upload: Option<String>,
    pub follow: bool,
    pub container: bool,
}

pub fn parse(s: &str) -> (CurlOptions, Extra) {
    let words = uf::words(s)
        .into_iter()
        .map(|w| match w.as_str() {
            "--data-ascii" => "--data".into(),
            _ => w,
        })
        .collect();
    let o = uf::parse(words);
    let mut x = Extra::default();
    let mut it = o.rest.iter().cloned();
    while let Some(w) = it.next() {
        let (name, inline) = match w.get(..2) {
            Some(n) if !w.starts_with("--") && w.len() > 2 && n.starts_with('-') => {
                (n.to_string(), Some(w[2..].to_string()))
            }
            _ => (w.clone(), None),
        };
        let mut val = || inline.clone().or_else(|| it.next());
        match name.as_str() {
            "-b" | "--cookie" => x.cookie = val(),
            "-e" | "--referer" => x.referer = val(),
            "-k" | "--insecure" => x.insecure = true,
            "--connect-timeout" => x.connect_timeout = val().and_then(|v| v.parse().ok()),
            "-o" | "--output" => x.output = val(),
            "-T" | "--upload-file" => x.upload = val(),
            "--location-trusted" => x.follow = true,
            "--FM-return-container-variable" => x.container = true,
            _ => {}
        }
    }
    (o, x)
}

/// `$var`'s bytes (`read`), else the text itself.
fn value_of(v: &str, read: &dyn Fn(&str) -> Vec<u8>) -> Vec<u8> {
    if v.starts_with('$') {
        read(v)
    } else {
        v.as_bytes().to_vec()
    }
}

/// The transport request of NET-03's, with [`Extra`]'s options.
pub fn request(
    r: uf::Request,
    o: &CurlOptions,
    x: &Extra,
    verify: bool,
    read: &dyn Fn(&str) -> Vec<u8>,
) -> Request {
    let mut headers = r.headers;
    let text = |v: &str| String::from_utf8_lossy(&value_of(v, read)).into_owned();
    if let Some(c) = x.cookie.as_deref().map(text).filter(|c| c.contains('=')) {
        headers.push(("Cookie".into(), c));
    }
    if let Some(e) = &x.referer {
        headers.push(("Referer".into(), e.clone()));
    }
    let (mut method, mut body) = (r.method, r.body);
    if let Some(u) = &x.upload {
        body = Some(value_of(u, read));
        if o.method.is_none() {
            method = "PUT".into();
        }
    }
    let secs = |s: Option<f64>| s.filter(|s| *s > 0.0).map(Duration::from_secs_f64);
    Request {
        method,
        // ponytail: NET-03 v1.1 N28 sends `"<>\^`{}` as typed with
        // encoding off, but the transport's URI parser refuses them; they
        // go `%XX`-encoded instead (a raw HTTP writer would be needed).
        url: r
            .url
            .chars()
            .map(|c| match c {
                '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '}' => format!("%{:02X}", c as u32),
                c => c.to_string(),
            })
            .collect(),
        headers,
        body,
        verify: verify && !x.insecure,
        follow: o.follow || x.follow,
        connect_timeout: secs(x.connect_timeout),
        max_time: secs(o.max_time),
    }
}

/// A response (none when the exchange failed, or when it is not to be
/// stored), FileMaker's error and `Get ( LastErrorDetail )`.
pub struct Outcome {
    pub response: Option<Response>,
    /// Whether the body is stored (NET-03 §2.5: 0, 401, `--show-error`).
    pub store: bool,
    pub code: u32,
    pub detail: String,
}

/// Sends the request: NET-03 §2.5's codes, the detail only with
/// `--show-error` (curl's messages for a refused connection and HTTP
/// errors; 🔸 the transport's own for other failures).
pub fn exchange(req: &Request, o: &CurlOptions) -> Outcome {
    let start = Instant::now();
    let mut store = false;
    let (response, code, detail) = match remote::http::send(req) {
        Ok(mut r) => {
            decompress(&mut r);
            let (code, s) = uf::status_error(r.status, o, r.body.is_empty());
            store = s;
            let d = uf::status_detail(r.status, o);
            (Some(r), code, d)
        }
        Err(Failure::Timeout(m)) => (None, uf::TIMEOUT, m),
        Err(Failure::Url(m)) => (None, uf::BAD_URL, m),
        Err(Failure::Connect(_)) => {
            let (host, port) = authority(&req.url);
            let ms = start.elapsed().as_millis();
            (
                None,
                uf::CONNECTION_FAILED,
                uf::connect_detail(&host, port, ms),
            )
        }
        Err(Failure::Tls(m) | Failure::Other(m)) => (None, uf::CONNECTION_FAILED, m),
    };
    Outcome {
        response,
        store,
        code: code.into(),
        detail: if o.show_error { detail } else { String::new() },
    }
}

/// Host and port of an `http(s)://` URL.
fn authority(url: &str) -> (String, u16) {
    let (scheme, rest) = url.split_once("://").unwrap_or(("http", url));
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let auth = auth.rsplit_once('@').map_or(auth, |x| x.1);
    let default = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        80
    };
    match auth.rsplit_once(':').map(|(h, p)| (h, p.parse())) {
        Some((h, Ok(p))) => (h.to_string(), p),
        _ => (auth.to_string(), default),
    }
}

/// A `gzip` or `deflate` (zlib) body decoded in place (🔸 NET-03 §4).
fn decompress(r: &mut Response) {
    let enc = r.header("Content-Encoding").map(str::to_ascii_lowercase);
    let b = &r.body;
    let out = match enc.as_deref() {
        Some("gzip") => (|| {
            let flags = *b.get(3)?;
            let mut i = 10;
            if flags & 4 != 0 {
                i += 2 + usize::from(u16::from_le_bytes([*b.get(i)?, *b.get(i + 1)?]));
            }
            for bit in [8, 16] {
                if flags & bit != 0 {
                    i += b.get(i..)?.iter().position(|&c| c == 0)? + 1;
                }
            }
            if flags & 2 != 0 {
                i += 2;
            }
            fmstore::xlsx::inflate(b.get(i..)?)
        })(),
        Some("deflate") => b.get(2..).and_then(fmstore::xlsx::inflate),
        _ => None,
    };
    if let Some(out) = out {
        r.body = out;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extra_options_and_authority() {
        let (o, x) = parse(r#"-X put --data-ascii @$b -k -o f.pdf -bk=v --foo"#);
        assert_eq!(o.method.as_deref(), Some("put"));
        assert_eq!(o.data, vec![uf::Data::Plain("@$b".into())]);
        assert!(x.insecure);
        assert_eq!(
            (x.output.as_deref(), x.cookie.as_deref()),
            (Some("f.pdf"), Some("k=v"))
        );
        assert_eq!(authority("http://127.0.0.1:1/x"), ("127.0.0.1".into(), 1));
        assert_eq!(authority("https://u:p@h/x"), ("h".into(), 443));
    }
}
