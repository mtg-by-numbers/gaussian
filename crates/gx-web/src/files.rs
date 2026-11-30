//! `gx-web::files`: the client's static files, or its `index.html` for a
//! client route.

use std::path::{Component, Path};

use crate::http;

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "json" | "map" => "application/json",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

pub fn serve(s: &mut std::net::TcpStream, web: Option<&Path>, path: &str) {
    let Some(root) = web else {
        return http::error(s, 404, "not_found", "no client directory was given");
    };
    let rel = Path::new(path.trim_start_matches('/'));
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return http::error(s, 404, "not_found", "no such file");
    }
    let mut file = root.join(rel);
    if !file.is_file() {
        if rel.extension().is_some() {
            return http::error(s, 404, "not_found", "no such file");
        }
        file = root.join("index.html");
    }
    match std::fs::read(&file) {
        Ok(b) => http::respond(s, 200, content_type(&file), &b),
        Err(_) => http::error(s, 404, "not_found", "no such file"),
    }
}
