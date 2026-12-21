//! Template `haste-grant`: continuous effects that grant haste, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a printed card whose one acting ability grants haste, maybe with other quiet
//! keywords and a fixed pump: an instant or sorcery, or an activated ability that costs mana and
//! maybe a tap, aimed at one target creature until end of turn (maybe after taking control of it
//! until end of turn and untapping it, a steal); or a permanent's static over the creatures its
//! controller controls, or over all creatures. The rules, paraphrased: a creature attacks only once its controller has
//! held it since their most recent turn began, unless it has haste (CR 302.6, 702.10b); a
//! resolved effect lasts as long as it says, and "until end of turn" ends in the cleanup step
//! (611.2a, 514.2); a static's effect reaches whatever it names at each moment, so a creature that
//! arrives later gains it and every creature loses it once the source leaves (611.3a); control is
//! applied before abilities (613.1b, 613.1f), and a creature taken this turn is new to its
//! controller. Every expected fact comes from the printed record and these rules, never from
//! the engine.

use super::expand::{self, Bindings, LIBS};
use super::face::{Ab, Corpus, Face, Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use super::two::perm;
use super::{Case, Expansion, case_name, layer_card, pass_round, token_zone};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/haste-grant.tpl");
const NAME: &str = "haste-grant";
/// A real vanilla green 2/2 creature card with mana value 2: every creature a case looks at.
const PLAIN: &str = "0994d596-0b15-4156-8e94-5b566dcad6cd";
/// A real Aura whose controller controls the creature it enchants, for as long as it stays.
const STEAL: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
/// The plain creature's printed size, and its mana value.
const SIZE: (i64, i64) = (2, 2);
const MANA_VALUE: i64 = 2;

/// How the subject grants haste.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// An instant or sorcery, cast at one target creature.
    Spell,
    /// A permanent's ability, activated at one target creature.
    Activated,
    /// A permanent's static over the creatures it names.
    Static,
}

/// Whose creatures a grant may reach.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Whose {
    /// Any creature.
    Any,
    /// A creature its controller controls.
    Yours,
    /// Another creature its controller controls.
    OtherYours,
    /// A creature another player controls (a steal's only).
    Theirs,
}

/// A subject: how it grants, its mana, whom it reaches, whether it first takes control of its
/// target until end of turn and untaps it, and its changes (a pump and the keywords as scenario
/// words, haste among them).
#[derive(Clone, Debug)]
pub struct Grant {
    pub kind: Kind,
    pub mana: Vec<Sym>,
    pub whose: Whose,
    pub steal: bool,
    pub untap: bool,
    pub pump: (i64, i64),
    pub keywords: Vec<String>,
}

fn is(v: &Value, kind: &str, arg: &str) -> bool {
    str_at(v, &["kind"]) == Some(kind)
        && (v.get("args").and_then(Value::str) == Some(arg)
            || str_at(v, &["args", "kind"]) == Some(arg))
}

/// "Controlled by" the players `k` names about the ability's controller (`One`: that player).
fn ctl(p: &Value, k: &str) -> bool {
    str_at(p, &["kind"]) == Some("ControlledBy")
        && str_at(p, &["args", "kind"]) == Some(k)
        && str_at(p, &["args", "args", "kind"]) == Some("AbilityController")
}

/// "Other": not the source itself.
fn other(p: &Value) -> bool {
    str_at(p, &["kind"]) == Some("Not")
        && is(
            p.get("args").unwrap_or(&Value::Null),
            "SameObject",
            "Source",
        )
}

/// A power or mana value at most a fixed number, which the plain creature is under.
fn under(p: &Value) -> bool {
    let t = at(p, &["args", "test"]).filter(|t| str_at(t, &["kind"]) == Some("Compare"));
    let most = t.filter(|t| str_at(t, &["args", "comparison"]) == Some("LessOrEqual"));
    let n = most
        .filter(|t| str_at(t, &["args", "value", "kind"]) == Some("Constant"))
        .and_then(|t| int_at(t, &["args", "value", "args"]));
    let have = match str_at(p, &["args", "property"]) {
        Some("Power") => SIZE.0,
        Some("ManaValue") => MANA_VALUE,
        _ => return false,
    };
    str_at(p, &["kind"]) == Some("Property") && n.is_some_and(|n| have <= n)
}

/// "Creature", maybe "or artifact".
fn creature(p: &Value) -> bool {
    let ty = |t: &Value, n: &str| is(t, "CardType", n);
    let union = |ts: &[Value]| {
        ts.iter().any(|t| ty(t, "Creature"))
            && ts.iter().all(|t| ty(t, "Creature") || ty(t, "Artifact"))
    };
    ty(p, "Creature")
        || (str_at(p, &["kind"]) == Some("AnyOf") && arr_at(p, &["args"]).is_some_and(union))
}

/// A filter of creatures that the plain creature meets: creatures (maybe artifacts too), maybe
/// with a power or mana value at most a number it is under, maybe its controller's (maybe other)
/// or another player's.
pub fn whose(v: &Value) -> Option<Whose> {
    let parts = match str_at(v, &["kind"])? {
        "AllOf" => arr_at(v, &["args"])?,
        _ => std::slice::from_ref(v),
    };
    let (mut cr, mut w, mut others) = (false, Whose::Any, false);
    for p in parts {
        let theirs = ctl(p, "OpponentsOf") || ctl(p, "OthersThan");
        match () {
            () if creature(p) => cr = true,
            () if ctl(p, "One") && w == Whose::Any => w = Whose::Yours,
            () if theirs && w == Whose::Any => w = Whose::Theirs,
            () if other(p) => others = true,
            () if under(p) => {}
            () => return None,
        }
    }
    match (cr, w, others) {
        (true, Whose::Yours, true) => Some(Whose::OtherYours),
        (true, w, false) => Some(w),
        _ => None,
    }
}

/// The changes of one effect: a fixed pump and quiet keywords (never defender), haste among them.
pub fn changes(cs: &[Value]) -> Option<((i64, i64), Vec<String>)> {
    let (mut pump, mut kws) = ((0, 0), Vec::new());
    for c in cs {
        let a = c.get("args")?;
        match str_at(c, &["kind"])? {
            "Pump" if pump == (0, 0) => {
                let n = |k: &str| {
                    int_at(a, &[k, "args"]).filter(|_| str_at(a, &[k, "kind"]) == Some("Constant"))
                };
                pump = (n("power")?, n("toughness")?);
            }
            "GrantKeyword" if a.get("args").is_none() => {
                let w = layer_card::word(str_at(a, &["kind"])?)?;
                (w != "defender" && !kws.contains(&w)).then_some(())?;
                kws.push(w);
            }
            _ => return None,
        }
    }
    (kws.iter().any(|k| k == "haste") && SIZE.1 + pump.1 > 0).then_some((pump, kws))
}

/// The one effect operation of instruction `ins`, with its kind.
fn op<'a>(ins: &'a Value, kind: &str) -> Option<&'a Value> {
    (str_at(ins, &["kind"]) == Some("Effect")).then_some(())?;
    let o = at(ins, &["args", "operation"])?;
    (str_at(o, &["kind"]) == Some(kind)).then(|| o.get("args"))?
}

/// The first target of the ability, as an object reference.
fn target0(v: &Value) -> bool {
    str_at(v, &["kind"]) == Some("One")
        && str_at(v, &["args", "kind"]) == Some("Target")
        && int_at(v, &["args", "args", "index"]) == Some(0)
        && int_at(v, &["args", "args", "slot"]) == Some(0)
}

/// An effect on the target until end of turn, its changes as given.
fn on_target(a: &Value) -> Option<&[Value]> {
    let ok = at(a, &["affected", "Objects"]).is_some_and(target0)
        && a.get("duration").and_then(Value::str) == Some("EndOfTurn")
        && str_at(a, &["source", "kind"]) == Some("Source");
    ok.then(|| arr_at(a, &["changes"]))?
}

/// What a target grant's body does: whether it steals, whether it untaps, its pump and keywords.
type Body = (bool, bool, (i64, i64), Vec<String>);

/// The body of a target grant: maybe a control change of the target until end of turn and its
/// untap, then one effect of [`changes`]. Returns whether it steals, whether it untaps, and the
/// changes.
fn body(b: &Value) -> Option<Body> {
    let ins = arr_at(b, &["instructions"])?;
    let (last, head) = ins.split_last()?;
    let (pump, kws) = changes(on_target(op(last, "CreateContinuousEffect")?)?)?;
    let take = |i: &Value| {
        let cs = op(i, "CreateContinuousEffect").and_then(on_target)?;
        let [c] = cs else { return None };
        is(c, "SetController", "AbilityController").then_some(())
    };
    let untap = |i: &Value| {
        let a = op(i, "SetTapped")?;
        (a.get("objects").is_some_and(target0) && a.get("tapped") == Some(&Value::Bool(false)))
            .then_some(())
    };
    match head {
        [] => Some((false, false, pump, kws)),
        [t] => take(t).map(|()| (true, false, pump, kws)),
        [t, u] => take(t).and(untap(u)).map(|()| (true, true, pump, kws)),
        _ => None,
    }
}

/// One target creature on the battlefield, chosen by the ability's controller.
fn one_target(v: &Value) -> Option<Whose> {
    (at(v, &["announcement", "modes"]).is_some_and(Value::is_null)).then_some(())?;
    let [t] = arr_at(v, &["announcement", "targets"])? else {
        return None;
    };
    let plain = ["chooser", "distribute", "players"]
        .iter()
        .all(|k| t.get(k).is_some_and(Value::is_null))
        && arr_at(t, &["constraints"]).is_some_and(<[_]>::is_empty)
        && int_at(t, &["count", "Exactly", "args"]) == Some(1)
        && str_at(t, &["count", "Exactly", "kind"]) == Some("Constant")
        && str_at(t, &["kind", "Object", "kind"]) == Some("Permanent")
        && arr_at(t, &["kind", "Object", "zones"])
            .is_some_and(|z| z.len() == 1 && z[0].str() == Some("Battlefield"));
    plain.then(|| whose(t.get("filter")?))?
}

/// A grant of ability `a` of a card that is a spell (`spell`) or a permanent.
fn acting(a: &Ab, spell: bool) -> Option<Grant> {
    let v = &a.value;
    let grant = |kind, mana, whose, (steal, untap, pump, keywords): Body| {
        // A steal may take any creature, or another player's; a plain grant is aimed at no
        // creature of another player's.
        let fits = if steal {
            matches!(whose, Whose::Any | Whose::Theirs)
        } else {
            whose != Whose::Theirs
        };
        fits.then_some(Grant {
            kind,
            mana,
            whose,
            steal,
            untap,
            pump,
            keywords,
        })
    };
    match a.kind.as_str() {
        "Spell" if spell => grant(
            Kind::Spell,
            Vec::new(),
            one_target(v)?,
            body(v.get("body")?)?,
        ),
        "Activated" if !spell => {
            let free = |k: &str| at(v, &["limits", k]).is_some_and(Value::is_null);
            (free("condition") && free("activators") && free("keyword")).then_some(())?;
            let mut mana = Vec::new();
            for p in arr_at(v, &["cost", "parts"])? {
                if p.str() != Some("TapSymbol") {
                    mana.extend(p.get("Mana")?.arr()?.iter().map(sym));
                }
            }
            grant(Kind::Activated, mana, one_target(v)?, body(v.get("body")?)?)
        }
        "Static" if !spell && str_at(v, &["kind"]) == Some("Ordinary") => {
            let z = at(v, &["affected", "Objects"])?;
            let ok = str_at(z, &["kind"]) == Some("Zone")
                && str_at(z, &["args", "kind"]) == Some("Permanent")
                && str_at(z, &["args", "scope", "Shared"]) == Some("Battlefield");
            let w = ok.then(|| whose(at(z, &["args", "filter"])?))??;
            let (pump, kws) = changes(arr_at(v, &["changes"])?)?;
            grant(Kind::Static, Vec::new(), w, (false, false, pump, kws))
        }
        _ => None,
    }
}

/// An ability that does nothing in a case: a quiet keyword, a way to cast the card, an activated
/// ability nobody activates, a trigger on the card's own entering (a case puts a permanent subject
/// onto the battlefield in its setup), or a spell's own colour (`spell`). A trigger on a step or an
/// attack could act as a case passes the turn.
fn idle(a: &Ab, spell: bool) -> bool {
    let own_entry = a.kind == "Triggered"
        && a.value.get("event").and_then(token_zone::event) == Some(token_zone::Shape::Enters);
    let colour = spell
        && a.kind == "Static"
        && at(&a.value, &["kind", "CharacteristicDefining"]).is_some()
        && arr_at(&a.value, &["changes"])
            .is_some_and(|cs| cs.iter().all(|c| str_at(c, &["kind"]) == Some("Colors")));
    a.kind == "Activated"
        || a.kind == "Casting"
        || own_entry
        || colour
        || (a.kind != "Triggered" && token_zone::idle(a))
}

/// The subject a face is, if any: an instant or sorcery whose one spell ability grants, or a
/// permanent (no planeswalker, no Aura or Equipment) whose one activated ability or static does,
/// everything else [`idle`] (and no other activated ability beside an activated grant).
pub fn subject(f: &Face) -> Option<Grant> {
    let spell = f.types == ["Instant"] || f.types == ["Sorcery"];
    let attached = f.subtypes.iter().any(|s| s == "Equipment" || s == "Aura");
    if !spell && (!perm(f) || f.is("Planeswalker") || attached) {
        return None;
    }
    let mut found: Option<Grant> = None;
    for a in &f.abilities {
        match acting(a, spell) {
            Some(g) if found.is_none() => found = Some(g),
            None if idle(a, spell) => {}
            _ => return None,
        }
    }
    let mut g = found?;
    if spell {
        g.mana = f.cost.clone();
    }
    let acts = f.abilities.iter().filter(|a| a.kind == "Activated").count();
    (plain_syms(&g.mana, false) && (g.kind != Kind::Activated || acts == 1)).then_some(g)
}

fn class(f: &Face) -> String {
    subject(f).map_or_else(String::new, |g| {
        let pump = g.pump != (0, 0);
        let more = g.keywords.len() > 1;
        format!(
            "{:?}/{:?}/{}/{}/{}",
            g.kind, g.whose, g.steal as u8, pump as u8, more as u8
        )
    })
}

/// The facts of creature `h` with the grant `g` on it (`on`) or not: each keyword and its size.
fn granted(h: &str, g: &Grant, on: bool) -> Vec<String> {
    let (p, t) = if on {
        (SIZE.0 + g.pump.0, SIZE.1 + g.pump.1)
    } else {
        SIZE
    };
    let word = if on { "has-keyword" } else { "not-keyword" };
    let mut s: Vec<String> = g
        .keywords
        .iter()
        .map(|k| format!("{word} {h} {k}"))
        .collect();
    s.push(format!("stats {h} {p} {t}"));
    s
}

/// How a form starts: the setup lines it adds, its action, the facts before the grant's own,
/// whether `@t` ends up with the grant, and its cites.
struct Start {
    setup: String,
    act: String,
    first: Vec<String>,
    t_on: bool,
    cites: &'static str,
}

/// The start of form `f` for grant `g`: `c` acts, `s` is the other seat.
fn start(f: &str, g: &Grant, c: usize, s: usize, steal_mana: &str) -> Start {
    let mana = expand::mana(&g.mana, 0).unwrap_or_default();
    let (zone, verb) = if g.kind == Kind::Spell {
        ("hand", "cast")
    } else {
        ("battlefield", "activate")
    };
    let pay = |m: &str| {
        if m.is_empty() {
            String::new()
        } else {
            format!("\nmana p{c} {m}")
        }
    };
    let subject = format!("\ncard p{c} {zone} \"Subject\" as @s");
    let placed = format!("\ncard p{c} battlefield \"Subject\" as @s");
    let new_t = format!("\ncard p{c} battlefield \"Plain Creature\" sick as @t");
    let resolve = |who: &str| format!("p{c} {who} target @t\np{c} pass-to p{c} empty");
    let taken = vec![format!("controller @t p{c}")];
    let (setup, act, first, t_on, cites) = match f {
        "own" => (
            format!("{subject}{new_t}{}", pay(&mana)),
            resolve(&format!("{verb} @s")),
            Vec::new(),
            true,
            "702.10b 302.6 611.2a 613.1f 514.2",
        ),
        "steal" if g.steal => {
            let tapped = if g.untap { " tapped" } else { "" };
            let mut first = taken;
            if g.untap {
                first.push("untapped @t".into());
            }
            (
                format!(
                    "{subject}\ncard p{s} battlefield \"Plain Creature\"{tapped} as @t{}",
                    pay(&mana)
                ),
                resolve(&format!("{verb} @s")),
                first,
                true,
                "702.10b 302.6 613.1b 611.2a 613.1f 514.2",
            )
        }
        "steal" => (
            format!(
                "{placed}\ncard p{c} hand \"Steal\" as @a\ncard p{s} battlefield \"Plain Creature\" as @t{}",
                pay(steal_mana)
            ),
            resolve("cast @a"),
            taken,
            true,
            "702.10b 302.6 613.1b 611.3a 613.1f",
        ),
        "enter" => (
            format!("{placed}\ncard p{c} hand \"Plain Creature\" as @t"),
            format!("p{c} op MOVE @t battlefield"),
            Vec::new(),
            true,
            "702.10b 302.6 611.3a 613.1f",
        ),
        _ => (
            format!("{placed}{new_t}"),
            format!("p{c} op EXILE @s"),
            Vec::new(),
            false,
            "702.10b 302.6 611.3a 613.1f",
        ),
    };
    Start {
        setup,
        act,
        first,
        t_on,
        cites,
    }
}

/// A case's form, its seat setup and actions, and its facts; `c` acts, `s` is the other seat and
/// `next` the seat after `c`. `@v` is `c`'s creature held since the turn began, `@n` one that
/// entered this turn; `@t` the creature the grant is shown on.
fn form(
    f: &str,
    g: &Grant,
    c: usize,
    s: usize,
    steal_mana: &str,
) -> (String, String, &'static str) {
    let next = c % 4 + 1;
    let st = start(f, g, c, s, steal_mana);
    let setup = format!(
        "card p{c} battlefield \"Plain Creature\" as @v\ncard p{c} battlefield \"Plain Creature\" sick as @n{}",
        st.setup
    );
    // Only a static reaches `@n`, and only while its source stays.
    let n_haste = g.kind == Kind::Static && f != "leave";
    let has = |b: bool| if b { "has-keyword" } else { "not-keyword" };
    let word = |b: bool| if b { "offered" } else { "not-offered" };
    let mut facts = st.first;
    facts.extend(granted("@t", g, st.t_on));
    facts.push(format!("{} @n haste", has(n_haste)));
    let mut body = String::new();
    if f == "leave" {
        let before = granted("@t", g, true).join("\n");
        body.push_str(&format!("[expect]\n{before}\nhas-keyword @n haste\n\n"));
    }
    body.push_str(&format!(
        "[actions]\n{}\n\n[expect]\n{}\n\n[actions]\np{c} pass-to p{c} begin-combat\n{}\n\n[expect]\ndecision p{c} attackers attackers\n{} attack @t p{s}\noffered attack @v p{s}\n{} attack @n p{s}",
        st.act,
        facts.join("\n"),
        pass_round(c),
        word(st.t_on),
        word(n_haste),
    ));
    // An effect until end of turn ends in the cleanup step, and a stolen creature goes back.
    if g.kind != Kind::Static {
        let mut after = Vec::new();
        if g.steal {
            after.push(format!("controller @t p{s}"));
        }
        after.extend(granted("@t", g, false));
        body.push_str(&format!(
            "\n\n[actions]\np{c} attack done\np{c} pass-to p{next} main1\n\n[expect]\n{}",
            after.join("\n")
        ));
    }
    (setup, body, st.cites)
}

/// The forms a subject plays: a target grant on its controller's new creature, a steal on another
/// seat's creature, and a static's reach over an arrival, a creature taken and its own leaving.
fn forms(g: &Grant) -> &'static [&'static str] {
    match (g.kind, g.steal) {
        (Kind::Static, _) => &["enter", "steal", "leave"],
        (_, true) => &["steal"],
        (_, false) => &["own"],
    }
}

/// The template's cases: per kept card, each of its kind's forms.
pub fn expand_haste_grant(corpus: &Corpus) -> Expansion {
    let (Some(plain), Some(steal)) = (corpus.by_id(PLAIN), corpus.by_id(STEAL)) else {
        return Expansion::default();
    };
    let Some(steal_mana) = expand::mana(&steal.cost, 0) else {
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
        let Some(g) = subject(f) else { continue };
        if expand::mana(&g.mana, 0).is_none() {
            continue;
        }
        for &form_name in forms(&g) {
            let (c, s) = expand::seats(cases.len());
            let (setup, body, cites) = form(form_name, &g, c, s, &steal_mana);
            let b = Bindings::from([
                ("name", case_name(NAME, f, form_name)),
                ("cites", cites.into()),
                ("rule", cites.split(' ').next().unwrap_or_default().into()),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("steal", steal.oracle_id.clone()),
                ("setup", setup),
                ("libs", LIBS.into()),
                ("c", c.to_string()),
                ("body", body),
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
