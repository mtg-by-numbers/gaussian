//! `gx-web::art`: card art from the directory the operator mounts with
//! `--art DIR`.
//!
//! | Route | What |
//! |---|---|
//! | `GET /art/named?exact=<name>` | `{"name","image_uris":{"normal":"/art/blob/<stem>.jpg"}}` when the index names the card and its image exists; else 404 |
//! | `GET /art/blob/<stem>.jpg` | the image: the stem is 64 lowercase hex characters, nothing else reaches the file system |
//! | `GET /art/token?...` | 404: the client draws its token placeholder |
//! | `GET /art/<set>/<number>` | `DIR/<set>/<number>.{jpg,png,webp}` |
//!
//! The directory is a flat cache of opaque 64-hex stems. Its optional
//! `index.tsv` maps names to stems, one `<card name>\t<stem>` line each; the
//! first line for a name wins and a stem that is not 64 lowercase hex
//! characters is skipped. The server reads the index once at start and never
//! writes into the directory, and never makes an outbound request.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Web client".

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::TcpStream;
use std::path::{Component, Path};
use std::sync::Arc;

use crate::http::{self, Request};
use crate::out::W;

/// Card name to stem, read once from `index.tsv`.
pub type Index = Arc<BTreeMap<String, String>>;

/// The `Cache-Control` of an image: its stem names its bytes.
const IMMUTABLE: &str = "public, max-age=31536000, immutable";

/// Whether `s` is exactly 64 lowercase hex characters.
pub fn is_stem(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// The index in `dir`: empty when the file is missing or unreadable.
pub fn load(dir: &Path) -> Index {
    let text = std::fs::read(dir.join("index.tsv")).unwrap_or_default();
    let mut map = BTreeMap::new();
    for line in String::from_utf8_lossy(&text).lines() {
        if let Some((name, stem)) = line.split_once('\t') {
            let stem = stem.trim_end();
            if is_stem(stem) && !name.is_empty() {
                map.entry(name.to_owned())
                    .or_insert_with(|| stem.to_owned());
            }
        }
    }
    Arc::new(map)
}

fn missing(s: &mut TcpStream) {
    http::error(s, 404, "not_found", "no such art");
}

/// Answers a `/art/` request.
pub fn serve(s: &mut TcpStream, root: Option<&Path>, index: &Index, req: &Request) {
    let Some(root) = root else {
        return http::error(s, 404, "not_found", "no art: placeholders only");
    };
    if req.method != "GET" {
        return http::error(s, 405, "method", "method not allowed");
    }
    let path = req.path.trim_end_matches('/');
    match path.trim_start_matches("/art/") {
        "named" => named(s, root, index, req),
        "token" => missing(s),
        rest => match rest.strip_prefix("blob/") {
            Some(file) => blob(s, root, file),
            None => by_number(s, root, rest),
        },
    }
}

fn named(s: &mut TcpStream, root: &Path, index: &Index, req: &Request) {
    let Some(name) = req.param("exact") else {
        return missing(s);
    };
    let Some(stem) = index.get(&name) else {
        return missing(s);
    };
    if !root.join(format!("{stem}.jpg")).is_file() {
        return missing(s);
    }
    let mut w = W::new();
    w.obj().str("name", &name);
    w.obj_at("image_uris")
        .str("normal", &format!("/art/blob/{stem}.jpg"))
        .end_obj()
        .end_obj();
    http::json(s, 200, &w.finish());
}

fn blob(s: &mut TcpStream, root: &Path, file: &str) {
    let Some(stem) = file.strip_suffix(".jpg").filter(|t| is_stem(t)) else {
        return missing(s);
    };
    let Ok(bytes) = std::fs::read(root.join(format!("{stem}.jpg"))) else {
        return missing(s);
    };
    let head = format!(
        "HTTP/1.1 200 {}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nCache-Control: {IMMUTABLE}\r\nConnection: close\r\n\r\n",
        http::reason(200),
        bytes.len()
    );
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(&bytes);
    let _ = s.flush();
    let _ = s.shutdown(std::net::Shutdown::Write);
}

/// `GET /art/<set>/<number>`.
fn by_number(s: &mut TcpStream, root: &Path, rel: &str) {
    let rel = Path::new(rel);
    if rel.components().count() != 2 || rel.components().any(|c| !matches!(c, Component::Normal(_)))
    {
        return missing(s);
    }
    for (ext, kind) in [
        ("jpg", "image/jpeg"),
        ("png", "image/png"),
        ("webp", "image/webp"),
    ] {
        if let Ok(b) = std::fs::read(root.join(rel).with_extension(ext)) {
            return http::respond(s, 200, kind, &b);
        }
    }
    missing(s);
}
