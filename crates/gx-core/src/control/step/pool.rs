//! `gx-core::control::step::pool`: unspent mana empties as a step ends (CR
//! 500.5, 106.4), except the types a seat's retained-mana rule keeps
//! (`gx_prog::player_rule::kind::RETAIN_MANA`) and the units that persist (CR 106.4, 611.2a):
//! `gx_prog::mana_rider::persists_turn` until the cleanup step's 514.2 turns them plain ([`wear`]),
//! `persists_combat` until the step that ends the combat phase does (CR 511.3). What would empty
//! becomes mana of another type while a rule of the seat says so, with what it carries (CR 614.1a); the
//! seat says which when two rules differ (CR 616.1, [`settle`]). What is lost costs life under a rule
//! that says so (CR 119.3).
//!
//! Cost: a pool that holds nothing emits nothing. The end of a step reads every pool in whole words
//! ([`any_full`]) and stops there when all are empty; [`empty_full`] does the rest, and only a program with
//! such a rule (`Program::has_retain_mana`) runs [`by_rules`], which walks the battlefield for it.

use gx_prog::mana_rider::{self as rider, persists_combat, persists_turn};
use gx_prog::player_rule::retain::{BECOMES, COSTS_LIFE};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, GameStore, SBA, StepError, choose};
use crate::control::player_rules;
use crate::mana::typed::kind;

/// What a seat's rules do with its unspent mana as a step ends (CR 500.5).
#[derive(Clone, Copy, Default)]
struct Kept {
    /// The types it keeps, bit `t` for type `t` (W U B R G C).
    types: u8,
    /// The types that the rest becomes instead of being lost, a bit for each that some rule says.
    becomes: u8,
    /// The seat loses 1 life for each mana it loses, however many rules say so.
    costs_life: bool,
}

impl Kept {
    /// Whether two rules say that the rest becomes different types: which one applies is the seat's choice
    /// (CR 616.1).
    const fn open(self) -> bool {
        self.becomes.count_ones() > 1
    }

    /// The one type that the rest becomes.
    const fn one(self) -> Option<u8> {
        if self.becomes.count_ones() == 1 {
            Some(self.becomes.trailing_zeros() as u8)
        } else {
            None
        }
    }
}

/// What seat `s` keeps through a step end: the `n` of each of its retained-mana rules (CR 500.5).
#[cold]
#[inline(never)]
fn kept<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: u8,
) -> Result<Kept, StepError> {
    let mut out = Kept::default();
    // Wrong engine (scenario mutant): the rule is ignored.
    if gx_state::mutant::on("retain-mana-ignored") {
        return Ok(out);
    }
    let bit = |t: u8| 1u8.checked_shl(u32::from(t)).unwrap_or(0);
    player_rules::each(cx, s, gx_prog::player_rule::kind::RETAIN_MANA, |r| {
        match r.n {
            COSTS_LIFE => out.costs_life = true,
            n if n < BECOMES => out.types |= bit(n),
            // Engine point (CR 614.1a): wrong, what would be lost is lost.
            _ if gx_state::mutant::on("unspent-mana-does-not-change") => {}
            n => out.becomes |= bit(n - BECOMES),
        }
    })?;
    // Engine point (CR 616.1): wrong, the first type stands and nobody is asked.
    if gx_state::mutant::on("unspent-mana-type-not-asked") {
        out.becomes &= out.becomes.wrapping_neg();
    }
    Ok(out)
}

/// Whether a pool cell is mana the seat keeps: of a kept type, whatever it may be spent on and
/// whatever spending it does (CR 500.5, 106.6), or a persisting unit (CR 106.4, 611.2a), one that
/// persists until end of combat only while `combat` goes on (CR 511.3), and after it by a kept
/// type alone (the caller turns it plain). What is kept keeps its class.
fn keeps(cell: u32, types: u8, combat: bool) -> bool {
    let key = mana::key_of(cell);
    let class = kind(key);
    // Engine points (CR 500.5): wrong, a kept type does not count for a unit that persisted, or for one
    // with a restriction or a rider.
    let counts = match class {
        0 => true,
        c if persists_combat(c) => !gx_state::mutant::on("mana-combat-persist-kept-type-ignored"),
        _ => !gx_state::mutant::on("mana-restricted-kept-type-ignored"),
    };
    (persists_turn(class) && !gx_state::mutant::on("mana-persist-ignored"))
        || (persists_combat(class) && combat)
        || (counts && types & 1u8.checked_shl(u32::from(mana::ty(key))).unwrap_or(0) != 0)
}

/// CR 500.5: unspent mana empties from each seat's pool as the step ends;
/// `EmptyPool` is emitted only for a pool that holds something that does not
/// stay. Mana a retained-mana rule keeps (CR 106.4), and mana that persists
/// (CR 106.4, 611.2a), is added back, cell by cell, after the pool empties.
/// `step` is the step that ends, `at` its frame and `b` the batch of its end.
///
/// `false` when something stands above the step first: the question which of two types a seat's mana becomes
/// (CR 616.1), or the replacement of the life that the lost mana costs. The step then ends when it is done.
pub(super) fn empty_pools<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, b): (u16, u16),
    step: u8,
) -> Result<bool, StepError> {
    // Engine point (CR 703.4q): wrong, unspent mana stays as a step ends.
    if gx_state::mutant::on("mana-kept-across-steps") {
        return Ok(true);
    }
    // The byte is set while a rule's question or its loss of life is not done, though the pools are empty.
    if !any_full(cx) && cx.read(usize::from(at) + SBA, 1) == 0 {
        return Ok(true);
    }
    empty_full(cx, (at, b), step)
}

/// Whether some seat's pool holds something. Every step's end asks it, so it reads whole words and has no
/// branch for each: a loop that stops at the first byte set may be compiled to 64 branches a pool.
#[inline(always)]
fn any_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let n = cx.seats();
    let seats = cx.g.regions().seats.iter().take(n);
    let words = seats.flat_map(|x| x.mana_pool.as_chunks::<8>().0);
    words.fold(0, |all, &w| all | u64::from_ne_bytes(w)) != 0
}

/// [`empty_pools`] where some pool holds something, or a rule about unspent mana is not done.
#[cold]
#[inline(never)]
fn empty_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, b): (u16, u16),
    step: u8,
) -> Result<bool, StepError> {
    if cx.env.derive.prog.has_retain_mana() {
        return by_rules(cx, (at, b), step);
    }
    for s in 0..cx.seats() {
        if full(cx, s) {
            empty_pool(cx, b, step, (s as u8, Kept::default()))?;
        }
    }
    Ok(true)
}

/// [`empty_pools`] in a program with a rule about unspent mana.
#[cold]
#[inline(never)]
fn by_rules<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, b): (u16, u16),
    step: u8,
) -> Result<bool, StepError> {
    if settle(cx, (at, b), step)? {
        return Ok(false);
    }
    let mut rows = 0;
    for s in 0..cx.seats() {
        if !full(cx, s) {
            continue;
        }
        let seat = s as u8;
        let kept = kept(cx, seat)?;
        // What [`settle`] changed is there as it is. A seat it had nothing to ask still loses the mark of mana
        // that lasted until combat ends (CR 511.3).
        if kept.open()
            && (gx_state::mutant::on("mana-kept-by-colour-keeps-its-mark")
                || loses(cx, step, (seat, kept)))
        {
            continue;
        }
        let lost = empty_pool(cx, b, step, (seat, kept))?;
        if kept.costs_life && lost != 0 && !gx_state::mutant::on("lost-mana-costs-no-life") {
            super::stage(
                cx,
                rows,
                Event::new(K::LoseLife, 0).with_seat(seat).with_b(lost),
            )?;
            rows += 1;
        }
    }
    if rows != 0 {
        // CR 119.3: all of it at once. The pools are empty when the step comes back to its end.
        super::propose(cx, at, rows)?;
        return Ok(false);
    }
    let byte = usize::from(at) + SBA;
    if cx.read(byte, 1) != 0 {
        cx.set(byte, 1, 0)?;
    }
    Ok(true)
}

/// Whether the pool of seat `s` holds something.
fn full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    s: usize,
) -> bool {
    let seats = cx.g.regions().seats;
    seats
        .get(s)
        .is_some_and(|x| x.mana_pool.iter().any(|&v| v != 0))
}

/// CR 616.1, 101.4: asks each seat in turn order whose mana two rules would turn into different types which one
/// applies, and changes that mana as it answers. `true` while a question is open. The step frame's `sba` byte
/// holds the place in turn order that was asked, from 1, with the answer above it ([`answered`]).
#[cold]
#[inline(never)]
fn settle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (at, b): (u16, u16),
    step: u8,
) -> Result<bool, StepError> {
    let byte = usize::from(at) + SBA;
    let word = cx.read(byte, 1) as u8;
    let (mut asked, said) = (word & 0xF, (word >> 4).checked_sub(1));
    let (first, n) = (usize::from(super::active(cx.g)), cx.seats());
    for k in usize::from(asked.saturating_sub(1))..n {
        let s = (first + k) % n;
        let here = asked == k as u8 + 1;
        asked = 0;
        // A place that was asked and gave no answer is that of a seat that has left (CR 800.4a).
        if !full(cx, s) || here && said.is_none() {
            continue;
        }
        let seat = s as u8;
        let rules = kept(cx, seat)?;
        if !rules.open() || !loses(cx, step, (seat, rules)) {
            continue;
        }
        if here && let Some(t) = said {
            let one = Kept {
                becomes: 1 << t,
                ..rules
            };
            empty_pool(cx, b, step, (seat, one))?;
            continue;
        }
        cx.set(byte, 1, k as u64 + 1)?;
        let spec = choose::Spec {
            kind: choose::kind::OPTION,
            seat,
            min: 1,
            max: 1,
            apnap: false,
            dest: at,
            reg: 0,
        };
        let ask = choose::push(cx, &spec)?;
        // An option is a mana type; the types no rule says are left out.
        choose::option::set_count(cx, ask, mana::TYPES as u8)?;
        choose::option::bar(cx, ask, (!rules.becomes).into())?;
        return Ok(true);
    }
    // The byte is left at the last place while the rest of the end runs, so that no seat is asked again.
    if word != 0 && word != 0xF {
        cx.set(byte, 1, 0xF)?;
    }
    Ok(false)
}

/// Writes the mana type `t` that the seat [`settle`] asked chose into the step frame at `at`.
pub(in crate::control) fn answered<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    t: u32,
) -> Result<(), StepError> {
    let byte = usize::from(at) + SBA;
    let asked = cx.read(byte, 1) & 0xF;
    cx.set(byte, 1, asked | u64::from(t + 1) << 4)
}

/// Whether combat goes on for the units that persist until it ends (CR 511.3).
fn in_combat<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
) -> bool {
    // Wrong engines (scenario mutants): such mana goes with its step, or stays past combat.
    !gx_state::mutant::on("mana-combat-persist-ignored")
        && (!super::super::turn_end::combat_ends(cx, step)
            || gx_state::mutant::on("mana-combat-persist-past-combat"))
}

/// Whether some mana of `seat` would be lost as `step` ends.
fn loses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    step: u8,
    (seat, rules): (u8, Kept),
) -> bool {
    let combat = in_combat(cx, step);
    let cells = crate::mana::pool(cx.g, seat);
    (cells.iter()).any(|&c| mana::count(c) != 0 && !keeps(c, rules.types, combat))
}

/// [`empty_pools`] of `seat`, whose pool holds something: how much mana it loses.
#[inline(never)]
fn empty_pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    step: u8,
    (seat, rules): (u8, Kept),
) -> Result<u32, StepError> {
    let (types, becomes) = (rules.types, rules.one());
    let combat = in_combat(cx, step);
    let cells = crate::mana::pool(cx.g, seat);
    let stays = |c: &u32| mana::count(*c) != 0 && keeps(*c, types, combat);
    // CR 614.1a: what would be lost is of another type instead, and carries what it carried.
    let left = |c: &u32| match becomes {
        _ if stays(c) => Some(*c),
        Some(t) if mana::count(*c) != 0 => Some(of_type(*c, t)),
        _ => None,
    };
    let gone = cells.iter().filter(|c| left(c).is_none());
    let lost = gone.map(|&c| u32::from(mana::count(c))).sum();
    if cells.iter().all(|c| left(c).is_none()) {
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
        return Ok(lost);
    }
    // As combat ends its units turn plain. Engine point (CR 511.3): wrong, they stay marked.
    let worn = |c: u8| {
        !combat && persists_combat(c) && !gx_state::mutant::on("mana-combat-persist-never-worn")
    };
    let same = |c: &u32| !worn(kind(mana::key_of(*c)));
    // Everything in the pool stays as it is: nothing empties.
    if cells
        .iter()
        .all(|c| mana::count(*c) == 0 || left(c) == Some(*c) && same(c))
    {
        return Ok(0);
    }
    cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(seat), &[])?;
    add_back(cx, b, seat, cells.iter().filter_map(left), worn)?;
    Ok(lost)
}

/// The pool cell `c` as mana of type `t`, with its restriction, its rider and what else it is (CR 106.6).
fn of_type(c: u32, t: u8) -> u32 {
    // Engine point (CR 106.6): wrong, the mana loses what it carried.
    if gx_state::mutant::on("changed-mana-loses-its-restriction") {
        return c & !0x0FFF | (t as u32) << 8;
    }
    c & !0x0F00 | (t as u32) << 8
}

/// No row says where worn mana came from.
const NO_ROW: gx_state::journal::CapacityExceeded = gx_state::journal::CapacityExceeded {
    what: gx_state::journal::Capacity::Pool,
    need: 1,
    free: 0,
};

/// Adds each cell of `cells` back to `seat`'s emptied pool (the fold joins equal keys); a unit
/// of a persisting class that is `worn` turns plain (CR 511.3, 514.2), and still says where it came from
/// (CR 106.3; `gx_prog::mana_rider::Mark`).
fn add_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    seat: u8,
    cells: impl Iterator<Item = u32>,
    worn: impl Fn(u8) -> bool,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let (riders, only) = (prog.mana_riders(), prog.mana_only());
    for c in cells {
        let mut key = mana::key_of(c);
        if worn(kind(key)) {
            // Engine point (CR 106.3): wrong, worn mana forgets its source.
            let from = if gx_state::mutant::on("worn-mana-of-no-source") {
                0
            } else {
                rider::from_of(riders, only, mana::class(key))
            };
            let plain = rider::marked(riders, only, 0, from).ok_or(StepError::Stall(NO_ROW))?;
            key = key & !0xFF | u16::from(plain);
        }
        let mut left = mana::count(c);
        while left > 0 {
            let step = left.min(255) as u8;
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, step));
            cx.emit_with(&ev, &[])?;
            left -= u16::from(step);
        }
    }
    Ok(())
}

/// CR 514.2: as the cleanup step's "until end of turn" effects end, each seat's persisting units
/// become plain mana, which the cleanup step's end empties. Mana made later in the cleanup step
/// (CR 514.3a) stays until the next cleanup's 514.2.
#[inline(always)]
pub(super) fn wear<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if gx_state::mutant::on("mana-persist-past-cleanup") {
        return Ok(());
    }
    for s in 0..cx.seats() {
        let cells = crate::mana::pool(cx.g, s as u8);
        let persists = |c: &u32| mana::count(*c) != 0 && persists_turn(kind(mana::key_of(*c)));
        if !cells.iter().any(persists) {
            continue;
        }
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::EmptyPool, b).with_seat(s as u8), &[])?;
        add_back(
            cx,
            b,
            s as u8,
            cells.iter().copied().filter(|c| mana::count(*c) != 0),
            persists_turn,
        )?;
    }
    Ok(())
}
