//! Template `token-zone`: tokens and zone-change triggers, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a printed card whose one trigger is a zone change with a fixed life gain, life
//! loss or draw for its controller ([`super::two::single_effect`]): its own death, its own
//! leaving, its own entering, or a watcher of a creature dying or entering. A token leaves like
//! any permanent: the triggers that look back hear it go, to a graveyard or anywhere else
//! (CR 603.6c, 603.10a, 700.4), and it then ceases to exist wherever it went (CR 111.7, 704.5d).
//! A token an effect makes enters the battlefield, so enter triggers hear it (CR 111.1, 603.6a).
//! A "nontoken" watcher hears only a card, a "token" one only a token. Every expected fact comes
//! from the printed record and these rules, never from the engine.

use super::expand::{self, Bindings, LIBS};
use super::face::{Ab, Corpus, Face, arr_at, at, str_at};
use super::two::{Eff, perm, plain_ann, seats_expect, single_effect};
use super::{Case, Expansion, case_name};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/token-zone.tpl");
const NAME: &str = "token-zone";
/// A real sorcery that makes a token copy of a target artifact, creature or land.
const COPY: &str = "dd6601c6-810d-4883-89d2-5d31419fb1cc";
/// A real vanilla creature card: the token, or the card, a watcher hears.
const PLAIN: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";

/// Keywords that add no trigger, change no move and leave the copy spell's target legal.
const QUIET: &[&str] = &[
    "Flying",
    "Trample",
    "Vigilance",
    "Haste",
    "Flash",
    "Reach",
    "Menace",
    "Lifelink",
    "FirstStrike",
    "Deathtouch",
    "Defender",
    "Ward",
    "Landwalk",
    "DoubleStrike",
    "Hexproof",
    "Infect",
    "Fear",
    "Shadow",
    "Wither",
    "Intimidate",
    "Skulk",
    "Horsemanship",
];

/// Mechanics used only from a hand or a graveyard, or to cast face down: idle on the battlefield.
const HAND: &[&str] = &[
    "Morph",
    "Megamorph",
    "Disguise",
    "Cycling",
    "Ninjutsu",
    "Unearth",
];

/// Whose creature a watcher hears.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    Any,
    Yours,
    Theirs,
}

/// Whether a watcher hears tokens, cards or both.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Any,
    Only,
    Non,
}

/// The one trigger of a subject.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// Its own death (CR 700.4).
    Dies,
    /// Its own leaving the battlefield, for any zone (CR 603.6c).
    Leaves,
    /// Its own entering (CR 603.6a).
    Enters,
    /// Another creature's death.
    WatchDies(Who, Tok),
    /// Another creature's entering.
    WatchEnters(Who, Tok),
}

/// How a case moves its token, or the card beside it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    /// A token is destroyed: it dies.
    Destroy,
    /// A token is exiled: it leaves and does not die.
    Exile,
    /// A token is returned to its owner's hand: it leaves and does not die.
    Hand,
    /// A token copy is made: it enters.
    Copy,
    /// A watched card, no token, dies or enters: the control for a token-only or nontoken watcher.
    Card,
}

impl Form {
    fn word(self) -> &'static str {
        match self {
            Form::Destroy => "destroy",
            Form::Exile => "exile",
            Form::Hand => "hand",
            Form::Copy => "copy",
            Form::Card => "card",
        }
    }
}

/// The forms a shape is played in, each with whether its trigger fires: by the rules above, a
/// token's death fires a dies trigger and its exile does not; any leaving fires a leaves
/// trigger; a token copy entering fires its own enter trigger; a watcher fires for what its
/// filter names, token or card.
pub fn forms(s: Shape) -> Vec<(Form, bool)> {
    match s {
        Shape::Dies => vec![(Form::Destroy, true), (Form::Exile, false)],
        Shape::Leaves => vec![
            (Form::Destroy, true),
            (Form::Exile, true),
            (Form::Hand, true),
        ],
        Shape::Enters => vec![(Form::Copy, true)],
        Shape::WatchDies(_, t) | Shape::WatchEnters(_, t) => {
            let token = (
                if matches!(s, Shape::WatchDies(..)) {
                    Form::Destroy
                } else {
                    Form::Copy
                },
                t != Tok::Non,
            );
            match t {
                Tok::Any => vec![token],
                _ => vec![token, (Form::Card, t == Tok::Non)],
            }
        }
    }
}

pub(super) fn parts(v: &Value) -> &[Value] {
    match str_at(v, &["kind"]) {
        Some("AllOf") => arr_at(v, &["args"]).unwrap_or(&[]),
        _ => std::slice::from_ref(v),
    }
}

fn is(v: &Value, kind: &str, arg: &str) -> bool {
    str_at(v, &["kind"]) == Some(kind)
        && (v.get("args").and_then(Value::str) == Some(arg)
            || str_at(v, &["args", "kind"]) == Some(arg))
}

/// The subject itself, maybe "owned by anyone" beside it.
fn this(v: &Value) -> bool {
    let ps = parts(v);
    ps.iter().any(|p| is(p, "SameObject", "Source"))
        && ps
            .iter()
            .all(|p| is(p, "SameObject", "Source") || is(p, "OwnedBy", "All"))
}

/// What one part of a watcher's filter says.
enum Part {
    /// Creatures, maybe beside artifacts.
    Creature,
    Who(Who),
    Tok(Tok),
    /// "Other", "owned by anyone": nothing a case changes.
    Skip,
}

/// "Creature", maybe "or artifact": a union a creature token meets.
fn any_of(ts: &[Value]) -> bool {
    let ty = |t: &Value, n: &str| is(t, "CardType", n);
    ts.iter().all(|t| ty(t, "Creature") || ty(t, "Artifact"))
        && ts.iter().any(|t| ty(t, "Creature"))
}

fn part(p: &Value) -> Option<Part> {
    let arg = p.get("args").unwrap_or(&Value::Null);
    let you = str_at(arg, &["args", "kind"]) == Some("AbilityController");
    Some(match (str_at(p, &["kind"])?, str_at(arg, &["kind"])) {
        ("CardType", _) if arg.str() == Some("Creature") => Part::Creature,
        ("AnyOf", _) if any_of(arg.arr()?) => Part::Creature,
        ("Not", _) if is(arg, "SameObject", "Source") => Part::Skip,
        ("Not", Some("Token")) => Part::Tok(Tok::Non),
        ("Token", _) => Part::Tok(Tok::Only),
        ("OwnedBy", Some("All")) => Part::Skip,
        ("ControlledBy", Some("One")) if you => Part::Who(Who::Yours),
        ("ControlledBy", Some("OpponentsOf")) if you => Part::Who(Who::Theirs),
        _ => return None,
    })
}

/// The creatures a watcher hears: other creatures, maybe by controller, token or not.
pub fn watch(v: &Value) -> Option<(Who, Tok)> {
    let (mut cr, mut who, mut tok) = (false, Who::Any, Tok::Any);
    for p in parts(v) {
        match part(p)? {
            Part::Creature => cr = true,
            Part::Who(w) => who = w,
            Part::Tok(t) => tok = t,
            Part::Skip => {}
        }
    }
    cr.then_some((who, tok))
}

/// The shape of a trigger's event, if the template plays it.
pub fn event(ev: &Value) -> Option<Shape> {
    if let Some(o) = ev.get("Object") {
        let ok = str_at(o, &["event"]) == Some("LeavesBattlefield") && this(o.get("objects")?);
        return ok.then_some(Shape::Leaves);
    }
    let zc = ev.get("ZoneChange")?;
    let objs = zc.get("objects")?;
    match (str_at(zc, &["from"]), str_at(zc, &["to"])) {
        (Some("Battlefield"), Some("Graveyard")) if this(objs) => Some(Shape::Dies),
        (Some("Battlefield"), Some("Graveyard")) => {
            watch(objs).map(|(w, t)| Shape::WatchDies(w, t))
        }
        (None, Some("Battlefield")) if this(objs) => Some(Shape::Enters),
        (None, Some("Battlefield")) => watch(objs).map(|(w, t)| Shape::WatchEnters(w, t)),
        _ => None,
    }
}

/// The shape and effect of a plain trigger the template plays: no target, no "if".
fn played(t: &Value) -> Option<(Shape, Eff)> {
    let plain = plain_ann(t) && t.get("intervening_if").is_some_and(Value::is_null);
    let eff = plain.then(|| single_effect(t.get("body"), false, false))??;
    Some((event(t.get("event")?)?, eff))
}

/// An ability that does nothing in a case: a quiet keyword, an activated ability nobody
/// activates, a way to cast the card face down or from a hand, or a trigger on a step, an
/// attack, a block or combat damage (a case never leaves main1).
pub(super) fn idle(a: &Ab) -> bool {
    let v = &a.value;
    let fight = str_at(v, &["event", "Object", "event"])
        .is_some_and(|e| ["Attacks", "Blocks"].contains(&e));
    match a.kind.as_str() {
        "Keyword" => a.keyword().is_some_and(|k| QUIET.contains(&k)),
        "Activated" => true,
        "Mechanic" => str_at(v, &["mechanic"]).is_some_and(|m| HAND.contains(&m)),
        "Triggered" => {
            fight
                || ["Turn", "Attack", "AttacksWith", "Damage"]
                    .iter()
                    .any(|k| at(v, &["event", k]).is_some())
        }
        _ => false,
    }
}

/// A subject's shape and effect: a permanent (no planeswalker) with one played trigger and
/// nothing else that acts.
pub(super) fn spec(f: &Face) -> Option<(Shape, Eff)> {
    if !perm(f) || f.is("Planeswalker") {
        return None;
    }
    let mut found = None;
    for a in &f.abilities {
        match (a.kind == "Triggered").then(|| played(&a.value)).flatten() {
            Some(x) if found.is_none() => found = Some(x),
            None if idle(a) => {}
            _ => return None,
        }
    }
    let (s, eff) = found?;
    // A copy spell targets an artifact or creature; two legendary copies meet the legend rule.
    let copied = matches!(s, Shape::Enters)
        && (f.supertypes.iter().any(|t| t == "Legendary")
            || !(f.is("Creature") || f.is("Artifact")));
    (!copied).then_some((s, eff))
}

fn class(f: &Face) -> String {
    spec(f).map_or_else(String::new, |(s, e)| {
        format!("{s:?}/{}", matches!(e, Eff::Draw(_)) as u8)
    })
}

/// The effect when the trigger fires, else none: life and hands as they started.
pub(super) fn fired(e: Eff, fires: bool) -> Eff {
    match (e, fires) {
        (_, true) => e,
        (Eff::Draw(_), false) => Eff::Draw(0),
        _ => Eff::Gain(0),
    }
}

/// One case's holes: the subject at seat `c`, the moved object at seat `t`, the copy spell's mana `cm`.
fn bind(c: usize, t: usize, s: Shape, (form, fires): (Form, bool), e: Eff, cm: &str) -> Bindings {
    let token = if form == Form::Card { "" } else { " token" };
    let (setup, act, cites);
    let mut exp = seats_expect(c, fired(e, fires), 0, &[1, 2, 3, 4]);
    match (s, form) {
        (Shape::Dies | Shape::Leaves, _) => {
            setup = format!("card p{c} battlefield \"Subject\" as @a token");
            act = match form {
                Form::Exile => format!("p{c} op EXILE @a"),
                Form::Hand => format!("p{c} op MOVE @a hand"),
                _ => format!("p{c} op DESTROY @a"),
            };
            cites = "111.7 603.6c 603.10a 700.4 704.5d";
            exp.push_str(&format!(
                "\ncount p{c} battlefield 0\ncount p{c} graveyard 0\ncount p{c} exile 0"
            ));
            if form == Form::Hand && !matches!(e, Eff::Draw(_)) {
                exp.push_str(&format!("\ncount p{c} hand 0"));
            }
        }
        (Shape::Enters, _) => {
            setup = format!(
                "card p{c} battlefield \"Subject\" as @a\ncard p{c} hand \"Copy\" as @copy\nmana p{c} {cm}"
            );
            act = format!("p{c} cast @copy target @a");
            cites = "111.1 603.6a";
            exp.push_str(&format!(
                "\ncount p{c} battlefield 2\ncount p{c} graveyard 1"
            ));
        }
        (Shape::WatchDies(..), _) => {
            setup = format!(
                "card p{c} battlefield \"Subject\" as @w\ncard p{t} battlefield \"Plain Creature\" as @b{token}"
            );
            act = format!("p{c} op DESTROY @b");
            cites = if form == Form::Card {
                "111.1 603.6c 603.10a 700.4"
            } else {
                "111.7 603.6c 603.10a 700.4 704.5d"
            };
            let gy = usize::from(form == Form::Card);
            exp.push_str(&format!(
                "\ncount p{t} graveyard {gy}\ncount p{c} battlefield 1"
            ));
        }
        (Shape::WatchEnters(..), Form::Card) => {
            setup = format!(
                "card p{c} battlefield \"Subject\" as @w\ncard p{t} hand \"Plain Creature\" as @b"
            );
            act = format!("p{t} op MOVE @b battlefield");
            cites = "111.1 603.6a";
            exp.push_str(&format!(
                "\ncount p{t} battlefield {}",
                if t == c { 2 } else { 1 }
            ));
        }
        (Shape::WatchEnters(..), _) => {
            setup = format!(
                "card p{c} battlefield \"Subject\" as @w\ncard p{t} battlefield \"Plain Creature\" as @b\ncard p{t} hand \"Copy\" as @copy\nmana p{t} {cm}"
            );
            act = format!("p{t} cast @copy target @b");
            cites = "111.1 603.6a";
            exp.push_str(&format!(
                "\ncount p{t} battlefield {}",
                if t == c { 3 } else { 2 }
            ));
        }
    }
    let turn = if matches!(s, Shape::WatchEnters(..)) {
        t
    } else {
        c
    };
    Bindings::from([
        ("setup", setup),
        ("actions", format!("{act}\np{turn} pass-to p{turn} empty")),
        ("expect", exp),
        ("cites", cites.into()),
        ("rule", cites.split(' ').next().unwrap_or_default().into()),
        ("turn", turn.to_string()),
    ])
}

/// The template's cases: per kept card, each of its shape's forms.
pub fn expand_token_zone(corpus: &Corpus) -> Expansion {
    let (Some(copy), Some(plain)) = (corpus.by_id(COPY), corpus.by_id(PLAIN)) else {
        return Expansion::default();
    };
    let Some(cm) = expand::mana(&copy.cost, 0) else {
        return Expansion::default();
    };
    let want = (corpus.faces.iter()).filter(|f| spec(f).is_some());
    let p = expand::pick(
        want,
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &p.faces {
        let Some((s, e)) = spec(f) else { continue };
        for fm in forms(s) {
            let (c, s2) = expand::seats(cases.len());
            let mine = matches!(
                s,
                Shape::WatchDies(Who::Yours, _) | Shape::WatchEnters(Who::Yours, _)
            );
            let t = if mine || !matches!(s, Shape::WatchDies(..) | Shape::WatchEnters(..)) {
                c
            } else {
                s2
            };
            let mut b = bind(c, t, s, fm, e, &cm);
            b.extend([
                ("name", case_name(NAME, f, fm.0.word())),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("copy", copy.oracle_id.clone()),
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
