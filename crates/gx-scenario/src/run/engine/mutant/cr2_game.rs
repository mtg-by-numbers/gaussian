//! `gx-scenario::run::engine::mutant::cr2_game`: the wrong engines of the
//! wave-2 `game` lane: an effect that ends the game (CR 104.2b, 104.3f,
//! 104.4c), a deal that is not the deck (CR 100.4, 103.2a), a random result
//! no generator gave (CR 100.3) and a loss that ends a game with seats left
//! (CR 104.3). Only this group's hooks run while one of its mutations is
//! active.

use super::hooks::Hooks;
use crate::run::Refusal;
use crate::run::engine::{Game, Layout};
use gx_prog::card::{DeckFacts, Identity, Kinds};
use gx_prog::format::Format;
use gx_prog::op::Opcode;
use gx_state::zone;
use std::any::Any;

group! {
    Cr2Game;
    /// WIN_GAME does nothing: the game does not end (CR 104.2b broken).
    WinGameIgnored,
    /// DRAW_GAME does nothing: the game goes on (CR 104.4c broken).
    DrawGameIgnored,
    /// WIN_GAME names a seat that has already lost the winner anyway
    /// (CR 104.3f broken).
    LostSeatWins,
    /// EXCHANGE_LIFE swaps the totals whatever "can't gain" or "can't lose"
    /// says (CR 119.7, 119.8 broken).
    ExchangeIgnoresCant,
    /// A constructed deck has no minimum size (CR 100.2a broken).
    ConstructedSizeIgnored,
    /// A constructed deck has no copy limit (CR 100.2a broken).
    ConstructedCopiesIgnored,
    /// A constructed deck needs one card fewer than sixty (CR 100.2a broken).
    ConstructedMinimumFiftyNine,
    /// A constructed deck may hold five copies of a card that is not a basic
    /// land (CR 100.2a broken).
    ConstructedFiveCopies,
    /// A limited deck is held to the constructed numbers (CR 100.2b broken).
    LimitedAsConstructed,
    /// A Commander deck is held to the constructed numbers only (CR 100.2c).
    CommanderAsConstructed,
    /// A deck check reads no colour identity (CR 903.4 broken).
    IdentityNotRead,
    /// A basic land is not basic and any other land is (CR 205.4c, 305.8).
    BasicSupertypeInverted,
    /// Commanders stay in the library at the deal (CR 103.2c broken).
    CommanderStaysInDeck,
    /// A multiplayer game's first mulligan counts toward the bottoming
    /// (CR 800.6, 903.12g broken).
    FirstMulliganCounted,
    /// A multiplayer game's starting seat skips its first draw (CR 800.7).
    StartingSeatSkipsDraw,
    /// The first turn goes to the seat after the starting seat (CR 103.8).
    FirstTurnPassedOn,
    /// A Commander deck may carry a sideboard of fifteen (CR 903.5f broken).
    CommanderSideboardAllowed,
    /// A constructed sideboard has no size limit (CR 100.4a broken).
    ConstructedSideboardUnbounded,
    /// A Brawl game starts at the Commander life, 40 (CR 103.4d, 119.1d broken).
    BrawlStartsAtForty,
    /// A layer-2 control effect for a departed seat applies anyway and moves
    /// control to that departed seat (CR 800.4b broken).
    DepartedSeatControlApplied,
    /// A card put onto the battlefield under a departed seat's control enters
    /// instead of staying in its zone (CR 800.4b broken).
    DepartedSeatEntryAllowed,
    /// The deal puts a card the seat did not register into its library, as if
    /// a sideboard card were part of the deck (CR 100.4, 103.2a broken).
    SideboardDealt,
    /// A coin flip or a die roll draws no random result: the generator is
    /// asked for nothing and the effect reads a stale register (CR 100.3).
    ChanceIgnored,
    /// One seat's loss ends the whole game, whatever seats remain (CR 104.3).
    LossEndsGame,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::WinGameIgnored, &["104.2", "104.2b"]),
    (M::DrawGameIgnored, &["104.4", "104.4c"]),
    (M::LostSeatWins, &["104.3f"]),
    (M::ExchangeIgnoresCant, &["119.7", "119.8"]),
    (M::ConstructedSizeIgnored, &["100.2", "100.2a"]),
    (M::ConstructedCopiesIgnored, &["100.2", "100.2a"]),
    (M::LimitedAsConstructed, &["100.2b"]),
    (M::CommanderAsConstructed, &["100.2c"]),
    (M::IdentityNotRead, &["903.4"]),
    (M::BasicSupertypeInverted, &["205.4c", "305.8"]),
    (M::CommanderStaysInDeck, &["103.2", "103.2c"]),
    (M::FirstMulliganCounted, &["800.6", "903.12g"]),
    (M::StartingSeatSkipsDraw, &["800.7"]),
    (M::FirstTurnPassedOn, &["103.8"]),
    (M::CommanderSideboardAllowed, &["903.5f"]),
    (M::ConstructedSideboardUnbounded, &["100.4a"]),
    (M::BrawlStartsAtForty, &["103.4d", "119.1d"]),
    (M::SideboardDealt, &["100.1", "100.1a", "100.1b", "100.4", "103.2a"]),
    (M::ChanceIgnored, &["100.3"]),
    (M::LossEndsGame, &["104.3"]),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ConstructedMinimumFiftyNine,
        &["100.2"],
        &["a-real-constructed-deck-needs-sixty-cards-and-four-copies"],
    ),
    (
        M::ConstructedFiveCopies,
        &["100.2"],
        &["a-real-constructed-deck-needs-sixty-cards-and-four-copies"],
    ),
    (
        M::DepartedSeatControlApplied,
        &["800.4b"],
        &["a-control-effect-for-a-departed-seat-changes-nothing"],
    ),
    (
        M::DepartedSeatEntryAllowed,
        &["800.4b"],
        &["a-permanent-does-not-enter-under-a-departed-seat"],
    ),
];

/// The turn-begin event's ordinal, to find the first turn.
const TURN_BEGIN: u8 = gx_state::event::EventKind::TurnBegin as u8;

impl Hooks for M {
    fn deck_format(self, f: &mut Format) {
        match self {
            M::ConstructedSizeIgnored => (f.deck_min, f.deck_max) = (0, None),
            M::ConstructedCopiesIgnored => f.copies = u8::MAX,
            M::ConstructedMinimumFiftyNine => f.deck_min = 59,
            M::ConstructedFiveCopies => f.copies = 5,
            M::LimitedAsConstructed => (f.deck_min, f.copies) = (60, 4),
            M::CommanderAsConstructed => {
                (f.deck_min, f.deck_max, f.copies) = (60, None, 4);
            }
            M::CommanderSideboardAllowed if f.commander.is_some() => f.sideboard = 15,
            M::ConstructedSideboardUnbounded if f.commander.is_none() => f.sideboard = u8::MAX,
            _ => {}
        }
    }

    fn start_life(self, row: u8, _seats: u8, life: i32) -> i32 {
        let brawl = gx_prog::format::format(row).is_some_and(|f| f.id == gx_prog::format::FormatId::Brawl);
        if self == M::BrawlStartsAtForty && brawl { 40 } else { life }
    }

    fn deck_facts(self, f: &mut DeckFacts) {
        match self {
            M::IdentityNotRead => f.identity = Identity::NONE,
            M::BasicSupertypeInverted => {
                f.kinds = if f.kinds.has(Kinds::BASIC) {
                    Kinds(f.kinds.0 & !Kinds::BASIC.0)
                } else {
                    f.kinds.or(Kinds::BASIC)
                };
            }
            _ => {}
        }
    }

    fn dealt<G: Layout>(self, g: &mut Game<G>) -> Result<(), Refusal> {
        if self == M::SideboardDealt {
            return deal_sideboard(g);
        }
        if self != M::CommanderStaysInDeck {
            return Ok(());
        }
        let n = g.n();
        let moves: Vec<(u16, usize)> = {
            let r = g.g.regions();
            zone::segment(r.order, r.zones, r.index, zone::command(n))
                .iter()
                .filter_map(|&s| r.slots.get(s as usize).map(|x| (s, x.owner() as usize)))
                .collect()
        };
        for (slot, owner) in moves {
            let to = zone::library(owner);
            g.move_slot_dirty(slot as usize, zone::command(n), to, zone::Pos::Bottom)?;
        }
        Ok(())
    }

    fn op<G: Layout>(self, g: &mut Game<G>, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        match (self, code) {
            (M::WinGameIgnored, Opcode::WinGame) | (M::DrawGameIgnored, Opcode::DrawGame) => {
                Some(1)
            }
            // CR 100.3 broken: no random result is drawn, so the effect reads
            // a register the flip or roll never wrote.
            (M::ChanceIgnored, Opcode::Flip | Opcode::Roll) => Some(1),
            (M::DepartedSeatEntryAllowed, Opcode::PutOntoBattlefield) => {
                let (obj, seat) = (regs[0], regs[1] as u8);
                let left = left_mask(g);
                if seat < 8 && left & (1u8 << seat) != 0 {
                    let bf = zone::battlefield(g.n());
                    let ev = gx_state::event::Event::zone_move(
                        0,
                        obj,
                        zone::pack_dest(bf, zone::Pos::Top),
                        zone::Cause::Effect,
                    );
                    let _ = g.emit(ev);
                    return Some(1);
                }
                None
            }
            _ => None,
        }
    }

    fn before<G: Layout>(
        self,
        _g: &mut Game<G>,
        code: Option<Opcode>,
        regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        // The seat WIN_GAME names, or the two seats EXCHANGE_LIFE names,
        // read before the action.
        match (self, code) {
            (M::LostSeatWins, Some(Opcode::WinGame)) => Some(Box::new([regs[0], 0])),
            (M::ExchangeIgnoresCant, Some(Opcode::ExchangeLife)) => {
                Some(Box::new([regs[0], regs[1]]))
            }
            _ => None,
        }
    }

    /// A routine's assembly text as the wrong engine reads it: under
    /// [`M::ChanceIgnored`] a coin flip or a die roll draws no random result,
    /// so its destination register loads 0 (CR 100.3 broken).
    fn text(self, t: &str) -> Option<String> {
        if self != M::ChanceIgnored {
            return None;
        }
        Some(
            t.split(';')
                .map(|s| {
                    let trimmed = s.trim_start();
                    let rest = trimmed
                        .strip_prefix("FLIP ")
                        .or_else(|| trimmed.strip_prefix("ROLL "));
                    match rest {
                        Some(r) => {
                            let dst = r.split(',').next().unwrap_or("r0").trim();
                            format!("LOAD {dst}, #0")
                        }
                        None => s.to_string(),
                    }
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }

    fn after<G: Layout>(
        self,
        g: &mut Game<G>,
        b: &super::Before,
        saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        if self == M::DepartedSeatControlApplied && b.decided {
            apply_departed_control(g)?;
            return Ok(());
        }
        if self == M::LossEndsGame {
            end_on_one_loss(g);
        }
        if b.decided && g.log.of(TURN_BEGIN) == 1 {
            match self {
                M::FirstMulliganCounted if b.turns == 0 && g.seats > 2 => {
                    return move_one(g, 0, true);
                }
                M::StartingSeatSkipsDraw if g.g.regions().turn_plan.cursor >= MAIN1 => {
                    let a = usize::from(g.g.regions().turn_plan.active);
                    return move_one(g, a, false);
                }
                M::FirstTurnPassedOn if g.g.regions().turn_plan.cursor >= 1 => {
                    let n = g.seats;
                    let a = g.g.regions().turn_plan.active;
                    if a == 2 {
                        let next = (a + 1) % n;
                        g.g.regions().turn_plan.active = next;
                        g.g.regions().header.seat_fields[2] = next;
                    }
                }
                _ => {}
            }
        }
        let Some(&[seat, other]) = saved.and_then(|s| s.downcast_ref::<[u32; 2]>()) else {
            return Ok(());
        };
        if self == M::ExchangeIgnoresCant {
            let (x, y) = (seat as usize, other as usize);
            let (lx, ly) = (b.lives.get(x).copied(), b.lives.get(y).copied());
            if let (Some(lx), Some(ly)) = (lx, ly) {
                let seats = &mut g.g.regions().seats;
                if let Some(s) = seats.get_mut(x) {
                    s.life = ly;
                }
                if let Some(s) = seats.get_mut(y) {
                    s.life = lx;
                }
            }
            return Ok(());
        }
        use gx_state::store::d13_multiplayer::SeatHeader;
        let (flags, winners) = (
            core::mem::offset_of!(SeatHeader, flags),
            core::mem::offset_of!(SeatHeader, winners),
        );
        let f = &mut g.g.regions().header.seat_fields;
        if let (Some(over), true) = (f.get(flags).copied(), seat < 8)
            && over & gx_state::event::verify::GAME_OVER == 0
        {
            f[winners] = 1 << seat;
            f[flags] = over | gx_state::event::verify::GAME_OVER;
        }
        Ok(())
    }
}

/// The main phase's index in `dsl::STEPS`.
const MAIN1: u8 = 3;

/// A card of seat `s` moves: its last hand card to the bottom of its
/// library (`down`), or its top library card into its hand's place when
/// the hand already holds eight (the draw undone).
fn move_one<G: Layout>(g: &mut Game<G>, s: usize, down: bool) -> Result<(), Refusal> {
    let (hand, lib) = (zone::hand(s), zone::library(s));
    let slot = {
        let r = g.g.regions();
        let seg = zone::segment(r.order, r.zones, r.index, hand);
        if down || seg.len() == 8 {
            seg.last().copied()
        } else {
            None
        }
    };
    match slot {
        Some(slot) => g.move_slot_dirty(slot as usize, hand, lib, zone::Pos::Bottom),
        None => Ok(()),
    }
}

/// CR 100.4, 103.2a broken: the deal adds one card to every seat's library,
/// as if a sideboard card were dealt with the deck. The extra card is a copy
/// of the deck's own bottom card (the wrong engine has no name to read), so
/// the library holds one card more than the seat registered.
fn deal_sideboard<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    let n = g.n();
    let mut adds: Vec<(u8, usize, u16)> = Vec::new();
    {
        let r = g.g.regions();
        for seat in 0..n as u8 {
            let lib = zone::library(usize::from(seat));
            let card = zone::segment(r.order, r.zones, r.index, lib)
                .last()
                .and_then(|&s| r.slots.get(s as usize))
                .map(|s| s.card);
            let free = (0..r.slots.len()).find(|&i| zone::bit(r.free, i));
            if let (Some(card), Some(free)) = (card, free) {
                adds.push((seat, free, card));
            }
        }
    }
    for (seat, slot, card) in adds {
        let lib = zone::library(usize::from(seat));
        let ev = gx_state::event::Event::zone_move(
            0,
            slot as u32,
            zone::pack_dest(lib, zone::Pos::Bottom),
            zone::Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(seat) << 24);
        let _ = g.emit(ev);
    }
    Ok(())
}

/// CR 104.3 broken: the first seat that leaves ends the game, whatever seats
/// remain; the end names no winner, so the survivors see a draw.
fn end_on_one_loss<G: Layout>(g: &mut Game<G>) {
    use gx_state::event::verify::GAME_OVER;
    use gx_state::store::d13_multiplayer::SeatHeader;
    let left = left_mask(g);
    if left == 0 || left.count_ones() as usize >= g.n() {
        return;
    }
    let (flags, winners) = (
        core::mem::offset_of!(SeatHeader, flags),
        core::mem::offset_of!(SeatHeader, winners),
    );
    let f = &mut g.g.regions().header.seat_fields;
    if let Some(over) = f.get(flags).copied()
        && over & GAME_OVER == 0
    {
        f[winners] = 0;
        f[flags] = over | GAME_OVER;
    }
}

/// The header's left seat mask (13-seat-header.toml).
fn left_mask<G: Layout>(g: &mut Game<G>) -> u8 {
    g.g.regions()
        .header.seat_fields
        .get(core::mem::offset_of!(
            gx_state::store::d13_multiplayer::SeatHeader,
            left
        ))
        .copied()
        .unwrap_or(0)
}

/// CR 800.4b broken: applies any live `Op::Control` record targeting a departed
/// seat directly via `ControlChange`, emulating a missing layer-2 skip.
fn apply_departed_control<G: Layout>(g: &mut Game<G>) -> Result<(), Refusal> {
    use gx_state::event::{Event, EventKind};
    use gx_state::store::{self, ObjRef};
    use gx_view::ce::part::{Op, Part};

    let left = left_mask(g);
    if left == 0 {
        return Ok(());
    }
    let bf = zone::battlefield(g.n());
    let mut todo: Vec<(u32, u8)> = Vec::new();
    {
        let r = g.g.regions();
        for (k, rec) in r.ce.iter().enumerate() {
            if r.ce_free
                .get(k / 32)
                .is_none_or(|w| w & (1 << (k % 32)) != 0)
            {
                continue;
            }
            let Some(p) = gx_view::ce::part_of(&g.prog, rec.routine, rec.part) else {
                continue;
            };
            if p.op != Op::Control {
                continue;
            }
            let seat = match (p.arg, p.from_regs) {
                (_, true) => rec.regs[0] as u8,
                (Part::EFFECT_CONTROLLER, false) => rec.controller(),
                (a, false) => a as u8,
            };
            if seat >= 8 || left & (1u8 << seat) == 0 {
                continue;
            }
            let Some(si) = store::resolve(r.slots, ObjRef::from_u32(rec.scope)) else {
                continue;
            };
            if r.slots
                .get(usize::from(si))
                .is_some_and(|s| s.zone == bf && s.controller() != seat)
            {
                todo.push((rec.scope, seat));
            }
        }
    }
    for (obj, seat) in todo {
        let ev = Event::new(EventKind::ControlChange, 0)
            .with_a(obj)
            .with_seat(seat);
        g.emit(ev)?;
    }
    Ok(())
}
