//! `gx-core::control::game::setup`: the start of a game and the deal helpers.
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).
//! Rules: [100 to 105](../../../../../docs/rules/100-105-general.md).
//!
//! A pure move out of `game.rs`: [`start`] and its variants, the `GameSetup`
//! row, slot lookup, and the shuffle, seating and opening-hand helpers.

use gx_state::event::{EmitStore, Event, Purpose, SourceFlag, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::{ChanceSource, Rng, Xoshiro256};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::attraction;

use super::{OPENING_HAND, Options, Setup, pc};
use crate::control::{Ctx, FrameKind, GameStore, StepError, step};

/// Starts a game: checks the setup (seat count, slots for every card),
/// then pushes the `Game` frame at [`pc::DEAL`], emits `GameSetup`, creates
/// every deck card in its owner's library, sets starting life and records it
/// in each seat's facts record. A store
/// that already has frames, or a setup that does not fit, is refused with
/// nothing written (Neon-218 F10).
pub fn start<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
) -> Result<(), StepError> {
    start_with(cx, setup, Options::DEFAULT)
}

/// [`start`] with game options.
pub fn start_with<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
) -> Result<(), StepError> {
    start_inner(cx, setup, options, false)
}

/// [`start_with`] where the winner of the random result chooses the
/// starting seat (CR 103.1): the deal stops at one `Choose` listing every
/// live seat, and its answer is the starting seat. [`start`] and
/// [`start_with`] keep the random result as the starting seat.
pub fn start_choosing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
) -> Result<(), StepError> {
    start_inner(cx, setup, options, true)
}

pub(super) fn start_inner<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    setup: &Setup<'_>,
    options: Options,
    ask: bool,
) -> Result<(), StepError> {
    let n = setup.decks.len();
    if cx.g.regions().control.depth != 0 {
        return Err(StepError::Started);
    }
    let Some(fmt) = gx_prog::format::format(setup.format) else {
        return Err(StepError::BadSetup);
    };
    if !(2..=cx.layout_seats()).contains(&n) {
        return Err(StepError::BadSetup);
    }
    let cards: usize = setup.decks.iter().map(|d| d.len()).sum();
    let free = {
        let r = cx.g.regions();
        (0..r.slots.len()).filter(|&i| zone::bit(r.free, i)).count()
    };
    if cards > free {
        return Err(no_slot());
    }
    let life = if setup.life == 0 {
        // Engine point (CR 903.7): the row's life is not read; a seat starts at 20.
        u32::from(if gx_state::mutant::on("commander-life-twenty") {
            20
        } else {
            start_life(fmt, n as u8)
        })
    } else {
        setup.life
    };
    if i32::try_from(life).is_err() {
        return Err(StepError::BadSetup);
    }
    // The seat facts record keeps the starting life in one byte (D-ARCH1 row 4:
    // per-seat game facts go to the seat facts record). CR 103.4 and 119.1
    // number 20, 30 and 40, so only a setup no format row produces is refused
    // here, before anything is written.
    let start = u8::try_from(life).map_err(|_| StepError::BadSetup)?;
    cx.push(FrameKind::Game, pc::DEAL, &[])?;
    let b = cx.batch()?;
    // Starting life is set, not gained (CR 103.4, 119.1): `GameSetup`
    // writes it, so no `GainLife` row and no `LIFE_GAINED` tally. When
    // `setup.life` is 0, the format row's `Format::life(n)` supplies it;
    // a nonzero `setup.life` stays an explicit override.
    let ev = game_setup(b, n, 0, setup.format, life, options.autopay);
    cx.emit_with(&ev, &[])?;
    // The number every card that reads "your starting life total" wants (CR
    // 103.4, 119.1): `GameSetup` sets each seat's life, and this writes the same
    // number to the seat facts record's `start_life` byte, once per seat. It
    // comes after `GameSetup` so the fold sees the seats, and before the deck's
    // `ZoneMove` loop so a store that fails later leaves a refused setup.
    for s in 0..n {
        let ev = Event::new(gx_state::event::EventKind::Designate, b)
            .with_seat(s as u8)
            .with_c(u32::from(gx_state::facts::id::START_LIFE) | (u32::from(start) << 8));
        cx.emit_with(&ev, &[])?;
    }
    for (s, deck) in setup.decks.iter().enumerate() {
        for &card in deck.iter() {
            let slot = free_slot(cx.g).ok_or_else(no_slot)?;
            let ev = Event::zone_move(
                b,
                slot as u32 | (card as u32) << 16,
                pack_dest(zone::library(s), Pos::Bottom),
                Cause::Create,
            )
            .with_b(card as u32 | (s as u32) << 24);
            cx.emit_with(&ev, &[])?;
        }
    }
    if ask {
        let at = cx.top().ok_or(StepError::NoGame)?.at as usize;
        cx.set(at + super::KEPT, 1, super::ASK_START)?;
    }
    Ok(())
}

pub(super) fn game_setup(
    b: u16,
    seats: usize,
    start: u8,
    format: u8,
    life: u32,
    autopay: bool,
) -> Event {
    Event::new(gx_state::event::EventKind::GameSetup, b)
        .with_seat(start)
        .with_b(life)
        .with_c(seats as u32 & 0xff | (format as u32) << 8 | u32::from(autopay) << 16)
}

pub(super) fn no_slot() -> StepError {
    StepError::NoSlot
}

pub(super) fn free_slot<G: EmitStore>(g: &mut G) -> Option<u16> {
    let r = g.regions();
    // The lowest free slot is at most the high-water mark (01).
    let hi = usize::from(r.header.slot_high) + 1;
    (0..r.slots.len().min(hi))
        .find(|&i| zone::bit(r.free, i))
        .map(|i| i as u16)
}

pub(super) fn nth_of<G: EmitStore>(g: &mut G, z: u8, k: usize) -> Option<ObjRef> {
    let r = g.regions();
    let slot = *zone::segment(r.order, r.zones, r.index, z).get(k)?;
    let incarnation = r.slots.get(slot as usize)?.incarnation;
    Some(ObjRef { slot, incarnation })
}

/// Stages seat `s`'s seven opening draws from row `from` of `env.staged`
/// (CR 103.5); `act` names each card (W4-13). Returns the next free row.
pub(super) fn stage_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    from: usize,
    s: usize,
) -> Result<usize, StepError> {
    for i in 0..OPENING_HAND {
        step::stage(cx, from + i, Event::draw(0, s as u8, 0))?;
    }
    Ok(from + OPENING_HAND)
}

/// Shuffles seat `s`'s library through the env's chance source (CR 103.3,
/// 701.24a): `Rng` lets the fold draw from the store's generator; any other
/// source writes its order into `Env::staging` and the event carries it.
pub(super) fn shuffle<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    if C::FLAG == SourceFlag::Rng {
        cx.emit_with(&Event::shuffle(b, s as u8, 0, SourceFlag::Rng), &[])?;
        return Ok(());
    }
    let len = {
        let r = cx.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::library(s)).len()
    };
    let env = &mut *cx.env;
    let order = env.staging.get_mut(..len).ok_or(StepError::BadSetup)?;
    env.chance.shuffle(order).map_err(StepError::Chance)?;
    let ev = Event::shuffle(b, s as u8, 0, C::FLAG);
    emit::<J, L, G>(
        cx.g,
        cx.d,
        cx.log,
        &ev,
        cx.env.staging.get(..len).unwrap_or(&[]),
    )?;
    Ok(())
}

/// Puts the Attractions of seat `s`'s shuffled cards into its Attraction deck, in the order the shuffle gave them
/// (CR 718.2, 103.3): one shuffle of all its cards puts each part of them into a random order. So the decklist is one
/// list, and an Attraction is in the library only until the deal.
pub(super) fn part_attractions<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !attraction::any(prog) || gx_state::mutant::on("attractions-stay-in-the-library") {
        return Ok(());
    }
    let mut k = 0;
    while let Some(o) = nth_of(cx.g, zone::library(s), k) {
        let r = cx.g.regions();
        let slot = r.slots.get(usize::from(o.slot));
        if slot.is_some_and(|x| attraction::has_back(prog, x)) {
            let to = pack_dest(zone::attraction_deck(s), Pos::Bottom);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), to, Cause::Effect), &[])?;
        } else {
            k += 1;
        }
    }
    Ok(())
}

/// Puts the first three sticker sheets of seat `s`'s shuffled cards into the command zone, face up, and takes the
/// others out of the game: three of its sheets at random, or all of up to three (CR 123.2a to 123.2c, 103.2d).
pub(super) fn part_stickers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    b: u16,
    s: usize,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_stickers() {
        return Ok(());
    }
    let (mut k, mut chosen) = (0, 0);
    while let Some(o) = nth_of(cx.g, zone::library(s), k) {
        let r = cx.g.regions();
        let command = zone::command(r.n);
        let slot = r.slots.get(usize::from(o.slot));
        if !slot.is_some_and(|x| prog.sticker_sheet(x.card).is_some()) {
            k += 1;
            continue;
        }
        // Engine point (CR 123.2a): wrong, a player has the stickers of all their sheets.
        let (to, why) = if chosen < 3 || gx_state::mutant::on("every-sheet-is-chosen") {
            (command, Cause::Effect)
        } else {
            (zone::NONE, Cause::Cease)
        };
        chosen += 1;
        cx.emit_with(
            &Event::zone_move(b, o.to_u32(), pack_dest(to, Pos::Bottom), why),
            &[],
        )?;
    }
    Ok(())
}

/// The starting seat: a random result through the env's source (CR 103.1).
pub(super) fn seating<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
) -> Result<u32, StepError> {
    if C::FLAG == SourceFlag::Rng {
        // The generator is read from a copy and the fold checks the same
        // value (03 "Randomness").
        let state = Xoshiro256::from_bytes(&cx.g.regions().header.rng)
            .ok_or(StepError::Emit(gx_state::event::EmitError::Unseeded))?;
        Rng::new(state)
            .chance(Purpose::Seating, n as u32)
            .map_err(StepError::Chance)
    } else {
        cx.env
            .chance
            .chance(Purpose::Seating, n as u32)
            .map_err(StepError::Chance)
    }
}

/// The first live seat at or after `from` in seat order (CR 800.4j).
pub(super) fn live_from(from: usize, live: u8, n: usize) -> Option<usize> {
    (0..n)
        .map(|k| (from + k) % n)
        .find(|&s| live & (1 << s) != 0)
}

/// The starting life of format row `fmt` at `n` seats (CR 103.4, 119.1).
fn start_life(fmt: &gx_prog::format::Format, n: u8) -> u8 {
    // Engine point (CR 119.1): wrong, every format starts at the Commander life.
    if gx_state::mutant::on("start-at-commander-life") {
        return gx_prog::format::format(gx_prog::format::FormatId::Commander as u8)
            .map_or(40, |f| f.life(n));
    }
    // Engine point (CR 119.1d): wrong, the life is read for four seats at any count.
    fmt.life(if gx_state::mutant::on("life-read-for-four-seats") {
        4
    } else {
        n
    })
}
