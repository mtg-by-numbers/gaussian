//! Redacted SpellBench v2 state projection over [`SeatView`] and [`ViewerHandles`].
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md) (`§3`, `§4`, `§10`, `§11`).

use crate::json::Out;
use gx_encode::view::{Named, Object as Obj, Place, SeatView, ViewerHandles};
use gx_state::zone::status;

pub(crate) type Vh<'a, 'b> = (&'a SeatView<'b>, &'a ViewerHandles);
type Rel = (u16, Named);
type Rels<'a> = (&'a [Rel], &'a [Rel], &'a [Rel]);

const TYPES: &str = "artifact battle conspiracy creature dungeon enchantment instant kindred land phenomenon plane planeswalker scheme sorcery vanguard";
const KWS: &str = "flying reach first_strike double_strike deathtouch lifelink trample vigilance haste menace defender indestructible hexproof shroud flash infect wither ward protection landwalk fear intimidate shadow horsemanship skulk flanking banding hexproof_from toxic split_second phasing decayed changeling devoid prowess exalted morph disguise kicker convoke affinity suspend cumulative_upkeep unearth madness foretell cascade flashback";
const STEPS: &str = "untap upkeep draw precombat_main begin_combat declare_attackers declare_blockers combat_damage end_combat postcombat_main end cleanup";
const PHASES: &str = "beginning precombat_main combat postcombat_main ending";
const ZONES: &str = "battlefield stack exile command graveyard hand";
const PSTATS: &str = "hand_size library_size graveyard_size poison energy rad";

pub(crate) const fn seat_id(s: u8) -> &'static str {
    ["p0", "p1"][(s & 1) as usize]
}
pub(crate) fn opt_str(o: &mut Out, k: &str, v: Option<&str>) {
    match v {
        Some(s) => o.str(k, s),
        None => o.raw(k, "null"),
    };
}
pub(crate) fn word(list: &str, i: u8) -> &str {
    list.split(' ').nth(usize::from(i)).unwrap_or("unknown")
}
pub(crate) fn ref_str<'b>(vh: Vh<'_, '_>, n: Named, b: &'b mut [u8; 17]) -> Option<&'b str> {
    if let Named::Seat(r) = n {
        return Some(seat_id(vh.0.abs(r)));
    }
    let Named::Object(at) = n else { return None };
    let id = vh.0.handle(vh.1, at)?;
    b[0] = b'h';
    for (i, c) in b[1..].iter_mut().enumerate() {
        *c = b"0123456789abcdef"[((id >> (60 - i * 4)) & 0xf) as usize];
    }
    core::str::from_utf8(b).ok()
}
pub(crate) fn write_state<'a>(o: &mut Out, vh: Vh<'_, '_>, name: &impl Fn(u16) -> &'a str) {
    let (v, st) = (vh.0, vh.0.step());
    o.obj_at("state").uint("turn", v.turn() as u64);
    o.str("phase", word(PHASES, gx_core::control::step::phase_of(st)));
    o.str("step", word(STEPS, st));
    o.str("active_player", seat_id(v.abs(v.active())));
    o.str("priority_player", seat_id(v.abs(v.priority())));
    o.arr_at("players");
    for s in 0..v.seats() as u8 {
        let f = v.seat_facts(v.rel(s));
        o.obj().str("id", seat_id(s));
        o.int("life", f.life as i64).obj_at("mana");
        for (k, m) in "W U B R G C".split(' ').zip(f.mana) {
            o.uint(k, m as u64);
        }
        o.end_obj();
        let vs = [f.hand, f.library, f.graveyard, f.poison, f.energy, f.rad];
        for (k, n) in PSTATS.split(' ').zip(vs) {
            o.uint(k, n as u64);
        }
        o.uint("lands_played", f.lands_played as u64);
        o.bool("left", f.left).end_obj();
    }
    o.end_arr();
    let r0: Vec<Rel> = v.attacks().map(|a| (a.attacker, a.target)).collect();
    let o_ref = Named::Object;
    let r1: Vec<Rel> = v.blocks().map(|b| (b.blocker, o_ref(b.attacker))).collect();
    let r2: Vec<Rel> = v.stack_targets().map(|e| (e.source, e.target)).collect();
    let mut g: [Vec<Obj>; 6] = Default::default();
    for obj in v.objects() {
        if let Some(slot) = g.get_mut((obj.place as usize).wrapping_sub(1)) {
            slot.push(obj);
        }
    }
    g[4].sort_by_key(|obj| obj.zone_seat.map_or(u8::MAX, |r| v.abs(r)));
    o.obj_at("zones");
    for (zn, objs) in ZONES.split(' ').zip(&g) {
        o.arr_at(zn);
        for obj in objs {
            write_obj(o, vh, obj, (&r0, &r1, &r2), name);
        }
        o.end_arr();
    }
    o.end_obj().end_obj();
}
fn write_obj<'a>(o: &mut Out, vh: Vh<'_, '_>, x: &Obj, r: Rels<'_>, f: &impl Fn(u16) -> &'a str) {
    let (v, mut b) = (vh.0, [0u8; 17]);
    let mut nm = "unknown";
    if x.known && x.card != 0 {
        nm = f(x.card);
    }
    let id = ref_str(vh, Named::Object(x.at), &mut b).unwrap_or("h0");
    o.obj().str("id", id);
    o.uint("card_id", x.card as u64).str("name", nm);
    o.str("owner", seat_id(v.abs(x.owner)));
    o.str("controller", seat_id(v.abs(x.controller)));
    o.bool("tapped", x.status & status::TAPPED != 0);
    o.bool("summoning_sick", x.status & status::SICK != 0);
    if x.place == Place::Battlefield && x.types & gx_prog::subtype_kinds::ty::CREATURE != 0 {
        o.int("power", x.power as i64);
        o.int("toughness", x.toughness as i64);
    } else {
        o.raw("power", "null").raw("toughness", "null");
    }
    o.uint("damage", x.damage as u64);
    write_bits(o, "types", x.types as u64, TYPES);
    write_bits(o, "keywords", x.keywords, KWS);
    o.arr_at("counters");
    let mut put = |k: u8, c: u32| {
        if k != 0 && c != 0 {
            o.obj().uint("kind", k as u64);
            o.uint("count", c as u64).end_obj();
        }
    };
    x.counters.iter().for_each(|&(k, c)| put(k, c));
    if x.more_counters {
        v.spill_counters(x.at, put);
    }
    o.end_arr();
    opt_ref(o, vh, "attached_to", x.attached.map(Named::Object));
    let atk = r.0.iter().find(|p| p.0 == x.at).map(|p| p.1);
    opt_ref(o, vh, "attacking", atk);
    write_refs(o, vh, "blocking", x.at, r.1);
    write_refs(o, vh, "targets", x.at, r.2);
    o.end_obj();
}
fn write_bits(o: &mut Out, k: &str, m: u64, ns: &str) {
    o.arr_at(k);
    for (bit, n) in ns.split(' ').enumerate() {
        if m & (1u64 << bit) != 0 {
            o.item_str(n);
        }
    }
    o.end_arr();
}
fn opt_ref(o: &mut Out, vh: Vh<'_, '_>, k: &str, n: Option<Named>) {
    let mut b = [0u8; 17];
    opt_str(o, k, n.and_then(|x| ref_str(vh, x, &mut b)));
}
fn write_refs(o: &mut Out, vh: Vh<'_, '_>, k: &str, at: u16, ps: &[Rel]) {
    let mut b = [0u8; 17];
    o.arr_at(k);
    for &(_, t) in ps.iter().filter(|p| p.0 == at) {
        if let Some(s) = ref_str(vh, t, &mut b) {
            o.item_str(s);
        }
    }
    o.end_arr();
}
