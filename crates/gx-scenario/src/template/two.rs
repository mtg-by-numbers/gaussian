//! Two pilot templates: `borrowed-permanent` and `that-player`.
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".

use super::expand::{self, Bindings};
use super::face::{self, Corpus, Face, Sym, arr_at, at, int_at, str_at};
use super::{Expansion, pass_round};
use gx_front::json::Value;

const BORROW_TPL: &str = include_str!("../../templates/borrowed-permanent.tpl");
const PLAYER_TPL: &str = include_str!("../../templates/that-player.tpl");
const STEAL: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
const GRAB: &str = "634d6357-af76-4e25-8c63-81522bc726f5";
const KILL: &str = "4c054431-3667-4e28-9d68-03b43447c35b";

#[derive(Clone, Copy)]
pub(super) enum Eff {
    Gain(i64),
    Lose(i64),
    Draw(i64),
}

enum Borrow {
    Blitz(Vec<Sym>),
    SacSelf(Vec<Sym>, Eff),
    Dies(Eff),
}

#[derive(Clone, Copy)]
enum Ev {
    Upkeep,
    DrawStep,
    CastWhite,
    DiesCr,
}

fn only_ab<'a>(f: &'a Face, k: &str, kws: bool) -> Option<&'a Value> {
    if kws
        && f.abilities
            .iter()
            .any(|a| a.kind != "Keyword" && a.kind != k)
    {
        return None;
    }
    let xs: Vec<_> = f.abilities.iter().filter(|a| a.kind == k).collect();
    (xs.len() == 1).then(|| &xs[0].value)
}

pub(super) fn perm(f: &Face) -> bool {
    let any = |s: &str| s.split(' ').any(|t| f.is(t));
    any("Artifact Creature Enchantment Planeswalker")
        && !any("Land Instant Sorcery Battle")
        && !f.subtypes.iter().any(|s| s == "Aura")
}

pub(super) fn plain_ann(v: &Value) -> bool {
    at(v, &["announcement", "modes"]).is_some_and(Value::is_null)
        && arr_at(v, &["announcement", "targets"]).is_some_and(<[_]>::is_empty)
}

fn who_ok(v: Option<&Value>, that: bool) -> bool {
    let Some(v) = v.filter(|v| str_at(v, &["kind"]) == Some("One")) else {
        return false;
    };
    let (ak, aak) = (
        str_at(v, &["args", "kind"]),
        str_at(v, &["args", "args", "kind"]),
    );
    (!that && ak == Some("AbilityController"))
        || (that
            && (ak == Some("EventSubject")
                || (ak == Some("ControllerOf") && aak == Some("EventSubject"))))
}

pub(super) fn single_effect(body: Option<&Value>, that: bool, dmg: bool) -> Option<Eff> {
    let [ins] = arr_at(body?, &["instructions"])? else {
        return None;
    };
    let op =
        (str_at(ins, &["kind"]) == Some("Effect")).then(|| at(ins, &["args", "operation"]))??;
    let a = op.get("args")?;
    let n = int_at(a, &["amount", "args"])
        .filter(|&n| n > 0 && str_at(a, &["amount", "kind"]) == Some("Constant"))?;
    let pl = who_ok(a.get("players"), that);
    let dmg_ok = dmg
        && arr_at(a, &["additional"]).is_some_and(<[_]>::is_empty)
        && a.get("rider").is_some_and(Value::is_null)
        && str_at(a, &["recipients", "kind"]) == Some("Players")
        && who_ok(at(a, &["recipients", "args"]), that);
    match str_at(op, &["kind"])? {
        "GainLife" if pl => Some(Eff::Gain(n)),
        "LoseLife" if pl => Some(Eff::Lose(n)),
        "Draw" if pl => Some(Eff::Draw(n)),
        "DealDamage" if dmg_ok => Some(Eff::Lose(n)),
        _ => None,
    }
}

fn tgt_cr(f: &Face) -> bool {
    let bar = "Hexproof Shroud Protection Ward";
    f.is("Creature") && perm(f) && bar.split(' ').all(|k| !f.has_keyword(k))
}

fn blitz_cost(f: &Face) -> Option<Vec<Sym>> {
    if !tgt_cr(f) {
        return None;
    }
    let m = f
        .abilities
        .iter()
        .find(|a| a.kind == "Mechanic" && str_at(&a.value, &["mechanic"]) == Some("Blitz"))?;
    let bad = |a: &face::Ab| {
        a.kind == "Triggered"
            && str_at(&a.value, &["event", "ZoneChange", "to"]) == Some("Battlefield")
            && !plain_ann(&a.value)
    };
    if f.abilities.iter().any(bad) {
        return None;
    }
    let [part] = arr_at(&m.value, &["cost", "parts"])? else {
        return None;
    };
    let syms: Vec<Sym> = arr_at(part, &["Mana"])?.iter().map(face::sym).collect();
    (!syms.is_empty() && face::plain_syms(&syms, false)).then_some(syms)
}

fn sac_self(f: &Face) -> Option<(Vec<Sym>, Eff)> {
    let act = tgt_cr(f).then(|| only_ab(f, "Activated", true))??;
    let ok = plain_ann(act)
        && at(act, &["limits", "condition"]).is_some_and(Value::is_null)
        && at(act, &["limits", "activators"]).is_some_and(Value::is_null);
    let (mut syms, mut sac) = (Vec::new(), false);
    for p in ok.then(|| arr_at(act, &["cost", "parts"]))?? {
        if p.str() == Some("TapSymbol") {
            continue;
        } else if let Some(ms) = arr_at(p, &["Mana"]) {
            syms.extend(ms.iter().map(face::sym));
        } else if str_at(p, &["Sacrifice", "objects", "kind"]) == Some("One")
            && str_at(p, &["Sacrifice", "objects", "args", "kind"]) == Some("Source")
        {
            sac = true;
        } else {
            return None;
        }
    }
    let eff = (sac && face::plain_syms(&syms, false))
        .then(|| single_effect(act.get("body"), false, false))??;
    matches!(eff, Eff::Gain(_) | Eff::Draw(_)).then_some((syms, eff))
}

fn dies_you(f: &Face) -> Option<Eff> {
    let ok = tgt_cr(f) && !f.has_keyword("Indestructible");
    let t = ok.then(|| only_ab(f, "Triggered", true))??;
    let zc = (plain_ann(t) && t.get("intervening_if").is_some_and(Value::is_null))
        .then(|| at(t, &["event", "ZoneChange"]))??;
    let same = str_at(zc, &["from"]) == Some("Battlefield")
        && str_at(zc, &["to"]) == Some("Graveyard")
        && str_at(zc, &["objects", "kind"]) == Some("SameObject")
        && str_at(zc, &["objects", "args", "kind"]) == Some("Source");
    let eff = same.then(|| single_effect(t.get("body"), false, false))??;
    matches!(eff, Eff::Gain(_) | Eff::Draw(_)).then_some(eff)
}

fn borrow_spec(f: &Face) -> Option<Borrow> {
    blitz_cost(f)
        .map(Borrow::Blitz)
        .or_else(|| sac_self(f).map(|(s, e)| Borrow::SacSelf(s, e)))
        .or_else(|| dies_you(f).map(Borrow::Dies))
}

pub(super) fn seats_expect(s: usize, eff: Eff, base: i64, ps: &[usize]) -> String {
    let row = |&p: &usize| match eff {
        Eff::Gain(n) => format!("life p{p} {}", if p == s { 20 + n } else { 20 }),
        Eff::Lose(n) => format!("life p{p} {}", if p == s { 20 - n } else { 20 }),
        Eff::Draw(n) => format!("count p{p} hand {}", if p == s { base + n } else { 0 }),
    };
    ps.iter().map(row).collect::<Vec<_>>().join("\n")
}

fn mana2(a: &[Sym], b: &[Sym]) -> Option<String> {
    let syms: Vec<Sym> = a.iter().chain(b).cloned().collect();
    expand::mana(&syms, 0)
}

pub fn expand_borrowed(corpus: &Corpus) -> Expansion {
    let (Some(steal), Some(grab), Some(kill)) =
        (corpus.by_id(STEAL), corpus.by_id(GRAB), corpus.by_id(KILL))
    else {
        return Expansion::default();
    };
    let cls = |f: &Face| match borrow_spec(f) {
        Some(Borrow::Blitz(_)) => format!("b/{}", f.colours.len()),
        Some(Borrow::SacSelf(ms, e)) => format!(
            "s{}/{}",
            matches!(e, Eff::Draw(_)) as u8,
            !ms.is_empty() as u8
        ),
        Some(Borrow::Dies(e)) => format!("d{}", matches!(e, Eff::Draw(_)) as u8),
        None => String::new(),
    };
    let ok = |f: &Face| borrow_spec(f).is_some();
    expand::each(
        corpus,
        "borrowed-permanent",
        BORROW_TPL,
        ok,
        cls,
        |c, s, f| {
            let (st, a, exp) = match borrow_spec(f)? {
                Borrow::Blitz(syms) => {
                    // Pay both costs so the alternative-cost choice is always posed.
                    let (bm, gm, ps) = (
                        mana2(&f.cost, &syms)?,
                        expand::mana(&grab.cost, 0)?,
                        pass_round(c),
                    );
                    let to_s: Vec<_> = (0..4)
                        .map(|k| (c - 1 + k) % 4 + 1)
                        .take_while(|&p| p != s)
                        .map(|p| format!("p{p} pass"))
                        .collect();
                    let st = format!(
                        "card p{c} hand \"Subject\" as @a\ncard p{s} hand \"Grab\" as @grab\nmana p{c} {bm}\nmana p{s} {gm}"
                    );
                    let a = format!(
                        "p{c} cast @a\np{c} choose yes\np{c} pass-to p{c} empty\n{}\np{s} cast @grab target @a\np{s} pass-to p{c} empty\np{c} pass-to p{c} begin-combat\n{ps}\np{c} pass-to p{c} main2\n{ps}\n{ps}",
                        to_s.join("\n")
                    );
                    (st, a, format!("zone @a battlefield\ncontroller @a p{s}"))
                }
                Borrow::SacSelf(syms, eff) => stolen(c, s, &mana2(&steal.cost, &syms)?, false, eff),
                Borrow::Dies(eff) => stolen(c, s, &mana2(&steal.cost, &kill.cost)?, true, eff),
            };
            Some(Bindings::from([
                ("setup", st),
                ("actions", a),
                ("expect", exp),
            ]))
        },
    )
}

fn stolen(c: usize, s: usize, m: &str, dies: bool, eff: Eff) -> (String, String, String) {
    let e = seats_expect(c, eff, 0, &[c, s]);
    let kc = if dies {
        format!("\ncard p{c} hand \"Kill\" as @kill")
    } else {
        String::new()
    };
    let act = if dies {
        "cast @kill target @a"
    } else {
        "activate @a"
    };
    let cgy = if dies {
        String::new()
    } else {
        format!("\ncount p{c} graveyard 1")
    };
    let st = format!(
        "card p{s} battlefield \"Subject\" as @a\ncard p{c} hand \"Steal\" as @steal{kc}\nmana p{c} {m}"
    );
    let a = format!(
        "p{c} cast @steal target @a\np{c} pass-to p{c} empty\np{c} {act}\np{c} pass-to p{c} empty"
    );
    (
        st,
        a,
        format!("zone @a graveyard\ncount p{s} graveyard 1{cgy}\n{e}"),
    )
}

fn spell_ev(flt: &Value) -> Option<Ev> {
    let k = str_at(flt, &["kind"])?;
    let mv_ok = k == "Property"
        && str_at(flt, &["args", "property"]) == Some("ManaValue")
        && str_at(flt, &["args", "test", "args", "comparison"]) == Some("LessOrEqual")
        && int_at(flt, &["args", "test", "args", "value", "args"]).is_some_and(|n| n >= 2);
    let plain = k == "Any"
        || (k == "CardType" && str_at(flt, &["args"]) == Some("Creature"))
        || (k == "Color" && str_at(flt, &["args"]) == Some("White"))
        || (k == "Not"
            && str_at(flt, &["args", "kind"]) == Some("Color")
            && str_at(flt, &["args", "args"]) == Some("Black"));
    (plain || mv_ok).then_some(Ev::CastWhite)
}

fn dies_cr_ev(zc: &Value) -> Option<Ev> {
    if str_at(zc, &["from"]) != Some("Battlefield") || str_at(zc, &["to"]) != Some("Graveyard") {
        return None;
    }
    let obj = zc.get("objects")?;
    let parts = if str_at(obj, &["kind"]) == Some("AllOf") {
        arr_at(obj, &["args"])?
    } else {
        std::slice::from_ref(obj)
    };
    let mut cr = false;
    for p in parts {
        let ctl = str_at(p, &["args", "kind"]) == Some("OpponentsOf")
            && str_at(p, &["args", "args", "kind"]) == Some("AbilityController");
        match str_at(p, &["kind"])? {
            "CardType" if str_at(p, &["args"]) == Some("Creature") => cr = true,
            "ControlledBy" if ctl => {}
            _ => return None,
        }
    }
    cr.then_some(Ev::DiesCr)
}

fn that_player_spec(f: &Face) -> Option<(Ev, Eff)> {
    let ok = perm(f)
        && !f
            .abilities
            .iter()
            .any(|a| matches!(a.kind.as_str(), "Static" | "Replacement"));
    let t = ok.then(|| only_ab(f, "Triggered", false))??;
    let ok = plain_ann(t) && t.get("intervening_if").is_some_and(Value::is_null);
    let dmg = !"Lifelink Infect Wither"
        .split(' ')
        .any(|k| f.has_keyword(k));
    let eff = ok.then(|| single_effect(t.get("body"), true, dmg))??;
    let ev = t.get("event")?;
    let kind = if let Some(turn) = ev.get("Turn") {
        let ok = matches!(
            str_at(turn, &["players", "kind"]),
            Some("All" | "OpponentsOf" | "OthersThan")
        );
        match ok.then(|| str_at(turn, &["point"]))?? {
            "UpkeepBegins" => Ev::Upkeep,
            "DrawStepBegins" => Ev::DrawStep,
            _ => return None,
        }
    } else if let Some(sp) = ev.get("Spell") {
        let ok = str_at(sp, &["event"]) == Some("Cast")
            && matches!(
                str_at(sp, &["players", "kind"]),
                Some("All" | "OpponentsOf")
            );
        ok.then(|| spell_ev(sp.get("spells")?))??
    } else {
        dies_cr_ev(ev.get("ZoneChange")?)?
    };
    Some((kind, eff))
}

pub fn expand_that_player(corpus: &Corpus) -> Expansion {
    let is_w = |f: &Face| {
        f.types == ["Creature"]
            && f.vanilla()
            && f.colours == ['W']
            && face::plain_syms(&f.cost, false)
            && expand::units(&f.cost, 0) <= 2
    };
    let (Some(white), Some(kill)) = (corpus.first(is_w), corpus.by_id(KILL)) else {
        return Expansion::default();
    };
    let cls = |f: &Face| {
        that_player_spec(f).map_or_else(String::new, |(ev, e)| {
            format!("{}/{}", ev as u8, matches!(e, Eff::Draw(_)) as u8)
        })
    };
    let ok = |f: &Face| that_player_spec(f).is_some();
    expand::each(corpus, "that-player", PLAYER_TPL, ok, cls, |c, s, f| {
        let (ev, eff) = that_player_spec(f)?;
        let (st, turn, step, a, base) = match ev {
            Ev::Upkeep => {
                let p = (s + 2) % 4 + 1;
                (
                    String::new(),
                    p,
                    "end",
                    format!("p{p} pass-to p{s} upkeep\np{s} pass-to p{s} empty"),
                    0,
                )
            }
            Ev::DrawStep => (
                String::new(),
                s,
                "upkeep",
                format!("p{s} pass-to p{s} main1"),
                1,
            ),
            Ev::CastWhite => {
                let m = expand::mana(&white.cost, 0)?;
                (
                    format!("card p{s} hand \"Act\" as @act\nmana p{s} {m}"),
                    s,
                    "main1",
                    format!("p{s} cast @act\np{s} pass-to p{s} empty"),
                    0,
                )
            }
            Ev::DiesCr => {
                let km = expand::mana(&kill.cost, 0)?;
                (
                    format!(
                        "card p{s} battlefield \"Act\" as @act\ncard p{c} hand \"Kill\" as @kill\nmana p{c} {km}"
                    ),
                    c,
                    "main1",
                    format!("p{c} cast @kill target @act\np{c} pass-to p{c} empty"),
                    0,
                )
            }
        };
        let exp = seats_expect(s, eff, base, &[1, 2, 3, 4]);
        Some(Bindings::from([
            ("act", white.oracle_id.clone()),
            ("setup", st),
            ("turn", turn.to_string()),
            ("step", step.into()),
            ("actions", a),
            ("expect", exp),
        ]))
    })
}
