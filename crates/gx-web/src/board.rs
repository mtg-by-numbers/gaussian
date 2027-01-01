//! `gx-web::board`: the viewpoint's board as the session last sent it, and
//! its reference-protocol `View`.
//!
//! Everything here comes from the one viewpoint the table reads: the human
//! seat's messages (the `view` of a `decision` or a `resync`, and the `defs`
//! of every message), or, when the viewpoint is a viewer that is no seat
//! (`gx_server::view::PUBLIC`, `ALL`), the viewer's `view` and `defs`. An
//! object's card is known only when the session wrote `card` for it (CR
//! 400.2), and nothing is remembered about a number across views, so a card
//! that went back into a hidden zone loses its name with the next view.
//!
//! Object ids: the reference client keys objects by id, and a number may be
//! used again after its object ceases to exist (CR 400.7). The adapter counts
//! the `move` events of each number and writes `id = moves * 65536 + number + 1`,
//! so an object that changes zones is a new object to the client.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md), "Adapter to the reference web client".

use std::collections::BTreeMap;

use gx_front::json::Value;
use gx_server::session::N;
use gx_server::view;

use crate::out::W;

mod text;

pub use text::*;

/// Status bits the session sends (`gx-state::zone::status`).
pub mod status {
    /// Tapped.
    pub const TAPPED: i64 = 1;
    /// Face down.
    pub const FACE_DOWN: i64 = 1 << 2;
    /// A token.
    pub const TOKEN: i64 = 1 << 4;
    /// A copy.
    pub const COPY: i64 = 1 << 5;
    /// Summoning sick.
    pub const SICK: i64 = 1 << 6;
    /// Attacking.
    pub const ATTACKING: i64 = 1 << 8;
}

/// One card definition (the session's `defs`).
#[derive(Clone, Debug, Default)]
pub struct Def {
    /// The card's name, read from the card data at run time.
    pub name: String,
    /// Card type bits (02-signature order).
    pub types: i64,
    /// Printed power and toughness.
    pub pt: (i64, i64),
    /// The cost in pip-vector order (W, U, B, R, G, C, snow, generic).
    pub cost: Vec<i64>,
}

/// One object as written by the session.
#[derive(Clone, Debug, Default)]
pub struct Obj {
    /// Its number (`o`; a slot, or past every slot for a hidden object).
    pub slot: u16,
    /// Its card, when the seat may see it.
    pub card: Option<u16>,
    /// Owner and controller.
    pub own: u8,
    /// Controller.
    pub ctl: u8,
    /// Public status bits.
    pub st: i64,
    /// Marked damage.
    pub dmg: i64,
    /// Counters: (kind id, count), as the session lists them (CR 122).
    pub ctr: Vec<(i64, i64)>,
    /// The number of the object it is attached to (CR 701.3).
    pub att: Option<u16>,
    /// Power and toughness after layer 7, when the session sent them (the
    /// engine's `chars`, CR 613.4).
    pub pt: Option<(i64, i64)>,
    /// Keyword bits after layer 6 (02 "Keyword bits").
    pub kw: i64,
    /// The type bits a face-down object has now (CR 708.2a), when the
    /// session sent them (`"ty"`); `None` for any other object.
    pub ty: Option<i64>,
    /// A stack object's targets (CR 601.2c).
    pub tg: Vec<Target>,
    /// A commander, wherever it is (CR 903.3; the session's `cmdr`).
    pub cmdr: bool,
    /// The seat an attacker attacks, or that defends the planeswalker or
    /// battle it attacks (CR 508.1b, 310.9; the session's `atk`).
    pub atk: Option<u8>,
    /// An attacker's blockers' slots (CR 509.1; the session's `blk`).
    pub blk: Vec<u16>,
    /// The attacker is blocked (CR 509.1h; the session's `blkd`), also
    /// after its blockers are gone.
    pub blocked: bool,
    /// A triggered ability on the stack (CR 603.3; the session's `trig`).
    pub trig: bool,
    /// A stack ability's source, while it is in a zone (CR 113.7; `src`).
    pub src: Option<u16>,
}

/// A stack object's target as the session wrote it.
#[derive(Clone, Debug)]
pub enum Target {
    /// A seat.
    Seat(u8),
    /// An object (its slot and controller).
    Obj(u16, u8),
}

impl Obj {
    /// Reads `{"o":..,"card":..,"own":..,"ctl":..,"st":..,"dmg":..}`.
    pub fn read(v: &Value) -> Option<Self> {
        let i = |k: &str| v.get(k).and_then(Value::int);
        Some(Self {
            slot: u16::try_from(i("o")?).ok()?,
            card: i("card").and_then(|c| u16::try_from(c).ok()),
            own: i("own").and_then(|c| u8::try_from(c).ok()).unwrap_or(0),
            ctl: i("ctl").and_then(|c| u8::try_from(c).ok()).unwrap_or(0),
            st: i("st").unwrap_or(0),
            dmg: i("dmg").unwrap_or(0),
            ctr: ints(v, "ctr")
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[k, n]| (k, n))
                .collect(),
            att: i("att").and_then(|a| u16::try_from(a).ok()),
            pt: match ints(v, "pt").as_slice() {
                [p, t] => Some((*p, *t)),
                _ => None,
            },
            kw: i("kw").unwrap_or(0),
            ty: i("ty"),
            tg: v
                .get("tg")
                .and_then(Value::arr)
                .unwrap_or_default()
                .iter()
                .filter_map(target)
                .collect(),
            cmdr: i("cmdr").is_some_and(|c| c != 0),
            atk: i("atk").and_then(|s| u8::try_from(s).ok()),
            blk: ints(v, "blk")
                .into_iter()
                .filter_map(|b| u16::try_from(b).ok())
                .collect(),
            blocked: i("blkd").is_some_and(|c| c != 0),
            trig: i("trig").is_some_and(|c| c != 0),
            src: i("src").and_then(|c| u16::try_from(c).ok()),
        })
    }
}

fn ints(v: &Value, k: &str) -> Vec<i64> {
    v.get(k)
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .filter_map(Value::int)
        .collect()
}

fn target(v: &Value) -> Option<Target> {
    if let Some(s) = v.get("seat").and_then(Value::int) {
        return u8::try_from(s).ok().map(Target::Seat);
    }
    let o = v.get("o").and_then(Value::int)?;
    let ctl = v.get("ctl").and_then(Value::int).unwrap_or(0);
    Some(Target::Obj(
        u16::try_from(o).ok()?,
        u8::try_from(ctl).unwrap_or(0),
    ))
}

/// The reference client's name of counter kind `k` (its counter map keys:
/// `P1P1`, `M1M1`, `LOYALTY`; a keyword counter by its keyword, CR
/// 122.1b; any other kind `C<k>`).
pub fn counter_name(k: i64) -> String {
    use gx_state::event::counter::{KEYWORD_FROM, is_keyword};
    use gx_view::sba_cand::counter as c;
    match u8::try_from(k).unwrap_or(0) {
        c::PLUS_ONE => "P1P1".into(),
        c::MINUS_ONE => "M1M1".into(),
        c::LOYALTY => "LOYALTY".into(),
        x if is_keyword(x) => gx_view::chars::kw::NAMES
            .get(usize::from(x - KEYWORD_FROM))
            .map_or_else(|| format!("C{k}"), |n| n.to_uppercase()),
        _ => format!("C{k}"),
    }
}

/// Keyword names of keyword bits `kw` (02 "Keyword bits"), as the client
/// shows them: `first_strike` is `First strike`.
pub fn keyword_names(kw: i64) -> Vec<String> {
    gx_view::chars::kw::NAMES
        .iter()
        .enumerate()
        .filter(|(b, _)| kw & (1i64 << b) != 0)
        .map(|(_, n)| {
            let n = n.replace('_', " ");
            let mut c = n.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        })
        .collect()
}

/// One seat's public numbers.
#[derive(Clone, Debug, Default)]
pub struct SeatRow {
    /// Life.
    pub life: i64,
    /// Hand, library and graveyard counts.
    pub counts: [i64; 3],
    /// The mana pool: units of each type (W, U, B, R, G, C), or empty.
    pub pool: Vec<i64>,
    /// Its commanders' card ids (CR 903.3), empty outside Commander.
    pub cmdrs: Vec<u16>,
    /// Casts of each commander from the command zone (CR 903.8).
    pub casts: Vec<i64>,
    /// Commander damage taken, one cell per (seat, commander) in seat
    /// order (CR 903.10a); empty when none.
    pub cmd_dmg: Vec<i64>,
}

impl SeatRow {
    /// Whether some one commander has dealt this seat 21 or more combat
    /// damage (CR 704.6c).
    pub fn commander_lethal(&self) -> bool {
        self.cmd_dmg.iter().any(|&d| d >= 21)
    }
}

/// The seat's board.
#[derive(Clone, Debug, Default)]
pub struct Board {
    /// The viewer.
    pub seat: u8,
    /// Active seat, priority seat, seats that left (mask), turn, step id.
    pub head: [i64; 5],
    /// Per seat.
    pub seats: Vec<SeatRow>,
    /// Zones: (name, its seat), objects top first.
    pub zones: Vec<(String, Option<u8>, Vec<Obj>)>,
}

impl Board {
    /// Reads a session `view` member.
    pub fn read(v: &Value) -> Self {
        let i = |k: &str| v.get(k).and_then(Value::int).unwrap_or(0);
        let seats = v.get("seats").and_then(Value::arr).unwrap_or_default();
        let zones = v.get("zones").and_then(Value::arr).unwrap_or_default();
        Self {
            seat: match v.get("viewer").and_then(Value::str) {
                Some("public") => view::PUBLIC,
                Some("all") => view::ALL,
                _ => u8::try_from(i("seat")).unwrap_or(0),
            },
            head: [i("active"), i("priority"), i("left"), i("turn"), i("step")],
            seats: seats.iter().map(seat_row).collect(),
            zones: zones.iter().map(zone).collect(),
        }
    }

    /// The objects of zone `name` (of seat `zs` when given).
    pub fn zone(&self, name: &str, zs: Option<u8>) -> impl Iterator<Item = &Obj> {
        self.zones
            .iter()
            .filter(move |(n, s, _)| n == name && (zs.is_none() || *s == zs))
            .flat_map(|(_, _, o)| o.iter())
    }
}

fn seat_row(v: &Value) -> SeatRow {
    let i = |k: &str| v.get(k).and_then(Value::int).unwrap_or(0);
    SeatRow {
        life: i("life"),
        counts: [i("hand"), i("library"), i("graveyard")],
        pool: pool_units(&ints(v, "pool")),
        cmdrs: ints(v, "cmdrs")
            .into_iter()
            .filter_map(|c| u16::try_from(c).ok())
            .collect(),
        casts: ints(v, "cmd_casts"),
        cmd_dmg: ints(v, "cmd_dmg"),
    }
}

/// The units of each mana type (W, U, B, R, G, C; CR 106.1) in a seat row's
/// pool. The session writes the pool's cells, each a unit key with its count
/// (`gx_state::event::emit::mana`), so mana of one type may fill several.
fn pool_units(cells: &[i64]) -> Vec<i64> {
    use gx_state::event::emit::mana;
    let mut out = vec![0i64; if cells.is_empty() { 0 } else { mana::TYPES }];
    for c in cells.iter().filter_map(|&c| u32::try_from(c).ok()) {
        if let Some(n) = out.get_mut(usize::from(mana::ty(mana::key_of(c)))) {
            *n += i64::from(mana::count(c));
        }
    }
    out
}

fn zone(v: &Value) -> (String, Option<u8>, Vec<Obj>) {
    let name = v.get("z").and_then(Value::str).unwrap_or("").to_owned();
    let zs = v
        .get("zs")
        .and_then(Value::int)
        .and_then(|s| u8::try_from(s).ok());
    let objs = v.get("objs").and_then(Value::arr).unwrap_or_default();
    (name, zs, objs.iter().filter_map(Obj::read).collect())
}

/// Reads a message's `defs` into `into`.
pub fn read_defs(v: &Value, into: &mut BTreeMap<u16, Def>) {
    for d in v.get("defs").and_then(Value::arr).unwrap_or_default() {
        let i = |k: &str| d.get(k).and_then(Value::int).unwrap_or(0);
        let Ok(card) = u16::try_from(i("card")) else {
            continue;
        };
        let def = Def {
            name: d.get("name").and_then(Value::str).unwrap_or("").to_owned(),
            types: i("types"),
            pt: (i("p"), i("t")),
            cost: d
                .get("cost")
                .and_then(Value::arr)
                .unwrap_or_default()
                .iter()
                .filter_map(Value::int)
                .collect(),
        };
        into.insert(card, def);
    }
}

/// What a writer of reference-protocol objects needs: the definitions and
/// the per-slot move counts.
pub struct Names<'a> {
    /// Card definitions sent to the seat.
    pub defs: &'a BTreeMap<u16, Def>,
    /// `move` events seen per slot.
    pub moves: &'a [u32],
}

impl Names<'_> {
    /// The reference id of the object in `slot`.
    pub fn id(&self, slot: u16) -> i64 {
        let m = self.moves.get(usize::from(slot)).copied().unwrap_or(0);
        i64::from(m) * 65536 + i64::from(slot) + 1
    }

    /// The name of a visible card, `""` otherwise.
    pub fn name(&self, card: Option<u16>) -> &str {
        card.and_then(|c| self.defs.get(&c))
            .map_or("", |d| d.name.as_str())
    }
}

/// Writes one `CardView` as an element.
pub fn card_view(w: &mut W, n: &Names<'_>, o: &Obj) {
    card_view_as(w, n, o, if o.slot == u16::MAX { 0 } else { n.id(o.slot) });
}

/// [`card_view`] with the element's `id` given.
///
/// A face-down object whose current types the session sent is written as
/// what it is now (CR 708.2a): no name, no mana cost, its current type line
/// and its power and toughness as the printed ones. Its controller, who may
/// look at the card (CR 708.5), is also given `face_down_peek`, the card's
/// name, and never as a characteristic.
fn card_view_as(w: &mut W, n: &Names<'_>, o: &Obj, id: i64) {
    let down = o.st & status::FACE_DOWN != 0 && o.ty.is_some();
    let def = o.card.and_then(|c| n.defs.get(&c)).filter(|_| !down);
    let face_down = o.card.is_none() || o.st & status::FACE_DOWN != 0;
    let name = if down { "" } else { n.name(o.card) };
    w.obj();
    w.int("id", id);
    w.str(
        "name",
        if name.is_empty() {
            "Face-down card"
        } else {
            name
        },
    );
    if face_down {
        w.bool("face_down", true);
    }
    if down && o.card.is_some() {
        w.str("face_down_peek", n.name(o.card));
    }
    let types = if down {
        o.ty.unwrap_or_default()
    } else {
        def.map_or(0, |d| d.types)
    };
    w.str("types", &type_line(types));
    if let Some(d) = def.filter(|d| !d.cost.is_empty()) {
        w.str("mana_cost", &cost_text(&d.cost));
    }
    w.obj_at("printing").str("name", name).end_obj();
    w.str("token", "");
    if o.st & status::TOKEN != 0 {
        w.bool("is_token", true);
    }
    if o.st & status::COPY != 0 {
        w.bool("is_copy", true);
    }
    let printed = if down {
        o.pt.unwrap_or_default()
    } else {
        def.map_or((0, 0), |d| d.pt)
    };
    let (p, t) = o.pt.unwrap_or(printed);
    w.bool("tapped", o.st & status::TAPPED != 0);
    w.int("power", p).int("toughness", t).int("damage", o.dmg);
    if types & CREATURE != 0 {
        w.str("printed_pt", &format!("{}/{}", printed.0, printed.1));
    }
    card_rest(w, n, o);
    w.end_obj();
}

/// The counters, keywords, attachment and control of `o`, the end of its
/// element.
fn card_rest(w: &mut W, n: &Names<'_>, o: &Obj) {
    w.bool("attacking", o.st & status::ATTACKING != 0);
    if let Some(s) = o.atk {
        w.int("attacking_player", i64::from(s));
    }
    if !o.blk.is_empty() {
        w.arr_at("blocked_by");
        for b in &o.blk {
            w.item_raw(&n.id(*b).to_string());
        }
        w.end_arr();
    }
    if o.blocked {
        w.bool("blocked", true);
    }
    if !o.ctr.is_empty() {
        w.obj_at("counters");
        for (k, n) in &o.ctr {
            w.int(&counter_name(*k), *n);
        }
        w.end_obj();
    }
    let kws = keyword_names(o.kw);
    if !kws.is_empty() {
        w.arr_at("keywords");
        for k in &kws {
            w.item_str(k);
        }
        w.end_arr();
    }
    if let Some(h) = o.att {
        w.int("attached_to", n.id(h));
    }
    w.int("controller", i64::from(o.ctl));
    w.int("owner", i64::from(o.own));
    w.bool("summon_sick", o.st & status::SICK != 0);
    if o.cmdr {
        w.bool("commander", true);
    }
}

fn cards<'a>(w: &mut W, n: &Names<'_>, k: &str, objs: impl Iterator<Item = &'a Obj>) {
    w.arr_at(k);
    for o in objs {
        card_view(w, n, o);
    }
    w.end_arr();
}

/// Writes one `PlayerView` as an element.
fn player(w: &mut W, n: &Names<'_>, b: &Board, end: &End, s: u8, seat_name: &str) {
    let row = b.seats.get(usize::from(s)).cloned().unwrap_or_default();
    let left = b.head[2] & (1 << s) != 0;
    w.obj();
    w.int("seat", i64::from(s)).str("name", seat_name);
    w.int("life", row.life).bool("lost", left);
    for k in [
        "spells_cast_this_turn",
        "life_gained_this_turn",
        "life_lost_this_turn",
        "tokens_created_this_turn",
    ] {
        w.int(k, 0);
    }
    w.int("library_size", row.counts[1]);
    w.int("hand_size", row.counts[0]);
    w.int("graveyard_size", row.counts[2]);
    // A viewer that is no seat is listed no hand at all ([`view::PUBLIC`]:
    // null) or every seat's hand ([`view::ALL`]); a seat viewer its own.
    if b.seat == view::PUBLIC {
        w.raw("hand", "null");
    } else {
        let hand: Vec<&Obj> = if b.seat == view::ALL || s == b.seat {
            b.zone("hand", Some(s)).collect()
        } else {
            Vec::new()
        };
        cards(w, n, "hand", hand.into_iter());
    }
    cards(
        w,
        n,
        "battlefield",
        b.zone("battlefield", None).filter(|o| o.ctl == s),
    );
    cards(w, n, "graveyard", b.zone("graveyard", Some(s)));
    cards(w, n, "exile", b.zone("exile", None).filter(|o| o.own == s));
    w.obj_at("pool");
    for (amount, sym) in row.pool.iter().zip(["W", "U", "B", "R", "G", "C"]) {
        if *amount != 0 {
            w.int(sym, *amount);
        }
    }
    w.end_obj();
    cards(
        w,
        n,
        "command",
        b.zone("command", None).filter(|o| o.own == s),
    );
    commanders(w, n, b, s);
    w.int("completed_dungeons", 0);
    w.ints("commander_casts", row.casts.iter().copied());
    cmd_damage(w, n, b, &row);
    if let Some(c) = end.lost.get(usize::from(s)).copied().flatten() {
        w.str("lost_to", c.name());
    }
    w.end_obj();
}

/// The object of seat `s`'s commander card `card` in the seat's board
/// (any listed zone), if the seat may see it.
fn commander_obj(b: &Board, s: u8, card: u16) -> Option<&Obj> {
    b.zones
        .iter()
        .flat_map(|(_, _, o)| o.iter())
        .find(|o| o.cmdr && o.own == s && o.card == Some(card))
}

/// The first synthetic id: above every id [`Names::id`] writes. That id is
/// `moves * 65536 + slot + 1` with `moves` a `u32` and `slot` a `u16`, so
/// it stays below 2^48 + 2^16; this base is 2^50, and 2^50 plus the eight
/// commander cells stays under 2^53, the last integer a browser number
/// holds exactly.
const UNSEEN_BASE: i64 = 1 << 50;

/// The id of seat `src`'s commander number `k` when no object of it is in
/// the viewer's sight: the roster writes it as the element's `id` and
/// `cmd_damage` as the key, so the client's `Number(id)` finds the same
/// commander in both.
fn unseen_id(src: u8, k: usize) -> i64 {
    UNSEEN_BASE + i64::from(src) * 2 + k as i64
}

/// `commanders`: seat `s`'s roster (CR 903.3), each as its object where it
/// is now; a commander out of the seat's sight (a library, another hand) is
/// written from its definition alone, under its [`unseen_id`].
fn commanders(w: &mut W, n: &Names<'_>, b: &Board, s: u8) {
    let row = b.seats.get(usize::from(s));
    w.arr_at("commanders");
    for (k, &card) in row
        .map_or(&[][..], |r| r.cmdrs.as_slice())
        .iter()
        .enumerate()
    {
        match commander_obj(b, s, card) {
            Some(o) => card_view(w, n, o),
            None => {
                let o = Obj {
                    slot: u16::MAX,
                    card: Some(card),
                    own: s,
                    ctl: s,
                    cmdr: true,
                    ..Obj::default()
                };
                card_view_as(w, n, &o, unseen_id(s, k));
            }
        }
    }
    w.end_arr();
}

/// `cmd_damage`: commander damage this seat has taken (CR 903.10a), keyed
/// by each commander's object id (its [`unseen_id`] when out of sight);
/// absent when none.
fn cmd_damage(w: &mut W, n: &Names<'_>, b: &Board, row: &SeatRow) {
    if row.cmd_dmg.iter().all(|&d| d == 0) {
        return;
    }
    w.obj_at("cmd_damage");
    for (cell, &d) in row.cmd_dmg.iter().enumerate().filter(|(_, d)| **d != 0) {
        let (src, k) = ((cell / 2) as u8, cell % 2);
        let card = b
            .seats
            .get(usize::from(src))
            .and_then(|r| r.cmdrs.get(k))
            .copied();
        let id = card
            .and_then(|c| commander_obj(b, src, c))
            .map_or_else(|| unseen_id(src, k), |o| n.id(o.slot))
            .to_string();
        w.int(&id, d);
    }
    w.end_obj();
}

/// Writes one `StackView` per stack object, top first.
fn stack(w: &mut W, n: &Names<'_>, b: &Board) {
    w.arr_at("stack");
    for o in b.zone("stack", None) {
        let name = n.name(o.card);
        w.obj();
        w.int("id", n.id(o.slot));
        let kind = match (o.card.is_some(), o.trig) {
            (true, _) => "spell",
            (false, true) => "trigger",
            (false, false) => "ability",
        };
        w.str("kind", kind);
        w.str("name", if name.is_empty() { "Ability" } else { name });
        w.str("text", "");
        w.int("controller", i64::from(o.ctl));
        w.arr_at("targets");
        for t in &o.tg {
            w.obj();
            match *t {
                Target::Seat(s) => {
                    w.int("player", i64::from(s)).bool("is_player", true);
                }
                Target::Obj(slot, ctl) => {
                    w.int("obj", n.id(slot)).int("player", i64::from(ctl));
                    w.bool("is_player", false);
                }
            }
            w.end_obj();
        }
        w.end_arr();
        w.bool("optional", false);
        if let Some(src) = o.src {
            w.int("source", n.id(src));
        }
        w.end_obj();
    }
    w.end_arr();
}

/// Why a seat lost (CR 104.3a, 704.5a, 704.5b, 704.6c), as the adapter
/// reads it from the seat's own messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Life 0 or less (CR 704.5a).
    Life,
    /// 21 or more combat damage from one commander (CR 704.6c).
    CommanderDamage,
    /// Drew from an empty library (CR 704.5b).
    EmptyLibrary,
    /// Conceded (CR 104.3a).
    Conceded,
    /// Left for a reason the seat's messages do not show.
    Other,
}

impl Cause {
    /// The wire name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Life => "life",
            Self::CommanderDamage => "commander_damage",
            Self::EmptyLibrary => "empty_library",
            Self::Conceded => "conceded",
            Self::Other => "other",
        }
    }
}

/// The game's end as the reference view states it: (over, winner seat),
/// and each seat's cause of loss once it has left.
#[derive(Clone, Copy, Debug, Default)]
pub struct End {
    /// The game is over.
    pub over: bool,
    /// The winners' seat mask.
    pub winners: u8,
    /// Each seat's cause of loss, `None` while it plays.
    pub lost: [Option<Cause>; N],
}

impl End {
    /// The lowest winning seat, when exactly one seat won.
    pub fn winner(&self) -> Option<i64> {
        (self.winners.count_ones() == 1).then(|| i64::from(self.winners.trailing_zeros()))
    }
}

/// Writes the reference protocol's `View` of board `b` for its seat,
/// with `decision` (a `Decision` text) when one is posed to it.
pub fn view(
    n: &Names<'_>,
    b: &Board,
    names: &[String],
    end: End,
    decision: Option<&str>,
) -> String {
    let (step, phase) = step_phase(b.head[4]);
    let mut w = W::new();
    w.obj();
    if view::is_viewer(b.seat) {
        w.opt("viewer", None).str(
            "visibility",
            if b.seat == view::ALL {
                "omniscient"
            } else {
                "public"
            },
        );
    } else {
        w.int("viewer", i64::from(b.seat)).str("visibility", "seat");
    }
    w.int("turn", b.head[3]).int("round", 0);
    w.str("step", step).str("phase", phase);
    w.int("active", b.head[0]).int("priority", b.head[1]);
    w.bool("over", end.over)
        .bool("draw", end.over && end.winner().is_none());
    w.opt("winner", end.winner());
    w.arr_at("players");
    for s in 0..b.seats.len().max(N) as u8 {
        let nm = names.get(usize::from(s)).map_or("", String::as_str);
        player(&mut w, n, b, &end, s, nm);
    }
    w.end_arr();
    stack(&mut w, n, b);
    w.arr_at("pending").end_arr();
    match decision {
        Some(d) => w.raw("decision", d),
        None => w.raw("decision", "null"),
    };
    w.end_obj();
    w.finish()
}
