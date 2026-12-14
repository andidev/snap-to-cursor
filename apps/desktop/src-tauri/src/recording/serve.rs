//! `rec://`: plays a recording's files in the editor's `<video>`. Only files inside the
//! captures directory's `rec_*` folders are served, and HTTP Range requests are answered
//! (WebKit's `<video>` needs them to play and seek).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use tauri::http::{Response, StatusCode};

use crate::recording::sidecar::{self, Track};

pub const SCHEME: &str = "rec";
/// The most bytes one response carries; the player asks again for the rest.
pub const MAX_CHUNK: u64 = 4 * 1024 * 1024;

/// The URL the editor plays `file` (inside `captures_dir`) from: `rec://localhost/rec_<id>/take.mov`
/// (`http://rec.localhost/…` on Windows, as WebView2 asks for custom schemes; on Linux the
/// loopback server's `http://127.0.0.1:<port>/<token>/…` once it runs, see [`LOOPBACK`]).
pub fn file_url(captures_dir: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(captures_dir).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str().map(|s| urlencoding(s)),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let base = if let Some((port, token)) = LOOPBACK.get() {
        format!("http://127.0.0.1:{port}/{token}")
    } else if cfg!(target_os = "windows") {
        format!("http://{SCHEME}.localhost")
    } else {
        format!("{SCHEME}://localhost")
    };
    Some(format!("{base}/{}", parts.join("/")))
}

fn urlencoding(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// The path a `rec://` URL asks for, relative to the captures directory (`rec_<id>/take.mov`).
pub fn rec_path(uri: &str) -> Option<String> {
    let url = url::Url::parse(uri).ok()?;
    let ours = (url.scheme() == SCHEME && url.host_str() == Some("localhost"))
        || (matches!(url.scheme(), "http" | "https")
            && url.host_str() == Some(&format!("{SCHEME}.localhost")));
    if !ours {
        return None;
    }
    let segs: Vec<String> = url
        .path_segments()?
        .map(|s| percent_decode(s))
        .collect::<Option<_>>()?;
    Some(segs.join("/"))
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The file `rel` names, if it is a file inside one of `captures_dir`'s `rec_*` folders, after
/// following any symlink.
pub fn resolve(captures_dir: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    let mut comps = rel.components();
    // Plain names only: no `..`, no root, nothing empty.
    if !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return None;
    }
    let first = comps.next()?.as_os_str().to_str()?;
    if !first.starts_with("rec_") || comps.next().is_none() {
        return None;
    }
    let root = captures_dir.canonicalize().ok()?;
    let path = captures_dir.join(rel).canonicalize().ok()?;
    let inside = path.strip_prefix(&root).ok()?;
    let top = inside.components().next()?.as_os_str().to_str()?;
    (top.starts_with("rec_") && inside.components().count() >= 2 && path.is_file()).then_some(path)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("mov") => "video/quicktime",
        Some("mp4") => "video/mp4",
        // A take's mic or computer sound beside it (Linux sidecars) is audio, not video.
        Some("webm")
            if path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|stem| {
                    [Track::Mic, Track::Computer]
                        .into_iter()
                        .any(|t| sidecar::stem(t) == stem)
                }) =>
        {
            "audio/webm"
        }
        Some("webm") => "video/webm",
        Some("m4a") => "audio/mp4",
        Some("gif") => "image/gif",
        Some("jpg" | "jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// `bytes=a-b`, `bytes=a-` or `bytes=-n` against a file of `len` bytes: the inclusive range,
/// at most [`MAX_CHUNK`] long. `Err(())` when it can't be satisfied; `Ok(None)` when it isn't
/// a byte range this understands (the whole file is served).
fn parse_range(header: &str, len: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = header.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    // Several ranges: only the first is served.
    let spec = spec.split(',').next().unwrap_or("").trim();
    let Some((a, b)) = spec.split_once('-') else {
        return Ok(None);
    };
    let (start, end) = match (a.trim(), b.trim()) {
        ("", "") => return Ok(None),
        ("", n) => {
            let n: u64 = n.parse().map_err(|_| ())?;
            if n == 0 || len == 0 {
                return Err(());
            }
            (len.saturating_sub(n), len - 1)
        }
        (a, b) => {
            let start: u64 = a.parse().map_err(|_| ())?;
            let end = if b.is_empty() {
                len.saturating_sub(1)
            } else {
                b.parse::<u64>().map_err(|_| ())?.min(len.saturating_sub(1))
            };
            if start >= len || end < start {
                return Err(());
            }
            (start, end)
        }
    };
    Ok(Some((start, end.min(start + MAX_CHUNK - 1))))
}

/// The response to a request for `rel` with an optional `Range` header.
pub fn respond(captures_dir: &Path, rel: &str, range: Option<&str>) -> Response<Vec<u8>> {
    let base = || {
        Response::builder()
            .header("Accept-Ranges", "bytes")
            .header("Cache-Control", "no-store")
    };
    let status_only = |s: StatusCode| base().status(s).body(Vec::new()).expect("response");
    let Some(path) = resolve(captures_dir, rel) else {
        return status_only(StatusCode::NOT_FOUND);
    };
    let Ok(mut file) = File::open(&path) else {
        return status_only(StatusCode::NOT_FOUND);
    };
    let Ok(len) = file.metadata().map(|m| m.len()) else {
        return status_only(StatusCode::INTERNAL_SERVER_ERROR);
    };
    let kind = content_type(&path);
    // No range (or one this doesn't understand): the whole file when it fits in one chunk,
    // else its first chunk as `bytes=0-` would get.
    // The editor reads a take's sound (`audio.m4a`, the mic and computer sidecars) whole, with
    // a plain fetch.
    let whole_ok = kind.starts_with("audio/");
    let range = match range.map(|r| parse_range(r, len)) {
        None | Some(Ok(None)) if len > MAX_CHUNK && !whole_ok => Some(Ok(Some((0, MAX_CHUNK - 1)))),
        r => r,
    };
    match range {
        Some(Err(())) => base()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header("Content-Range", format!("bytes */{len}"))
            .body(Vec::new())
            .expect("response"),
        Some(Ok(Some((start, end)))) => {
            let mut buf = vec![0; (end - start + 1) as usize];
            if file.seek(SeekFrom::Start(start)).is_err() || file.read_exact(&mut buf).is_err() {
                return status_only(StatusCode::INTERNAL_SERVER_ERROR);
            }
            base()
                .status(StatusCode::PARTIAL_CONTENT)
                .header("Content-Type", kind)
                .header("Content-Range", format!("bytes {start}-{end}/{len}"))
                .header("Content-Length", buf.len().to_string())
                .body(buf)
                .expect("response")
        }
        _ => {
            let mut buf = Vec::with_capacity(len as usize);
            if file.read_to_end(&mut buf).is_err() {
                return status_only(StatusCode::INTERNAL_SERVER_ERROR);
            }
            base()
                .status(StatusCode::OK)
                .header("Content-Type", kind)
                .header("Content-Length", buf.len().to_string())
                .body(buf)
                .expect("response")
        }
    }
}

/// Linux: WebKitGTK's `<video>` plays through GStreamer, which opens only http(s), blob and file
/// URLs, never an app's own scheme: `rec://` failed at once ("Loading failed, error:
/// FormatError"), so the editor showed no video and no filmstrip. There the editor's files come
/// from a loopback HTTP server instead: 127.0.0.1 on a free port, behind a random token as the
/// first path segment, serving what `rec://` would ([`respond`]). Its port and token.
static LOOPBACK: std::sync::OnceLock<(u16, String)> = std::sync::OnceLock::new();

/// Starts the loopback server for `captures_dir` (Linux; see [`LOOPBACK`]). Once. `dev_origin`:
/// the dev server's origin in a debug build, whose pages may read the files too.
#[cfg(target_os = "linux")]
pub fn start_loopback(captures_dir: PathBuf, dev_origin: Option<String>) -> std::io::Result<()> {
    use base64::Engine;
    use rand::Rng;
    let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let mut bytes = [0u8; 24];
    rand::rng().fill_bytes(&mut bytes);
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    if LOOPBACK.set((port, token.clone())).is_err() {
        return Ok(());
    }
    std::thread::Builder::new()
        .name("rec-loopback".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                let (dir, token, dev) = (captures_dir.clone(), token.clone(), dev_origin.clone());
                std::thread::spawn(move || serve_loopback(conn, &dir, &token, dev.as_deref()));
            }
        })?;
    Ok(())
}

/// One request on a loopback connection, then it closes.
#[cfg(target_os = "linux")]
fn serve_loopback(
    mut conn: std::net::TcpStream,
    captures_dir: &Path,
    token: &str,
    dev_origin: Option<&str>,
) {
    use std::io::Write;
    let _ = conn.set_read_timeout(Some(std::time::Duration::from_secs(10)));
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16 * 1024 {
        match conn.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => head.extend_from_slice(&buf[..n]),
        }
    }
    let head = String::from_utf8_lossy(&head);
    let _ = conn.write_all(&loopback_answer(captures_dir, &head, token, dev_origin));
}

/// The bytes a loopback request with `head` is answered with: the file it asks for (see
/// [`respond`]), or 404 without the token. The editor's page is another origin than the
/// loopback server and fetches the sidecars: our own pages may read them ([`allow_origin`]).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn loopback_answer(
    captures_dir: &Path,
    head: &str,
    token: &str,
    dev_origin: Option<&str>,
) -> Vec<u8> {
    let (mut response, head_only) = match loopback_request(head, token) {
        Some((rel, range, head_only)) => (respond(captures_dir, &rel, range.as_deref()), head_only),
        None => (
            Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new())
                .expect("response"),
            false,
        ),
    };
    allow_origin(&mut response, request_header(head, "origin"), dev_origin);
    http_bytes(&response, head_only)
}

/// The value of the header `name` (any case) in a request's `head`, past its request line.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn request_header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.split("\r\n")
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(name))
        .map(|(_, v)| v.trim())
}

/// Lets the page at `origin` read `response` when it is one of ours (see
/// [`crate::screenshot::ui::cors_origin`]); nothing for another origin, or none.
fn allow_origin(response: &mut Response<Vec<u8>>, origin: Option<&str>, dev_origin: Option<&str>) {
    let Some(value) = origin
        .and_then(|o| crate::screenshot::ui::cors_origin(o, dev_origin))
        .and_then(|o| o.parse().ok())
    else {
        return;
    };
    let h = response.headers_mut();
    h.insert("Access-Control-Allow-Origin", value);
    h.insert("Vary", "Origin".parse().expect("header"));
}

/// A loopback request's head: the file it asks for (relative to the captures directory), its
/// `Range` header, and whether it is a HEAD. `None` for another method, or a path without the
/// token.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn loopback_request(head: &str, token: &str) -> Option<(String, Option<String>, bool)> {
    let mut first = head.split("\r\n").next()?.split(' ');
    let method = first.next()?;
    let target = first.next()?;
    if !matches!(method, "GET" | "HEAD") {
        return None;
    }
    let path = target.split(['?', '#']).next()?;
    let rest = path.strip_prefix('/')?.strip_prefix(token)?.strip_prefix('/')?;
    let rel: Vec<String> = rest.split('/').map(percent_decode).collect::<Option<_>>()?;
    let range = request_header(head, "range").map(str::to_string);
    Some((rel.join("/"), range, method == "HEAD"))
}

/// `r` as HTTP/1.1 bytes, closing the connection after it; no body for a HEAD.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn http_bytes(r: &Response<Vec<u8>>, head_only: bool) -> Vec<u8> {
    let s = r.status();
    let mut out = format!(
        "HTTP/1.1 {} {}\r\n",
        s.as_u16(),
        s.canonical_reason().unwrap_or("")
    );
    for (k, v) in r.headers() {
        out.push_str(&format!("{}: {}\r\n", k, v.to_str().unwrap_or("")));
    }
    if !r.headers().contains_key("Content-Length") {
        out.push_str(&format!("Content-Length: {}\r\n", r.body().len()));
    }
    out.push_str("Connection: close\r\n\r\n");
    let mut bytes = out.into_bytes();
    if !head_only {
        bytes.extend_from_slice(r.body());
    }
    bytes
}

/// The `rec://` handler: files are read off the main thread.
pub fn serve_rec(
    ctx: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: tauri::http::Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    use tauri::Manager;
    let captures = ctx
        .app_handle()
        .try_state::<std::sync::Arc<crate::commands::SettingsState>>()
        .map(|s| s.paths.captures_dir.clone());
    let rel = rec_path(&request.uri().to_string());
    let range = request
        .headers()
        .get("Range")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    // The editor fetches the take's sound (its page's origin is not `rec://`): only our own
    // pages may read it.
    let dev_origin = cfg!(debug_assertions)
        .then(|| ctx.app_handle().config().build.dev_url.as_ref())
        .flatten()
        .map(|u| u.origin().ascii_serialization());
    let origin = request
        .headers()
        .get("Origin")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    std::thread::spawn(move || {
        let mut response = match (captures, rel) {
            (Some(dir), Some(rel)) => respond(&dir, &rel, range.as_deref()),
            _ => Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(Vec::new())
                .expect("response"),
        };
        allow_origin(&mut response, origin.as_deref(), dev_origin.as_deref());
        responder.respond(response);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, PathBuf) {
        let d = tempfile::tempdir().unwrap();
        let caps = d.path().join("captures");
        std::fs::create_dir_all(caps.join("rec_1")).unwrap();
        let bytes: Vec<u8> = (0..100u8).collect();
        std::fs::write(caps.join("rec_1/take.mov"), &bytes).unwrap();
        std::fs::write(caps.join("rec_1/video.mp4"), &bytes[..10]).unwrap();
        (d, caps)
    }

    fn header<'a>(r: &'a Response<Vec<u8>>, name: &str) -> Option<&'a str> {
        r.headers().get(name).and_then(|v| v.to_str().ok())
    }

    #[test]
    fn full_request_serves_the_whole_file() {
        let (_d, caps) = store();
        let r = respond(&caps, "rec_1/take.mov", None);
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.body().len(), 100);
        assert_eq!(header(&r, "Content-Type"), Some("video/quicktime"));
        assert_eq!(header(&r, "Accept-Ranges"), Some("bytes"));
        std::fs::write(caps.join("rec_1/take.mp4"), vec![0u8; 10]).unwrap();
        let take_mp4 = respond(&caps, "rec_1/take.mp4", None);
        assert_eq!(header(&take_mp4, "Content-Type"), Some("video/mp4"));
        std::fs::write(caps.join("rec_1/take.webm"), vec![0u8; 10]).unwrap();
        let webm = respond(&caps, "rec_1/take.webm", None);
        assert_eq!(header(&webm, "Content-Type"), Some("video/webm"));
        let mp4 = respond(&caps, "rec_1/video.mp4", None);
        assert_eq!(header(&mp4, "Content-Type"), Some("video/mp4"));
    }

    /// A request without a range never reads a whole long take into memory: past one chunk
    /// it gets the first chunk as a 206, and the player asks for the rest.
    /// The editor reads a take's sound with one plain fetch: it comes whole, however long.
    #[test]
    fn a_takes_sound_comes_whole() {
        let (_d, caps) = store();
        let len = MAX_CHUNK + 10;
        std::fs::write(caps.join("rec_1/audio.m4a"), vec![7u8; len as usize]).unwrap();
        let r = respond(&caps, "rec_1/audio.m4a", None);
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.body().len() as u64, len);
        assert_eq!(header(&r, "Content-Type"), Some("audio/mp4"));
    }

    /// The editor decodes a take's mic and computer sidecars with one plain fetch each.
    #[test]
    fn audio_sidecars_are_served_whole() {
        let (_d, caps) = store();
        let len = MAX_CHUNK + 10;
        std::fs::write(caps.join("rec_1/computer.webm"), vec![7u8; len as usize]).unwrap();
        let r = respond(&caps, "rec_1/computer.webm", None);
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.body().len() as u64, len);
        assert_eq!(header(&r, "Content-Type"), Some("audio/webm"));
        std::fs::write(caps.join("rec_1/take.webm"), vec![7u8; len as usize]).unwrap();
        let video = respond(&caps, "rec_1/take.webm", None);
        assert_eq!(video.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(header(&video, "Content-Type"), Some("video/webm"));
    }

    #[test]
    fn full_request_for_a_long_file_gets_the_first_chunk() {
        let (_d, caps) = store();
        let len = MAX_CHUNK + 10;
        std::fs::write(caps.join("rec_1/big.mov"), vec![7u8; len as usize]).unwrap();
        let r = respond(&caps, "rec_1/big.mov", None);
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.body().len() as u64, MAX_CHUNK);
        assert_eq!(
            header(&r, "Content-Range"),
            Some(format!("bytes 0-{}/{len}", MAX_CHUNK - 1).as_str())
        );
        // A range this doesn't understand, likewise.
        let r = respond(&caps, "rec_1/big.mov", Some("items=1-2"));
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.body().len() as u64, MAX_CHUNK);
    }

    #[test]
    fn range_request_gets_206_with_content_range() {
        let (_d, caps) = store();
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=10-19"));
        assert_eq!(r.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(r.body(), &(10..20u8).collect::<Vec<_>>());
        assert_eq!(header(&r, "Content-Range"), Some("bytes 10-19/100"));
        assert_eq!(header(&r, "Accept-Ranges"), Some("bytes"));
        assert_eq!(header(&r, "Content-Length"), Some("10"));

        // WebKit's first probe, an open end, and a suffix.
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=0-1"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 0-1/100"));
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=90-"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 90-99/100"));
        assert_eq!(r.body().len(), 10);
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=-5"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 95-99/100"));
        // An end past the file is cut to it.
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=50-500"));
        assert_eq!(header(&r, "Content-Range"), Some("bytes 50-99/100"));
    }

    #[test]
    fn out_of_bounds_range_is_416() {
        let (_d, caps) = store();
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=100-200"));
        assert_eq!(r.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(header(&r, "Content-Range"), Some("bytes */100"));
        assert!(r.body().is_empty());
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=20-10"));
        assert_eq!(r.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    }

    #[test]
    fn paths_outside_the_rec_folders_are_rejected() {
        let (d, caps) = store();
        std::fs::write(d.path().join("secret.txt"), b"no").unwrap();
        std::fs::write(caps.join("shot.png"), b"no").unwrap();
        std::fs::create_dir_all(caps.join("other")).unwrap();
        std::fs::write(caps.join("other/take.mov"), b"no").unwrap();
        for rel in [
            "../secret.txt",
            "rec_1/../../secret.txt",
            "rec_1/../shot.png",
            "shot.png",
            "other/take.mov",
            "/etc/passwd",
            "rec_1",
            "rec_1/missing.mov",
        ] {
            assert_eq!(
                respond(&caps, rel, None).status(),
                StatusCode::NOT_FOUND,
                "{rel}"
            );
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.path().join("secret.txt"), caps.join("rec_1/out.mov"))
                .unwrap();
            std::os::unix::fs::symlink(d.path(), caps.join("rec_2")).unwrap();
            assert_eq!(
                respond(&caps, "rec_1/out.mov", None).status(),
                StatusCode::NOT_FOUND
            );
            assert_eq!(
                respond(&caps, "rec_2/secret.txt", None).status(),
                StatusCode::NOT_FOUND
            );
        }
    }

    #[test]
    fn urls_round_trip_to_the_relative_path() {
        let (_d, caps) = store();
        let url = file_url(&caps, &caps.join("rec_1/take.mov")).unwrap();
        assert_eq!(rec_path(&url).as_deref(), Some("rec_1/take.mov"));
        assert_eq!(
            rec_path("rec://localhost/rec_a%20b/take.mov").as_deref(),
            Some("rec_a b/take.mov")
        );
        assert_eq!(
            rec_path("http://rec.localhost/rec_1/take.mov").as_deref(),
            Some("rec_1/take.mov")
        );
        assert_eq!(rec_path("http://rec.localhost.evil/rec_1/take.mov"), None);
        assert_eq!(rec_path("frozen://localhost/rec_1/take.mov"), None);
        assert_eq!(file_url(&caps, Path::new("/elsewhere/take.mov")), None);
    }

    #[test]
    fn loopback_requests_need_the_token() {
        let get = "GET /tok/rec_a%20b/take.webm HTTP/1.1\r\nHost: 127.0.0.1\r\nrange: bytes=10-\r\n\r\n";
        assert_eq!(
            loopback_request(get, "tok"),
            Some(("rec_a b/take.webm".into(), Some("bytes=10-".into()), false))
        );
        let head = "HEAD /tok/rec_1/take.webm?x=1 HTTP/1.1\r\n\r\n";
        assert_eq!(loopback_request(head, "tok"), Some(("rec_1/take.webm".into(), None, true)));
        assert_eq!(loopback_request("GET /rec_1/take.webm HTTP/1.1\r\n\r\n", "tok"), None);
        assert_eq!(loopback_request("GET /tokx/rec_1/take.webm HTTP/1.1\r\n\r\n", "tok"), None);
        assert_eq!(loopback_request("POST /tok/rec_1/take.webm HTTP/1.1\r\n\r\n", "tok"), None);
        // `..` is refused later, by `resolve`.
        let (rel, _, _) = loopback_request("GET /tok/rec_1/../x HTTP/1.1\r\n\r\n", "tok").unwrap();
        let (_d, caps) = store();
        assert_eq!(respond(&caps, &rel, None).status(), StatusCode::NOT_FOUND);
    }

    /// The editor (`tauri://localhost`, or the dev server) fetches the sidecars from the
    /// loopback server, another origin: its answers name our pages, and only those.
    #[test]
    fn loopback_answers_let_only_our_pages_read() {
        let (_d, caps) = store();
        let ask = |origin: Option<&str>| {
            let origin = origin.map_or(String::new(), |o| format!("Origin: {o}\r\n"));
            let head = format!("GET /tok/rec_1/take.mov HTTP/1.1\r\n{origin}\r\n");
            String::from_utf8_lossy(&loopback_answer(
                &caps,
                &head,
                "tok",
                Some("http://localhost:1420"),
            ))
            .into_owned()
        };
        let ours = ask(Some("tauri://localhost"));
        assert!(ours.starts_with("HTTP/1.1 200 OK\r\n"), "{ours}");
        assert!(
            ours.contains("access-control-allow-origin: tauri://localhost\r\n"),
            "{ours}"
        );
        assert!(ours.contains("vary: Origin\r\n"), "{ours}");
        let dev = ask(Some("http://localhost:1420"));
        assert!(
            dev.contains("access-control-allow-origin: http://localhost:1420\r\n"),
            "{dev}"
        );
        for other in [Some("https://evil.example"), None] {
            let text = ask(other);
            assert!(text.starts_with("HTTP/1.1 200 OK\r\n"), "{text}");
            assert!(
                !text.to_ascii_lowercase().contains("access-control"),
                "{text}"
            );
        }
        // The token is still needed, whatever the origin.
        let head = "GET /rec_1/take.mov HTTP/1.1\r\nOrigin: tauri://localhost\r\n\r\n";
        let text = String::from_utf8_lossy(&loopback_answer(&caps, head, "tok", None)).into_owned();
        assert!(text.starts_with("HTTP/1.1 404 Not Found\r\n"), "{text}");
        assert!(
            text.ends_with("Content-Length: 0\r\nConnection: close\r\n\r\n"),
            "{text}"
        );
    }

    #[test]
    fn loopback_answers_are_plain_http() {
        let (_d, caps) = store();
        let r = respond(&caps, "rec_1/take.mov", Some("bytes=0-9"));
        let text = String::from_utf8(http_bytes(&r, false)).unwrap();
        assert!(text.starts_with("HTTP/1.1 206 Partial Content\r\n"), "{text}");
        assert!(text.contains("content-range: bytes 0-9/100\r\n"), "{text}");
        assert!(text.contains("Connection: close\r\n\r\n"));
        assert_eq!(http_bytes(&r, false).len() - http_bytes(&r, true).len(), 10);
    }
}
