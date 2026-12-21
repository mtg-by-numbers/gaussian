//! Template `token-sac`: tokens and sacrifice, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! Three kinds of subject, each a printed card. An outlet: a permanent whose one acting ability
//! has a sacrifice of one creature or token among its costs and a fixed life gain, life loss or
//! draw for its controller. An edict: an instant or sorcery whose one instruction makes a target
//! player, each player or each opponent sacrifice one creature. A watcher: a creature that hears
//! its own death or leaving, or a permanent that hears another creature die ([`token_zone::spec`]),
//! fed by a fixed real outlet (a cost) and a fixed real edict (an effect). The rules, paraphrased:
//! a player sacrifices only a permanent they control, and the sacrificing player chooses which,
//! in turn order from the active player (CR 701.21a, 101.4); a "token" or "nontoken" filter takes
//! only that kind; a sacrificed token goes to the graveyard, so it dies and leaves, and the
//! abilities that look back hear it (CR 700.4, 603.6c, 603.10a), then it ceases to exist
//! (CR 111.7, 704.5d). Every expected fact comes from the printed record and these rules.

use super::expand::{self, Bindings, LIBS};
use super::face::{Corpus, Face, Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use super::token_zone::{self, Shape, Tok, Who};
use super::two::{Eff, perm, plain_ann, seats_expect, single_effect};
use super::{Case, Expansion, case_name, pass_round};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/token-sac.tpl");
const NAME: &str = "token-sac";
/// A real creature whose one ability costs only a sacrificed creature and pumps itself.
pub(super) const OUTLET: &str = "aa76cc50-5be0-4844-b3a4-fb33fca3cdd3";
/// A real instant: a target player sacrifices a creature.
pub(super) const EDICT: &str = "058917c1-21ab-488a-9f9c-591c55f3c596";
/// A real vanilla creature card: the token, or the card, a sacrifice takes.
pub(super) const PLAIN: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";
const ALL: [usize; 4] = [1, 2, 3, 4];

/// What one sacrifice may take: card types (none for any permanent), whether "another", and
/// whether tokens only, nontokens only or either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Takes {
    pub types: Vec<String>,
    pub other: bool,
    pub tok: Tok,
}

impl Takes {
    /// Whether it takes a plain creature, a token one or a card.
    pub fn creature(&self, token: bool) -> bool {
        (self.types.is_empty() || self.types.iter().any(|t| t == "Creature"))
            && match self.tok {
                Tok::Any => true,
                Tok::Only => token,
                Tok::Non => !token,
            }
    }

    /// Whether it takes the card `f` that carries it.
    pub fn this(&self, f: &Face) -> bool {
        !self.other
            && self.tok != Tok::Only
            && (self.types.is_empty() || self.types.iter().any(|t| f.is(t)))
    }
}

/// The objects of a sacrifice: permanents on the battlefield of at most one card type or union
/// of types, maybe "another", maybe "token" or "nontoken", taking a plain creature of some kind.
pub fn takes(objs: &Value) -> Option<Takes> {
    let perms = str_at(objs, &["kind"]) == Some("Zone")
        && str_at(objs, &["args", "kind"]) == Some("Permanent")
        && str_at(objs, &["args", "scope", "Shared"]) == Some("Battlefield");
    let mut t = Takes {
        types: Vec::new(),
        other: false,
        tok: Tok::Any,
    };
    let mut typed = 0;
    for p in token_zone::parts(at(objs, &["args", "filter"]).filter(|_| perms)?) {
        let arg = p.get("args").unwrap_or(&Value::Null);
        match (str_at(p, &["kind"])?, str_at(arg, &["kind"])) {
            ("Any", _) => {}
            ("CardType", _) => {
                typed += 1;
                t.types.push(arg.str()?.into());
            }
            ("AnyOf", _) => {
                typed += 1;
                for x in arg.arr()? {
                    (str_at(x, &["kind"]) == Some("CardType")).then_some(())?;
                    t.types.push(x.get("args")?.str()?.into());
                }
            }
            ("Not", Some("SameObject")) if str_at(arg, &["args", "kind"]) == Some("Source") => {
                t.other = true;
            }
            ("Not", Some("Token")) => t.tok = Tok::Non,
            ("Token", _) => t.tok = Tok::Only,
            _ => return None,
        }
    }
    (typed <= 1 && (t.creature(true) || t.creature(false))).then_some(t)
}

/// An outlet: its sacrifice, the mana of its cost and its effect.
#[derive(Clone)]
pub struct Outlet {
    pub takes: Takes,
    pub mana: Vec<Sym>,
    pub(super) eff: Eff,
}

/// An activated ability whose costs are mana, maybe a tap and one sacrifice of one object, with
/// no target, condition or activator rule and a fixed effect for its controller.
pub fn outlet_ab(v: &Value) -> Option<Outlet> {
    let free = |k: &str| at(v, &["limits", k]).is_some_and(Value::is_null);
    let eff = (plain_ann(v) && free("condition") && free("activators"))
        .then(|| single_effect(v.get("body"), false, false))??;
    let (mut mana, mut sac) = (Vec::new(), None);
    for p in arr_at(v, &["cost", "parts"])? {
        if p.str() == Some("TapSymbol") {
            continue;
        }
        if let Some(m) = p.get("Mana").and_then(Value::arr) {
            mana.extend(m.iter().map(sym));
            continue;
        }
        let s = p.get("Sacrifice")?;
        if int_at(s, &["choose", "Exactly", "args"]) != Some(1) || sac.is_some() {
            return None;
        }
        sac = Some(takes(s.get("objects")?)?);
    }
    plain_syms(&mana, false).then_some(())?;
    Some(Outlet {
        takes: sac?,
        mana,
        eff,
    })
}

/// A permanent whose one acting ability is an outlet ([`outlet_ab`]); anything else is idle.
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
            None if token_zone::idle(a) => {}
            _ => return None,
        }
    }
    found
}

/// Who an edict makes sacrifice.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Edicted {
    Target,
    Each,
    Opponents,
}

/// An instant or sorcery whose one instruction makes a target player (any player), each player
/// or each opponent sacrifice one object it [`takes`].
pub fn edict(f: &Face) -> Option<(Edicted, Takes)> {
    let [a] = &f.abilities[..] else { return None };
    let spell = (f.types == ["Instant"] || f.types == ["Sorcery"]) && a.kind == "Spell";
    let modes = at(&a.value, &["announcement", "modes"]).filter(|_| spell)?;
    let [ins] = arr_at(&a.value, &["body", "instructions"]).filter(|_| modes.is_null())? else {
        return None;
    };
    let op =
        at(ins, &["args", "operation"]).filter(|o| str_at(o, &["kind"]) == Some("Sacrifice"))?;
    let x = op.get("args")?;
    let one = [
        ["choose", "AsManyAsCan", "args"],
        ["choose", "Exactly", "args"],
    ]
    .iter()
    .any(|k| int_at(x, k) == Some(1));
    let t = takes(x.get("objects")?).filter(|t| one && !t.other)?;
    let pl = x.get("players")?;
    let who = match (
        str_at(pl, &["kind"])?,
        str_at(pl, &["args", "kind"]),
        arr_at(&a.value, &["announcement", "targets"])?,
    ) {
        ("One", Some("Target"), [p])
            if str_at(p, &["kind"]) == Some("Player")
                && str_at(p, &["filter", "kind"]) == Some("Any")
                && int_at(p, &["count", "Exactly", "args"]) == Some(1) =>
        {
            Edicted::Target
        }
        ("All", _, []) => Edicted::Each,
        ("OpponentsOf", Some("AbilityController"), []) => Edicted::Opponents,
        _ => return None,
    };
    (plain_syms(&f.cost, false) && expand::mana(&f.cost, 0).is_some()).then_some((who, t))
}

/// A watcher: a creature hearing its own death or leaving, or a permanent hearing another
/// creature die ([`token_zone::spec`]).
pub(super) fn watcher(f: &Face) -> Option<(Shape, Eff)> {
    let (s, e) = token_zone::spec(f)?;
    match s {
        Shape::Dies | Shape::Leaves if f.is("Creature") => Some((s, e)),
        Shape::WatchDies(..) => Some((s, e)),
        _ => None,
    }
}

/// One subject of the template.
#[derive(Clone)]
pub(super) enum Subject {
    Outlet(Outlet),
    Edict(Edicted, Takes),
    Watcher(Shape, Eff),
}

/// The subject a face is, if any: an outlet first, then an edict, then a watcher.
pub(super) fn subject(f: &Face) -> Option<Subject> {
    (outlet(f).map(Subject::Outlet))
        .or_else(|| edict(f).map(|(w, t)| Subject::Edict(w, t)))
        .or_else(|| watcher(f).map(|(s, e)| Subject::Watcher(s, e)))
}

fn class(f: &Face) -> String {
    let draw = |e: &Eff| matches!(e, Eff::Draw(_)) as u8;
    match subject(f) {
        Some(Subject::Outlet(o)) => format!("outlet/{:?}/{}", o.takes.tok, draw(&o.eff)),
        Some(Subject::Edict(w, t)) => format!("edict/{w:?}/{:?}", t.tok),
        Some(Subject::Watcher(s, e)) => format!("watcher/{s:?}/{}", draw(&e)),
        None => String::new(),
    }
}

/// The choice facts: a decision for seat `p`, and which objects it offers.
fn offers(p: usize, xs: &[(&str, bool)]) -> String {
    let mut s = format!("decision p{p} choose");
    for (x, on) in xs {
        s.push_str(&format!(
            "\n{}offered choose {x}",
            if *on { "" } else { "not-" }
        ));
    }
    s
}

/// A token picked ceases, so no graveyard or exile holds it; a card picked is in the graveyard.
fn gone(p: usize, token: bool, tag: &str, kept: usize, gy: usize) -> String {
    let (other, fate) = if token {
        ("n", String::new())
    } else {
        ("t", format!("\nzone @n{tag} graveyard"))
    };
    format!(
        "count p{p} battlefield {kept}\ncount p{p} graveyard {}\ncount p{p} exile 0\nzone @{other}{tag} battlefield{fate}",
        gy + usize::from(!token)
    )
}

/// One victim's two creatures: `@t{tag}` a token, `@n{tag}` a card.
fn pair(p: usize, tag: &str) -> String {
    format!(
        "card p{p} battlefield \"Plain Creature\" as @t{tag} token\ncard p{p} battlefield \"Plain Creature\" as @n{tag}"
    )
}

const TOKEN_CITES: &str = "701.21a 111.7 704.5d";

/// An outlet's case at seat `c`, opponent `s`: it offers only its controller's permanents its
/// filter takes, and the pick is gone (a token ceases) while the effect happens.
fn outlet_case(f: &Face, o: &Outlet, c: usize, s: usize, token: bool) -> Option<Bindings> {
    let cm = expand::mana(&o.mana, 0)?;
    let mana = if cm.is_empty() {
        String::new()
    } else {
        format!("\nmana p{c} {cm}")
    };
    let k = &o.takes;
    let offer = offers(
        c,
        &[
            ("@t", k.creature(true)),
            ("@n", k.creature(false)),
            ("@o", k.this(f)),
            ("@x", false),
        ],
    );
    let pick = if token { "@t" } else { "@n" };
    let after = format!(
        "{}\n{}\nzone @x battlefield",
        seats_expect(c, o.eff, 0, &ALL),
        gone(c, token, "", 2, 0)
    );
    Some(Bindings::from([
        (
            "setup",
            format!(
                "card p{c} battlefield \"Subject\" as @o\n{}\ncard p{s} battlefield \"Plain Creature\" as @x token{mana}",
                pair(c, "")
            ),
        ),
        (
            "body",
            format!(
                "[actions]\np{c} activate @o\n\n[expect]\n{offer}\n\n[actions]\np{c} choose {pick}\np{c} pass-to p{c} empty\n\n[expect]\n{after}"
            ),
        ),
        ("cites", if token { TOKEN_CITES } else { "701.21a" }.into()),
        ("turn", c.to_string()),
    ]))
}

/// An edict's case cast by seat `c`: a target opponent, or the next two seats in turn order,
/// each choose in that order among only their own creatures; the first picks a token when it
/// may (`token`), the second the other kind when it may.
fn edict_case(f: &Face, w: Edicted, k: &Takes, c: usize, token: bool) -> Option<Bindings> {
    let cm = expand::mana(&f.cost, 0)?;
    let next = |d: usize| (c - 1 + d) % 4 + 1;
    let victims = if w == Edicted::Target {
        vec![next(1)]
    } else {
        vec![next(1), next(2)]
    };
    let (mut setup, mut body, mut after) = (
        format!("card p{c} hand \"Subject\" as @e\nmana p{c} {cm}"),
        String::new(),
        format!("count p{c} graveyard 1"),
    );
    let target = if w == Edicted::Target {
        format!(" target p{}", victims[0])
    } else {
        String::new()
    };
    for (i, &v) in victims.iter().enumerate() {
        let want = token != (i == 1);
        let tok = if k.creature(want) { want } else { !want };
        let others: Vec<String> = victims
            .iter()
            .filter(|&&u| u != v)
            .map(|u| format!("@t{u}"))
            .collect();
        let mut xs = vec![
            (format!("@t{v}"), k.creature(true)),
            (format!("@n{v}"), k.creature(false)),
        ];
        xs.extend(others.into_iter().map(|x| (x, false)));
        let xs: Vec<(&str, bool)> = xs.iter().map(|(x, b)| (x.as_str(), *b)).collect();
        setup.push_str(&format!("\n{}", pair(v, &v.to_string())));
        body.push_str(&format!(
            "\n\n[expect]\n{}\n\n[actions]\np{v} choose @{}{v}",
            offers(v, &xs),
            if tok { "t" } else { "n" }
        ));
        after.push_str(&format!("\n{}", gone(v, tok, &v.to_string(), 1, 0)));
    }
    let cites = if token {
        "701.21a 101.4 111.7 704.5d"
    } else {
        "701.21a 101.4"
    };
    Some(Bindings::from([
        ("setup", setup),
        (
            "body",
            format!(
                "[actions]\np{c} cast @e{target}\n{}{body}\n\n[expect]\n{after}",
                pass_round(c)
            ),
        ),
        ("cites", cites.into()),
        ("turn", c.to_string()),
    ]))
}

/// A watcher's case: seat `t` sacrifices a token (or the card control) by the fixed outlet
/// (`cost`) or the fixed edict cast on itself; the watcher at seat `c` fires as the rules say.
fn watcher_case(
    s: Shape,
    e: Eff,
    c: usize,
    t: usize,
    cost: bool,
    token: bool,
    em: &str,
) -> Bindings {
    let fires = match s {
        Shape::WatchDies(_, tk) if token => tk != Tok::Non,
        Shape::WatchDies(_, tk) => tk != Tok::Only,
        _ => true,
    };
    let own = matches!(s, Shape::Dies | Shape::Leaves);
    let mut setup = if own {
        format!(
            "card p{c} battlefield \"Subject\" as @t token\ncard p{c} battlefield \"Plain Creature\" as @n"
        )
    } else {
        format!("card p{c} battlefield \"Subject\" as @w\n{}", pair(t, ""))
    };
    let pick = if token { "@t" } else { "@n" };
    let act = if cost {
        setup.push_str(&format!("\ncard p{t} battlefield \"Outlet\" as @o"));
        format!("p{t} activate @o\np{t} choose {pick}")
    } else {
        setup.push_str(&format!("\ncard p{t} hand \"Edict\" as @e\nmana p{t} {em}"));
        format!(
            "p{t} cast @e target p{t}\n{}\np{t} choose {pick}",
            pass_round(t)
        )
    };
    let kept = 1 + usize::from(cost) + usize::from(!own && t == c);
    let after = format!(
        "{}\n{}",
        seats_expect(c, token_zone::fired(e, fires), 0, &ALL),
        gone(t, token, "", kept, usize::from(!cost))
    );
    let cites = if token {
        "700.4 701.21a 603.6c 603.10a 111.7 704.5d"
    } else {
        "700.4 701.21a 603.10a"
    };
    Bindings::from([
        ("setup", setup),
        (
            "body",
            format!("[actions]\n{act}\np{t} pass-to p{t} empty\n\n[expect]\n{after}"),
        ),
        ("cites", cites.into()),
        ("turn", t.to_string()),
    ])
}

/// The template's cases: per kept card, each form its kind plays.
pub fn expand_token_sac(corpus: &Corpus) -> Expansion {
    let fixed = (
        corpus.by_id(PLAIN),
        corpus.by_id(OUTLET),
        corpus.by_id(EDICT),
    );
    let (Some(plain), Some(out), Some(ed)) = fixed else {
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
        let forms: Vec<(&str, bool, bool)> = match &sub {
            Subject::Outlet(o) => [("token", true), ("card", false)]
                .into_iter()
                .filter(|&(_, tk)| o.takes.creature(tk))
                .map(|(w, tk)| (w, true, tk))
                .collect(),
            Subject::Edict(w, k) => [("token", false, true), ("card", false, false)]
                .into_iter()
                .filter(|&(_, _, tk)| k.creature(tk))
                .take(if *w == Edicted::Target { 2 } else { 1 })
                .collect(),
            Subject::Watcher(Shape::WatchDies(_, tk), _) if *tk != Tok::Any => {
                vec![
                    ("cost", true, true),
                    ("edict", false, true),
                    ("cost-card", true, false),
                ]
            }
            Subject::Watcher(..) => vec![("cost", true, true), ("edict", false, true)],
        };
        for (word, cost, token) in forms {
            let (c, s2) = expand::seats(cases.len());
            let b = match &sub {
                Subject::Outlet(o) => outlet_case(f, o, c, s2, token),
                Subject::Edict(w, k) => edict_case(f, *w, k, c, token),
                Subject::Watcher(s, e) => {
                    let t = match s {
                        Shape::WatchDies(Who::Any | Who::Theirs, _) => s2,
                        _ => c,
                    };
                    Some(watcher_case(*s, *e, c, t, cost, token, &em))
                }
            };
            let Some(mut b) = b else { continue };
            let rule = b["cites"].split(' ').next().unwrap_or_default().to_string();
            b.extend([
                ("name", case_name(NAME, f, word)),
                ("rule", rule),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("outlet", out.oracle_id.clone()),
                ("edict", ed.oracle_id.clone()),
                ("libs", LIBS.into()),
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
