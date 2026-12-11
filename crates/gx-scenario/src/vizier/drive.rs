//! `gx-scenario::vizier::drive`: each fixture action as scenario actions,
//! and the passes that carry it to the profile's resting point
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! - A cast or an activation without `hold` resolves back to its pre-action
//!   stack depth (or until a non-priority decision stops it), so mana
//!   abilities and non-`hold` activations preserve previously `hold`-pinned
//!   stack items; a case ending on a non-`hold` cast still drains the stack.
//! - An attack first passes priority on to the actor's declare-attackers
//!   decision; without `hold` the combat runs past end-of-combat into the
//!   postcombat main phase, with no blockers declared.
//! - A block passes priority on to declare-blockers and leaves combat open
//!   for follow-up actions; playing a land in combat, or ending the case on
//!   a non-`hold` settling action from declare-attackers through
//!   end-of-combat, finishes combat into the postcombat main phase.
//! - A decision other than priority stops the passing and is left to the
//!   case's next action.

use super::{Driver, STEPS};
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::Printed;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// The most passes one fixture action may drive.
pub(super) const PASSES: usize = 256;

/// The index of a scenario step word in turn order.
pub(super) fn step_index(w: &str) -> usize {
    STEPS.iter().position(|s| s.2 == w).unwrap_or(0)
}

/// Tracks whether the turn's declare step for a combat declaration has passed.
struct DeclareStep<'a> {
    by: usize,
    kind: &'a str,
    target: usize,
    turn: Option<u32>,
    armed: bool,
}

impl<'a> DeclareStep<'a> {
    fn new(by: usize, kind: &'a str) -> Self {
        Self {
            by,
            kind,
            target: step_index(kind),
            turn: None,
            armed: false,
        }
    }

    fn observe(&mut self, turn: u32, active: u8, step: &str) {
        if self.kind == "blockers" || usize::from(active) == self.by {
            self.turn.get_or_insert(turn);
            if self.turn == Some(turn) && step_index(step) <= self.target {
                self.armed = true;
            }
        }
    }

    fn passed(&self, turn: u32, step: &str) -> Result<bool, Refusal> {
        let Some(t) = self.turn else {
            return Ok(false);
        };
        if turn != t {
            return if self.armed {
                Ok(true)
            } else {
                Err(Refusal::illegal(format!(
                    "no {} declaration for that player",
                    self.kind
                )))
            };
        }
        Ok(self.armed && step_index(step) >= self.target)
    }
}

/// The scenario argument for a fixture's word answer: option words for
/// `ChooseOne([Tap, Untap])` (`tap` = 0, `untap` = 1, `decline` = 2; CR 608.2d,
/// 701.26a-b) map to their option indices; colour words and booleans map to
/// scenario words (`W`..`G`, `yes`/`no`); any other word (a creature type,
/// CR 205.3m) passes through as written.
pub(super) fn word_arg(w: &str) -> Arg {
    if w.eq_ignore_ascii_case("tap") {
        return Arg::Int(0);
    }
    if w.eq_ignore_ascii_case("untap") {
        return Arg::Int(1);
    }
    if w.eq_ignore_ascii_case("decline") {
        return Arg::Int(2);
    }
    let colours = [
        ("white", "W"),
        ("blue", "U"),
        ("black", "B"),
        ("red", "R"),
        ("green", "G"),
        ("true", "yes"),
        ("false", "no"),
    ];
    let word = colours
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(w))
        .map_or_else(|| w.to_string(), |(_, v)| (*v).to_string());
    Arg::Word(word)
}

impl Driver<'_> {
    /// `ability printed N [producing COLOUR]`: N counts the printed lines of
    /// the face from 1 (CR 113.1), and names the activated ability on that
    /// line; past them it counts on into the abilities the face has without
    /// printing. When `producing` is set, selects the split mana ability of
    /// that line producing that mana type (CR 106.1, 605.1a).
    fn printed(&mut self, source: &str, n: u32, producing: Option<&str>) -> Result<u8, Refusal> {
        let at = format!("${source} ability printed {n}");
        let Arg::Handle(h) = self.handle(source)? else {
            return Err(Refusal::fault("a handle"));
        };
        let i = (n as usize)
            .checked_sub(1)
            .ok_or_else(|| Refusal::invalid(at.clone()))?;
        let want = match producing {
            Some(c) => Some(
                gx_oracle::vizier::case::COLOURS
                    .iter()
                    .position(|&w| w == c)
                    .map(|p| p as u8)
                    .ok_or_else(|| Refusal::invalid(format!("{at} producing {c}")))?,
            ),
            None => None,
        };
        match self.eng.printed_ability(&h, i, want) {
            Printed::Activated(k) => Ok(k),
            Printed::Other => Err(Refusal::unsupported("action:ability-kind", at)),
            Printed::Past(k) => Ok(k),
            Printed::NoColour => Err(Refusal::illegal(format!(
                "{at} does not produce {}",
                producing.unwrap_or("")
            ))),
            Printed::Missing => Err(Refusal::unsupported("action:ability-printed", at)),
        }
    }

    /// `checkpoint`: the game saved to its blob and restored, its views
    /// rebuilt. A round trip that changes the state is a fault.
    fn checkpoint(&mut self) -> Result<(), Refusal> {
        match self.eng.checkpoint() {
            Some(Ok(())) => Ok(()),
            Some(Err(RunRefusal::NotImpl(m))) => {
                Err(Refusal::unsupported("directive:checkpoint-open-op", m))
            }
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::fault(format!("checkpoint: {m}"))),
            None => Err(Refusal::fault("no game")),
        }
    }

    /// `assert_replay` at action `at`: a fresh game driven through the
    /// actions before it must hold the same state, blob for blob.
    pub(super) fn assert_replay(&mut self, at: usize) -> Result<(), Refusal> {
        let mut again = Driver::new(self.case, self.salt)?;
        for (i, a) in self.case.actions[..at].iter().enumerate() {
            again.act(i, a)?;
        }
        if self.blob()? == again.blob()? {
            Ok(())
        } else {
            Err(Refusal::fault("assert_replay: the replay differs"))
        }
    }

    fn blob(&mut self) -> Result<Vec<u8>, Refusal> {
        match self.eng.state_blob() {
            Some(Ok(b)) => Ok(b),
            Some(Err(e)) => Err(Refusal::fault(format!("the state blob: {e}"))),
            None => Err(Refusal::fault("no game")),
        }
    }

    pub(super) fn target_args(&self, ts: &[Target]) -> Result<Vec<Arg>, Refusal> {
        let mut out = Vec::new();
        for t in ts {
            out.push(Arg::Word("target".into()));
            out.push(self.target(t)?);
        }
        Ok(out)
    }

    pub(super) fn target(&self, t: &Target) -> Result<Arg, Refusal> {
        match t {
            Target::Player(p) => Ok(Arg::Seat(super::seat(*p))),
            Target::Object(a) => self.handle(a),
        }
    }

    /// Completes mana for a cast when the case declared no `mana` for `by`
    /// (`isolated_action_v3`: `exact_unique_normal_cost`, CR 601.2f, 601.2h).
    pub(super) fn complete_mana(
        &mut self,
        by: usize,
        card: &str,
        face: u8,
        modes: usize,
        x: Option<u32>,
    ) -> Result<(), Refusal> {
        if self.case.mana.iter().any(|(p, _)| *p == by) {
            return Ok(());
        }
        let Arg::Handle(h) = self.handle(card)? else {
            return Err(Refusal::fault("a handle"));
        };
        match self.eng.complete_cast_mana(by as u8, &h, (face, modes), x) {
            Some(Ok(())) => Ok(()),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("completion mana: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn choose_many(&mut self, by: usize, picks: &PickList) -> Result<(), Refusal> {
        match picks {
            PickList::Targets(targets) => {
                if self.already_auto_chosen(by, targets)? {
                    return Ok(());
                }
                if self.answer_state_based(by, targets.len())? {
                    return Ok(());
                }
                if targets.is_empty() && self.yes_no_pending()? {
                    return self.apply(by, Verb::Choose, vec![Arg::Word("no".into())]);
                }
                // An optional choice the engine skipped (nothing payable, nothing
                // to pick; CR 608.2d) leaves an empty decline nothing to answer.
                if targets.is_empty() && self.pending_choice()?.is_none() && self.at_priority()? {
                    return Ok(());
                }
                if let [Target::Object(alias)] = targets.as_slice() {
                    let v = self.handle(alias)?;
                    if let Arg::Handle(h) = &v
                        && self.yes_no_accepts(h)?
                    {
                        return self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())]);
                    }
                }
                let picked = self.object_slots(targets);
                let mut args = Vec::with_capacity(targets.len() + 1);
                args.push(Arg::Word("list".into()));
                for t in targets {
                    args.push(self.target(t)?);
                }
                self.apply(by, Verb::Choose, args)?;
                self.note_explicit_slots(&picked);
                Ok(())
            }
            PickList::Ordinals(ordinals) => self.apply_choose_ordinals(by, ordinals),
        }
    }

    fn choose_ordered(&mut self, by: usize, picks: &PickList) -> Result<(), Refusal> {
        match picks {
            PickList::Targets(targets) => {
                let mut args = Vec::with_capacity(targets.len() + 1);
                args.push(Arg::Word("ordered-list".into()));
                for t in targets {
                    args.push(self.target(t)?);
                }
                self.apply(by, Verb::Choose, args)
            }
            PickList::Ordinals(ordinals) => {
                let mut args = Vec::with_capacity(ordinals.len() + 1);
                args.push(Arg::Word("ordered-ordinals".into()));
                for &o in ordinals {
                    args.push(Arg::Int(i64::from(o)));
                }
                self.apply(by, Verb::Choose, args)
            }
        }
    }

    pub(super) fn act(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        self.eng.rebind_handles();
        if !matches!(a, Act::Checkpoint | Act::AssertReplay | Act::Payment { .. }) {
            self.auto_declined = false;
        }
        if !matches!(
            a,
            Act::Checkpoint | Act::AssertReplay | Act::Choose { .. } | Act::ChooseMany { .. }
        ) {
            self.snapshot_auto_choice()?;
        }
        if matches!(
            a,
            Act::Cast { .. } | Act::Activate { .. } | Act::Pass(_) | Act::Attack { .. }
        ) {
            self.answer_unscripted()?;
        }
        let res = match a {
            Act::Pass(p) => {
                let n = self.stack_count()?;
                self.apply(*p, Verb::Pass, Vec::new())?;
                if n > 0 && self.stack_count()? < n {
                    self.auto_declined = true;
                }
                Ok(())
            }
            Act::Checkpoint => return self.checkpoint(),
            // A replay skips the assertions inside it ([`Self::assert_replay`]).
            Act::AssertReplay => return Ok(()),
            Act::Concede(p) => {
                self.conceded[*p] = true;
                self.apply(*p, Verb::Concede, Vec::new())
            }
            Act::Play { by, card } => {
                let at = step_index(self.read()?.step);
                if (step_index("blockers")..=step_index("end-combat")).contains(&at) {
                    self.finish_combat()?;
                }
                let h = self.handle(card)?;
                self.apply(*by, Verb::Play, vec![h])
            }
            Act::Choose { by, value } => {
                let one = std::slice::from_ref(value);
                if self.already_auto_chosen(*by, one)? {
                    return Ok(());
                }
                let v = self.target(value)?;
                if let Arg::Handle(h) = &v
                    && self.yes_no_accepts(h)?
                {
                    self.apply(*by, Verb::Choose, vec![Arg::Word("yes".into())])
                } else if let Arg::Handle(h) = &v
                    && self.unlisted_for_done(h)?
                {
                    self.apply(*by, Verb::Choose, vec![Arg::Word("done".into())])
                } else {
                    let picked = self.object_slots(one);
                    self.apply(*by, Verb::Choose, vec![v])?;
                    self.note_explicit_slots(&picked);
                    Ok(())
                }
            }
            Act::ChooseMany { by, picks } => self.choose_many(*by, picks),
            Act::ChooseOrdered { by, picks } => self.choose_ordered(*by, picks),
            Act::ChooseNumber { by, n } => self.choose_number(*by, *n),
            Act::ChooseWord { by, word } => self.choose_word(at, *by, word),
            Act::Payment { by, kind } => self.payment(*by, kind),
            Act::Cancel(by) => self.cancel_or_decline(*by),
            Act::Cast { .. } => self.cast(at, a),
            Act::Activate { .. } => self.activate(at, a),
            Act::Attack {
                by,
                attackers,
                at: target,
                hold,
            } => self.attack(at, *by, attackers, target, *hold),
            Act::Block { by, pairs, .. } => self.block(at, *by, pairs),
            Act::Assign {
                by,
                source,
                shares,
                hold,
            } => self.assign(*by, source, shares, *hold),
        };
        res?;
        self.bind_unnamed_tokens();
        Ok(())
    }

    fn activate(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Activate {
            by,
            source,
            ability,
            creating,
            targets,
            costs,
            producing,
            x,
            hold,
        } = a
        else {
            return Ok(());
        };
        if x.is_some() {
            return Err(Refusal::unsupported(
                "action:activate-x",
                "an activation's X",
            ));
        }
        let before_stack = creating.is_some().then(|| self.stack_slots()).transpose()?;
        self.mana_floor = None;
        let mut res_to = (!*hold).then(|| self.stack_count()).transpose()?;
        let prep = self.begin_pay(at, *by)?;
        let pool_before: u32 = self.pool_of(*by)?.iter().sum();
        let index = self.printed(source, *ability, producing.as_deref())?;
        let src = self.handle(source)?;
        let mut args = vec![
            src.clone(),
            Arg::Word("ability".into()),
            Arg::Int(i64::from(index)),
        ];
        args.extend(self.target_args(targets)?);
        for (k, o) in costs {
            args.extend([Arg::Word((*k).into()), self.handle(o)?]);
        }
        self.apply(*by, Verb::Activate, args)?;
        if costs.is_empty()
            && let Arg::Handle(h) = &src
            && self.singleton_self_cost(*by, h)?
        {
            self.apply(*by, Verb::Choose, vec![src])?;
        }
        if self.open_stage()?.1 {
            self.apply(*by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        self.close_cost_stage(*by, costs.is_empty())?;
        if self.cost_stage_pending()? {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        // CR 605.3b: a mana ability never uses the stack, so what it triggered
        // (put on the stack under CR 117.5, before its controller next gets
        // priority) stays there for the case's own passes.
        if prep.is_none() && self.pool_of(*by)?.iter().sum::<u32>() > pool_before {
            self.mana_floor = res_to;
            res_to = res_to.map(|_| self.stack_count()).transpose()?;
        }
        self.finish_or_resolve(prep, res_to)?;
        if let (Some(alias), Some(before)) = (creating, before_stack) {
            let new_stack = self.new_stack_slot(&before)?;
            let new_token = self.eng.unbound_tokens().into_iter().next();
            let slot = if *hold {
                new_stack.or(new_token)
            } else {
                new_token.or(new_stack)
            };
            if let Some(s) = slot {
                self.bind_created(alias, s);
            }
        }
        Ok(())
    }

    fn stack_slots(&mut self) -> Result<Vec<usize>, Refusal> {
        let r = self.read()?;
        Ok(r.zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map(|z| z.2.iter().map(|o| o.slot).collect())
            .unwrap_or_default())
    }

    fn new_stack_slot(&mut self, before: &[usize]) -> Result<Option<usize>, Refusal> {
        let r = self.read()?;
        Ok(r.zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .and_then(|z| {
                z.2.iter()
                    .rev()
                    .find(|o| o.handles.is_empty() && !before.contains(&o.slot))
                    .map(|o| o.slot)
            }))
    }

    /// `(cast_open, activate_closable)` of [`CoreEngine::open_stage`].
    pub(super) fn open_stage(&mut self) -> Result<(bool, bool), Refusal> {
        match self.eng.open_stage() {
            Some(Ok(s)) => Ok(s),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::fault(format!("reading: {m}"))),
            None => Err(Refusal::fault("no game")),
        }
    }

    pub(super) fn cost_stage_pending(&mut self) -> Result<bool, Refusal> {
        match self.eng.cost_stage_pending() {
            Some(Ok(yes)) => Ok(yes),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => Err(Refusal::fault(format!("reading: {m}"))),
            None => Err(Refusal::fault("no game")),
        }
    }

    /// The engine slot an alias names, `usize::MAX` when unbound (so the
    /// declaration itself reports the unknown alias, in written order).
    fn slot_of(&mut self, alias: &str) -> usize {
        match self.handle(alias) {
            Ok(Arg::Handle(h)) => self.eng.handle_slot(&h).unwrap_or(usize::MAX),
            _ => usize::MAX,
        }
    }

    fn attack(
        &mut self,
        idx: usize,
        by: usize,
        attackers: &[String],
        at: &Target,
        hold: bool,
    ) -> Result<(), Refusal> {
        self.blockers_declared = false;
        self.blockers.clear();
        let mut manual = false;
        if self.pass_until(by, "attackers")? {
            let at_arg = self.target(at)?;
            // The engine's attacker cursor only moves forward (CR 508.1a), so
            // declare in ascending slot order whatever order the case wrote.
            let mut order: Vec<&String> = attackers.iter().collect();
            order.sort_by_key(|x| self.slot_of(x));
            for x in order {
                let h = self.handle(x)?;
                self.apply(by, Verb::Attack, vec![h, at_arg.clone()])?;
            }
            let prep = self.begin_pay(idx, by)?;
            self.done(by, "attackers", Verb::Attack)?;
            manual = prep.is_some();
            if prep.is_some() {
                self.finish_or_resolve(prep, None)?;
            } else if self.read()?.decision == Some((by as u8, "attackers")) {
                self.auto_declined = true;
            }
            if !attackers.is_empty() {
                self.attacks[by] += 1;
                if let Target::Player(p) = at {
                    self.defending = vec![*p];
                }
            }
        } else if !attackers.is_empty() {
            return Err(Refusal::illegal("no attackers declaration for that player"));
        }
        if hold || manual {
            Ok(())
        } else {
            self.finish_combat()
        }
    }

    fn block(&mut self, idx: usize, by: usize, pairs: &[(String, String)]) -> Result<(), Refusal> {
        if self.pass_until(by, "blockers")? {
            let mut order: Vec<&(String, String)> = pairs.iter().collect();
            order.sort_by_key(|(b, _)| self.slot_of(b));
            for (b, at) in order {
                let args = vec![self.handle(b)?, self.handle(at)?];
                self.apply(by, Verb::Block, args)?;
                if !self.blockers.iter().any(|x| x == b) {
                    self.blockers.push(b.clone());
                }
            }
            let prep = self.begin_pay(idx, by)?;
            self.done(by, "blockers", Verb::Block)?;
            self.blockers_declared = true;
            if prep.is_some() {
                self.finish_or_resolve(prep, None)?;
            } else if self.read()?.decision == Some((by as u8, "blockers")) {
                self.auto_declined = true;
            }
        } else if !pairs.is_empty() {
            return Err(Refusal::illegal("no blockers declaration for that player"));
        } else {
            self.blockers_declared = true;
        }
        Ok(())
    }

    /// Finishes an open combat (from declare-attackers through end-of-combat)
    /// and drains remaining stack items on a final non-`hold` cast at the end
    /// of a case whose last non-directive action was a settling action without
    /// `hold`.
    pub(super) fn settle_end(&mut self) -> Result<(), Refusal> {
        let last = self
            .case
            .actions
            .iter()
            .rev()
            .find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        let settling = matches!(
            last,
            Some(
                Act::Block { hold: false, .. }
                    | Act::Assign { hold: false, .. }
                    | Act::Cast { hold: false, .. }
                    | Act::Activate { hold: false, .. }
                    | Act::Attack { hold: false, .. }
            )
        );
        if !settling {
            return Ok(());
        }
        if matches!(last, Some(Act::Cast { hold: false, .. })) {
            self.resolve(0)?;
        } else if matches!(last, Some(Act::Activate { hold: false, .. }))
            && let Some(floor) = self.mana_floor.take()
        {
            self.resolve(floor)?;
        }
        let at = step_index(self.read()?.step);
        if (step_index("attackers")..=step_index("end-combat")).contains(&at) {
            self.finish_combat()?;
        }
        Ok(())
    }

    /// A cast without `hold` made once combat has its blockers (declare
    /// blockers up to end of combat) and back to an empty stack runs the
    /// combat to its end, as an attack or a block without `hold` does
    /// (docs/compliance.md, Driving): the spell resolved first, so a trick
    /// lands before combat damage and its effect meets the rest of combat.
    pub(super) fn settle_combat_after_cast(&mut self) -> Result<(), Refusal> {
        if self.pay.is_some() || self.stack_count()? > 0 {
            return Ok(());
        }
        let at = step_index(self.read()?.step);
        if (step_index("blockers")..step_index("end-combat")).contains(&at) {
            self.finish_combat()?;
        }
        Ok(())
    }

    /// Ends a declaration the engine has not closed itself (it closes one
    /// when no other creature can join it).
    fn done(&mut self, by: usize, kind: &str, verb: Verb) -> Result<(), Refusal> {
        match self.read()?.decision {
            Some((p, k)) if usize::from(p) == by && k == kind => {
                self.apply(by, verb, vec![Arg::Word("done".into())])
            }
            _ => Ok(()),
        }
    }

    pub(super) fn stack_count(&mut self) -> Result<usize, Refusal> {
        Ok(self
            .read()?
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map_or(0, |z| z.2.len()))
    }

    /// Passes priority until the stack is back to `before` objects.
    pub(super) fn resolve(&mut self, before: usize) -> Result<(), Refusal> {
        let mut resolved = false;
        for _ in 0..PASSES {
            let r = self.read()?;
            let stack = r
                .zones
                .iter()
                .find(|z| z.0 == crate::dsl::Zone::Stack)
                .map_or(0, |z| z.2.len());
            match r.decision {
                Some((p, "priority")) if stack > before => {
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                    if self.stack_count()? < stack {
                        resolved = true;
                    }
                }
                _ => {
                    if resolved {
                        self.auto_declined = true;
                    }
                    return Ok(());
                }
            }
        }
        Err(Refusal::unsupported(
            "drive:no-rest",
            "the stack did not settle",
        ))
    }

    /// Passes priority until `by` is asked for its `kind` combat declaration.
    /// Returns `Ok(true)` when that decision is posed, or `Ok(false)` once the
    /// declare step passes without offering it (CR 508.8, 509.1).
    fn pass_until(&mut self, by: usize, kind: &str) -> Result<bool, Refusal> {
        let mut window = DeclareStep::new(by, kind);
        for _ in 0..PASSES {
            let r = self.read()?;
            window.observe(r.turn, r.active, r.step);
            match r.decision {
                Some((p, k)) if usize::from(p) == by && k == kind => return Ok(true),
                Some((p, "priority")) => {
                    if window.passed(r.turn, r.step)? {
                        return Ok(false);
                    }
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                }
                // The other side's empty declaration on the way (a block step with no blocks).
                Some((p, "blockers")) if kind == "attackers" => {
                    self.apply(usize::from(p), Verb::Block, vec![Arg::Word("done".into())])?;
                }
                Some((_, k)) => {
                    return Err(Refusal::unsupported(
                        "drive:open-decision",
                        format!("{k} before {kind}"),
                    ));
                }
                None => return Err(Refusal::illegal("the game is over")),
            }
        }
        Err(Refusal::illegal(format!(
            "no {kind} declaration for that player"
        )))
    }

    /// Runs the combat past its end-of-combat step into the postcombat main phase.
    pub(super) fn finish_combat(&mut self) -> Result<(), Refusal> {
        let end = step_index("end-combat");
        for _ in 0..PASSES {
            let r = self.read()?;
            let at = step_index(r.step);
            let in_combat = (step_index("begin-combat")..=end).contains(&at);
            match r.decision {
                Some((p, "blockers")) => {
                    self.apply(usize::from(p), Verb::Block, vec![Arg::Word("done".into())])?;
                    self.blockers_declared = true;
                }
                Some((p, "priority")) if in_combat => {
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?
                }
                _ => return Ok(()),
            }
        }
        Err(Refusal::unsupported(
            "drive:no-rest",
            "the combat did not end",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::word_arg;
    use crate::dsl::Arg;

    #[test]
    fn word_arg_maps_option_and_colour_words() {
        assert_eq!(word_arg("tap"), Arg::Int(0));
        assert_eq!(word_arg("untap"), Arg::Int(1));
        assert_eq!(word_arg("decline"), Arg::Int(2));
        assert_eq!(word_arg("blue"), Arg::Word("U".into()));
        assert_eq!(word_arg("true"), Arg::Word("yes".into()));
        assert_eq!(word_arg("false"), Arg::Word("no".into()));
        assert_eq!(word_arg("Goblin"), Arg::Word("Goblin".into()));
    }
}
