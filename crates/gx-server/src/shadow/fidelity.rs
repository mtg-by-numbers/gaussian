//! Observation fidelity (R-OBS-1): stage an observation, read the staged state back through
//! the seat view the bot sees, and compare it with the observation field by field. Every
//! mismatch names the field and the object. The stager and the wire are two definitions of
//! one state; this is the check between them.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use gx_encode::Board;
use gx_encode::view::{Place, SeatView};
use gx_front::json::{Value, parse};
use gx_state::store::n4;
use gx_state::zone::{self, status};
use gx_view::derive::Buffer;

use crate::sbagent::choice::color_idx;
use crate::sbagent::msg::{Choose, Observation, PermanentRec, parse_choose, parse_game_start};
use crate::shadow::stage::{
    self, StagedState, counter_id, keyword_bit, mana_type, parse_types, seat_idx,
};
use crate::shadow::{ShadowCatalog, ShadowConfig, ShadowSession, splitmix64};

/// One field the staged state reads differently from the observation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The field (`power`, `hand_size`, ...).
    pub field: &'static str,
    /// The wire object id, or the seat (`p0`, `p1`) for a seat field, or `game`.
    pub object: String,
    /// What the observation states.
    pub want: String,
    /// What the staged state reads.
    pub got: String,
}

/// Compares the staged state with `obs`, as `obs.viewer` sees it.
pub fn check(staged: &StagedState, obs: &Observation) -> Vec<Mismatch> {
    let g = &staged.buf.0;
    let viewer = seat_idx(&obs.viewer) as u8;
    let view = SeatView::new(Board::from_ref(g, Some(staged.buf.1.view())), viewer);
    let bf: Vec<u16> = Board::from_ref(g, None)
        .zone(zone::battlefield(n4::N))
        .to_vec();
    let mut out = Vec::new();
    let mut put = |field, object: &str, want: String, got: String| {
        if want != got {
            out.push(Mismatch {
                field,
                object: object.to_owned(),
                want,
                got,
            });
        }
    };
    let s = |x: &dyn core::fmt::Debug| format!("{x:?}");
    put("turn", "game", s(&obs.turn.max(1)), s(&view.turn()));
    put(
        "stack_size",
        "game",
        s(&obs.stack.len()),
        s(&view.stack_len()),
    );
    let n_bf: usize = obs.players.iter().map(|p| p.battlefield.len()).sum();
    put("battlefield_size", "game", s(&n_bf), s(&bf.len()));
    let n_ex: usize = obs.players.iter().map(|p| p.exile.len()).sum();
    let ex = Board::from_ref(g, None).zone(zone::exile(n4::N)).len();
    put("exile_size", "game", s(&n_ex), s(&ex));
    for p in &obs.players {
        let abs = seat_idx(&p.seat) as u8;
        let f = view.seat_facts(view.rel(abs));
        let who = p.seat.as_str();
        put("life", who, s(&p.life), s(&f.life));
        put("poison", who, s(&p.poison), s(&u32::from(f.poison)));
        put("energy", who, s(&p.energy), s(&u32::from(f.energy)));
        let hand = p.hand_count.max(p.hand.len() as u32);
        put("hand_size", who, s(&hand), s(&u32::from(f.hand)));
        put(
            "library_size",
            who,
            s(&p.library_count),
            s(&u32::from(f.library)),
        );
        put(
            "graveyard_size",
            who,
            s(&p.graveyard.len()),
            s(&usize::from(f.graveyard)),
        );
        let mut want = [0u32; 6];
        for (k, &v) in &p.mana_pool {
            if let Some(t) = mana_type(k) {
                want[usize::from(t)] += v;
            }
        }
        put("mana_pool", who, s(&want), s(&f.mana.map(u32::from)));
        for perm in &p.battlefield {
            check_perm(&view, &bf, staged, perm, &mut put);
        }
    }
    out
}

type Put<'a> = dyn FnMut(&'static str, &str, String, String) + 'a;

fn check_perm(
    view: &SeatView<'_>,
    bf: &[u16],
    staged: &StagedState,
    perm: &PermanentRec,
    put: &mut Put<'_>,
) {
    let id = perm.obj.object_id.as_str();
    let s = |x: &dyn core::fmt::Debug| format!("{x:?}");
    let Some(at) = staged
        .v2_to_obj
        .get(id)
        .and_then(|o| bf.iter().position(|&sl| sl == o.slot))
        .and_then(|i| u16::try_from(i).ok())
    else {
        return put("missing", id, "staged".into(), "absent".into());
    };
    let Some(o) = view.object_at(at).filter(|o| o.place == Place::Battlefield) else {
        return put("missing", id, "listed".into(), "unlisted".into());
    };
    let flag = |b: u16| o.status & b != 0;
    put("tapped", id, s(&perm.tapped), s(&flag(status::TAPPED)));
    put(
        "face_down",
        id,
        s(&perm.obj.face_down),
        s(&flag(status::FACE_DOWN)),
    );
    put(
        "phased_out",
        id,
        s(&perm.phased_out),
        s(&flag(status::PHASED_OUT)),
    );
    put("token", id, s(&perm.obj.is_token), s(&flag(status::TOKEN)));
    put(
        "attacking",
        id,
        s(&perm.attacking),
        s(&flag(status::ATTACKING)),
    );
    let ctl = seat_idx(&perm.obj.controller_seat) as u8;
    put("controller", id, s(&ctl), s(&view.abs(o.controller)));
    put("damage", id, s(&perm.damage), s(&u32::from(o.damage)));
    let host = o
        .attached
        .and_then(|a| bf.get(usize::from(a)))
        .and_then(|sl| staged.obj_to_v2.get(sl).cloned());
    put("attached_to", id, s(&perm.attached_to), s(&host));
    let mut got: BTreeMap<u8, u32> = o
        .counters
        .iter()
        .filter(|&&(k, n)| k != 0 && n != 0)
        .map(|&(k, n)| (k, n))
        .collect();
    view.spill_counters(at, |k, n| *got.entry(k).or_default() += n);
    let mut want: BTreeMap<u8, u32> = BTreeMap::new();
    for (k, &n) in perm.counters.iter().filter(|&(_, &n)| n > 0) {
        match counter_id(k) {
            Some(c) => *want.entry(c).or_default() += n,
            None => put("counters_unmapped", id, k.clone(), String::new()),
        }
    }
    put("counters", id, s(&want), s(&got));
    if perm.obj.face_down {
        return;
    }
    let colours = perm.obj.colors.iter().filter_map(|c| color_idx(c));
    let colours = colours.fold(0u8, |m, i| m | 1 << i);
    put("colours", id, s(&colours), s(&(o.colours & 0x1f)));
    put("types", id, s(&parse_types(&perm.obj.types)), s(&o.types));
    if let (Some(pw), Some(tg)) = (perm.obj.power, perm.obj.toughness) {
        put("power", id, s(&pw), s(&i32::from(o.power)));
        put("toughness", id, s(&tg), s(&i32::from(o.toughness)));
    }
    check_keywords(id, &perm.obj.keywords, o.keywords, put);
}

/// Keywords: each the wire lists that the staged state lacks, and each evergreen one the
/// staged state has that the wire does not list.
fn check_keywords(id: &str, wire: &[String], staged: u64, put: &mut Put<'_>) {
    let mut want = 0u64;
    for k in wire {
        match wire_keyword_bit(k) {
            Some(b) => want |= 1 << b,
            None => put("keywords_unmapped", id, k.clone(), String::new()),
        }
    }
    for (b, name) in stage::KWS.split(' ').enumerate().take(48) {
        match (want >> b & 1 != 0, staged >> b & 1 != 0) {
            (true, false) => put("keywords_missing", id, name.into(), String::new()),
            (false, true) if WIRE_KWS >> b & 1 != 0 => {
                put("keywords_extra", id, String::new(), name.into());
            }
            _ => {}
        }
    }
}

/// The keyword bits the wire's `keywords` list states (flying through protection, the
/// evergreen ones): a staged keyword past them (affinity, devoid) is not a mismatch.
const WIRE_KWS: u64 = (1 << 19) - 1;

/// A wire keyword's `chars` bit, folding the qualities the bits do not carry
/// (`protection_from_red` is protection, `islandwalk` is landwalk).
fn wire_keyword_bit(k: &str) -> Option<u32> {
    let n = k.to_ascii_lowercase().replace([' ', '-'], "_");
    keyword_bit(&n).or_else(|| {
        let base = if n.starts_with("hexproof_from") {
            "hexproof_from"
        } else if n.starts_with("protection") {
            "protection"
        } else if n.ends_with("walk") {
            "landwalk"
        } else {
            return None;
        };
        keyword_bit(base)
    })
}

/// Mismatch counts by field over a replay.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// Observations staged and checked.
    pub decisions: u64,
    /// Observations `stage_observation` refused (checked through `stage_board` instead).
    pub stage_errors: u64,
    /// Battlefield permanents checked.
    pub permanents: u64,
    /// Mismatches per field.
    pub by_field: BTreeMap<&'static str, u64>,
    /// Up to three examples per field.
    pub examples: BTreeMap<&'static str, Vec<String>>,
    /// Keyword mismatches per `field:keyword`.
    pub keywords: BTreeMap<String, u64>,
}

impl Tally {
    /// Adds one checked observation's mismatches.
    pub fn add(&mut self, turn: u32, ms: &[Mismatch]) {
        for m in ms {
            *self.by_field.entry(m.field).or_default() += 1;
            if m.field.starts_with("keywords") {
                let k = format!("{}:{}{}", m.field, m.want, m.got);
                *self.keywords.entry(k).or_default() += 1;
            }
            let ex = self.examples.entry(m.field).or_default();
            if ex.len() < 3 {
                ex.push(format!(
                    "T{turn} {}: want {} got {}",
                    m.object, m.want, m.got
                ));
            }
        }
    }
}

/// Replays capture lines (raw `in_*.jsonl` requests, or tee lines `{"dir":"in","msg":..}`)
/// through the stager and the check, one session per `game_start`; `on` sees each checked
/// request with its mismatches.
pub fn replay<'l>(
    cat: &ShadowCatalog,
    lines: impl Iterator<Item = &'l str>,
    t: &mut Tally,
    on: &mut dyn FnMut(&Choose, &[Mismatch]),
) {
    let mut sess: Option<ShadowSession> = None;
    for line in lines {
        let Ok(v) = parse(line.as_bytes()) else {
            continue;
        };
        let msg = match (v.get("dir").and_then(Value::str), v.get("msg")) {
            (Some("in"), Some(m)) => m,
            (Some(_), _) => continue,
            _ => &v,
        };
        match msg.get("request_type").and_then(Value::str) {
            Some("game_start") => {
                let gs = parse_game_start(msg);
                sess = Some(cat.build_session_with_config(&gs, &ShadowConfig::default()));
            }
            Some("choose") => {
                let Some(se) = sess.as_mut() else { continue };
                let req = parse_choose(msg);
                if req.decision.observation.players.is_empty() {
                    continue;
                }
                se.observe(&req);
                let seed = splitmix64(se.base_seed ^ req.decision.seat_step);
                let staged = stage::stage_observation(se, &req, seed).unwrap_or_else(|_| {
                    t.stage_errors += 1;
                    stage::stage_board(se, &req, seed)
                });
                let obs = &req.decision.observation;
                t.decisions += 1;
                t.permanents += obs
                    .players
                    .iter()
                    .map(|p| p.battlefield.len() as u64)
                    .sum::<u64>();
                let ms = check(&staged, obs);
                t.add(obs.turn, &ms);
                on(&req, &ms);
            }
            _ => {}
        }
    }
}
