//! `gx-scenario::run::engine::ask`: two facts the corpus adapter reads to
//! translate an answer (docs/compliance.md): the seat a per-opponent yes/no
//! question is about (CR 702.116a), and the regeneration shields standing on
//! each permanent (CR 701.19a, 616.1).

use super::pending::Options;
use super::snapshot::{resolve_dest, resolve_obj};
use super::{CoreEngine, Counts, Either, Game, Layout, ScenarioTape, refused};
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control as ctl;
use gx_core::control::choose::kind;
use gx_core::legal::{class, code, operand::OBJECT_BASE};
use gx_state::event::EmitStore as _;
use gx_state::journal::Full;

/// Bit of the second operand of `RESELECT`: the player the creature attacks now is the one offered
/// (`gx-core::exec::reselect`, CR 508.4).
const ITS_PLAYER: u16 = 1 << 9;

/// The mana types in the order of the engine's numbers (CR 106.1b).
const MANA_TYPES: [&str; 6] = ["white", "blue", "black", "red", "green", "colorless"];

/// A permanent with regeneration shields (an `ObjRef` word) and how many: the
/// engine never asks which one is used, whatever made them (CR 701.19a).
pub type ShieldGroup = (u32, u8);

impl CoreEngine {
    /// The regeneration shields standing now, counted by recipient; `None`
    /// before a setup.
    pub fn regen_shields(&mut self) -> Option<Vec<ShieldGroup>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.regen_shields()),
            Some(Either::N4(g)) => Some(g.regen_shields()),
            Some(Either::N8(g)) => Some(g.regen_shields()),
            None => None,
        }
    }

    /// The slot of the source of the stack ability in `slot` (CR 113.7).
    pub fn ability_source(&mut self, slot: usize) -> Option<usize> {
        match &mut self.game {
            Some(Either::N2(g)) => g.ability_source(slot),
            Some(Either::N4(g)) => g.ability_source(slot),
            Some(Either::N8(g)) => g.ability_source(slot),
            None => None,
        }
    }

    /// The one seat the open choice of a defender is limited to: "that player or
    /// a planeswalker they control" (CR 508.4, 702.116a).
    pub fn defender_seat(&mut self) -> Option<u8> {
        match &mut self.game {
            Some(Either::N2(g)) => g.defender_seat(),
            Some(Either::N4(g)) => g.defender_seat(),
            Some(Either::N8(g)) => g.defender_seat(),
            None => None,
        }
    }

    /// The card of the dungeon named `name`, and its place among those the open question of
    /// `seat`'s venture offers to begin (CR 701.49a, 701.49d); `None` when no such dungeon is known.
    pub fn dungeon_begins(&mut self, seat: u8, name: &str) -> Option<(u16, Option<u32>)> {
        match &mut self.game {
            Some(Either::N2(g)) => g.dungeon_begins(seat, name),
            Some(Either::N4(g)) => g.dungeon_begins(seat, name),
            Some(Either::N8(g)) => g.dungeon_begins(seat, name),
            None => None,
        }
    }

    /// The slot of the object that asks to have the card just drawn revealed ([`Game::reveal_asker`]).
    pub fn reveal_asker(&mut self) -> Option<usize> {
        match &mut self.game {
            Some(Either::N2(g)) => g.reveal_asker(),
            Some(Either::N4(g)) => g.reveal_asker(),
            Some(Either::N8(g)) => g.reveal_asker(),
            None => None,
        }
    }

    /// Whether the spell that is the card of `handle` has an {X} in its mana cost (CR 107.3a).
    pub fn costs_x(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.costs_x(handle),
            Some(Either::N4(g)) => g.costs_x(handle),
            Some(Either::N8(g)) => g.costs_x(handle),
            None => false,
        }
    }

    /// The slots of the objects with an effect whose end the seat may pay for now (CR 116.2c); `None`
    /// in a game with no such effect.
    pub fn endable(&mut self, seat: u8) -> Option<Vec<usize>> {
        match &mut self.game {
            Some(Either::N2(g)) => g.endable(seat),
            Some(Either::N4(g)) => g.endable(seat),
            Some(Either::N8(g)) => g.endable(seat),
            None => None,
        }
    }

    /// Leaves the first turn for the opening hands the setup wrote: the seats keep or take a mulligan,
    /// from the active one on, then act with their cards, and that turn begins (CR 103.5, 103.6).
    pub fn hold_opening_hands(&mut self) -> Option<Result<(), Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.hold_opening_hands()),
            Some(Either::N4(g)) => Some(g.hold_opening_hands()),
            Some(Either::N8(g)) => Some(g.hold_opening_hands()),
            None => None,
        }
    }

    /// Whether the game has not begun its first turn (CR 103.8).
    pub fn before_first_turn(&mut self) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.g.regions().turn_plan.turn_no == 0,
            Some(Either::N4(g)) => g.g.regions().turn_plan.turn_no == 0,
            Some(Either::N8(g)) => g.g.regions().turn_plan.turn_no == 0,
            None => false,
        }
    }

    /// Kept `ShieldUse` events since the first action; `None` before a setup.
    pub fn shield_uses(&self) -> Option<u32> {
        let k = gx_state::event::EventKind::ShieldUse as u8;
        match &self.game {
            Some(Either::N2(g)) => Some(g.log.of(k)),
            Some(Either::N4(g)) => Some(g.log.of(k)),
            Some(Either::N8(g)) => Some(g.log.of(k)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    /// The opponent the open yes/no question is about when the resolving
    /// routine asks once for each seat of a loop (myriad, CR 702.116a): the
    /// loop head's register, read from the suspended `Resolve` frame.
    pub(super) fn asked_seat(&mut self, dec: &ctl::Decision) -> Option<u8> {
        use gx_prog::op::{Arg, Instr, Opcode};
        use gx_state::store::d04_control_stack::FrameResolve;
        if dec.topic != ctl::Topic::YesNo {
            return None;
        }
        let r = self.g.regions();
        let res = resolve_dest(r.frames, r.control.used, dec.frame)?;
        let slot = resolve_obj(r.frames, res)
            .and_then(|o| gx_state::store::resolve(r.slots, o))
            .and_then(|si| r.slots.get(usize::from(si)))?;
        let ops = ctl::resolve::effect_of(&self.prog, slot)?.ops;
        let pc = usize::from(res.pc);
        let asks = ops.get(pc.checked_sub(1)?).map(|w| Instr::decode(*w));
        if !matches!(asks, Some(Ok(i)) if i.op == Opcode::ChooseMay) {
            return None;
        }
        let head = ops.get(..pc)?.iter().rev().find_map(|w| {
            let h = Instr::decode(*w).ok()?;
            let Arg::Imm(end) = h.args[2] else {
                return None;
            };
            (h.op == Opcode::ForEachSeat && usize::from(end) >= pc).then_some(h)
        })?;
        let Arg::Reg(reg) = head.args[0] else {
            return None;
        };
        let at = usize::from(res.at) + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
        let seat = u32::from_le_bytes(r.frames.get(at..at + 4)?.try_into().ok()?);
        u8::try_from(seat).ok()
    }

    fn costs_x(&mut self, handle: &str) -> bool {
        use gx_view::ce::part::Program as _;
        let slot = self.live_slot(handle).or_else(|| self.follow(handle));
        let card = slot.and_then(|s| Some(self.g.regions().slots.get(s)?.card));
        card.and_then(|c| self.prog.spell(c, 0))
            .is_some_and(|s| s.x != 0)
    }

    fn endable(&mut self, seat: u8) -> Option<Vec<usize>> {
        use gx_core::control::land;
        use gx_view::ce::part::Program as _;
        if !self.prog.has_end_costs() {
            return None;
        }
        let dec = self.pending().ok()?.filter(|d| d.answerer == seat);
        let codes = dec.map_or_else(Vec::new, |d| self.legal_codes(&d).unwrap_or_default());
        let slots = 0..self.g.regions().slots.len();
        let ends = |slot: &usize| {
            let act = land::operand(*slot as u16, land::action::END_EFFECT as u8);
            codes.contains(&code(class::SPECIAL, act))
        };
        Some(slots.filter(ends).collect())
    }

    fn hold_opening_hands(&mut self) -> Result<(), Refusal> {
        use gx_state::store::d04_control_stack::{FrameGame, FrameHeader};
        let mut body = [0u8; FrameGame::SIZE - FrameHeader::SIZE];
        let plan = &mut self.g.regions().turn_plan;
        body[offset_of!(FrameGame, start) - FrameHeader::SIZE] = plan.active;
        // The first turn gets its number as it begins.
        plan.turn_no = 0;
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            cx.push(ctl::FrameKind::Game, ctl::game::pc::MULLIGAN, &body)?;
            Ok(())
        })
    }

    fn dungeon_begins(&mut self, seat: u8, name: &str) -> Option<(u16, Option<u32>)> {
        use gx_view::ce::part::Program as _;
        let open = self.pending_choice().ok()?.map_or(0, |p| p.choices.len());
        let f = *self.g.regions().seat_facts.get(usize::from(seat))?;
        let all = self.prog.dungeons();
        // A dungeon printed on one side of a card is called by that side's name (CR 201.2).
        let called = |d: &&gx_prog::dungeon::Dungeon| {
            let full = self.prog.name_of(self.prog.face(d.card, 0).name);
            full.is_some_and(|f| f.split(" // ").next() == Some(name))
        };
        let one = all.iter().find(called)?;
        let card = one.card;
        // On a room with an arrow the marker moves, and no dungeon is begun (CR 701.49b).
        let moves =
            (all.iter().find(|d| d.card + 1 == f.dungeon)).is_some_and(|d| !d.bottom(f.room));
        let offered: Vec<u16> = (all.iter().filter(|d| d.named == one.named))
            .map(|d| d.card)
            .collect();
        let place = offered.iter().position(|&c| c == card);
        let place = place.filter(|_| !moves && offered.len() == open);
        Some((card, place.and_then(|i| u32::try_from(i).ok())))
    }

    /// The one player whose defenders the `RESELECT` a `Resolve` frame waits at offers;
    /// `None` when it offers every defender, or another question is open.
    fn defender_seat(&mut self) -> Option<u8> {
        use gx_prog::op::{Arg, Instr, Opcode};
        use gx_state::store::d04_control_stack::FrameResolve;
        let dec = self.pending().ok()??;
        let r = self.g.regions();
        let res = resolve_dest(r.frames, r.control.used, dec.frame)?;
        let slot = resolve_obj(r.frames, res)
            .and_then(|o| gx_state::store::resolve(r.slots, o))
            .and_then(|si| r.slots.get(usize::from(si)))?;
        let ops = ctl::resolve::effect_of(&self.prog, slot)?.ops;
        let i = Instr::decode(*ops.get(usize::from(res.pc))?).ok()?;
        let value = |reg: u8| {
            let at = usize::from(res.at) + offset_of!(FrameResolve, regs) + 4 * usize::from(reg);
            let word = r.frames.get(at..at + 4)?.try_into().ok()?;
            Some(u32::from_le_bytes(word))
        };
        let seat = match (i.op, i.args) {
            (Opcode::Reselect, [_, Arg::Reg(only), _]) => value(only)?,
            // The player the creature attacks now (CR 508.4).
            (Opcode::Reselect, [Arg::Reg(o), Arg::Imm(only), _]) if only & ITS_PLAYER != 0 => {
                let o = value(o)?;
                u32::from(r.combatants.iter().find(|c| c.obj == o)?.defending)
            }
            _ => return None,
        };
        u8::try_from(seat.checked_sub(1)?).ok()
    }

    /// What the open option or yes/no decision `dec` asks, read from the
    /// suspended `Resolve` frame ([`asked_options`]).
    pub(super) fn options_of(&mut self, dec: &ctl::Decision) -> Options {
        use gx_prog::op::Instr;
        let mana = self.asked_by_activation(dec);
        let r = self.g.regions();
        let multi = ctl::frame_at(r.frames, r.control.used, dec.frame).is_some_and(|f| {
            gx_core::control::choose::option::is_multi(r.frames, usize::from(f.at))
        });
        if multi {
            return Options::SomeOf;
        }
        if gx_core::control::choose::option::is_counter_kind(r.frames, r.control.used, dec.frame) {
            return Options::CounterKind;
        }
        if mana {
            return Options::OneOf;
        }
        let asked = resolve_dest(r.frames, r.control.used, dec.frame).and_then(|res| {
            let o = resolve_obj(r.frames, res)?;
            let slot = r
                .slots
                .get(usize::from(gx_state::store::resolve(r.slots, o)?))?;
            let ops = ctl::resolve::effect_of(&self.prog, slot)?.ops;
            let pc = usize::from(res.pc);
            // The two instructions up to `pc` and the four from it.
            Some(
                [2, 1, 0]
                    .map(|back| pc.checked_sub(back))
                    .map(|i| {
                        i.and_then(|i| ops.get(i))
                            .and_then(|w| Instr::decode(*w).ok())
                            .map(|i| i.op)
                    })
                    .into_iter()
                    .chain([pc + 1, pc + 2, pc + 3].map(|i| {
                        ops.get(i)
                            .and_then(|w| Instr::decode(*w).ok())
                            .map(|i| i.op)
                    }))
                    .collect::<Vec<_>>(),
            )
        });
        asked.map_or(Options::Amount, |ops| asked_options(&ops))
    }

    /// Whether a mutating creature spell that resolves asks where it goes (CR 702.140c).
    pub(super) fn merges(&mut self, dec: &ctl::Decision) -> bool {
        use gx_view::ce::part::{Program as _, layout};
        if dec.topic != ctl::Topic::Plain {
            return false;
        }
        let r = self.g.regions();
        let frame = ctl::frame_at(r.frames, r.control.used, dec.frame);
        let spell = frame
            .filter(|f| f.kind == ctl::FrameKind::Resolve)
            .and_then(|f| {
                let at = usize::from(f.at)
                    + offset_of!(gx_state::store::d04_control_stack::FrameResolve, obj);
                let word = r.frames.get(at..at + 4)?;
                let o =
                    gx_state::store::ObjRef::from_u32(u32::from_le_bytes(word.try_into().ok()?));
                r.slots
                    .get(usize::from(gx_state::store::resolve(r.slots, o)?))
            });
        spell.is_some_and(|s| {
            s.face == 1 && s.stack_source == 0 && self.prog.layout(s.card) == layout::MUTATE
        })
    }

    /// The object that asks to have the card just drawn revealed (CR 121.2, 702.94a): the card itself for its
    /// own miracle, or the permanent whose rule asks. `None` at any other question.
    pub(super) fn reveal_asker(&mut self) -> Option<usize> {
        use gx_state::store::d04_control_stack::FrameChoose;
        let dec = self.pending().ok()??;
        let r = self.g.regions();
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == ctl::FrameKind::Choose)?;
        let at = usize::from(f.at);
        if r.frames.get(at + offset_of!(FrameChoose, kindx)) != Some(&kind::MIRACLE) {
            return None;
        }
        // Behind the asked and the yes masks: the card, then the permanent, 0 for the card's own.
        let word = |i: usize| {
            let at = at + FrameChoose::SIZE + 4 + 4 * i;
            Some(u32::from_le_bytes(
                r.frames.get(at..at + 4)?.try_into().ok()?,
            ))
        };
        let by = word(1).filter(|&o| o != 0).or(word(0))?;
        let o = gx_state::store::ObjRef::from_u32(by);
        gx_state::store::resolve(r.slots, o).map(usize::from)
    }

    /// Whether a player is asked which type their unspent mana becomes as a step ends (CR 616.1): an option for the
    /// step itself.
    pub(super) fn asks_mana_type(&mut self, dec: &ctl::Decision) -> bool {
        let r = self.g.regions();
        let at = |f| ctl::frame_at(r.frames, r.control.used, f);
        at(dec.frame)
            .filter(|f| f.kind == ctl::FrameKind::Choose)
            .and_then(|f| at(f.below))
            .is_some_and(|d| d.kind == ctl::FrameKind::Step)
    }

    /// The colours a mana ability's unit ask offers, in option order, when the open `Choose`
    /// decision is one (CR 106.1b, 605.3b).
    fn asks_unit_mana(&mut self, dec: &ctl::Decision) -> Option<Vec<&'static str>> {
        let r = self.g.regions();
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame)?;
        let parent = ctl::frame_at(r.frames, r.control.used, f.below)
            .filter(|p| p.kind == ctl::FrameKind::Activate)?;
        let (kinds, n) = self
            .control(|g, d, log, env| {
                let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                cx.pull(gx_view::derive::ViewId::Chars)?;
                Ok(ctl::activate::unit_colours(&mut cx, parent))
            })
            .ok()
            .flatten()?;
        kinds
            .into_iter()
            .take(n)
            .map(|t| MANA_TYPES.get(usize::from(t)).copied())
            .collect()
    }

    /// What the text of the card a `Resolve` frame's routine is of says of the `n` `options` it asks for: its words
    /// only where there is one for each. The card is found by its routine: an ability's source may have left
    /// (CR 113.7a).
    pub(super) fn asks(
        &mut self,
        dec: &ctl::Decision,
        options: Option<Options>,
        n: usize,
    ) -> super::oracle::Asks {
        if !matches!(options, Some(Options::OneOf | Options::Amount)) {
            return super::oracle::Asks::default();
        }
        if self.asks_mana_type(dec) {
            return super::oracle::Asks {
                words: MANA_TYPES.to_vec(),
                ..super::oracle::Asks::default()
            };
        }
        if let Some(words) = self.asks_unit_mana(dec)
            && words.len() == n
        {
            return super::oracle::Asks {
                words,
                ..super::oracle::Asks::default()
            };
        }
        let r = self.g.regions();
        let routine = resolve_dest(r.frames, r.control.used, dec.frame)
            .and_then(|res| gx_state::store::resolve(r.slots, resolve_obj(r.frames, res)?))
            .and_then(|si| ctl::resolve::effect_of(&self.prog, r.slots.get(usize::from(si))?));
        let asks = match (&self.prog, routine) {
            (super::Prog::Real(book), Some(sp)) => book.asks(sp),
            _ => super::oracle::Asks::default(),
        };
        super::oracle::Asks {
            words: if asks.words.len() == n {
                asks.words
            } else {
                Vec::new()
            },
            ..asks
        }
    }

    /// The `CHOOSE` code that answers the open question with the player in `seat`:
    /// that player, however the question numbers its answers. A target, seat or
    /// Aura host choice numbers players by seat. A choice of a defender
    /// (CR 508.4) numbers its own list: the opponents of the attacking player in
    /// seat order, then what they control. `None` when that player is not on it.
    /// Any other question's numbers are not players, so the line is refused.
    pub(super) fn player_code(&mut self, seat: u8) -> Result<Option<u32>, Refusal> {
        let by_seat = Ok(Some(code(class::CHOOSE, u32::from(seat))));
        let Some(p) = self.pending_choice()? else {
            return by_seat;
        };
        if p.options == Some(Options::Defender) {
            let at = (self.defender_list()?.iter()).position(|&d| d == u32::from(seat));
            return Ok(at.map(|i| code(class::CHOOSE, i as u32)));
        }
        let players = match p.ckind {
            None | Some(kind::OBJECT | kind::PLAYER) => true,
            // The creature-type kind also carries an Aura's host (CR 303.4f).
            Some(kind::TYPE) => self.asks_aura_host()?,
            _ => false,
        };
        if players {
            return by_seat;
        }
        Err(refused(format!(
            "choose p{}: the answers of the open question are not players or defenders",
            seat + 1
        )))
    }

    /// The answers of the open choice of a defender, in its order: a seat, or a reference to a
    /// planeswalker or battle (CR 508.4).
    fn defender_list(&mut self) -> Result<Vec<u32>, Refusal> {
        use super::{Counts, Full, ScenarioTape};
        let only = self.defender_seat();
        let attacking = self.g.regions().turn_plan.active;
        let mut list = Vec::new();
        // One by one: the engine allocates nothing while it runs.
        while let Some(d) = self.control(|g, d, log, env| {
            let cx = &mut ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            cx.pull(gx_view::derive::ViewId::Chars)?;
            Ok(ctl::combat::defenders(&mut *cx.g, &*cx.d, attacking, list.len(), only).1)
        })? {
            list.push(d.target);
        }
        Ok(list)
    }

    /// The `CHOOSE` code of the planeswalker or battle in `slot` at an open choice of a defender
    /// (CR 508.4); `None` at any other question.
    pub(super) fn defender_code(&mut self, slot: usize) -> Result<Option<u32>, Refusal> {
        if !self.asks_defender()? {
            return Ok(None);
        }
        let at = (self.defender_list()?.iter()).position(|&d| defender_slot(d) == Some(slot));
        let at = at.ok_or_else(|| refused("choose: no defender on the list"))?;
        Ok(Some(code(class::CHOOSE, at as u32)))
    }

    fn asks_defender(&mut self) -> Result<bool, Refusal> {
        let p = self.pending_choice()?;
        Ok(p.is_some_and(|p| p.options == Some(Options::Defender)))
    }

    /// The `CHOOSE` code of the bare number `n`, or of `yes` (1) and `no` (0). A question for a
    /// player, an object or a target has names for answers, and so has a library search: a number would
    /// pick one by its place, `no` the first player. The refusal says which name the number stood for.
    pub(super) fn number_code(&mut self, n: u32) -> Result<u32, Refusal> {
        let open = self.pending_choice()?;
        // A library search lists its cards by their slots (CR 701.23a).
        let search = open
            .as_ref()
            .is_some_and(|p| p.ckind == Some(kind::LIBRARY));
        if self.auto_flex || !(search || open.is_some_and(|p| p.names_players())) {
            return Ok(code(class::CHOOSE, n));
        }
        let (seat, slot) = if search {
            (None, Some(n as usize))
        } else if self.asks_defender()? {
            let list = self.defender_list()?;
            // The option past the defenders leaves an attacker attacking nothing (CR 506.4c, 508.7).
            if n as usize == list.len() {
                return Ok(code(class::CHOOSE, n));
            }
            let d = list.get(n as usize).copied();
            (d, d.and_then(defender_slot))
        } else {
            (Some(n), n.checked_sub(OBJECT_BASE).map(|s| s as usize))
        };
        let seats = self.g.regions().n as u32;
        let mut names: Vec<String> = self.handles.keys().cloned().collect();
        names.retain(|h| slot.is_some() && self.chosen_slot(h) == slot);
        let name = match (names.first(), seat.filter(|&s| s < seats)) {
            (_, Some(s)) => format!("p{}", s + 1),
            (Some(h), None) => format!("@{h}"),
            (None, None) => "a handle".into(),
        };
        Err(refused(format!(
            "choose {n}: the open question is which player, object or target; name it, here {name}"
        )))
    }

    /// Whether the pending decision asks what an Aura enchants as it enters.
    fn asks_aura_host(&mut self) -> Result<bool, Refusal> {
        use super::{Counts, Full, ScenarioTape};
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            Ok(cx.frame(dec.frame).is_some_and(|f| {
                ctl::choose::asks_host(&mut cx, f) && !ctl::choose::asks_copy(&mut cx, f)
            }))
        })
    }

    /// The slot of the source of the stack ability in `slot` (CR 113.7).
    fn ability_source(&mut self, slot: usize) -> Option<usize> {
        let r = self.g.regions();
        let none = gx_state::store::ObjRef::NONE;
        let obj = gx_state::store::ObjRef {
            slot: u16::try_from(slot).ok()?,
            ..none
        };
        super::snapshot::source_slot(r.slots, obj)
    }

    /// Whether `dec` is a mana ability's own question, which type of mana it
    /// adds: it never uses the stack, so its `Activate` frame asks (CR 605.3b).
    fn asked_by_activation(&mut self, dec: &ctl::Decision) -> bool {
        use gx_state::store::d04_control_stack::FrameChoose;
        let r = self.g.regions();
        let dest = usize::from(dec.frame) + core::mem::offset_of!(FrameChoose, dest);
        let Some(&[lo, hi]) = r.frames.get(dest..dest + 2) else {
            return false;
        };
        ctl::frame_at(r.frames, r.control.used, u16::from_le_bytes([lo, hi]))
            .is_some_and(|f| f.kind == ctl::FrameKind::Activate)
    }

    fn regen_shields(&mut self) -> Vec<ShieldGroup> {
        use gx_state::event::emit::shield_flag;
        let r = self.g.regions();
        let live = r
            .shields
            .iter()
            .enumerate()
            .filter(|(k, s)| {
                s.flags & shield_flag::REGENERATION != 0
                    && s.recipient != 0
                    && r.shields_free
                        .get(k / 32)
                        .is_some_and(|w| w & (1 << (k % 32)) == 0)
            })
            .map(|(_, s)| s.recipient);
        let mut out: Vec<ShieldGroup> = Vec::new();
        for who in live {
            match out.iter_mut().find(|g| g.0 == who) {
                Some(g) => g.1 = g.1.saturating_add(1),
                None => out.push((who, 1)),
            }
        }
        out
    }
}

/// What a `Resolve` frame's ask numbers, from the instructions around its
/// `pc`: two before it, the one at it and three after.
fn asked_options(ops: &[Option<gx_prog::op::Opcode>]) -> Options {
    use gx_prog::op::Opcode as O;
    let &[two, one, at, after, next, last] = ops else {
        return Options::Amount;
    };
    let near = |op| one == Some(op) || at == Some(op);
    match (one, at) {
        // Three lists and more are compared one by one; two branch at once.
        (Some(O::ChooseValue), Some(O::JumpIf))
            if [after, next, last].iter().all(|&op| op == Some(O::SetOp)) =>
        {
            // The two piles trade registers unless the first is taken.
            Options::PileOf
        }
        (Some(O::ChooseValue), Some(O::RemoveCounters | O::MoveCounters)) => Options::Counters,
        // The number is added to those of the other kinds first.
        (Some(O::ChooseValue), Some(O::Add)) if after == Some(O::RemoveCounters) => {
            Options::Counters
        }
        (Some(O::ChooseValue), Some(O::Eq | O::JumpIf)) => Options::OneOf,
        (Some(O::ChooseMay), Some(O::JumpIf))
            if two == Some(O::SetOp) && after == Some(O::SetOp) =>
        {
            Options::Pile
        }
        (Some(O::ChooseMay), Some(O::JumpIfNot)) if after == Some(O::TakeTop) => Options::TopCard,
        _ if near(O::Reselect) => Options::Defender,
        _ if near(O::PayCost) => Options::Payment,
        _ if at == Some(O::Venture) => Options::Venture,
        _ => Options::Amount,
    }
}

/// The slot of the planeswalker or battle a defender choice names; `None` for a player.
fn defender_slot(d: u32) -> Option<usize> {
    let object = d >= gx_core::exec::SEAT_LIMIT;
    object.then(|| usize::from(gx_state::store::ObjRef::from_u32(d).slot))
}
