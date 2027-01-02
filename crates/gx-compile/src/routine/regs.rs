//! `gx-compile::routine::regs`: routine register allocation and dead-register release.
//!
//! A routine has eight scalar registers (`gx_prog::op::REGS`). Scratch registers
//! allocated by an effect, a branch condition or a mode are released once that
//! step finishes, keeping every register a later instruction may still read and
//! recording the true high watermark in [`Compiled::regs`].

use gx_ir::effect::Effect;
use gx_prog::filter::prop;

use super::{Compiled, NO_COPY, Text, value};
use crate::filter::Refusal;

/// Refusal of a body that needs more registers at once than the engine has.
pub(super) const FULL: &str = "compile:registers";

impl Text<'_> {
    /// Whether an earlier instruction of this body left a move in a set
    /// register that a later `Moved(k)` read can name.
    pub(crate) fn has_this_way_moves(&self) -> bool {
        self.this_way.has_moves()
    }

    /// The operand holding the object the body's `k`th manifest made
    /// (`ObjRef::Manifested`, CR 701.40a, 608.2c); a read before that manifest
    /// compiled has no register and refuses.
    pub(crate) fn made_operand(&self, k: u8) -> Result<String, Refusal> {
        // Wrong compile (CR 701.62a, 608.2c): "that creature" is the source.
        if crate::toggle::on("manifested-object-is-the-source") {
            return Ok("ctx.self".into());
        }
        self.made
            .get(usize::from(k))
            .map(|r| format!("r{r}"))
            .ok_or_else(|| "compile:manifested object before its manifest".into())
    }

    /// Takes the registers of the objects made, picked, exiled and returned so far: a mode names its
    /// own, counted from its first (CR 608.2c, 700.2). [`Text::made_objects`] puts them back.
    pub(super) fn own_objects(&mut self) -> [Vec<u8>; 4] {
        // Wrong compile (CR 608.2c): a mode names those of the modes before it.
        if crate::toggle::on("mode-names-the-objects-of-the-one-before") {
            return Default::default();
        }
        [
            &mut self.made,
            &mut self.picked,
            &mut self.exiled,
            &mut self.returned,
        ]
        .map(core::mem::take)
    }

    /// Puts back what [`Text::own_objects`] took.
    pub(super) fn made_objects(&mut self, objects: [Vec<u8>; 4]) {
        if !crate::toggle::on("mode-names-the-objects-of-the-one-before") {
            [self.made, self.picked, self.exiled, self.returned] = objects;
        }
    }

    /// Whether operand `o` is a register that stays 0 when there was nothing to pick, to exile or
    /// to put where the instruction said (CR 608.2c, 608.2d). A returned object's is dead instead
    /// ([`Text::pin_returned`]).
    fn may_be_nothing(&self, o: &str) -> bool {
        let Some(r) = o.strip_prefix('r').and_then(|r| r.parse::<u8>().ok()) else {
            return false;
        };
        self.picked.contains(&r) || self.exiled.contains(&r) || self.this_way.holds_card(r)
    }

    /// The operand holding the card the body's `k`th single-card top-of-library
    /// exile moved to exile (`ObjRef::Exiled`, CR 406.1, 608.2c); a read before
    /// that exile compiled has no register and refuses.
    pub(crate) fn exiled_operand(&self, k: u8) -> Result<String, Refusal> {
        // Wrong compile (CR 406.1, 608.2c): "that card" is the source.
        if crate::toggle::on("exiled-object-is-the-source") {
            return Ok("ctx.self".into());
        }
        self.exiled
            .get(usize::from(k))
            .map(|r| format!("r{r}"))
            .ok_or_else(|| "compile:exiled object before its exile".into())
    }

    /// The operand holding the one object effect `k` moved (`ObjRef::Moved`, CR 400.7j, 608.2c), 0 when it
    /// moved nothing: the card its register names, or the member of its set.
    pub(crate) fn moved_operand(&mut self, k: u8) -> Result<String, Refusal> {
        let all = gx_ir::filter::ObjSet::Moved(k);
        let read = super::results::plain(&all).ok_or("compile:moved object")?;
        if let Some(r) = read.card(self) {
            return Ok(format!("r{r}"));
        }
        let (s, one, of) = (read.set(self)?, self.reg()?, self.reg()?);
        self.lines.push(format!("LOAD r{one}, #0"));
        let head = super::flow::hole(self);
        self.lines.push(format!("LOAD r{one}, r{of}"));
        self.lines.push(format!("NEXT #{head}"));
        let end = self.pc();
        super::flow::fill(self, head, format!("FOR_EACH_IN r{of}, s{s}, #{end}"));
        self.this_way.one.push(one);
        Ok(format!("r{one}"))
    }

    /// The operand holding the object the body's `k`th return of one object
    /// to the battlefield made (`ObjRef::Returned`, CR 400.7, 608.2c); a read
    /// before that return compiled has no register and refuses.
    pub(crate) fn returned_operand(&self, k: u8) -> Result<String, Refusal> {
        // CR 713.8c: in the `both` copy, a return collected both cards into a set and never wrote
        // the single-object register; refuse here so `for_both` leaves the copy out instead of
        // silently dropping an instruction that reads a dead register.
        if self.returned_set(k).is_some() {
            return Err("compile:returned set as one object".into());
        }
        // Wrong compile (CR 400.7, 608.2c): "it" is the object that left.
        if crate::toggle::on("returned-object-is-the-old-one") {
            return Ok("ctx.self".into());
        }
        self.returned
            .get(usize::from(k))
            .map(|r| format!("r{r}"))
            .ok_or_else(|| "compile:returned object before its return".into())
    }

    /// The register pinned for a return of `set` to the battlefield a later
    /// instruction of the body reads (`ObjRef::Returned`, CR 400.7, 608.2c):
    /// the put leaves the new object in it (`exec::moved`). `None` for a set
    /// no `Returned` names, a return of anything but the source or the object
    /// an event moved, or a body that reads none. The register is dead until the
    /// put writes it: a card that is no longer where the return looks for it
    /// returns nothing, and an op that reads the object does nothing (CR 608.2h).
    pub(crate) fn pin_returned(
        &mut self,
        set: &gx_ir::filter::ObjSet,
    ) -> Result<Option<u8>, Refusal> {
        use gx_ir::filter::{ObjRef, ObjSet};
        // CR 701.20a: the one card a reveal of the top card showed (effect `k`).
        let revealed = |k: u8| {
            matches!(
                self.effects.get(usize::from(k)),
                Some(Effect::Library(l)) if super::reveal_set::is_top_card(l)
            )
        };
        let one = matches!(
            set,
            ObjSet::One(ObjRef::Source | ObjRef::SourceBecame | ObjRef::EventDestination)
        ) || super::results::plain(set).is_some_and(|r| revealed(r.k));
        if !one || !format!("{:?}", self.effects).contains("Returned(") {
            return Ok(None);
        }
        if self.batched {
            return Err("compile:returned object in a batch".into());
        }
        let r = self.reg()?;
        self.returned.push(r);
        // A seat is attached to nothing: a read with no value. A number that an earlier op left
        // there would be read as a seat, and a counter for "it" stops the game (scenarios/603,
        // a-real-creature-whose-card-was-exiled-in-answer-does-not-come-back).
        let attached = gx_prog::filter::prop::ATTACHED;
        let line = format!("GET r{r}, ctx.controller, #{attached}");
        self.lines.push(line);
        Ok(Some(r))
    }

    /// Associates the most recently pinned [`Self::returned`] entry with set register `set`
    /// (used in the `both` copy when a melded permanent returns two cards, CR 713.8c).
    pub(crate) fn note_returned_set(&mut self, set: u8) {
        if let Some(k) = self.returned.len().checked_sub(1) {
            self.returned_sets.push((k, set));
        }
    }

    /// The set register holding the cards returned by the `k`th return, when the `both` copy
    /// collected both cards of a melded permanent into a set (CR 713.8c).
    pub(crate) fn returned_set(&self, k: u8) -> Option<u8> {
        let k = usize::from(k);
        self.returned_sets
            .iter()
            .rev()
            .find(|&&(idx, _)| idx == k)
            .map(|&(_, s)| s)
    }

    /// The operand holding the permanent the body's `k`th pick chose
    /// (`ObjRef::Picked`, CR 608.2c, 608.2d); a read before that pick compiled
    /// has no register and refuses.
    pub(crate) fn picked_operand(&self, k: u8) -> Result<String, Refusal> {
        // Wrong compile (CR 608.2d): "the chosen creature" is the source.
        if crate::toggle::on("picked-object-is-the-source") {
            return Ok("ctx.self".into());
        }
        // `u8::MAX`: the pick made just before (a counter put on a picked
        // permanent, which forgets it at once).
        let at = match k {
            u8::MAX => self.picked.len().checked_sub(1),
            k => Some(usize::from(k)),
        };
        at.and_then(|at| self.picked.get(at))
            .map(|r| format!("r{r}"))
            .ok_or_else(|| "compile:picked object before its pick".into())
    }

    /// Allocates the next free scalar register, updating the peak count.
    pub(crate) fn reg(&mut self) -> Result<u8, Refusal> {
        let r = self.next;
        if r >= self.limit {
            return Err(FULL.into());
        }
        self.next += 1;
        self.peak = self.peak.max(self.next);
        Ok(r)
    }

    /// Whether register operand `s` holds a bound value (CR 608.2h), a read kept
    /// from an earlier move (CR 608.2i), what an earlier effect did (CR 608.2c) or the count of
    /// resolutions this turn (CR 603.7h): later steps read it again, so an op never writes over it.
    pub(crate) fn holds(&self, s: &str) -> bool {
        let is = |r: u8| s.strip_prefix('r').and_then(|n| n.parse::<u8>().ok()) == Some(r);
        self.resolved.is_some_and(is)
            || self.bound_values.iter().any(|b| is(b.1))
            || self.this_way.kept.iter().any(|k| is(k.1))
            || self.kept_players.is_some_and(is)
            // "If any were moved this way, you gain that much life" (CR 608.2c).
            || self.excess.held.iter().any(|h| is(h.1))
            || self.performed.holds(is)
            || self.this_way.captures(is)
    }

    /// One past the highest target register still holding a target a later op
    /// reads: `c.targets`, less the registers of the target words, which the top
    /// of the body gathered into sets (CR 608.2b), so an op may overwrite them.
    /// The kept players of a target word leave one register, too ([`super::players::kept`]).
    pub(crate) fn held(&self, c: &Compiled) -> u8 {
        if let Some(m) = self.kept_players.filter(|m| *m < c.targets) {
            return m + 1;
        }
        self.word
            .as_ref()
            .map_or(c.targets, |w| w.base.min(c.targets))
    }

    /// The target words gathered into sets (none unless compiled with a plan).
    pub(super) fn words(&self) -> &[Vec<u8>] {
        self.word.as_ref().map_or(&[], |w| &w.words)
    }

    pub(super) fn pc(&self) -> usize {
        self.lines.len()
    }

    /// The register holding target `i`'s original reference, or `i` when the
    /// body reads no information about it (CR 608.2h).
    pub(crate) fn copy(&self, i: u8) -> u8 {
        match self.copies.get(usize::from(i)) {
            Some(&k) if k != NO_COPY => k,
            _ => i,
        }
    }

    /// The copy of each target read as it was before the body moved it (CR 608.2h),
    /// and the controller of each target read as the body began ("that opponent",
    /// CR 608.2c), as the body's as-of plan names them (`asof::Plan::before`,
    /// `start`): both are read once, at the start of resolution, into
    /// [`Text::copies`] (`i` and `8 + i`). So is the source of each target that is an ability
    /// (`asof::Plan::sources`, CR 113.7a; `16 + i`).
    pub(super) fn snapshot_targets(&mut self) -> Result<(), Refusal> {
        let info = self.asof.before();
        if info & self.asof.after_return() != 0 {
            return Err("compile:target read after return".into());
        }
        for i in (0..8u8).filter(|i| info & (1 << i) != 0) {
            let k = self.reg()?;
            self.lines.push(format!("LOAD r{k}, r{i}"));
            self.copies[usize::from(i)] = k;
        }
        if self.asof.filter_start() != 0 {
            return Err("compile:filter controller after a change".into());
        }
        let ctl = self.asof.start();
        for i in (0..8u8).filter(|i| ctl & (1 << i) != 0) {
            let k = self.reg()?;
            let p = if value::target_may_be_player(i, self.targets) {
                prop::PLAYER_OR_CONTROLLER
            } else {
                prop::CONTROLLER
            };
            self.lines
                .push(format!("GET r{k}, r{}, #{p}", self.copy(i)));
            self.copies[usize::from(i) + 8] = k;
        }
        let of = self.asof.sources();
        for i in (0..8u8).filter(|i| of & (1 << i) != 0) {
            let k = self.reg()?;
            let p = prop::SOURCE_OF;
            self.lines.push(format!("GET r{k}, r{i}, #{p}"));
            self.copies[usize::from(i) + 16] = k;
        }
        Ok(())
    }

    /// One past the highest scalar register index any later instruction in this
    /// routine may still read.
    fn live_floor(&self) -> u8 {
        let mut floor = 0u8;
        for &r in &self.copies {
            if r != NO_COPY {
                floor = floor.max(r + 1);
            }
        }
        for &(_, _, r) in &self.pre_counts.counts {
            floor = floor.max(r + 1);
        }
        for &(_, _, r) in &self.pre_counts.tests {
            floor = floor.max(r + 1);
        }
        for &(_, r) in self.bound.iter().chain(&self.picks) {
            floor = floor.max(r + 1);
        }
        for &(_, r) in &self.bound_values {
            floor = floor.max(r + 1);
        }
        for s in &self.after_batch {
            if let Some(r) = s.strip_prefix('r').and_then(|n| n.parse::<u8>().ok()) {
                floor = floor.max(r + 1);
            }
        }
        floor = self.kept_players.map_or(floor, |r| floor.max(r + 1));
        floor = self.was_there.map_or(floor, |r| floor.max(r + 1));
        floor = floor.max(self.this_way.live_floor());
        floor = floor.max(self.performed.live_floor());
        floor = self.excess.held.iter().fold(floor, |f, h| f.max(h.1 + 1));
        if let Some(r) = self.done {
            floor = floor.max(r + 1);
        }
        if let Some((k, a)) = self.pay_any {
            floor = floor.max(k.max(a) + 1);
        }
        if let Some(r) = self.carry {
            floor = floor.max(r + 1);
        }
        for &(_, r) in &self.chosen_pays {
            floor = floor.max(r + 1);
        }
        if let Some(Some(r)) = self.library_asked {
            floor = floor.max(r + 1);
        }
        let held = [&self.made, &self.picked, &self.exiled, &self.returned];
        floor = held.into_iter().flatten().fold(floor, |f, &r| f.max(r + 1));
        floor = floor.max(super::pay::live_floor(self));
        if let Some(r) = super::choose_type::kept(self) {
            floor = floor.max(r + 1);
        }
        floor
    }

    /// Ends a top-level instruction that the effects `later` follow: what only it read is given up, and the
    /// scratch registers from `mark` on are released ([`Text::release`]).
    pub(super) fn step_done(&mut self, later: Option<&[Effect]>, mark: u8, c: &mut Compiled) {
        self.this_way.forget(later.unwrap_or(&[]));
        self.release(mark, c);
    }

    /// Releases scratch registers at or above `mark` that no later instruction
    /// reads, preserving `c.regs` at the true maximum and clearing cached
    /// scratch slots (`token_dest`, `arm_regs`) that fall above the new floor.
    pub(crate) fn release(&mut self, mark: u8, c: &mut Compiled) {
        self.peak = self.peak.max(self.next);
        c.regs = c.regs.max(self.peak);
        let floor = mark.max(self.live_floor());
        if self.next > floor {
            self.next = floor;
        }
        if self.token_dest.is_some_and(|d| d >= self.next) {
            self.token_dest = None;
        }
        for slot in &mut self.arm_regs {
            if slot.is_some_and(|r| r >= self.next) {
                *slot = None;
            }
        }
    }
}

/// Writes `put`, a step on operand `o`, jumped over when `o` holds nothing (CR 608.2d, 609.3): its
/// 0 is also the first player's seat, so an op that takes a player would act on them.
pub(crate) fn if_there(
    o: &str,
    t: &mut Text<'_>,
    put: impl FnOnce(&mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    // Wrong compile (scenario mutant `NothingIsTheFirstPlayer`): no jump.
    if t.there.as_deref() == Some(o)
        || !t.may_be_nothing(o)
        || crate::toggle::on("nothing-is-the-first-player")
    {
        return put(t);
    }
    let at = super::flow::hole(t);
    let outer = t.there.replace(o.to_owned());
    let done = put(t);
    t.there = outer;
    done?;
    let after = t.pc();
    super::flow::fill(t, at, format!("JUMP_IF_NOT {o}, #{after}"));
    Ok(())
}
