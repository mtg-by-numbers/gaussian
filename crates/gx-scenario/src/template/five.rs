//! Five pilot templates: `x-symbols`, `lifelink-once`, `crewed-size`, `flashback-exile`, `untap-lock`.
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".

use super::expand::{self, Bindings};
use super::face::{self, Corpus, Face, Sym, arr_at, at, int_at, str_at};
use super::{Expansion, pass_round};
use gx_front::json::Value;

const X_TPL: &str = include_str!("../../templates/x-symbols.tpl");
const LL_TPL: &str = include_str!("../../templates/lifelink-once.tpl");
const CREW_TPL: &str = include_str!("../../templates/crewed-size.tpl");
const FB_TPL: &str = include_str!("../../templates/flashback-exile.tpl");
const UNTAP_TPL: &str = include_str!("../../templates/untap-lock.tpl");
const WATCHER: &str = "95e94dea-5ac0-4d6f-adec-ca147aee861f";
const COUNTER: &str = "cc187110-1148-4090-bbb8-e205694a39f5";
const STEAL: &str = "cd0d7141-46d2-4aa3-bc77-6b3b4513803e";
const LL_EXCL: &str = "Flying Fear Intimidate Shadow Horsemanship Skulk Landwalk Protection Defender Trample FirstStrike DoubleStrike";

fn one<T>(xs: &[T]) -> Option<&T> {
    match xs {
        [x] => Some(x),
        _ => None,
    }
}

fn is_spell(f: &Face) -> bool {
    f.types == ["Instant"] || f.types == ["Sorcery"]
}

fn plain_cr(f: &Face) -> bool {
    f.types == ["Creature"] && f.vanilla()
}

fn targets(spell: &Value) -> Option<&[Value]> {
    at(spell, &["announcement", "modes"])?
        .is_null()
        .then(|| arr_at(spell, &["announcement", "targets"]))?
}

fn x_count(f: &Face) -> usize {
    f.cost.iter().filter(|s| matches!(s, Sym::X)).count()
}

fn want_x(f: &Face) -> bool {
    if x_count(f) == 0 || !face::plain_syms(&f.cost, true) || f.has_keyword("Flash") {
        return false;
    }
    let perm = "Artifact Creature Enchantment Planeswalker"
        .split(' ')
        .any(|t| f.is(t))
        && !"Land Instant Sorcery Battle".split(' ').any(|t| f.is(t))
        && !f.subtypes.iter().any(|s| s == "Aura");
    if perm {
        return f.abilities.iter().all(|a| {
            matches!(
                a.kind.as_str(),
                "Keyword" | "Triggered" | "Activated" | "Replacement"
            )
        });
    }
    let Some(sp) = one(&f.abilities).filter(|a| is_spell(f) && a.kind == "Spell") else {
        return false;
    };
    targets(&sp.value).is_some_and(<[_]>::is_empty)
}

pub fn expand_x(corpus: &Corpus) -> Expansion {
    let cls = |f: &Face| format!("{}/x{}/{}", f.types.join("+"), x_count(f), f.colours.len());
    expand::each(corpus, "x-symbols", X_TPL, want_x, cls, |_, _, f| {
        let mana = expand::mana(&f.cost, 2).filter(|m| !m.is_empty())?;
        Some(Bindings::from([
            ("mana", mana),
            ("mv", expand::units(&f.cost, 2).to_string()),
        ]))
    })
}

fn want_ll(f: &Face) -> bool {
    f.types == ["Creature"]
        && f.size.is_some_and(|(p, _)| p >= 2)
        && f.only_keywords()
        && f.has_keyword("Lifelink")
        && f.keywords.iter().all(|k| !LL_EXCL.contains(k.as_str()))
}

pub fn expand_lifelink(corpus: &Corpus) -> Expansion {
    let b = corpus.first(|f| plain_cr(f) && f.size == Some((1, 1)));
    let (Some(blocker), Some(_)) = (b, corpus.by_id(WATCHER)) else {
        return Expansion::default();
    };
    let cls = |f: &Face| {
        let mut kws = f.keywords.clone();
        kws.sort_unstable();
        kws.dedup();
        format!("{}/{}", f.size.map_or(0, |(p, _)| p.min(5)), kws.join("+"))
    };
    expand::each(corpus, "lifelink-once", LL_TPL, want_ll, cls, |c, s, f| {
        Some(Bindings::from([
            ("blocker", blocker.oracle_id.clone()),
            ("s", s.to_string()),
            ("passes", pass_round(c)),
            ("life", (20 + f.size?.0).to_string()),
        ]))
    })
}

fn crew_n(f: &Face) -> Option<i64> {
    let ok = f.is("Artifact")
        && !f.is("Creature")
        && f.subtypes.iter().any(|s| s == "Vehicle")
        && f.size.is_some_and(|(_, t)| t > 0)
        && f.abilities
            .iter()
            .all(|a| matches!(a.kind.as_str(), "Keyword" | "Activated"));
    let acts: Vec<&Value> = ok.then(|| {
        f.abilities
            .iter()
            .filter(|a| a.kind == "Activated")
            .map(|a| &a.value)
            .collect()
    })?;
    let act = *one(&acts).filter(|a| str_at(a, &["origin"]) == Some("Crew"))?;
    let part = one(arr_at(act, &["cost", "parts"])?)?;
    let con = one(arr_at(part, &["Constrained", "constraints"])?)?;
    let n = int_at(con, &["TotalProperty", "amount", "args"])?;
    (1..=6).contains(&n).then_some(n)
}

pub fn expand_crew(corpus: &Corpus) -> Expansion {
    let Some(pilot) = corpus.first(|f| plain_cr(f) && f.size.is_some_and(|(p, _)| p >= 6)) else {
        return Expansion::default();
    };
    let cls = |f: &Face| {
        let (p, t) = f.size.unwrap_or((0, 0));
        format!("crew{}/{}/{}", crew_n(f).unwrap_or(0), p.min(6), t.min(6))
    };
    let ok = |f: &Face| crew_n(f).is_some();
    expand::each(corpus, "crewed-size", CREW_TPL, ok, cls, |c, _, f| {
        let (p, t) = f.size?;
        Some(Bindings::from([
            ("pilot", pilot.oracle_id.clone()),
            ("passes", pass_round(c)),
            ("p", p.to_string()),
            ("t", t.to_string()),
        ]))
    })
}

fn fb_spec(f: &Face) -> Option<(Vec<Sym>, &'static str)> {
    let ok = is_spell(f) && f.abilities.len() == 2 && !f.cost.contains(&Sym::X);
    let cast = ok.then(|| f.abilities.iter().find(|a| a.kind == "Casting"))??;
    let spell = f.abilities.iter().find(|a| a.kind == "Spell")?;
    let p = cast.value.get("Permission")?;
    if str_at(p, &["origin"])? != "Flashback" || str_at(p, &["leave_stack"])? != "Exile" {
        return None;
    }
    let part = one(arr_at(p, &["cost", "parts"])?)?;
    let syms: Vec<Sym> = arr_at(part, &["Mana"])?.iter().map(face::sym).collect();
    if syms.is_empty() || !face::plain_syms(&syms, false) {
        return None;
    }
    let tgt = match targets(&spell.value)? {
        [] => "none",
        [t] if int_at(t, &["count", "Exactly", "args"]) == Some(1) => {
            if str_at(t, &["kind"]) == Some("Player")
                && t.get("players").is_some_and(Value::is_null)
            {
                "player"
            } else if str_at(t, &["kind", "Object", "kind"]) == Some("Permanent")
                && str_at(t, &["filter", "kind"]) == Some("CardType")
                && str_at(t, &["filter", "args"]) == Some("Creature")
            {
                "creature"
            } else {
                return None;
            }
        }
        _ => return None,
    };
    Some((syms, tgt))
}

pub fn expand_flashback(corpus: &Corpus) -> Expansion {
    let cmana = corpus.by_id(COUNTER).and_then(|f| expand::mana(&f.cost, 0));
    let (Some(cmana), Some(cr)) = (cmana, corpus.first(plain_cr)) else {
        return Expansion::default();
    };
    let cls = |f: &Face| {
        format!(
            "{}/{}/{}",
            f.types.join("+"),
            fb_spec(f).map_or("", |s| s.1),
            f.colours.len()
        )
    };
    let ok = |f: &Face| fb_spec(f).is_some();
    expand::each(corpus, "flashback-exile", FB_TPL, ok, cls, |c, s, f| {
        let (syms, tgt) = fb_spec(f)?;
        let (setup, target) = match tgt {
            "player" => (String::new(), format!(" target p{s}")),
            "creature" => (
                format!("card p{s} battlefield \"Plain Creature\" as @t"),
                " target @t".into(),
            ),
            _ => (String::new(), String::new()),
        };
        let to_s = (0..4)
            .map(|k| (c - 1 + k) % 4 + 1)
            .take_while(|&p| p != s)
            .map(|p| format!("p{p} pass"))
            .collect::<Vec<_>>()
            .join("\n");
        Some(Bindings::from([
            ("cr", cr.oracle_id.clone()),
            ("setup", setup),
            ("s", s.to_string()),
            ("mana", expand::mana(&syms, 0)?),
            ("cmana", cmana.clone()),
            ("target", target),
            ("to_s", to_s),
            ("passes_s", pass_round(s)),
        ]))
    })
}

fn lock_targets(f: &Face) -> Option<usize> {
    let sp = one(&f.abilities)
        .filter(|a| is_spell(f) && face::plain_syms(&f.cost, false) && a.kind == "Spell")?;
    let t = one(targets(&sp.value)?)?;
    let flt = str_at(t, &["filter", "kind"])?;
    if str_at(t, &["kind", "Object", "kind"]) != Some("Permanent")
        || !(flt == "Any"
            || (flt == "CardType" && str_at(t, &["filter", "args"]) == Some("Creature")))
    {
        return None;
    }
    let n = match (
        int_at(t, &["count", "Exactly", "args"]),
        int_at(t, &["count", "UpTo", "args"]),
    ) {
        (Some(1), _) => 1,
        (_, Some(2)) => 2,
        _ => return None,
    };
    let mut has_lock = false;
    for ins in arr_at(&sp.value, &["body", "instructions"])? {
        let op = at(ins, &["args", "operation"])?;
        let k = str_at(op, &["kind"])?;
        if !matches!(k, "SetTapped" | "CreateContinuousEffect" | "Draw" | "Mill") {
            return None;
        }
        has_lock |= k == "CreateContinuousEffect"
            && str_at(op, &["args", "duration"]) == Some("DuringControllersNextUntapStep")
            && arr_at(op, &["args", "changes"])
                .unwrap_or(&[])
                .iter()
                .any(|c| {
                    str_at(c, &["kind"]) == Some("Rule")
                        && str_at(c, &["args", "UntapStep", "behavior"]) == Some("Skip")
                });
    }
    has_lock.then_some(n)
}

pub fn expand_untap(corpus: &Corpus) -> Expansion {
    let (Some(steal), Some(cub)) = (corpus.by_id(STEAL), corpus.first(plain_cr)) else {
        return Expansion::default();
    };
    let cls = |f: &Face| format!("{}/t{}", f.types.join("+"), lock_targets(f).unwrap_or(0));
    let ok = |f: &Face| lock_targets(f).is_some();
    expand::each(corpus, "untap-lock", UNTAP_TPL, ok, cls, |c, s, f| {
        let both: Vec<Sym> = f.cost.iter().chain(&steal.cost).cloned().collect();
        let (other, targets) = if lock_targets(f)? == 2 {
            (
                format!("card p{s} battlefield \"Plain Cub\" as @other tapped"),
                "target @victim target @other",
            )
        } else {
            (String::new(), "target @victim")
        };
        Some(Bindings::from([
            ("cub", cub.oracle_id.clone()),
            ("s", s.to_string()),
            ("other", other),
            ("mana", expand::mana(&both, 0)?),
            ("targets", targets.into()),
            ("passes", pass_round(c)),
        ]))
    })
}
