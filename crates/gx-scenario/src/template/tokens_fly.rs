//! Template `tokens-fly`: tokens with flying, played with real cards (#6485).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a printed card whose one acting ability makes a fixed number of creature
//! tokens of one fixed recipe with flying for its controller: an instant or sorcery, an activated
//! ability that costs mana and maybe a tap, or a trigger on its own entering or death. The rules,
//! paraphrased: the effect that makes a token says what the token is, its keyword abilities
//! among the rest (CR 111.1, 111.3); a creature with flying is blocked only by creatures with
//! flying or reach (702.9b, 702.17b), and blocks any attacker it may (509.1a, 509.1b); a creature
//! attacks only once its controller has held it since their turn began (302.6, 508.1a). Every
//! expected fact comes from the printed record and these rules, never from the engine.

use super::block::may_block;
use super::expand::{self, Bindings, LIBS};
use super::face::{Ab, Corpus, Face, Sym, arr_at, at, int_at, plain_syms, str_at, sym};
use super::token_zone::{self, Shape};
use super::two::{perm, plain_ann};
use super::{Case, Expansion, case_name, pass_round};
use gx_front::json::Value;

const TPL: &str = include_str!("../../templates/tokens-fly.tpl");
const NAME: &str = "tokens-fly";
/// A real vanilla creature card: a creature with neither flying nor reach.
const PLAIN: &str = "009a8e38-74d0-4b4a-b8ca-62c9f3183531";
/// The keywords a token may have: flying, and those that change no block either way.
const KW: &[&str] = &[
    "Flying",
    "Vigilance",
    "Haste",
    "Lifelink",
    "Deathtouch",
    "FirstStrike",
    "DoubleStrike",
    "Trample",
    "Hexproof",
    "Indestructible",
];

/// How the subject makes its tokens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// An instant or sorcery, cast.
    Spell,
    /// A permanent's ability, activated.
    Activated,
    /// A permanent's trigger on its own entering, put onto the battlefield from a hand.
    Enters,
    /// A creature's trigger on its own death, destroyed.
    Dies,
}

/// A subject: how it acts, the mana it costs, how many tokens it makes, and the token as a face.
#[derive(Clone, Debug)]
pub struct Maker {
    pub kind: Kind,
    pub mana: Vec<Sym>,
    pub count: i64,
    pub token: Face,
}

fn letter(c: &Value) -> Option<char> {
    let i = ["White", "Blue", "Black", "Red", "Green"]
        .iter()
        .position(|n| c.str() == Some(n))?;
    Some(['W', 'U', 'B', 'R', 'G'][i])
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v?.arr()?
        .iter()
        .map(|s| s.str().map(String::from))
        .collect()
}

/// The tokens one instruction makes: its controller gets `count` creature tokens of one defined
/// recipe with flying, a fixed size and only [`KW`] keywords, entering untapped with nothing else.
pub fn made(body: Option<&Value>) -> Option<(i64, Face)> {
    let [ins] = arr_at(body?, &["instructions"])? else {
        return None;
    };
    let op =
        at(ins, &["args", "operation"]).filter(|o| str_at(o, &["kind"]) == Some("CreateTokens"))?;
    let x = op.get("args")?;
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
        .filter(|_| str_at(t, &["amount", "kind"]) == Some("Constant"))?;
    let r = at(t, &["recipe", "Defined"])?;
    let off = |k: &str| r.get(k) == Some(&Value::Bool(false));
    let plain = off("chosen_color")
        && off("chosen_creature_type")
        && r.get("abilities_of").is_some_and(Value::is_null);
    let keywords: Vec<String> = (arr_at(r, &["abilities"])?.iter())
        .map(|a| {
            (str_at(a, &["kind"]) == Some("Keyword"))
                .then(|| str_at(a, &["args", "kind"]))?
                .map(String::from)
        })
        .collect::<Option<_>>()?;
    let pt: Vec<i64> = (arr_at(r, &["power_toughness"])?.iter())
        .map(|v| (str_at(v, &["kind"]) == Some("Constant")).then(|| v.get("args")?.int())?)
        .collect::<Option<_>>()?;
    let mut colours: Vec<char> = arr_at(r, &["colors"])?
        .iter()
        .map(letter)
        .collect::<Option<_>>()?;
    colours.sort_unstable();
    let token = Face {
        oracle_id: String::new(),
        types: strings(r.get("card_types"))?,
        supertypes: strings(r.get("supertypes"))?,
        subtypes: strings(r.get("subtypes"))?,
        size: Some((*pt.first()?, *pt.get(1)?)),
        colours,
        keywords,
        ..Face::default()
    };
    let ok = plain
        && (1..=4).contains(&count)
        && token.is("Creature")
        && token.supertypes.is_empty()
        && token.has_keyword("Flying")
        && token.keywords.iter().all(|k| KW.contains(&k.as_str()));
    ok.then_some((count, token))
}

/// An activated ability whose costs are mana and maybe a tap, with no target, condition or
/// activator rule, that makes the tokens.
fn activated(v: &Value, made: Made) -> Option<(Vec<Sym>, i64, Face)> {
    let free = |k: &str| at(v, &["limits", k]).is_some_and(Value::is_null);
    (plain_ann(v) && free("condition") && free("activators")).then_some(())?;
    let mut mana = Vec::new();
    for p in arr_at(v, &["cost", "parts"])? {
        if p.str() != Some("TapSymbol") {
            mana.extend(p.get("Mana")?.arr()?.iter().map(sym));
        }
    }
    let (n, t) = made(v.get("body"))?;
    Some((mana, n, t))
}

/// What ability `a` of face `f` makes, when it makes the tokens: a spell's ability (`spell`), an
/// activation, or a trigger on the card's own entering or a creature's own death.
fn acting(f: &Face, a: &Ab, spell: bool, made: Made) -> Option<(Kind, Vec<Sym>, i64, Face)> {
    let v = &a.value;
    let shape = (a.kind == "Triggered" && v.get("intervening_if").is_some_and(Value::is_null))
        .then(|| token_zone::event(v.get("event")?))
        .flatten();
    let kind = match (a.kind.as_str(), shape) {
        ("Spell", _) if spell => Kind::Spell,
        ("Activated", _) if !spell => {
            let (mana, n, t) = activated(v, made)?;
            return Some((Kind::Activated, mana, n, t));
        }
        ("Triggered", Some(Shape::Enters)) if !spell => Kind::Enters,
        ("Triggered", Some(Shape::Dies)) if f.is("Creature") => Kind::Dies,
        _ => return None,
    };
    let mana = if spell { f.cost.clone() } else { Vec::new() };
    let (n, t) = made(v.get("body").filter(|_| plain_ann(v)))?;
    Some((kind, mana, n, t))
}

/// An ability that does nothing in a case: a quiet keyword, a way to cast the card, or an
/// activated ability nobody activates. A trigger could act as a case passes turns.
fn idle(a: &Ab) -> bool {
    a.kind == "Activated" || a.kind == "Casting" || (a.kind != "Triggered" && token_zone::idle(a))
}

/// The subject a face is, if any: an instant or sorcery whose one spell ability makes the
/// tokens, or a permanent (no planeswalker) whose one acting ability does, everything else
/// [`idle`] (and no other activated ability beside an activated maker).
pub fn maker(f: &Face) -> Option<Maker> {
    maker_of(f, made)
}

/// What an instruction body makes: a count of tokens and the token as a face ([`made`]).
pub type Made = fn(Option<&Value>) -> Option<(i64, Face)>;

/// The subject a face is, as [`maker`] reads it, for the tokens `made` reads.
pub fn maker_of(f: &Face, made: Made) -> Option<Maker> {
    let spell = f.types == ["Instant"] || f.types == ["Sorcery"];
    if !spell && (!perm(f) || f.is("Planeswalker")) {
        return None;
    }
    let mut found = None;
    for a in &f.abilities {
        match acting(f, a, spell, made) {
            Some(x) if found.is_none() => found = Some(x),
            None if idle(a) => {}
            _ => return None,
        }
    }
    let (kind, mana, count, token) = found?;
    let acts = f.abilities.iter().filter(|a| a.kind == "Activated").count();
    (plain_syms(&mana, false) && (kind != Kind::Activated || acts == 1)).then_some(Maker {
        kind,
        mana,
        count,
        token,
    })
}

fn class(f: &Face) -> String {
    maker(f).map_or_else(String::new, |m| {
        let (more, art) = (m.token.keywords.len() > 1, m.token.is("Artifact"));
        format!(
            "{:?}/{}/{}/{}",
            m.kind,
            m.count.min(2),
            more as u8,
            art as u8
        )
    })
}

/// What the tokens are once made: each one, its size, flying, type, subtypes and colours, and
/// no other seat holds a token (CR 111.1, 111.3).
fn made_facts(c: usize, m: &Maker) -> String {
    let t = &m.token;
    let (p, tough) = t.size.unwrap_or_default();
    let mut s: Vec<String> = (1..=4)
        .map(|q| format!("tokens p{q} {} creature", if q == c { m.count } else { 0 }))
        .collect();
    for k in 1..=m.count {
        s.push(format!("zone @k{k} battlefield\nstats @k{k} {p} {tough}"));
        s.push(format!("has-keyword @k{k} flying\nhas-type @k{k} creature"));
        s.extend(t.subtypes.iter().map(|x| format!("subtype @k{k} {x}")));
        s.push(if t.colours.is_empty() {
            format!("colourless @k{k}")
        } else {
            let cs: Vec<String> = t.colours.iter().map(char::to_string).collect();
            format!("colour @k{k} {}", cs.join(" "))
        });
    }
    if matches!(m.kind, Kind::Spell | Kind::Dies) {
        s.push("zone @s graveyard".into());
    }
    s.join("\n")
}

fn word(b: bool) -> &'static str {
    if b { "offered" } else { "not-offered" }
}

/// The case after the tokens are made, in form `attack` or `block`, for maker seat `c` and
/// opponent `s`. `block`: on `s`'s turn its flier and its plain creature attack `c`, and the
/// token may block either while `c`'s plain creature may block only the plain one. `attack`:
/// `s` holds a plain creature, a flier and a reacher and declares no attack; on `c`'s next turn
/// the token may attack, and only the flier and the reacher may block it.
fn combat(attack: bool, c: usize, s: usize, m: &Maker, cards: &[&Face; 3]) -> (String, String) {
    let [plain, flyer, reacher] = *cards;
    let t = &m.token;
    if !attack {
        let setup = format!(
            "card p{c} battlefield \"Plain Creature\" as @g\ncard p{s} battlefield \"Flyer\" as @fa\ncard p{s} battlefield \"Plain Creature\" as @ga"
        );
        let facts = [
            ("@k1", t, "@fa", flyer),
            ("@k1", t, "@ga", plain),
            ("@g", plain, "@fa", flyer),
            ("@g", plain, "@ga", plain),
        ]
        .map(|(b, bf, a, af)| format!("{} block {b} {a}", word(may_block(af, bf))));
        let body = format!(
            "[actions]\np{c} pass-to p{s} begin-combat\n{}\np{s} attack @fa p{c}\np{s} attack @ga p{c}\n{}\n\n[expect]\ndecision p{c} blockers\n{}",
            pass_round(s),
            pass_round(s),
            facts.join("\n")
        );
        return (setup, body);
    }
    let setup = format!(
        "card p{s} battlefield \"Plain Creature\" as @sg\ncard p{s} battlefield \"Flyer\" as @sf\ncard p{s} battlefield \"Reacher\" as @sr"
    );
    // Attackers are offered in slot order, so after the first token only a later token is.
    let done = if m.count > 1 {
        format!("\np{c} attack done")
    } else {
        String::new()
    };
    let facts = [("@sg", plain), ("@sf", flyer), ("@sr", reacher)]
        .map(|(b, bf)| format!("{} block {b} @k1", word(may_block(t, bf))));
    let body = format!(
        "[actions]\np{c} pass-to p{s} begin-combat\n{}\np{s} attack done\np{s} pass-to p{c} begin-combat\n{}\n\n[expect]\ndecision p{c} attackers attackers\noffered attack @k1 p{s}\n\n[actions]\np{c} attack @k1 p{s}{done}\n{}\n\n[expect]\ndecision p{s} blockers\n{}",
        pass_round(s),
        pass_round(c),
        pass_round(c),
        facts.join("\n")
    );
    (setup, body)
}

/// The template's cases: per kept card, the token as a blocker and as an attacker.
pub fn expand_tokens_fly(corpus: &Corpus) -> Expansion {
    let only = |kw: &'static str| {
        move |f: &Face| {
            f.types == ["Creature"] && f.keywords == [kw] && f.only_keywords() && f.size.is_some()
        }
    };
    let fixed = (
        corpus.by_id(PLAIN),
        corpus.first(only("Flying")),
        corpus.first(only("Reach")),
    );
    let (Some(plain), Some(flyer), Some(reacher)) = fixed else {
        return Expansion::default();
    };
    let want = (corpus.faces.iter()).filter(|f| maker(f).is_some());
    let p = expand::pick(
        want,
        class,
        |f| corpus.supported(&f.oracle_id),
        expand::PER_CLASS,
        expand::CAP,
    );
    let mut cases = Vec::new();
    for f in &p.faces {
        let Some(m) = maker(f) else { continue };
        let Some(cm) = expand::mana(&m.mana, 0) else {
            continue;
        };
        for (form, attack) in [("block", false), ("attack", true)] {
            let (c, s) = expand::seats(cases.len());
            let (more, body) = combat(attack, c, s, &m, &[plain, flyer, reacher]);
            let (zone, act) = match m.kind {
                Kind::Spell => ("hand", format!("p{c} cast @s")),
                Kind::Activated => ("battlefield", format!("p{c} activate @s")),
                Kind::Enters => ("hand", format!("p{c} op MOVE @s battlefield")),
                Kind::Dies => ("battlefield", format!("p{c} op DESTROY @s")),
            };
            let size = m
                .token
                .size
                .map(|(p, t)| format!("{p}/{t}"))
                .unwrap_or_default();
            let mut setup = format!("card p{c} {zone} \"Subject\" as @s");
            if !cm.is_empty() {
                setup.push_str(&format!("\nmana p{c} {cm}"));
            }
            for k in 1..=m.count {
                setup.push_str(&format!("\nawait @k{k} \"{size}\""));
            }
            let cites = if attack {
                "702.9b 702.17b 111.1 111.3 302.6 508.1a 509.1b"
            } else {
                "702.9b 111.1 111.3 509.1a 509.1b"
            };
            let b = Bindings::from([
                ("name", case_name(NAME, f, form)),
                ("cites", cites.into()),
                ("id", f.oracle_id.clone()),
                ("plain", plain.oracle_id.clone()),
                ("flyer", flyer.oracle_id.clone()),
                ("reacher", reacher.oracle_id.clone()),
                ("setup", format!("{setup}\n{more}")),
                ("libs", LIBS.into()),
                ("c", c.to_string()),
                ("act", act),
                ("made", made_facts(c, &m)),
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
