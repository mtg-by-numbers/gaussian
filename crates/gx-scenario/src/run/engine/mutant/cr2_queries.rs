//! `gx-scenario::run::engine::mutant::cr2_queries`: the wrong engines of the
//! wave-2 `queries` lane. A lane adds its variants to `group!`, its rows to
//! `ALL` and overrides of the [`Hooks`](super::hooks::Hooks) it needs; a
//! routine-text rewrite is a helper here that
//! `program::cr2_queries::rewrite` calls, since this lane's `row` rebuilds
//! `row.ops` from the def's text and so `Hooks::text` does not reach it. Only
//! this group's hooks run while one of its mutations is active.

use super::super::{Game, Layout};
use crate::dsl::{Action, Arg, Verb};
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::event::Event;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use std::any::Any;

group! {
    Cr2Queries;
    /// `NAME_SHARES` answers as `NAME_DIFFERS` (CR 201.2a).
    NameSharesAsDiffers,
    /// `NAME_DIFFERS` answers as `NAME_SHARES` (CR 201.2c).
    NameDiffersAsShares,
    /// `NAMES_DISTINCT` is always true (CR 201.2b).
    NamesAlwaysDistinct,
    /// `TARGET_COUNT` counts only the targets still legal (CR 115.9a).
    TargetCountLegalOnly,
    /// `TARGETS_ANY` answers as `TARGETS_ONLY` (CR 115.9b).
    TargetsAnyAsOnly,
    /// `TARGETS_ONLY` answers as `TARGETS_ANY` (CR 115.9c).
    TargetsOnlyAsAny,
    /// A spell that never says "target" needs a creature target anyway, so a
    /// shroud creature protects the board from it (CR 115.10).
    UntargetedNeedsTarget,
    /// A sweeper destroys its objects one at a time, not together (CR 608.2f).
    OneAtATime,
    /// The arms of a union effect run in separate batches instead of one
    /// simultaneous batch (CR 608.2f).
    UnionArmsSplit,
    /// A spell that left the stack stops resolving (CR 608.2m).
    StopsWhenGone,
    /// A `FOR_EACH_SEAT` loop draws for the first seat it visits only, so the
    /// first of two one-step actions over several players has not run for
    /// every player before the second asks (CR 608.2e).
    EachStepPerSeat,
    /// A cast naming one object for two instances of "target" is not made
    /// (CR 115.3).
    SameTargetRefused,
    /// Equip names no target, so it is offered whatever its host choices
    /// (CR 115.1e).
    EquipUntargeted,
    /// `BASE_PT` reads the power after every modifying effect and counter
    /// (CR 208.4b).
    BasePtCurrent,
    /// A reveal shows the card to the first seat only (CR 701.20a).
    RevealToFirstSeat,
    /// A reveal pulls the card out of its zone (CR 701.20b).
    RevealMovesCard,
    /// Revealing a revealed card hides it again (CR 701.20c).
    RevealTwiceHides,
    /// Looking at a card shows it to the first seat, not the one that looks
    /// (CR 701.20e).
    LookAtFirstSeat,
    /// A shuffle leaves the revealed cards revealed, and the same objects
    /// (CR 701.20d).
    ShuffleKeepsReveal,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::NameSharesAsDiffers, &["201.2", "201.2a"]),
    (M::NameDiffersAsShares, &["201.2c"]),
    (M::NamesAlwaysDistinct, &["201.2b"]),
    (M::BasePtCurrent, &["208.4b"]),
    (M::TargetCountLegalOnly, &["115.9a"]),
    (M::TargetsAnyAsOnly, &["115.9", "115.9b"]),
    (M::TargetsOnlyAsAny, &["115.9", "115.9c"]),
    (M::OneAtATime, &["608.2f"]),
    (M::UnionArmsSplit, &["608.2f"]),
    (M::EquipUntargeted, &["115.1e"]),
    (M::SameTargetRefused, &["115.3"]),
    (M::StopsWhenGone, &["608.2m"]),
    (M::EachStepPerSeat, &["608.2e"]),
    (M::UntargetedNeedsTarget, &["115.10", "115.10a", "115.10b"]),
    (M::RevealToFirstSeat, &["701.20", "701.20a"]),
    (M::RevealMovesCard, &["701.20b"]),
    (M::RevealTwiceHides, &["701.20c"]),
    (M::LookAtFirstSeat, &["701.20e"]),
    (M::ShuffleKeepsReveal, &["701.20d"]),
];

/// [`M::EachStepPerSeat`]: the `FOR_EACH_SEAT` loop whose body draws exits
/// past the loop after its first seat, so a `DRAW` inside the loop draws for
/// the first seat the loop visits and no other (CR 608.2e). A `JUMP` in place
/// of the `NEXT` keeps every op count and jump target of the routine valid.
pub(in crate::run::engine) fn first_seat_only(t: &str) -> String {
    let mut lines: Vec<String> = t.split(';').map(|s| s.trim().to_string()).collect();
    for h in 0..lines.len() {
        let Some(rest) = lines[h].strip_prefix("FOR_EACH_SEAT ") else {
            continue;
        };
        let args: Vec<&str> = rest.split(',').map(str::trim).collect();
        let Some(end) = args.get(2).and_then(|e| e.strip_prefix('#')) else {
            continue;
        };
        let Ok(end) = end.parse::<usize>() else {
            continue;
        };
        // The body is `h + 1 .. end`, its last line the `NEXT` back to the head.
        let (Some(body), Some(next)) = (lines.get(h + 1..end), lines.get(end.wrapping_sub(1)))
        else {
            continue;
        };
        if !body.iter().any(|l| l.starts_with("DRAW ")) || *next != format!("NEXT #{h}") {
            continue;
        }
        lines[end - 1] = format!("JUMP #{end}");
    }
    lines.join("; ")
}

impl super::hooks::Hooks for M {
    fn regs<G: Layout>(self, _g: &mut Game<G>, code: Opcode, mut regs: [u32; 8]) -> [u32; 8] {
        match (self, code) {
            (M::RevealToFirstSeat, Opcode::Reveal) | (M::LookAtFirstSeat, Opcode::LookAt) => {
                regs[1] = if code == Opcode::Reveal { 1 } else { 0 };
            }
            _ => {}
        }
        regs
    }

    fn before<G: Layout>(
        self,
        g: &mut Game<G>,
        code: Option<Opcode>,
        regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        // A shuffled library's slots, as they were before the shuffle.
        if self == M::ShuffleKeepsReveal && code == Some(Opcode::Shuffle) {
            let r = g.g.regions();
            let seg = zone::segment(r.order, r.zones, r.index, zone::library(regs[0] as usize));
            let rows: Vec<(u16, u16, u8)> = seg
                .iter()
                .map(|&si| {
                    let x = &r.slots[usize::from(si)];
                    (si, x.incarnation, x.known)
                })
                .collect();
            return Some(Box::new(rows));
        }
        // The revealed object and the mask it already had, read before the op.
        if code != Some(Opcode::Reveal) || !matches!(self, M::RevealMovesCard | M::RevealTwiceHides)
        {
            return None;
        }
        let known = store::resolve(g.g.regions().slots, ObjRef::from_u32(regs[0]))
            .map_or(0, |si| g.g.regions().slots[si as usize].known);
        Some(Box::new([regs[0], regs[1], u32::from(known)]))
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        _b: &super::Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if let Some(rows) = saved.and_then(|s| s.downcast_ref::<Vec<(u16, u16, u8)>>()) {
            for &(si, inc, known) in rows {
                let x = &mut g.g.regions().slots[usize::from(si)];
                (x.incarnation, x.known) = (inc, known);
            }
            return Ok(());
        }
        let Some(&[obj, mask, known]) = saved.and_then(|s| s.downcast_ref::<[u32; 3]>()) else {
            return Ok(());
        };
        let n = g.g.regions().n;
        match self {
            M::RevealMovesCard => {
                let to = pack_dest(zone::exile(n), Pos::Top);
                g.emit(Event::zone_move(0, obj, to, Cause::Effect)).map(|_| ())
            }
            _ => {
                if let Some(si) = store::resolve(g.g.regions().slots, ObjRef::from_u32(obj)) {
                    g.g.regions().slots[si as usize].known = (known ^ mask) as u8;
                }
                Ok(())
            }
        }
    }

    fn decide<G: Layout>(self, _g: &mut Game<G>, a: &Action) -> Option<u32> {
        let handles: Vec<&str> = a
            .args
            .iter()
            .filter_map(|x| match x {
                Arg::Handle(h) => Some(h.as_str()),
                _ => None,
            })
            .collect();
        let twice = handles
            .iter()
            .enumerate()
            .any(|(i, h)| handles[..i].contains(h));
        (self == M::SameTargetRefused && a.verb == Verb::Cast && twice).then_some(0)
    }
}
