//! The game invariants of the audit (#5172 (b)): facts about a position that hold at every
//! decision, written out here in plain code over the store's fields and never by calling the
//! engine's own state-based-action routine (CR 704.5, 400.1, 400.7, 303.4, 301.5, 800.4).
//! A function returns the names of the invariants a position breaks; one name is one signature.

use gx_core::control::{Decision, DecisionKind};
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameChoose, FrameHeader};
use gx_state::store::n4::{Derived, Store};
use gx_state::zone::{self, status};
use gx_view::ce::part::{Program, attach};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::counter::{LOYALTY, counters_in};
use gx_view::sba_cand::ty::{CREATURE, PLANESWALKER};

/// Each seat's non-token, non-copy cards, sorted: what a seat has to keep for the whole game.
pub type Cards = [Vec<u16>; 4];

const LEFT_AT: usize = 4;

/// A counter or damage value with its top bit set: an unsigned field that was taken below zero
/// and wrapped.
const fn wrapped(n: u32, bits: u32) -> bool {
    n >> (bits - 1) != 0
}

fn live(g: &Store, i: usize) -> bool {
    !zone::bit(&g.free, i) && g.slots[i].zone != zone::NONE
}

/// The cards each seat owns now, tokens and copies left out.
pub fn cards(g: &Store) -> Cards {
    let mut out: Cards = Default::default();
    for (i, s) in g.slots.iter().enumerate() {
        let skip = s.status & (status::TOKEN | status::COPY) != 0;
        if live(g, i)
            && !skip
            && s.stack_source == 0
            && let Some(v) = out.get_mut(usize::from(s.owner()))
        {
            v.push(s.card);
        }
    }
    out.iter_mut().for_each(|v| v.sort_unstable());
    out
}

/// Every invariant the position at decision `dec` breaks, each once. `start` is what [`cards`]
/// said at the first decision of the game.
pub fn broken(
    (g, d, prog): (&Store, &Derived, &dyn Program),
    dec: &Decision,
    start: &Cards,
) -> Vec<&'static str> {
    let mut out = Vec::new();
    let mut add = |name: &'static str, bad: bool| {
        if bad && !out.contains(&name) {
            out.push(name);
        }
    };
    let left = g.header.seat_fields[LEFT_AT];
    let gone = |seat: u8| seat < 8 && left >> seat & 1 != 0;
    let priority = dec.kind == DecisionKind::Priority;

    // Each seat keeps its cards (seats that left lost theirs, CR 800.4a).
    let now = cards(g);
    for s in 0..4 {
        add("cards-changed", !gone(s as u8) && now[s] != start[s]);
    }

    // One zone per object, and the zone's list holds it (CR 400.1, 400.7).
    let mut seen = vec![0u8; g.slots.len()];
    for z in 0..=255u8 {
        if z == zone::NONE {
            continue;
        }
        for &s in g.zone_slots(z) {
            let Some(sl) = g.slots.get(usize::from(s)) else {
                add("zone-list-bad-slot", true);
                continue;
            };
            seen[usize::from(s)] = seen[usize::from(s)].saturating_add(1);
            add("zone-list-wrong-zone", sl.zone != z);
        }
    }
    for (i, &k) in seen.iter().enumerate() {
        add("object-not-in-one-list", live(g, i) != (k == 1) || k > 1);
    }

    for (i, s) in g.slots.iter().enumerate().filter(|&(i, _)| live(g, i)) {
        // Attachments: the host exists and lists it back (CR 303.4, 301.5). A host that is gone is
        // pending state-based work inside a resolution, so only a priority decision says so.
        if s.attached != ObjRef::NONE.to_u32() {
            match g.resolve(ObjRef::from_u32(s.attached)) {
                None => add("attachment-host-gone", priority),
                Some(h) => {
                    let listed = gx_state::event::emit::attached_to(&g.slots, usize::from(h));
                    add("attachment-not-listed", !listed.into_iter().any(|x| x == i));
                }
            }
        }
        // No negative damage or counter (the fields are unsigned: a wrapped value is one).
        add("negative-damage", wrapped(u32::from(s.damage), 16));
        let cells = [s.counters_0, s.counters_1, s.counters_2];
        add(
            "negative-counter",
            cells.iter().any(|&c| wrapped(c >> 8, 24)),
        );
        // A seat that left owns and controls nothing (CR 800.4a).
        let (own, ctl) = (s.owner(), s.controller());
        add("leaver-owns", gone(own));
        add(
            "leaver-controls",
            gone(ctl) && s.zone == zone::battlefield(4),
        );
        // Tokens exist on the battlefield only (CR 111.7, 704.5d), and when state-based actions are
        // done: a priority decision.
        add(
            "token-off-battlefield",
            priority && s.status & status::TOKEN != 0 && s.zone != zone::battlefield(4),
        );
    }
    for (i, c) in g.counter_spill.iter().enumerate() {
        add(
            "negative-counter",
            !zone::bit(&g.counter_free, i) && wrapped(c.cell >> 8, 24),
        );
    }

    // The decision itself: an answer exists, and a pick list can reach its minimum.
    add("decision-without-answers", dec.count == 0);
    if dec.kind == DecisionKind::Choose {
        let at = usize::from(dec.frame);
        let byte = |k: usize| g.frames.get(at + k).copied().unwrap_or(0);
        let is_choose = byte(core::mem::offset_of!(FrameHeader, kind))
            == gx_core::control::FrameKind::Choose as u8;
        let min = byte(core::mem::offset_of!(FrameChoose, min));
        let picked = byte(core::mem::offset_of!(FrameChoose, picked));
        add(
            "pick-minimum-over-candidates",
            is_choose && u16::from(min.saturating_sub(picked)) > dec.count,
        );
    }

    if priority {
        priority_only((g, d, prog), &mut add);
    }
    out
}

/// One permanent as the priority-time checks see it.
pub struct Perm {
    pub creature: bool,
    pub toughness: i32,
    pub damage: u16,
    pub planeswalker: bool,
    pub loyalty: u32,
    pub aura: bool,
    pub attached: bool,
}

/// The invariants one permanent breaks once state-based actions are done (CR 704.5f, 704.5g,
/// 704.5i, 704.5m).
pub fn perm_broken(p: &Perm, add: &mut impl FnMut(&'static str, bool)) {
    add("creature-toughness-zero", p.creature && p.toughness <= 0);
    add(
        "creature-lethal-damage",
        p.creature && p.toughness > 0 && i32::from(p.damage) >= p.toughness,
    );
    add("planeswalker-no-loyalty", p.planeswalker && p.loyalty == 0);
    add("aura-unattached", p.aura && !p.attached);
}

fn priority_only(
    (g, d, prog): (&Store, &Derived, &dyn Program),
    add: &mut impl FnMut(&'static str, bool),
) {
    let v = d.view();
    for &si in g.zone_slots(zone::battlefield(4)) {
        let i = usize::from(si);
        let (Some(s), Some(e)) = (g.slots.get(i), chars::get(&v, i)) else {
            continue;
        };
        let types = chars::types(&e);
        perm_broken(
            &Perm {
                creature: types & CREATURE != 0,
                toughness: i32::from(chars::toughness(&v, i).unwrap_or(1)),
                damage: s.damage,
                planeswalker: types & PLANESWALKER != 0,
                loyalty: counters_in(&g.counter_spill, s, LOYALTY),
                aura: chars::face_of(prog, e.copy).attach == attach::AURA,
                attached: s.attached != ObjRef::NONE.to_u32(),
            },
            add,
        );
    }
}
