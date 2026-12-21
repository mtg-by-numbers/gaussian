//! Template `draw-sac`: draws and sacrifice, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! Three kinds of subject, each a printed card. An outlet: a permanent whose one acting ability
//! sacrifices a creature, or the card itself, as a cost and has its controller draw a fixed
//! number of cards. A watcher: a creature that hears its own death or leaving, or a permanent
//! that hears another creature die, and has its controller draw ([`token_sac::watcher`]), fed
//! by a fixed real outlet (a cost) or a fixed real edict (an effect). An edict
//! ([`token_sac::edict`]) whose sacrifice takes a fixed real creature that draws as it dies.
//! The rules, paraphrased: the controller of the ability draws, the controller of a dies
//! trigger being whoever controlled its source as it died, not the player who made it go
//! (CR 603.3a, 603.10a); the cards are drawn one at a time (CR 121.1, 121.2); a draw from an
//! empty library takes no card, and its player loses at the next check of the state-based
//! actions, not at once, so a draw of several from a short library first takes what is there
//! (CR 121.4, 704.5b); a draw replaced by another event still happens on an empty library,
//! and a player who drew nothing does not lose (CR 121.6a, 614.11); the players an edict
//! names choose in turn order, and the dies triggers this makes go on the stack in APNAP
//! order (CR 701.21a, 101.4, 603.3b). Every expected fact comes from the printed record and
//! these rules, never from the engine.

use super::expand::{self, Bindings};
use super::face::{Corpus, Face, Sym, arr_at, at, plain_syms, str_at, sym};
use super::token_sac::{self, Edicted, Takes};
use super::token_zone::{self, Shape, Tok, Who};
use super::two::{Eff, perm, plain_ann, single_effect};
use super::{Case, Expansion, case_name, pass_round};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/draw-sac.tpl");
const NAME: &str = "draw-sac";
/// A real creature card whose one ability has its controller draw a card as it dies.
const DRAWER: &str = "df4569d7-ee75-4ba0-bbc3-7766ac686523";
/// The stand-in whose controller gains 1 life instead of each card they would draw.
const TO_LIFE: &str = "Stub Draw To Life";
const ALL: [usize; 4] = [1, 2, 3, 4];
/// The cards in a library that is neither empty nor short.
const FULL: i64 = 8;

/// The library of a drawing player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lib {
    /// Eight cards: the draws take the top ones.
    Full,
    /// None: the first draw takes nothing, and the player loses at the next check.
    Empty,
    /// One card fewer than the draw: the cards there are drawn, then the player loses.
    Short,
    /// None, with the stand-in that turns each draw into 1 life: no card, no loss.
    Replaced,
}

impl Lib {
    fn word(self) -> &'static str {
        match self {
            Lib::Full => "full",
            Lib::Empty => "empty",
            Lib::Short => "short",
            Lib::Replaced => "replaced",
        }
    }

    /// The cards in the library before a draw of `n`.
    fn cards(self, n: i64) -> i64 {
        match self {
            Lib::Full => FULL,
            Lib::Short => n - 1,
            Lib::Empty | Lib::Replaced => 0,
        }
    }

    fn cites(self) -> &'static str {
        match self {
            Lib::Full => "121.1 121.2",
            Lib::Empty => "121.4 704.5b",
            Lib::Short => "121.2 121.4 704.5b",
            Lib::Replaced => "121.6a 614.11",
        }
    }

    /// The forms a draw of `n` is played in: a short library needs two cards drawn.
    fn all(n: i64) -> Vec<Lib> {
        let all = [Lib::Full, Lib::Empty, Lib::Short, Lib::Replaced];
        all.into_iter()
            .filter(|&l| l != Lib::Short || n > 1)
            .collect()
    }
}

/// An outlet: its sacrifice (none for the card itself), its mana and the cards it draws.
#[derive(Clone)]
pub struct Outlet {
    pub takes: Option<Takes>,
    pub mana: Vec<Sym>,
    pub draws: i64,
}

/// An activated ability that sacrifices one permanent a filter takes ([`token_sac::outlet_ab`])
/// or the card itself, beside mana and maybe a tap, and has its controller draw `n`.
pub fn outlet_ab(v: &Value) -> Option<Outlet> {
    if let Some(o) = token_sac::outlet_ab(v) {
        let Eff::Draw(n) = o.eff else { return None };
        return Some(Outlet {
            takes: Some(o.takes),
            mana: o.mana,
            draws: n,
        });
    }
    let free = |k: &str| at(v, &["limits", k]).is_some_and(Value::is_null);
    let eff = (plain_ann(v) && free("condition") && free("activators"))
        .then(|| single_effect(v.get("body"), false, false))??;
    let Eff::Draw(n) = eff else { return None };
    let (mut mana, mut me) = (Vec::new(), false);
    for p in arr_at(v, &["cost", "parts"])? {
        if p.str() == Some("TapSymbol") {
            continue;
        }
        if let Some(m) = p.get("Mana").and_then(Value::arr) {
            mana.extend(m.iter().map(sym));
            continue;
        }
        let objs = p.get("Sacrifice")?.get("objects")?;
        let this = str_at(objs, &["kind"]) == Some("One")
            && str_at(objs, &["args", "kind"]) == Some("Source");
        (this && !me).then_some(())?;
        me = true;
    }
    (me && plain_syms(&mana, false)).then_some(Outlet {
        takes: None,
        mana,
        draws: n,
    })
}

/// A permanent whose one activated ability is an outlet ([`outlet_ab`]); anything else is idle.
pub fn outlet(f: &Face) -> Option<Outlet> {
    if !perm(f) || f.is("Planeswalker") {
        return None;
    }
    let mut found = None;
    for a in &f.abilities {
        match (a.kind == "Activated")
            .then(|| outlet_ab(&a.value))
            .flatten()
        {
            Some(o) if found.is_none() => found = Some(o),
            // A second activated ability would be the one `activate` names first.
            None if a.kind != "Activated" && token_zone::idle(a) => {}
            _ => return None,
        }
    }
    found
}

/// One subject of the template.
#[derive(Clone)]
pub enum Subject {
    Outlet(Outlet),
    /// A watcher and the cards it draws.
    Watcher(Shape, i64),
    Edict(Edicted, Takes),
}

/// The subject a face is, if any: an outlet first, then a watcher that draws, then an edict.
pub fn subject(f: &Face) -> Option<Subject> {
    let watcher = || match token_sac::watcher(f)? {
        (s, Eff::Draw(n)) => Some(Subject::Watcher(s, n)),
        _ => None,
    };
    (outlet(f).map(Subject::Outlet))
        .or_else(watcher)
        .or_else(|| token_sac::edict(f).map(|(w, t)| Subject::Edict(w, t)))
}

fn class(f: &Face) -> String {
    match subject(f) {
        Some(Subject::Outlet(o)) => {
            let tok = o.takes.map_or("self".into(), |t| format!("{:?}", t.tok));
            format!("outlet/{tok}/{}", (o.draws > 1) as u8)
        }
        Some(Subject::Watcher(s, n)) => format!("watcher/{s:?}/{}", (n > 1) as u8),
        Some(Subject::Edict(w, t)) => format!("edict/{w:?}/{:?}", t.tok),
        None => String::new(),
    }
}

/// The facts of seat `p` after a draw of `n` from library `lib`: the cards drawn and the
/// library left, or a loss, or the life the stand-in gave.
fn drew(p: usize, n: i64, lib: Lib) -> String {
    match lib {
        Lib::Full => format!(
            "count p{p} hand {n}\ncount p{p} library {}\nalive p{p}",
            FULL - n
        ),
        Lib::Empty | Lib::Short => format!("lost p{p}"),
        Lib::Replaced => format!("life p{p} {}\ncount p{p} hand 0\nalive p{p}", 20 + n),
    }
}

/// The facts after: each drawing seat as [`drew`] says, every other seat with no card drawn,
/// still in the game.
fn after(drawers: &[(usize, i64, Lib)]) -> String {
    let rows = ALL
        .iter()
        .map(|&p| match drawers.iter().find(|d| d.0 == p) {
            Some(&(_, n, lib)) => drew(p, n, lib),
            None => format!("count p{p} hand 0\nalive p{p}"),
        });
    rows.collect::<Vec<_>>().join("\n")
}

/// Each seat's library: eight filler cards, or what [`Lib::cards`] says for a drawing seat.
fn libs(drawers: &[(usize, i64, Lib)]) -> String {
    let rows = ALL.iter().filter_map(|&p| {
        let k = drawers
            .iter()
            .find(|d| d.0 == p)
            .map_or(FULL, |&(_, n, lib)| lib.cards(n));
        (k > 0).then(|| format!("card p{p} library \"Filler Card\" x {k}"))
    });
    rows.collect::<Vec<_>>().join("\n")
}

/// The stand-in on each drawing seat whose library is [`Lib::Replaced`].
fn stand_ins(drawers: &[(usize, i64, Lib)]) -> String {
    (drawers.iter())
        .filter(|d| d.2 == Lib::Replaced)
        .map(|d| format!("\ncard p{} battlefield \"{TO_LIFE}\"", d.0))
        .collect()
}

/// The bindings every case has: who acts, the libraries, the stand-ins and the cites; `facts`
/// lead the last `[expect]`.
fn bind(
    setup: String,
    body: String,
    facts: &str,
    (turn, prio): (usize, usize),
    ds: &[(usize, i64, Lib)],
    cites: String,
) -> Bindings {
    Bindings::from([
        ("setup", format!("{setup}{}", stand_ins(ds))),
        ("body", format!("{body}\n\n[expect]\n{facts}{}", after(ds))),
        ("libs", libs(ds)),
        ("turn", turn.to_string()),
        ("prio", prio.to_string()),
        ("cites", cites),
    ])
}

/// Whether the drawing seat is still in the game after drawing from `lib`, so the cards it
/// owns are where the case put them (a seat that lost takes its objects out, CR 800.4a).
fn stays(lib: Lib) -> bool {
    matches!(lib, Lib::Full | Lib::Replaced)
}

/// An outlet's case: seat `c` activates it in seat `a`'s turn, sacrificing a creature card
/// (or a token when only a token may go) or the outlet itself, and draws.
fn outlet_case(o: &Outlet, c: usize, a: usize, lib: Lib) -> Option<Bindings> {
    let cm = expand::mana(&o.mana, 0)?;
    let mut setup = format!("card p{c} battlefield \"Subject\" as @o");
    if !cm.is_empty() {
        setup.push_str(&format!("\nmana p{c} {cm}"));
    }
    let mut act = format!("p{c} activate @o");
    let gone = match &o.takes {
        Some(k) => {
            let token = !k.creature(false);
            let tk = |t: bool| if t { " token" } else { "" };
            setup.push_str(&format!(
                "\ncard p{c} battlefield \"Plain Creature\" as @v{}\ncard p{c} battlefield \"Plain Creature\" as @k{}",
                tk(token),
                tk(!token)
            ));
            act.push_str(&format!("\np{c} choose @v"));
            if token { "" } else { "zone @v graveyard\n" }
        }
        None => "zone @o graveyard\n",
    };
    let body = format!("[actions]\n{act}\np{c} pass-to p{a} empty");
    let facts = if stays(lib) { gone } else { "" };
    let cites = format!("701.21a {}", lib.cites());
    Some(bind(
        setup,
        body,
        facts,
        (a, c),
        &[(c, o.draws, lib)],
        cites,
    ))
}

/// A watcher's case: seat `c`'s watcher hears a creature sacrificed by seat `t`, by the fixed
/// outlet's cost or by the fixed edict seat `a` casts at `t`, and `c` draws, whoever `t` is.
fn watcher_case(s: Shape, n: i64, c: usize, a: usize, cost: bool, lib: Lib, em: &str) -> Bindings {
    let own = matches!(s, Shape::Dies | Shape::Leaves);
    let t = match s {
        Shape::WatchDies(Who::Any | Who::Theirs, _) => a,
        _ => c,
    };
    let token = matches!(s, Shape::WatchDies(_, Tok::Only));
    let mut setup = format!("card p{c} battlefield \"Subject\" as @w");
    let pick = if own {
        "@w"
    } else {
        setup.push_str(&format!(
            "\ncard p{t} battlefield \"Plain Creature\" as @v{}",
            if token { " token" } else { "" }
        ));
        "@v"
    };
    setup.push_str(&format!("\ncard p{t} battlefield \"Plain Creature\" as @k"));
    let (prio, act) = if cost {
        setup.push_str(&format!("\ncard p{t} battlefield \"Outlet\" as @o"));
        (t, format!("p{t} activate @o\np{t} choose {pick}"))
    } else {
        setup.push_str(&format!("\ncard p{a} hand \"Edict\" as @e\nmana p{a} {em}"));
        let cast = format!("p{a} cast @e target p{t}\n{}", pass_round(a));
        (a, format!("{cast}\np{t} choose {pick}"))
    };
    let cites = format!("700.4 701.21a 603.6c 603.10a 603.3a {}", lib.cites());
    let body = format!("[actions]\n{act}\np{t} pass-to p{a} empty");
    bind(setup, body, "", (a, prio), &[(c, n, lib)], cites)
}

/// An edict's case cast by seat `c`: a target opponent, or the next two seats, each hold the
/// fixed drawer and a plain creature card; each chooses in turn order and sacrifices the
/// drawer, whose trigger has that seat draw. The first draws from `lib`, the second from an
/// empty library and loses.
fn edict_case(f: &Face, w: Edicted, k: &Takes, c: usize, lib: Lib) -> Option<Bindings> {
    let cm = expand::mana(&f.cost, 0)?;
    let next = |d: usize| (c - 1 + d) % 4 + 1;
    let victims = if w == Edicted::Target {
        vec![next(1)]
    } else {
        vec![next(1), next(2)]
    };
    let token = !k.creature(false);
    let mut setup = format!("card p{c} hand \"Subject\" as @e\nmana p{c} {cm}");
    let target = if w == Edicted::Target {
        format!(" target p{}", victims[0])
    } else {
        String::new()
    };
    let mut body = format!("[actions]\np{c} cast @e{target}\n{}", pass_round(c));
    let mut ds = Vec::new();
    for (i, &v) in victims.iter().enumerate() {
        setup.push_str(&format!(
            "\ncard p{v} battlefield \"Drawer\" as @d{v}{}\ncard p{v} battlefield \"Plain Creature\" as @n{v}",
            if token { " token" } else { "" }
        ));
        body.push_str(&format!(
            "\n\n[expect]\ndecision p{v} choose\noffered choose @d{v}\n{}offered choose @n{v}\n\n[actions]\np{v} choose @d{v}",
            if k.creature(false) { "" } else { "not-" }
        ));
        ds.push((v, 1, if i == 0 { lib } else { Lib::Empty }));
    }
    body.push_str(&format!("\np{c} pass-to p{c} empty"));
    let mut cites = format!("701.21a 101.4 700.4 603.6c 603.3b {}", lib.cites());
    if victims.len() > 1 && lib != Lib::Empty {
        cites.push_str(" 121.4 704.5b");
    }
    Some(bind(setup, body, "", (c, c), &ds, cites))
}

impl Subject {
    /// The libraries a subject is played with, each with whether the fixed outlet's cost (not
    /// the fixed edict) makes a watcher's creature go.
    fn forms(&self) -> Vec<(Lib, bool)> {
        match self {
            Subject::Outlet(o) => Lib::all(o.draws).into_iter().map(|l| (l, true)).collect(),
            Subject::Watcher(_, n) => (Lib::all(*n).into_iter())
                .map(|l| (l, matches!(l, Lib::Full | Lib::Empty)))
                .chain([(Lib::Full, false)])
                .collect(),
            Subject::Edict(Edicted::Target, _) => vec![(Lib::Full, false), (Lib::Empty, false)],
            Subject::Edict(..) => vec![(Lib::Full, false)],
        }
    }

    /// The case of face `f` acted by seat `c` in seat `a`'s turn, and the word its name ends in.
    fn case(
        &self,
        f: &Face,
        (c, a): (usize, usize),
        (lib, cost): (Lib, bool),
        em: &str,
    ) -> Option<(Bindings, String)> {
        let lw = lib.word();
        Some(match self {
            Subject::Outlet(o) => (outlet_case(o, c, a, lib)?, lw.to_string()),
            Subject::Watcher(s, n) => {
                let how = if cost { "cost" } else { "edict" };
                (
                    watcher_case(*s, *n, c, a, cost, lib, em),
                    format!("{how}-{lw}"),
                )
            }
            Subject::Edict(w @ Edicted::Target, k) => {
                (edict_case(f, *w, k, c, lib)?, lw.to_string())
            }
            Subject::Edict(w, k) => (edict_case(f, *w, k, c, lib)?, format!("{lw}-empty")),
        })
    }
}

/// The template's cases: per kept card, each library its kind plays.
pub fn expand_draw_sac(corpus: &Corpus) -> Expansion {
    let fixed = (
        corpus.by_id(token_sac::PLAIN),
        corpus.by_id(token_sac::OUTLET),
        corpus.by_id(token_sac::EDICT),
        corpus.by_id(DRAWER),
    );
    let (Some(plain), Some(out), Some(ed), Some(dr)) = fixed else {
        return Expansion::default();
    };
    let Some(em) = expand::mana(&ed.cost, 0) else {
        return Expansion::default();
    };
    let want = (corpus.faces.iter()).filter(|f| subject(f).is_some());
    let p = expand::pick(
        want,
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &p.faces {
        let Some(sub) = subject(f) else { continue };
        for form in sub.forms() {
            let (c, a) = expand::seats(cases.len());
            let a = if a == c { c % 4 + 1 } else { a };
            let Some((mut b, word)) = sub.case(f, (c, a), form, &em) else {
                continue;
            };
            let rule = b["cites"].split(' ').next().unwrap_or_default().to_string();
            b.extend([
                ("name", case_name(NAME, f, &word)),
                ("rule", rule),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("outlet", out.oracle_id.clone()),
                ("edict", ed.oracle_id.clone()),
                ("drawer", dr.oracle_id.clone()),
            ]);
            cases.push(Case::new(NAME, &b, TPL));
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: p.unsupported,
    }
}
