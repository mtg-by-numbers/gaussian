//! `gx-web::lobby`: the lobby's routes. The browser picks a deck and
//! starts a four-seat Commander table (CR 903: always four seats, never
//! fewer); the server checks every intent, links the table's program and
//! answers with the join link and the seat's token.
//!
//! | Route | What |
//! |---|---|
//! | `GET /api/lobby` | what this server offers (card data, saved decks kept, tables, art) |
//! | `GET /api/decks` | every deck, with playability |
//! | `GET /api/decks/<id>` | one deck's cards with their card facts |
//! | `POST /api/decks` | import a deck: `{"name","commander","list"}`, names resolved through the card data; the answer carries the deck's `owner` token |
//! | `DELETE /api/decks/<id>` | delete a saved deck; needs its owner token (`?token=` or bearer) |
//! | `GET /api/card?name=` | one card's facts, by a name the seat can see |
//! | `POST /api/tables` | start a table: `{"deck","bots"}` |
//!
//! Never trusting the client: the deck id must name a playable deck, the
//! bot count must be 3 (one person and three bots: the seats for more
//! people are not built), a list is bounded (lines, bytes, name length)
//! and resolved on the server; tables are bounded by
//! [`crate::serve::Shared::table_cap`].
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Lobby API".

use std::net::TcpStream;
use std::path::{Component, Path, PathBuf};

use gx_front::json::{self, Value};
use gx_view::ce::part::Program;

use crate::carddb::CardDb;
use crate::decks::{self, Deck, Source, Standing, Store};
use crate::http::{self, Request, cut};
use crate::out::W;
use crate::pool::{self, List, Pool};
use crate::serve::{Shared, token_of};
use crate::table::Refused;

/// The largest `POST /api/decks` body, in bytes.
pub const DECK_BODY: usize = 16 * 1024;
/// Bot seats at a lobby table: Commander is four seats, one person.
pub const BOTS: u8 = 3;

/// What the lobby reads from.
pub struct Lobby {
    /// The deck store; `None` without the card release.
    pub store: Option<Store>,
    /// The card data set; `None` when `GX_CARDDB` is unset or absent.
    pub db: Option<CardDb>,
    /// The engine's card pool; `None` without the card release.
    pub pool: Option<&'static Pool>,
    /// A local art directory the operator enabled (`--art DIR`).
    pub art: Option<PathBuf>,
}

impl Lobby {
    /// A lobby over the release's pool, the card data set and the data
    /// directory, each optional.
    pub fn open(db: Option<CardDb>, data: Option<PathBuf>, art: Option<PathBuf>) -> Self {
        let pool = Pool::get().ok().flatten();
        let standing = |id: &str| {
            db.as_ref()
                .map_or(Standing::Legal, |d| Standing::of(d.commander(id)))
        };
        let store = pool.map(|p| Store::open(p, data, &standing));
        // Read the printings now, and the release's rules text on a thread
        // of its own, so the first deck view does not wait on either.
        if let Some(d) = &db {
            let _ = d.printings("");
        }
        if pool.is_some() {
            std::thread::spawn(pool::rules_text);
        }
        Self {
            store,
            db,
            pool,
            art,
        }
    }

    fn name_of(&self, id: &str) -> String {
        self.db
            .as_ref()
            .and_then(|d| d.card(id))
            .map(|c| c.name.clone())
            .or_else(|| self.pool.and_then(|p| p.card(id)).map(|l| l.name.clone()))
            .unwrap_or_else(|| id.to_owned())
    }

    fn identity_of(&self, id: &str) -> String {
        if let Some(c) = self.db.as_ref().and_then(|d| d.card(id)) {
            return c.identity.replace(',', "");
        }
        let bits = self
            .pool
            .and_then(|p| p.card(id))
            .map_or(0, |l| gx_compile::layout::identity_of(&[&l.card]));
        "WUBRG"
            .chars()
            .enumerate()
            .filter(|(i, _)| bits & (1 << i) != 0)
            .map(|(_, c)| c)
            .collect()
    }

    /// A deck's summary object.
    fn summary(&self, w: &mut W, d: &Deck) {
        self.summary_open(w, d);
        w.end_obj();
    }

    /// A deck's summary object, left open for more fields.
    fn summary_open(&self, w: &mut W, d: &Deck) {
        w.obj();
        w.str("id", &d.id).str("name", &d.name);
        w.str(
            "source",
            match d.source {
                Source::BuiltIn => "built-in",
                Source::Saved => "saved",
            },
        );
        let cmdr = d.list.commanders.first();
        w.str(
            "commander",
            &cmdr.map(|c| self.name_of(c)).unwrap_or_default(),
        );
        w.str(
            "identity",
            &cmdr.map(|c| self.identity_of(c)).unwrap_or_default(),
        );
        w.int("cards", d.list.len() as i64);
        w.bool("playable", d.check.playable());
        w.int("unsupported", i64::from(d.check.unsupported_cards()));
        if let Some(p) = &d.check.illegal {
            w.str("problem", p);
        }
    }

    /// One card's facts object (`count` and `commander` when in a deck).
    fn card(&self, w: &mut W, id: &str, count: Option<(u16, bool)>) {
        w.obj();
        w.str("oracle_id", id).str("name", &self.name_of(id));
        if let Some((n, c)) = count {
            w.int("count", i64::from(n)).bool("commander", c);
        }
        let v = self.pool.map(|p| p.verdict(id));
        let refused = v.map_or_else(|| vec!["release:absent".to_owned()], |v| v.refused);
        w.bool("supported", refused.is_empty());
        w.arr_at("reasons");
        for r in &refused {
            w.item_str(r);
        }
        w.end_arr();
        if let Some(t) = pool::rules_text().get(id) {
            w.str("text", t);
        }
        let Some(db) = &self.db else {
            w.end_obj();
            return;
        };
        if let Some(c) = db.card(id) {
            w.str("type_line", &c.type_line)
                .str("mana_cost", &c.mana_cost);
            w.str("mana_value", &c.mana_value).str("colors", &c.colors);
            w.str("identity", &c.identity).str("keywords", &c.keywords);
            w.str("layout", &c.layout);
        }
        w.str("commander_legality", db.commander(id));
        let prints = db.printings(id);
        w.int("printing_count", prints.len() as i64);
        w.arr_at("printings");
        for p in prints.iter().take(6) {
            w.obj();
            w.str("set", &p.set).str("number", &p.number);
            w.str("rarity", &p.rarity).str("released", &p.released);
            w.end_obj();
        }
        w.end_arr();
        if let (Some(_), Some(p)) = (&self.art, prints.first()) {
            w.str("art", &format!("/art/{}/{}", p.set, p.number));
        }
        w.end_obj();
    }
}

/// Refuses a state-changing request that is not the page's own (403).
fn guard(req: &Request) -> Result<(), Refused> {
    req.same_origin().map_err(|(c, m)| (403, c, m.to_owned()))
}

/// The lobby routes under `/api/` that `serve` does not answer itself. The
/// answer is built under the lobby's lock and written after it is let go.
pub fn route<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request, m: &str, rest: &[&str]) {
    match answer(sh, req, m, rest) {
        Ok(b) => http::json(s, 200, &b),
        Err((st, c, msg)) => http::error(s, st, c, &msg),
    }
}

fn answer<P: Program>(
    sh: &Shared<P>,
    req: &Request,
    m: &str,
    rest: &[&str],
) -> Result<String, Refused> {
    let (started, now) = {
        let hub = sh.lock();
        (hub.started(), hub.clock())
    };
    let not_found = || (404, "not_found", "no such route".to_owned());
    let mut lobby = sh.lobby().ok_or_else(not_found)?;
    match (m, rest) {
        ("GET", ["lobby"]) => {
            let mut w = W::new();
            w.obj().str("engine", "gaussian").int("seats", 4);
            w.ints("bots", [i64::from(BOTS)]);
            w.bool("cards", lobby.pool.is_some());
            w.bool("carddb", lobby.db.is_some());
            w.bool(
                "persisted",
                lobby.store.as_ref().is_some_and(Store::persisted),
            );
            w.bool("art", lobby.art.is_some());
            w.int("tables", started as i64)
                .int("table_cap", sh.table_cap as i64);
            w.end_obj();
            Ok(w.finish())
        }
        ("GET", ["decks"]) => {
            let mut w = W::new();
            w.arr();
            for d in lobby.store.as_ref().map_or(&[][..], Store::all) {
                lobby.summary(&mut w, d);
            }
            w.end_arr();
            Ok(w.finish())
        }
        ("GET", ["decks", id]) => {
            let Some(d) = lobby.store.as_ref().and_then(|st| st.get(id)) else {
                return Err((404, "unknown_deck", format!("no deck {:?}", cut(id))));
            };
            let mut w = W::new();
            w.obj().raw("deck", &{
                let mut x = W::new();
                lobby.summary(&mut x, d);
                x.finish()
            });
            w.arr_at("cards");
            for c in &d.list.commanders {
                lobby.card(&mut w, c, Some((1, true)));
            }
            for (c, n) in &d.list.main {
                lobby.card(&mut w, c, Some((*n, false)));
            }
            w.end_arr().end_obj();
            Ok(w.finish())
        }
        ("GET", ["card"]) => {
            let name = req.param("name").unwrap_or_default();
            let id = lobby
                .db
                .as_ref()
                .and_then(|d| d.oracle_of(&name))
                .or_else(|| lobby.pool.and_then(|p| p.oracle_of(&name)))
                .map(str::to_owned)
                .ok_or((404, "unknown_card", "no card of that name".to_owned()))?;
            let mut w = W::new();
            lobby.card(&mut w, &id, None);
            Ok(w.finish())
        }
        ("POST", ["decks"]) => {
            guard(req)?;
            import(&mut lobby, req, now)
        }
        ("DELETE", ["decks", id]) => {
            guard(req)?;
            let st = lobby.store.as_mut().ok_or((
                503,
                "no_cards",
                "the card release is absent".to_owned(),
            ))?;
            match st.get(id) {
                None => return Err((404, "unknown_deck", format!("no deck {:?}", cut(id)))),
                Some(d) if d.source == Source::Saved && !d.owned_by(token_of(req).as_deref()) => {
                    return Err((
                        401,
                        "unauthorized",
                        "this deck's owner token is required".to_owned(),
                    ));
                }
                Some(_) => {}
            }
            match st.delete(id) {
                Ok(true) => Ok("{}".to_owned()),
                Ok(false) => Err((404, "unknown_deck", format!("no deck {:?}", cut(id)))),
                Err(e) if e.starts_with("a built-in") => Err((403, "built_in", e)),
                Err(e) => Err((409, "store", e)),
            }
        }
        _ => Err(not_found()),
    }
}

/// `POST /api/decks`: reads, resolves, checks and saves a visitor's list. A
/// list that fails the deck check is answered with its reasons and not
/// saved (`"saved":false`).
fn import(lobby: &mut Lobby, req: &Request, now: u64) -> Result<String, Refused> {
    if req.body.len() > DECK_BODY {
        return Err((413, "too_large", "a deck import is at most 16 KiB".into()));
    }
    let Some(v) = json::parse(&req.body).ok() else {
        return Err((400, "bad_request", "the request is not JSON".into()));
    };
    let (Some(db), Some(pool)) = (&lobby.db, lobby.pool) else {
        return Err((
            409,
            "no_carddb",
            "card details are unavailable on this server, so card names cannot be read".into(),
        ));
    };
    let text = |k: &str| {
        v.get(k)
            .and_then(Value::str)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let name: String = text("name").chars().take(80).collect();
    let list =
        resolve(db, &cut(&text("commander")), &text("list")).map_err(|e| (400, "bad_deck", e))?;
    let standing = |id: &str| Standing::of(db.commander(id));
    let check = decks::check(pool, &list, &standing);
    let playable = check.playable();
    let id = gx_server::table::random_hex()
        .map(|h| format!("s{}", h.get(..12).unwrap_or("0")))
        .map_err(|e| (500, "random", e))?;
    let owner = gx_server::table::random_hex().map_err(|e| (500, "random", e))?;
    let d = Deck {
        id,
        name: if name.is_empty() {
            "Imported deck".into()
        } else {
            name
        },
        source: Source::Saved,
        list,
        check,
        owner: playable.then(|| owner.clone()),
        last_used: now,
    };
    let mut w = W::new();
    if !playable {
        lobby.summary_open(&mut w, &d);
        w.bool("saved", false).end_obj();
        return Ok(w.finish());
    }
    let d = match lobby.store.as_mut() {
        Some(st) => st.save(d, now).cloned(),
        None => Err("the card release is absent".into()),
    }
    .map_err(|e| (409, "store", e))?;
    lobby.summary_open(&mut w, &d);
    w.bool("saved", true).str("owner", &owner).end_obj();
    Ok(w.finish())
}

/// A list from a commander name and list text; every name must resolve.
fn resolve(db: &CardDb, commander: &str, text: &str) -> Result<List, String> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() > decks::LINES_MAX {
        return Err(format!("a list has at most {} lines", decks::LINES_MAX));
    }
    let mut unknown: Vec<String> = Vec::new();
    let mut list = List::default();
    if commander.is_empty() {
        return Err("name the commander".into());
    }
    match db.oracle_of(commander) {
        Some(id) => list.commanders.push(id.to_owned()),
        None => unknown.push(commander.to_owned()),
    }
    for l in lines {
        let (n, name) = match decks::import_line(l) {
            None => continue,
            Some(r) => r?,
        };
        let Some(id) = db.oracle_of(&name) else {
            unknown.push(name);
            continue;
        };
        if list.commanders.iter().any(|c| c == id) {
            continue;
        }
        match list.main.iter_mut().find(|(o, _)| o == id) {
            Some((_, k)) => *k = k.saturating_add(n),
            None => list.main.push((id.to_owned(), n)),
        }
    }
    if !unknown.is_empty() {
        let shown: Vec<String> = unknown
            .iter()
            .take(10)
            .map(|n| format!("{:?}", cut(n)))
            .collect();
        return Err(format!(
            "{} card names are not known: {}",
            unknown.len(),
            shown.join(", ")
        ));
    }
    if list.main.is_empty() {
        return Err("the list names no cards".into());
    }
    Ok(list)
}

/// `POST /api/tables`: `{"deck": id, "bots": 3}`; answers the table, its
/// id, the seat token and the join path.
pub fn start<P: Program>(s: &mut TcpStream, sh: &Shared<P>, req: &Request) {
    if let Err((st, c, m)) = guard(req) {
        return http::error(s, st, c, &m);
    }
    let Some(v) = json::parse(&req.body).ok() else {
        return http::error(s, 400, "bad_request", "the request is not JSON");
    };
    let deck = v.get("deck").and_then(Value::str).unwrap_or("").to_owned();
    // `bots` is the integer 3 or absent; a string or a fraction is no 3.
    let bots = match v.get("bots") {
        None => Some(i64::from(BOTS)),
        Some(b) => b.int(),
    };
    if bots != Some(i64::from(BOTS)) {
        return http::error(
            s,
            400,
            "seats",
            "a Commander table is four seats: you and three bots (seats for other people are not built yet)",
        );
    }
    let lists: Result<Vec<List>, (u16, &str, String)> = match sh.lobby() {
        None => Err((503, "no_lobby", "this server starts no tables".into())),
        Some(l) => match l.store.as_ref() {
            None => Err((503, "no_cards", "the card release is absent".into())),
            Some(st) => match st.get(&deck) {
                None => Err((400, "unknown_deck", format!("no deck {:?}", cut(&deck)))),
                Some(d) if !d.check.playable() => {
                    Err((400, "unplayable", unplayable(d, |id| l.name_of(id))))
                }
                Some(d) => {
                    let mut v = vec![d.list.clone()];
                    v.extend(st.opponents(&d.id, 3).iter().map(|o| o.list.clone()));
                    Ok(v)
                }
            },
        },
    };
    let out = lists.and_then(|l| {
        if l.len() < 4 {
            return Err((
                503,
                "no_cards",
                "fewer than three bot decks are playable".into(),
            ));
        }
        sh.start(&l)
    });
    match out {
        Ok((info, id, token)) => {
            // The deck was used now: it is the last the store gives up.
            let now = sh.lock().clock();
            if let Some(st) = sh.lobby().as_mut().and_then(|l| l.store.as_mut()) {
                st.touch(&deck, now);
            }
            let mut w = W::new();
            w.obj().raw("table", &info).str("id", &id).int("seat", 0);
            w.str("token", &token);
            w.str("join", &format!("/t/{id}?seat=0&token={token}"));
            w.end_obj();
            http::json(s, 200, &w.finish());
        }
        Err((st, c, m)) => http::error(s, st, c, &m),
    }
}

/// Why `d` is not offered, in words.
fn unplayable(d: &Deck, name: impl Fn(&str) -> String) -> String {
    let u = &d.check.unsupported;
    if u.is_empty() {
        return format!(
            "not a legal Commander deck: {}",
            d.check.illegal.as_deref().unwrap_or("?")
        );
    }
    let shown: Vec<String> = u.iter().take(10).map(|(id, _, _)| name(id)).collect();
    format!(
        "{} cards the engine cannot play yet: {}",
        d.check.unsupported_cards(),
        shown.join(", ")
    )
}

/// `GET /art/<set>/<number>`: a local art file, only when the operator
/// enabled an art directory; otherwise 404 and the client draws its
/// placeholder.
pub fn art(s: &mut TcpStream, root: Option<&Path>, path: &str) {
    let Some(root) = root else {
        return http::error(s, 404, "not_found", "no art: placeholders only");
    };
    let rel = Path::new(path.trim_start_matches("/art/"));
    let parts = rel.components().count();
    if parts != 2 || rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return http::error(s, 404, "not_found", "no such art");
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
    http::error(s, 404, "not_found", "no such art")
}
