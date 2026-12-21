//! Template `mana-sac`: mana and sacrifice, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! Two kinds of subject, each a printed card. An outlet: a permanent whose one acting ability is a
//! mana ability with a sacrifice among its costs, of the card itself or of one permanent a filter
//! takes, maybe a tap and mana too, that adds a fixed amount of mana for its controller. A maker:
//! a card whose one acting ability makes a fixed number of Treasure tokens for its controller
//! ([`tokens_fly::maker_of`]: a spell, an activation, or a trigger on its own entering or
//! death). The rules, paraphrased: an activated ability with no target that could add mana is a
//! mana ability, and it resolves as it is activated, with no stack (CR 605.1a, 605.3b); a player
//! sacrifices only a permanent they control, and a filter says which (CR 701.21a, 602.2b); a
//! creature sacrificed dies, and the triggers that hear it wait for the next time a player would
//! get priority (CR 700.4, 603.3, 117.5); mana stays in the pool until the step ends (CR 106.4);
//! a Treasure is an artifact token that taps and sacrifices itself for one mana of any colour
//! (CR 111.10a), it is no creature, so it taps the turn it is made (CR 302.6), and once sacrificed
//! it ceases to exist (CR 111.7). Every expected fact comes from the printed record and these
//! rules, never from the engine.

use super::expand::{self, Bindings, LIBS};
use super::face::{Corpus, Face, Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use super::token_sac::{Takes, takes};
use super::token_zone::{self, Tok};
use super::tokens_fly::{self, Kind, Maker};
use super::two::{perm, plain_ann};
use super::{Case, Expansion, case_name};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/mana-sac.tpl");
const NAME: &str = "mana-sac";
/// A real enchantment whose one trigger, on any creature dying, gains its controller 1 life.
pub const WATCHER: &str = "c93965a8-c527-4b1f-8322-b043f910ffb7";
const ALL: [usize; 4] = [1, 2, 3, 4];

/// The mana one ability adds: its units, and whether a colour is chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Adds {
    pub units: i64,
    pub choice: bool,
}

fn amount(v: &Value) -> Option<i64> {
    let a = v.get("Amount")?;
    let n = int_at(a, &["amount", "args"]).filter(|&n| n > 0)?;
    (str_at(a, &["amount", "kind"]) == Some("Constant")).then_some(n)
}

/// The mana of an `AddMana`: a fixed amount of one kind, a fixed bundle, a choice among bundles
/// of one size, or a fixed number of units each of one chosen colour.
pub fn adds(m: &Value) -> Option<Adds> {
    if let Some(n) = amount(m) {
        return Some(Adds {
            units: n,
            choice: false,
        });
    }
    if let Some(xs) = m.get("All").and_then(Value::arr) {
        let units = xs.iter().map(amount).sum::<Option<i64>>()?;
        return Some(Adds {
            units,
            choice: false,
        });
    }
    let one = |v: &Value| -> Option<i64> {
        let xs: Vec<i64> = v
            .get("ChooseOne")?
            .arr()?
            .iter()
            .map(amount)
            .collect::<Option<_>>()?;
        let n = *xs.first()?;
        (xs.len() > 1 && xs.iter().all(|&x| x == n)).then_some(n)
    };
    if let Some(n) = one(m) {
        return Some(Adds {
            units: n,
            choice: true,
        });
    }
    let r = m.get("Repeat")?;
    let n = (str_at(r, &["amount", "kind"]) == Some("Constant"))
        .then(|| int_at(r, &["amount", "args"]))??;
    (one(r.get("production")?)? == 1 && n > 0).then_some(())?;
    ["Once", "EachUnit"]
        .contains(&str_at(r, &["choice"])?)
        .then_some(Adds {
            units: n,
            choice: true,
        })
}

/// What a mana ability's sacrifice takes: its own source, or one permanent a filter takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sac {
    Source,
    One(Takes),
}

/// An outlet: its sacrifice, whether it taps, the mana of its cost and the mana it adds.
#[derive(Clone, Debug, PartialEq)]
pub struct Outlet {
    /// Its place among the card's activated abilities (0 for one read alone).
    pub index: usize,
    pub sac: Sac,
    pub tap: bool,
    pub mana: Vec<Sym>,
    pub adds: Adds,
}

/// An activated ability with no target, condition or activator rule whose costs are maybe a
/// tap, maybe mana and one sacrifice, and whose one instruction adds mana for its controller.
pub fn outlet_ab(v: &Value) -> Option<Outlet> {
    let free = |k: &str| at(v, &["limits", k]).is_some_and(Value::is_null);
    (plain_ann(v) && free("condition") && free("activators")).then_some(())?;
    let [ins] = arr_at(v, &["body", "instructions"])? else {
        return None;
    };
    let op = at(ins, &["args", "operation"]).filter(|o| str_at(o, &["kind"]) == Some("AddMana"))?;
    let a = op.get("args")?;
    let you = str_at(a, &["players", "kind"]) == Some("One")
        && str_at(a, &["players", "args", "kind"]) == Some("AbilityController")
        && a.get("restriction").is_some_and(Value::is_null);
    let adds = you.then(|| adds(a.get("mana")?))??;
    let (mut mana, mut sac, mut tap) = (Vec::new(), None, false);
    for p in arr_at(v, &["cost", "parts"])? {
        if p.str() == Some("TapSymbol") {
            tap = true;
            continue;
        }
        if let Some(m) = p.get("Mana").and_then(Value::arr) {
            mana.extend(m.iter().map(sym));
            continue;
        }
        let s = p.get("Sacrifice").filter(|_| sac.is_none())?;
        let objs = s.get("objects")?;
        sac = Some(if str_at(objs, &["args", "kind"]) == Some("Source") {
            (str_at(objs, &["kind"]) == Some("One")).then_some(Sac::Source)?
        } else {
            (int_at(s, &["choose", "Exactly", "args"]) == Some(1)).then_some(())?;
            Sac::One(takes(objs)?)
        });
    }
    plain_syms(&mana, false).then_some(())?;
    Some(Outlet {
        index: 0,
        sac: sac?,
        tap,
        mana,
        adds,
    })
}

/// A permanent (no planeswalker) whose one acting ability is an outlet ([`outlet_ab`]); anything
/// else is idle ([`token_zone::idle`]). The outlet's index counts the activated abilities before it.
pub fn outlet(f: &Face) -> Option<Outlet> {
    if !perm(f) || f.is("Planeswalker") {
        return None;
    }
    let (mut found, mut index) = (None, 0);
    for a in &f.abilities {
        let o = (a.kind == "Activated")
            .then(|| outlet_ab(&a.value))
            .flatten();
        index += usize::from(a.kind == "Activated" && found.is_none());
        match o {
            Some(o) if found.is_none() => {
                found = Some(Outlet {
                    index: index - 1,
                    ..o
                })
            }
            None if token_zone::idle(a) => {}
            _ => return None,
        }
    }
    found
}

/// The Treasures one instruction makes: its controller gets a fixed number (1 to 4) of untapped
/// colourless artifact tokens of the subtype Treasure whose one ability taps and sacrifices the
/// token for one mana of any colour, and nothing else ([`tokens_fly::Made`]).
pub fn treasures(body: Option<&Value>) -> Option<(i64, Face)> {
    let [ins] = arr_at(body?, &["instructions"])? else {
        return None;
    };
    let x =
        at(ins, &["args", "operation"]).filter(|o| str_at(o, &["kind"]) == Some("CreateTokens"))?;
    let x = x.get("args")?;
    let e = x.get("entry")?;
    let quiet = e.get("controller").is_some_and(Value::is_null)
        && e.get("tapped") == Some(&Value::Bool(false))
        && [["counters"], ["states"]]
            .iter()
            .all(|k| arr_at(e, k).is_some_and(<[_]>::is_empty));
    let you = str_at(x, &["players", "kind"]) == Some("One")
        && str_at(x, &["players", "args", "kind"]) == Some("AbilityController");
    let [t] = arr_at(x, &["tokens"]).filter(|_| quiet && you)? else {
        return None;
    };
    let count = int_at(t, &["amount", "args"])
        .filter(|n| (1..=4).contains(n) && str_at(t, &["amount", "kind"]) == Some("Constant"))?;
    let r = at(t, &["recipe", "Defined"])?;
    let words =
        |k: &str| arr_at(r, &[k]).map(|xs| xs.iter().filter_map(Value::str).collect::<Vec<_>>());
    let plain = words("card_types") == Some(vec!["Artifact"])
        && words("subtypes") == Some(vec!["Treasure"])
        && [["supertypes"], ["colors"]]
            .iter()
            .all(|k| arr_at(r, k).is_some_and(<[_]>::is_empty));
    let [ab] = arr_at(r, &["abilities"]).filter(|_| plain)? else {
        return None;
    };
    let o = (str_at(ab, &["kind"]) == Some("Activated")).then(|| outlet_ab(ab.get("args")?))??;
    let one = Adds {
        units: 1,
        choice: true,
    };
    (o.sac == Sac::Source && o.mana.is_empty() && o.adds == one && o.tap).then_some(())?;
    let token = Face {
        types: vec!["Artifact".into()],
        subtypes: vec!["Treasure".into()],
        ..Face::default()
    };
    Some((count, token))
}

/// One subject of the template.
#[derive(Clone)]
pub enum Subject {
    Outlet(Outlet),
    Maker(Maker),
}

/// The subject a face is, if any: an outlet first, then a maker of Treasures.
pub fn subject(f: &Face) -> Option<Subject> {
    (outlet(f).map(Subject::Outlet))
        .or_else(|| tokens_fly::maker_of(f, treasures).map(Subject::Maker))
}

fn class(f: &Face) -> String {
    match subject(f) {
        Some(Subject::Outlet(o)) => {
            let sac = match &o.sac {
                Sac::Source => format!("self/{}", f.is("Creature") as u8),
                Sac::One(t) => format!("one/{:?}", t.tok),
            };
            format!(
                "outlet/{sac}/{}/{}/{}",
                o.tap as u8,
                !o.mana.is_empty() as u8,
                o.adds.choice as u8
            )
        }
        Some(Subject::Maker(m)) => format!("maker/{:?}/{}", m.kind, m.count.min(2)),
        None => String::new(),
    }
}

/// Whether a sacrifice of `t` may take a permanent of face `g`, the source itself when `this`.
fn may_take(t: &Takes, g: &Face, this: bool) -> bool {
    t.tok != Tok::Only
        && !(this && t.other)
        && (t.types.is_empty() || t.types.iter().any(|x| g.is(x)))
}

/// The choice facts: a decision for seat `c`, and which objects it offers.
fn offers(c: usize, xs: &[(&str, bool)]) -> String {
    let mut s = format!("decision p{c} choose");
    for (x, on) in xs {
        let not = if *on { "" } else { "not-" };
        s.push_str(&format!("\n{not}offered choose {x}"));
    }
    s
}

/// Every seat's life: seat `c` gained `gain`, the others 20.
fn lives(c: usize, gain: i64) -> String {
    let row = |p: usize| format!("life p{p} {}", if p == c { 20 + gain } else { 20 });
    ALL.map(row).join("\n")
}

/// An outlet's case in `form` (`self`, `card` or `token`) at seat `c`, opponent `s`: the
/// sacrifice offers only its controller's permanents its filter takes; the mana is in the pool
/// at once, with no stack; a creature sacrificed dies, and the watcher's trigger waits until a
/// player would get priority, then resolves with the mana still in the pool.
fn outlet_case(f: &Face, o: &Outlet, form: &str, c: usize, s: usize, w: &Face) -> Option<Bindings> {
    let cm = expand::mana(&o.mana, 0)?;
    let mut setup =
        format!("card p{c} battlefield \"Subject\" as @s\ncard p{c} battlefield \"Watcher\" as @w");
    if !cm.is_empty() {
        setup.push_str(&format!("\nmana p{c} {cm}"));
    }
    let mut body = format!("[actions]\np{c} activate @s ability {}", o.index);
    let (died, gone) = match &o.sac {
        Sac::Source => (f.is("Creature"), "zone @s graveyard".to_string()),
        Sac::One(t) => {
            setup.push_str(&format!(
                "\ncard p{c} battlefield \"Plain Creature\" as @t token\ncard p{c} battlefield \"Plain Creature\" as @n\ncard p{s} battlefield \"Plain Creature\" as @x token"
            ));
            let xs = [
                ("@t", t.creature(true)),
                ("@n", t.creature(false)),
                ("@s", may_take(t, f, true)),
                ("@w", may_take(t, w, false)),
                ("@x", false),
            ];
            let token = form == "token";
            let pick = if token { "@t" } else { "@n" };
            body.push_str(&format!(
                "\n\n[expect]\n{}\n\n[actions]\np{c} choose {pick}",
                offers(c, &xs)
            ));
            let gone = if token {
                format!(
                    "tokens p{c} 0\ncount p{c} graveyard 0\ncount p{c} exile 0\nzone @n battlefield"
                )
            } else {
                "zone @n graveyard\nzone @t battlefield".to_string()
            };
            (
                true,
                format!("{gone}\nzone @s battlefield\nzone @x battlefield"),
            )
        }
    };
    let units = o.adds.units;
    body.push_str(&format!(
        "\n\n[expect]\npool p{c} {units}\n{gone}\n{}",
        lives(c, 0)
    ));
    if died {
        body.push_str(&format!(
            "\n\n[actions]\np{c} pass-to p{c} empty\n\n[expect]\npool p{c} {units}\n{}",
            lives(c, 1)
        ));
    }
    let cites = match form {
        "token" => "605.3b 106.4 701.21a 602.2b 700.4 603.3 111.7",
        "card" => "605.3b 106.4 701.21a 602.2b 700.4 603.3",
        _ if died => "605.3b 106.4 701.21a 700.4 603.3",
        _ => "605.3b 106.4 701.21a",
    };
    Some(Bindings::from([
        ("setup", setup),
        ("body", body),
        ("cites", cites.into()),
        ("turn", c.to_string()),
    ]))
}

/// A maker's case at seat `c`: the Treasures are its controller's alone, untapped; each taps and
/// sacrifices itself the same turn for one mana, and is then gone from every zone.
fn maker_case(m: &Maker, c: usize) -> Option<Bindings> {
    let cm = expand::mana(&m.mana, 0)?;
    let (zone, act) = match m.kind {
        Kind::Spell => ("hand", format!("p{c} cast @s")),
        Kind::Activated => ("battlefield", format!("p{c} activate @s")),
        Kind::Enters => ("hand", format!("p{c} op MOVE @s battlefield")),
        Kind::Dies => ("battlefield", format!("p{c} op DESTROY @s")),
    };
    let mut setup = format!("card p{c} {zone} \"Subject\" as @s");
    if !cm.is_empty() {
        setup.push_str(&format!("\nmana p{c} {cm}"));
    }
    let n = m.count;
    let mut made: Vec<String> = (1..=4)
        .map(|q| format!("tokens p{q} {} artifact", if q == c { n } else { 0 }))
        .collect();
    let mut sac = String::new();
    for k in 1..=n {
        setup.push_str(&format!("\nawait @k{k} \"Treasure\""));
        made.push(format!("untapped @k{k}\nsubtype @k{k} Treasure"));
        sac.push_str(&format!("\np{c} activate @k{k}"));
    }
    let yard = usize::from(matches!(m.kind, Kind::Spell | Kind::Dies));
    let body = format!(
        "[actions]\n{act}\np{c} pass-to p{c} empty\n\n[expect]\npool p{c} 0\n{}\n\n[actions]{sac}\n\n[expect]\npool p{c} {n}\ntokens p{c} 0\ncount p{c} graveyard {yard}\ncount p{c} exile 0",
        made.join("\n")
    );
    let cites = "111.10a 111.1 302.6 605.3b 106.4 701.21a 111.7";
    Some(Bindings::from([
        ("setup", setup),
        ("body", body),
        ("cites", cites.into()),
        ("turn", c.to_string()),
    ]))
}

/// The template's cases: per kept card, each form its kind plays.
pub fn expand_mana_sac(corpus: &Corpus) -> Expansion {
    let fixed = (corpus.by_id(super::token_sac::PLAIN), corpus.by_id(WATCHER));
    let (Some(plain), Some(watcher)) = fixed else {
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
        let forms: Vec<&str> = match &sub {
            Subject::Outlet(Outlet {
                sac: Sac::Source, ..
            }) => vec!["self"],
            Subject::Outlet(Outlet {
                sac: Sac::One(t), ..
            }) => [("token", true), ("card", false)]
                .into_iter()
                .filter(|&(_, tk)| t.creature(tk))
                .map(|(w, _)| w)
                .collect(),
            Subject::Maker(_) => vec!["make"],
        };
        for form in forms {
            let (c, s) = expand::seats(cases.len());
            let b = match &sub {
                Subject::Outlet(o) => outlet_case(f, o, form, c, s, watcher),
                Subject::Maker(m) => maker_case(m, c),
            };
            let Some(mut b) = b else { continue };
            let rule = b["cites"].split(' ').next().unwrap_or_default().to_string();
            b.extend([
                ("name", case_name(NAME, f, form)),
                ("rule", rule),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("watcher", watcher.oracle_id.clone()),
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
