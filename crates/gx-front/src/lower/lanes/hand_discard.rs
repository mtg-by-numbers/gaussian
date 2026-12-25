//! `gx-front::lower::lanes::hand_discard`: `Reveal`/`LookAt(Zone(Hand))` +
//! `ChooseObjects` + `DiscardObjects` -> [`Discard::ChosenFromHand`], and
//! `Reveal(Zone(Hand))` + `ChooseObjects` + `Move(Exile)` ->
//! `[Effect::Reveal, Effect::ChooseCards]` (CR 608.2d, 609.3, 701.9a, 701.20a,
//! 701.20e), each compiled as one `CHOOSE_OBJS` pick list.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::Hooks;
use crate::json::Value;
use crate::lower::{Refusal, args, filter, kind};
use gx_ir::discard::Discard;
use gx_ir::effect::{ChooseCards, Destination, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};

/// None globally: all five kinds are [`exempt`]ed only inside matched triples.
pub const KINDS: &[&str] = &[];

/// Census exemption hook (`triple` is called from `ability::instructions`).
pub const HOOKS: Hooks = Hooks {
    exempt: Some(exempt),
    ..Hooks::NONE
};

pub(super) const UNUSED: u64 = 0x8000_0000;
const MAX_COUNT: i64 = 127;

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

pub(super) fn keys(v: &Value, want: &[&str]) -> bool {
    v.obj().is_some_and(|m| {
        m.len() == want.len() && want.iter().all(|k| m.iter().any(|(n, _)| n == k))
    })
}

fn result_id(v: &Value) -> Option<u64> {
    v.uint()
        .or_else(|| v.int().and_then(|i| u64::try_from(i).ok()))
}

pub(super) fn effect_op(inst: &Value) -> Option<(u64, &str, &Value)> {
    let a = (kind(inst) == Some("Effect")).then(|| args(inst))?;
    if !keys(a, &["operation", "result"]) {
        return None;
    }
    let op = field(a, "operation");
    Some((result_id(field(a, "result"))?, kind(op)?, args(op)))
}

pub(super) fn reveal_or_look_hand(inst: &Value) -> Option<(u64, bool, &Value)> {
    let (res, opk, oa) = effect_op(inst)?;
    if res >= UNUSED {
        return None;
    }
    let reveal = match opk {
        "Reveal" if keys(oa, &["objects"]) => true,
        "LookAt"
            if keys(oa, &["objects", "player"])
                && kind(field(oa, "player")) == Some("AbilityController") =>
        {
            false
        }
        _ => return None,
    };
    let objs = field(oa, "objects");
    let za = (kind(objs) == Some("Zone")).then(|| args(objs))?;
    if !keys(za, &["filter", "kind", "scope"])
        || field(za, "kind").str() != Some("Card")
        || kind(field(za, "filter")) != Some("Any")
    {
        return None;
    }
    let scope = field(za, "scope");
    let ps = scope.get("Players").filter(|_| keys(scope, &["Players"]))?;
    if !keys(ps, &["players", "zone"]) || field(ps, "zone").str() != Some("Hand") {
        return None;
    }
    let players = field(ps, "players");
    (kind(players) == Some("One")).then(|| (res, reveal, args(players)))
}

pub(super) fn is_observed_hand(v: &Value, r0: u64) -> bool {
    let inner = if kind(v) == Some("InZone") {
        let a = args(v);
        if !keys(a, &["objects", "zone"]) || field(a, "zone").str() != Some("Hand") {
            return false;
        }
        field(a, "objects")
    } else {
        v
    };
    kind(inner) == Some("Observed") && result_id(args(inner)) == Some(r0)
}

fn choose_count(v: &Value) -> Option<u8> {
    let n = if keys(v, &["AsManyAsCan"]) {
        v.get("AsManyAsCan")?
    } else if keys(v, &["Exactly"]) {
        v.get("Exactly")?
    } else {
        return None;
    };
    (kind(n) == Some("Constant"))
        .then(|| args(n).int())
        .flatten()
        .filter(|&k| (1..=MAX_COUNT).contains(&k))
        .map(|k| k as u8)
}

fn choose_observed(
    inst: &Value,
    r0: u64,
    reveal: bool,
) -> Option<(u64, &Value, u8, Option<&Value>)> {
    let (r1, "ChooseObjects", ca) = effect_op(inst)? else {
        return None;
    };
    if r1 >= UNUSED
        || r1 == r0
        || !keys(ca, &["constraints", "count", "objects", "player"])
        || !field(ca, "constraints").arr().is_some_and(<[_]>::is_empty)
    {
        return None;
    }
    let count = choose_count(field(ca, "count"))?;
    let chooser = field(ca, "player");
    if !reveal && kind(chooser) != Some("AbilityController") {
        return None;
    }
    let objs = field(ca, "objects");
    let raw_filter = if kind(objs) == Some("Matching") {
        let ma = args(objs);
        if !keys(ma, &["filter", "objects"]) || !is_observed_hand(field(ma, "objects"), r0) {
            return None;
        }
        Some(field(ma, "filter"))
    } else if is_observed_hand(objs, r0) {
        None
    } else {
        return None;
    };
    Some((r1, chooser, count, raw_filter))
}

pub(super) fn discard_selected(inst: &Value, r1: u64) -> Option<u64> {
    let (r2, "DiscardObjects", da) = effect_op(inst)? else {
        return None;
    };
    let objs = keys(da, &["objects"]).then(|| field(da, "objects"))?;
    (kind(objs) == Some("Selected") && result_id(args(objs)) == Some(r1)).then_some(r2)
}

fn move_selected_exile(inst: &Value, r1: u64) -> Option<u64> {
    let (r2, "Move", ma) = effect_op(inst)? else {
        return None;
    };
    if !keys(ma, &["destination", "objects", "qualifiers"])
        || !field(ma, "qualifiers").arr().is_some_and(<[_]>::is_empty)
    {
        return None;
    }
    let objs = field(ma, "objects");
    if kind(objs) != Some("Selected") || result_id(args(objs)) != Some(r1) {
        return None;
    }
    let dest = field(ma, "destination");
    let ex = dest.get("Exile").filter(|_| keys(dest, &["Exile"]))?;
    let arr = ex.get("arrival")?;
    if !keys(ex, &["arrival", "visibility"])
        || field(ex, "visibility").str() != Some("FaceUp")
        || !keys(arr, &["counters", "states"])
    {
        return None;
    }
    let plain = field(arr, "counters").arr().is_some_and(<[_]>::is_empty)
        && field(arr, "states").arr().is_some_and(<[_]>::is_empty);
    plain.then_some(r2)
}

fn owned_by_from(v: &Value, from: PlayerRef) -> bool {
    kind(v) == Some("OwnedBy")
        && kind(args(v)) == Some("One")
        && filter::player_ref(args(args(v))).ok() == Some(from)
}

pub(super) fn lower_hand_filter(v: &Value, from: PlayerRef) -> Result<Filter, Refusal> {
    if owned_by_from(v, from) {
        return Ok(Filter::Any);
    }
    if kind(v) == Some("AllOf")
        && let Some(xs) = args(v).arr()
    {
        let mut kept = Vec::new();
        for x in xs {
            if !owned_by_from(x, from) {
                kept.push(filter::filter(x)?);
            }
        }
        return Ok(match kept.len() {
            0 => Filter::Any,
            1 => kept.pop().unwrap(),
            _ => Filter::AllOf(kept),
        });
    }
    filter::filter(v)
}

pub(super) fn reads_any(v: &Value, r0: u64, r1: u64, r2: Option<u64>) -> bool {
    let hit = |id: Option<u64>| id.is_some_and(|x| x == r0 || x == r1 || r2 == Some(x));
    match v {
        Value::Arr(xs) => xs.iter().any(|x| reads_any(x, r0, r1, r2)),
        Value::Obj(kv) => {
            let used = match kind(v) {
                Some("Observed" | "Selected") => hit(result_id(args(v))),
                Some("Result" | "Transition") => hit(result_id(field(args(v), "result"))),
                _ => false,
            };
            used || kv.iter().any(|(_, x)| reads_any(x, r0, r1, r2))
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Discard { reveal: bool },
    Exile,
}

fn matched(ins: &[Value], at: usize) -> Option<(Kind, Result<Vec<Effect>, Refusal>)> {
    let (r0, reveal, from_v) = reveal_or_look_hand(ins.get(at)?)?;
    let (r1, chooser_v, count, raw_filter) = choose_observed(ins.get(at + 1)?, r0, reveal)?;
    let (action, r2) = if let Some(r2) = discard_selected(ins.get(at + 2)?, r1) {
        (Kind::Discard { reveal }, r2)
    } else if reveal && let Some(r2) = move_selected_exile(ins.get(at + 2)?, r1) {
        (Kind::Exile, r2)
    } else {
        return None;
    };
    let r2_live = (r2 < UNUSED).then_some(r2);
    if ins[at + 3..].iter().any(|x| reads_any(x, r0, r1, r2_live)) {
        return None;
    }
    let lowered = (|| {
        let from = filter::player_ref(from_v)?;
        let chooser = filter::player_ref(chooser_v)?;
        let filt = match raw_filter {
            Some(fv) => lower_hand_filter(fv, from)?,
            None => Filter::Any,
        };
        let filt = if crate::toggle::on("hand-discard-drops-filter") {
            Filter::Any
        } else {
            filt
        };
        Ok(match action {
            Kind::Discard { reveal } => vec![Effect::Discard(Box::new(Discard::ChosenFromHand {
                chooser,
                from,
                filter: filt,
                count,
                reveal,
            }))],
            Kind::Exile => {
                let hand = ObjSet::Zone {
                    zone: Zone::Hand,
                    players: Some(PlayerSet::One(from)),
                    filter: Filter::Any,
                };
                let set = ObjSet::Zone {
                    zone: Zone::Hand,
                    players: Some(PlayerSet::One(from)),
                    filter: filt,
                };
                vec![
                    Effect::Reveal(hand),
                    Effect::ChooseCards(Box::new(ChooseCards {
                        player: chooser,
                        set,
                        n: count,
                        upto: false,
                        to: Some(Destination::Exile),
                        tapped: false,
                    })),
                ]
            }
        })
    })();
    Some((action, lowered))
}

/// Lowers `Reveal`/`LookAt(Hand)` + `ChooseObjects` + `DiscardObjects` or
/// `Reveal(Hand)` + `ChooseObjects` + `Move(Exile)` at `ins[at..at + 3]`.
pub(crate) fn triple(ins: &[Value], at: usize) -> Option<(usize, Result<Vec<Effect>, Refusal>)> {
    matched(ins, at).map(|(_, res)| (3, res))
}

fn exempt(a: &Value, k: &str) -> bool {
    let mut n = [0usize; 8];
    tally(a, &mut n);
    let (m_rev_dis, m_look_dis, m_exile) = (n[5], n[6], n[7]);
    let m_dis = m_rev_dis + m_look_dis;
    let m_rev = m_rev_dis + m_exile;
    let m = m_dis + m_exile;
    m > 0
        && match k {
            "Operation::ChooseObjects" => n[0] == m,
            "Operation::DiscardObjects" => m_dis > 0 && n[1] == m_dis,
            "ObjectSet::Observed" => n[2] == m,
            "Operation::Reveal" => m_rev > 0 && n[3] == m_rev,
            "Operation::LookAt" => m_look_dis > 0 && n[4] == m_look_dis,
            _ => false,
        }
}

fn tally(v: &Value, n: &mut [usize; 8]) {
    match v {
        Value::Arr(xs) => {
            for (i, x) in xs.iter().enumerate() {
                if let Some((action, Ok(_))) = matched(xs, i) {
                    let slot = match action {
                        Kind::Discard { reveal: true } => 5,
                        Kind::Discard { reveal: false } => 6,
                        Kind::Exile => 7,
                    };
                    n[slot] += 1;
                }
                tally(x, n);
            }
        }
        Value::Obj(kv) => {
            if let Some(i) = match kind(v) {
                Some("ChooseObjects") => Some(0),
                Some("DiscardObjects") => Some(1),
                Some("Observed") => Some(2),
                Some("Reveal") => Some(3),
                Some("LookAt") => Some(4),
                _ => None,
            } {
                n[i] += 1;
            }
            kv.iter().for_each(|(_, x)| tally(x, n));
        }
        _ => {}
    }
}
