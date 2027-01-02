//! `gx-scenario::vizier::drive`: each fixture action as scenario actions,
//! and the passes that carry it to the profile's resting point
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).
//!
//! - A cast or an activation without `hold` resolves the whole stack (or until a
//!   non-priority decision stops it), what an earlier `hold` left there too; a mana
//!   ability leaves the stack as it is.
//! - An attack first passes priority on to the actor's declare-attackers
//!   decision; without `hold` the combat runs past end-of-combat into the
//!   postcombat main phase, with no blockers declared.
//! - A block passes priority on to declare-blockers and leaves combat open
//!   for follow-up actions; playing a land in combat, or ending the case on
//!   a non-`hold` settling action from declare-attackers through
//!   end-of-combat, finishes combat into the postcombat main phase.
//! - A decision other than priority stops the passing and is left to the
//!   case's next action.

use super::held::Held;
use super::{Driver, STEPS};
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::Printed;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, Payment, Target};

/// The most passes one fixture action may drive.
pub(super) const PASSES: usize = 256;

/// Whether `a` is an answer to a question the game asked.
fn answers_a_question(a: &Act) -> bool {
    matches!(
        a,
        Act::Choose { .. }
            | Act::ChooseMany { .. }
            | Act::ChooseOrdered { .. }
            | Act::ChooseNumber { .. }
            | Act::ChooseWord { .. }
            | Act::ChooseDivision { .. }
            | Act::ChooseDungeon { .. }
            | Act::Payment { .. }
    )
}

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
            // A turn whose declare step is already behind (the actor sits in a
            // later step) is not the window; wait for the actor's next turn.
            if step_index(step) <= self.target {
                self.turn.get_or_insert(turn);
            }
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

/// The words of an activation: the X it announces comes before its targets (CR 107.3a, 602.2b).
fn activation(src: &Arg, index: u8, x: Option<u32>) -> Vec<Arg> {
    let mut args = vec![
        src.clone(),
        Arg::Word("ability".into()),
        Arg::Int(i64::from(index)),
    ];
    if let Some(x) = x {
        args.extend([Arg::Word("x".into()), Arg::Int(i64::from(x))]);
    }
    args
}

/// The colour `producing` names for one mana: those of several are answered one by one as the ability asks.
fn only<'a>(producing: &'a Option<String>, more: &[String]) -> Option<&'a str> {
    producing.as_deref().filter(|_| more.is_empty())
}

/// The number X and what may define it: life paid, source counters removed, a text count,
/// and whether the cost has a life or a counter leg (CR 118.3).
type XNumber = (u32, u32, u32, Option<u32>, bool, bool);

impl Driver<'_> {
    /// `ability printed N [producing COLOUR]`: N counts the printed lines of
    /// the face from 1 (CR 113.1), and names the activated ability on that
    /// line; past them it counts on into the abilities the face has without
    /// printing. When `producing` is set, selects the split mana ability of
    /// that line producing that mana type (CR 106.1, 605.1a).
    pub(super) fn printed(
        &mut self,
        (source, granted): (&str, Option<&str>),
        n: u32,
        producing: Option<&str>,
    ) -> Result<u8, Refusal> {
        let at = match granted {
            Some(from) => format!("${source} ability {n} granted by ${from}"),
            None => format!("${source} ability printed {n}"),
        };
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
        let named = match granted {
            Some(from) => {
                let Arg::Handle(g) = self.handle(from)? else {
                    return Err(Refusal::fault("a handle"));
                };
                self.eng.given_ability((&h, &g), i, want)
            }
            None => self.eng.printed_ability(&h, i, want),
        };
        match named {
            Printed::Activated(k) => Ok(k),
            Printed::Other => Err(Refusal::unsupported("action:ability-kind", at)),
            Printed::Past(k) => Ok(k),
            Printed::NoColour => Err(Refusal::illegal(format!(
                "{at} does not produce {}",
                producing.unwrap_or("")
            ))),
            Printed::Absent => Err(Refusal::illegal(format!("{at}: no such ability"))),
            Printed::Missing => Err(Refusal::unsupported("action:ability-printed", at)),
        }
    }

    /// Whether the line `n` of `source` can make mana of more than one colour (CR 106.1b),
    /// which its controller then chooses.
    fn has_a_colour_choice(&mut self, of: (&str, Option<&str>), n: u32) -> bool {
        let colours = gx_oracle::vizier::case::COLOURS.iter().take(5);
        colours
            .filter(|c| self.printed(of, n, Some(c)).is_ok())
            .count()
            > 1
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
        let mut again = self.fresh()?;
        for (i, a) in self.case.actions[..at].iter().enumerate() {
            again.act(i, a)?;
        }
        if self.blob()? == again.blob()? {
            Ok(())
        } else {
            Err(Refusal::fault("assert_replay: the replay differs"))
        }
    }

    pub(super) fn blob(&mut self) -> Result<Vec<u8>, Refusal> {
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

    /// Resumes settling paused by a non-priority decision (`resume`, from
    /// [`Driver::resolve`]) only when the case's next action cannot be made at
    /// the present decision — never when that action is a legal response.
    fn resume_settling(
        &mut self,
        at: usize,
        a: &Act,
        resume: Option<usize>,
    ) -> Result<(), Refusal> {
        let chose = matches!(
            a,
            Act::Choose { .. }
                | Act::ChooseMany { .. }
                | Act::ChooseOrdered { .. }
                | Act::ChooseNumber { .. }
                | Act::ChooseWord { .. }
                | Act::ChooseWords { .. }
                | Act::ChooseDivision { .. }
                | Act::ChooseDungeon { .. }
        );
        let Some(b) = resume.filter(|_| chose) else {
            return Ok(());
        };
        if !self.at_priority()? {
            if self.stack_count()? > b {
                self.resume_to = Some(b);
            }
            return Ok(());
        }
        self.settle_on(at, b)
    }

    /// Settles the stack down to `b` objects where the case's next action
    /// cannot be made at the present priority decision.
    pub(super) fn settle_on(&mut self, at: usize, b: usize) -> Result<(), Refusal> {
        if self.should_settle_before_next(at, false) {
            self.resolve(Some(at), b)?;
            if b > 0
                && self.resume_to.is_none()
                && self.at_priority()?
                && self.stack_count()? > 0
                && self.should_settle_before_next(at, false)
            {
                self.resolve(Some(at), 0)?;
            }
        }
        Ok(())
    }

    /// "Sacrifice any number of" is an X that the case says by naming them (CR 107.1c, 602.2b).
    fn x_by_objects(
        &mut self,
        src: &Arg,
        index: u8,
        (source, costs): (&str, &[(&'static str, String)]),
    ) -> Option<u32> {
        let objects = costs.iter().filter(|(_, o)| o != source).count() as u32;
        let Arg::Handle(h) = src else {
            return None;
        };
        (objects > 0 && self.eng.cost_counts_x(h, index)).then_some(objects)
    }

    /// "Pay half your life": the case says the number and the engine counts it (CR 107.1a). Takes the X out of
    /// `args` then, and gives it with the life and the counters there are before the cost is paid.
    fn computed_x(
        &mut self,
        by: usize,
        src: &Arg,
        x: Option<u32>,
        args: &mut Vec<Arg>,
    ) -> Result<Option<XNumber>, Refusal> {
        let Some(n) = x.filter(|_| !self.announces_x(by, args)) else {
            return Ok(None);
        };
        let seat = u8::try_from(by).ok();
        let (text, life_leg, counter_leg) = match (src, args.get(2)) {
            (Arg::Handle(h), Some(Arg::Int(index))) => {
                u8::try_from(*index).ok().map_or((None, false, false), |i| {
                    let (life, counters) = self.eng.x_cost_legs(h, i);
                    let text = seat.and_then(|s| self.eng.text_x(s, h, i));
                    (text, life, counters)
                })
            }
            _ => (None, false, false),
        };
        args.drain(3..5);
        Ok(Some((
            n,
            self.life_of(by)?,
            self.counters_of_source(src)?,
            text,
            life_leg,
            counter_leg,
        )))
    }

    /// Refuses the number `n` of [`Self::computed_x`] unless it is the life paid, the counters removed or how many
    /// objects were given up, with the source or without. A card discarded may have its mana value counted instead.
    fn comes_to(
        &mut self,
        by: usize,
        src: &Arg,
        (n, life, counters, text, life_leg, counter_leg): XNumber,
        (source, costs): (&str, &[(&'static str, String)]),
    ) -> Result<(), Refusal> {
        let gone = costs.iter().filter(|(kind, _)| *kind != "discard");
        let own = gone.clone().filter(|(_, o)| o == source).count() as u32;
        let given = gone.count() as u32 - own;
        let paid = life.saturating_sub(self.life_of(by)?);
        let removed = counters.saturating_sub(self.counters_of_source(src)?);
        let objects = given > 0 && [given, given + own].contains(&n);
        let ok = if n == 0 {
            text == Some(0) || (paid == 0 && life_leg) || (removed == 0 && counter_leg)
        } else {
            n == paid || n == removed || objects || text == Some(n)
        };
        if ok {
            return Ok(());
        }
        Err(Refusal::illegal("a number the cost does not come to"))
    }

    /// What the mana ability activated at `at` triggered is over before an action that needs it (CR 603.3b).
    fn triggers_of_mana(&mut self, at: usize, by: usize, before: usize) -> Result<(), Refusal> {
        if self.stack_count()? <= before {
            return Ok(());
        }
        if self.next_waits_for_triggers(at, by) {
            self.resolve(Some(at), before)?;
        }
        self.settle_on(at, before)
    }

    /// Whether the triggers of the mana ability activated at `at` are over before the case goes on: unless what it
    /// does next is to spend the mana, or to make more, or `by` passes, which is how it resolves them itself.
    fn next_waits_for_triggers(&self, at: usize, by: usize) -> bool {
        let mut later = self.case.actions.iter().skip(at + 1);
        let next = later.find(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay));
        next.is_some_and(|a| {
            !matches!(
                a,
                Act::Activate { .. }
                    | Act::Cast { .. }
                    | Act::BeginCast { .. }
                    | Act::Payment { .. }
            ) && !matches!(a, Act::Pass(p) if *p == by)
        })
    }

    fn prepare_act(&mut self, a: &Act) -> Result<Option<usize>, Refusal> {
        self.eng.rebind_handles();
        if let Act::Activate { by, .. } = a {
            let later = self.later_pips(self.at, *by);
            self.eng.set_flex_later(later);
        }
        let directive = matches!(a, Act::Checkpoint | Act::AssertReplay);
        if !directive && !matches!(a, Act::Assign { .. }) {
            self.forced_assigns = None;
        }
        if !directive && !matches!(a, Act::Payment { .. }) {
            self.auto_declined = false;
            self.amount_paid = false;
        }
        let resume = if directive {
            None
        } else {
            self.resume_to.take()
        };
        // A player who leaves takes nothing back: what was settled before is still answered.
        let settles = !directive && !matches!(a, Act::Concede(_));
        if settles
            && !matches!(
                a,
                Act::Choose { .. } | Act::ChooseMany { .. } | Act::Cancel(_)
            )
        {
            self.copies.clear();
            self.snapshot_auto_choice()?;
        }
        if !directive
            && !matches!(
                a,
                Act::Choose { .. } | Act::ChooseMany { .. } | Act::ChooseNumber { .. }
            )
        {
            self.snapshot_shields();
        }
        self.reuse_token_names(a);
        if settles && !super::sole::answers(a) {
            self.snapshot_offers();
        }
        self.answer_unscripted_before(a)?;
        self.answer_sole(a)?;
        Ok(resume)
    }

    /// Plays a land after combat, which is finished first where it is not over (CR 305.1).
    fn play_land(&mut self, by: usize, card: &str, back: bool) -> Result<(), Refusal> {
        let at = step_index(self.read()?.step);
        if (step_index("blockers")..=step_index("end-combat")).contains(&at) {
            self.finish_combat()?;
        }
        let mut args = vec![self.handle(card)?];
        if back {
            args.extend([Arg::Word("face".into()), Arg::Int(1)]);
        }
        self.apply(by, Verb::Play, args)
    }

    /// The case's own pass.
    fn pass(&mut self, p: usize) -> Result<(), Refusal> {
        let before = self.pass_snapshot()?;
        let forced = self.forced_before_pass()?;
        // The case ends the step itself: its mana empties (CR 500.5).
        let (step, kept) = (self.eng.turn_step(), self.sticky_mana.clone());
        self.sticky_mana.fill([0; 6]);
        self.apply(p, Verb::Pass, Vec::new())
            .map_err(|e| self.classify_pass_skew(p, e))?;
        self.keep_forced(forced)?;
        if self.eng.turn_step() == step {
            self.sticky_mana = kept;
            self.sync_sticky_mana(step)?;
        }
        if self.pass_started_resolution(before)? {
            self.auto_declined = true;
        }
        Ok(())
    }

    /// A "may pay" the previous answer already paid with the objects it named (CR 118.12)
    /// leaves a `payment auto` after it nothing to pay.
    fn takes_payment_noop(&mut self) -> Result<bool, Refusal> {
        Ok(self.amount_paid && self.pay_none()?)
    }

    /// Takes that `payment auto` as the nothing it has to pay.
    fn pay_noop(&mut self) -> Result<(), Refusal> {
        self.amount_paid = false;
        Ok(())
    }

    pub(super) fn act(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let refused = match self.act_once(at, a) {
            Err(e) if answers_a_question(a) => e,
            done => return done,
        };
        // The case passed or activated an ability and answers next, and a priority decision
        // takes no answer: the question is one the stack asks as it resolves (CR 117.4,
        // 608.2d). What a `hold` left there with no pass stays; after a cast, what is refused is
        // what the case may mean to be refused.
        let left = matches!(
            at.checked_sub(1).and_then(|i| self.case.actions.get(i)),
            Some(Act::Pass(_) | Act::Activate { hold: false, .. })
        );
        if !left || self.stack_count()? == 0 || !self.at_priority()? {
            return Err(refused);
        }
        self.resolve(Some(at), 0)?;
        if self.at_priority()? {
            return Err(refused);
        }
        self.act_once(at, a)
    }

    fn act_once(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        self.at = at;
        let resume = self.prepare_act(a)?;
        self.name_made(a)?;
        self.pay_before_answer(at, a)?;
        let held = self.holds_choice_payment(at, a);
        self.note_no_target(at, a)?;
        self.answer_what_is_asked(at, a)?;
        let res = match a {
            _ if self.answer_form(a)? => Ok(()),
            Act::Pass(p) => self.pass(*p),
            Act::Checkpoint => return self.checkpoint(),
            // A replay skips the assertions inside it ([`Self::assert_replay`]).
            Act::AssertReplay => return Ok(()),
            Act::EndEffect(by) => self.end_effect(at, *by),
            Act::Concede(p) => {
                self.conceded[*p] = true;
                self.apply(*p, Verb::Concede, Vec::new())
            }
            Act::Variables { by, values } => values
                .iter()
                .try_for_each(|(_, n)| self.choose_x(*by, i64::from(*n))),
            Act::Keep(p) => self.apply(*p, Verb::Keep, Vec::new()),
            Act::Mulligan(p) => self.apply(*p, Verb::Mulligan, Vec::new()),
            Act::Play { by, card, back } => self.play_land(*by, card, *back),
            _ if self.said_before_splice(at, a) || self.said.contains(&at) => Ok(()),
            // The one card that could meld was taken with no question asked.
            Act::Choose { value, .. } if self.melded_already(value)? => Ok(()),
            Act::Choose { by, value, .. } => self.library_choose(*by, value),
            Act::ChooseMany { by, picks } => self.library_choose_many(at, *by, picks),
            Act::ChooseOrdered { by, picks } => self.choose_ordered_library(*by, picks),
            Act::ChooseNumber { by, of, n } => self.choose_number_for(*by, of, *n),
            Act::ChooseWord { by, of, word } => self.choose_word(at, *by, (of, word)),
            Act::ChooseDivision { by, shares } => self.choose_division(*by, shares),
            Act::ChooseDungeon { by, name } => self.choose_dungeon(*by, name),
            Act::ChooseWords { by, words } => words
                .iter()
                .try_for_each(|w| self.choose_word(at, *by, ("", w))),
            Act::Payment {
                kind: Payment::Auto,
                ..
            } if self.takes_payment_noop()? => self.pay_noop(),
            Act::Payment { by, kind } => self.payment_made(at, *by, kind),
            Act::Cancel(by) => self.cancel_or_decline(*by),
            Act::Cast { .. } => self.cast(at, a),
            Act::BeginCast { by, card } => self.begin_cast(at, *by, card),
            Act::Activate { .. } => self.activate(at, a),
            Act::Attack {
                by,
                attackers,
                at: target,
                bands,
                hold,
            } => self.attack(at, *by, attackers, target, bands, *hold),
            Act::Block { by, pairs, .. } => self.block(at, *by, pairs),
            Act::Assign {
                by,
                source,
                shares,
                hold,
            } => self.assign(*by, source, shares, *hold),
        };
        if let Some(by) = held {
            self.keep_choice_payment(by)?;
        }
        if self.begun && ends_begun_cast(a) {
            self.begun = false;
            self.eng.set_autopay(true);
        }
        if res.is_ok() {
            self.note_asked(a)?;
        }
        res.and_then(|()| self.place_waiting())
            .and_then(|()| self.answer_copies())
            .and_then(|()| self.settle_choose_mana(at, a))
            .and_then(|()| self.feed_held())
            .and_then(|()| self.close_held_if_done())
            .and_then(|()| self.settle_owed())
            .and_then(|()| self.resume_settling(at, a, resume))
            .and_then(|()| self.pay_unscripted(at))?;
        self.bind_unnamed_tokens();
        Ok(())
    }

    /// Closes an activation's held answers once a choice action let the engine go on
    /// with what the case had named before it.
    fn close_held_if_done(&mut self) -> Result<(), Refusal> {
        if self.held.is_some() && self.pending_choice()?.is_none() {
            self.close_held()?;
        }
        Ok(())
    }

    /// `choose for $x choice 0 = $v` (CR 101.3, 608.2d, 701.25a, 702.35a).
    pub(super) fn choose_one(&mut self, by: usize, value: &Target) -> Result<(), Refusal> {
        let one = std::slice::from_ref(value);
        if self.names_own_ability(value) && self.yes_no_pending()? {
            return self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())]);
        }
        if self.already_auto_chosen(by, one)? || self.sole_opponent_named(by, value)? {
            return Ok(());
        }
        if self.answer_opponent(by, value)? {
            return Ok(());
        }
        let v = self.target(value)?;
        if let Arg::Handle(h) = &v
            && self.yes_no_accepts(h)?
        {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
            self.named_under_yes_is_offered(by, value)
        } else if let Arg::Handle(h) = &v
            && self.yes_no_pending()?
            && self.yes_pairs(by, h)
        {
            self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])
        } else if self.names_under_yes(by)? {
            // "You may choose a new target": the target is the yes (CR 608.2d, 115.7).
            self.choose_targets(by, one, false)
        } else if let Arg::Handle(h) = &v
            && self.unlisted_for_done(h)?
        {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])
        } else {
            let picked = self.object_slots(one);
            self.apply(by, Verb::Choose, vec![v.clone()])
                .map_err(|e| self.classify_choose_skew(by, std::slice::from_ref(&v), e))?;
            self.note_explicit_slots(&picked);
            Ok(())
        }
    }

    fn activate(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Activate {
            by,
            source,
            ability,
            granted,
            creating,
            targets,
            groups,
            modes,
            divisions,
            costs,
            producing,
            more,
            x,
            colour,
            hold,
        } = a
        else {
            return Ok(());
        };
        self.colour_given_later(at, *by, colour.as_deref())?;
        if self.pay_ask_for(*by)? {
            return self.activate_during_pay_ask(at, a);
        }
        if let Some(res) = self.try_special(at, a) {
            return res;
        }
        let before_stack = creating.is_some().then(|| self.stack_slots()).transpose()?;
        self.mana_floor = None;
        let before = self.stack_count()?;
        self.depth = before;
        let one = only(producing, more);
        let index = self.printed((source, granted.as_deref()), *ability, one)?;
        let src = self.handle(source)?;
        let index = self.mode_index(&src, *ability, modes, index);
        let named_x = x.is_some();
        let (each, x) = &self.each_mana((producing, more), modes, (&src, index), *x);
        let mana = matches!(&src, Arg::Handle(h) if self.eng.is_mana_ability(h, index));
        let prep = self.begin_activation_pay(at, *by, mana)?;
        let made = mana.then(|| self.pool_of(*by)).transpose()?;
        let row = self.eng.auto_choice_log().map_or(0, |(tail, _)| tail);
        // CR 605.3b: a mana ability never uses the stack, so it preserves held
        // stack items and leaves any trigger it caused for the case's passes.
        let res_to = (!*hold && !mana).then_some(0);
        let x = x.or_else(|| self.x_by_objects(&src, index, (source.as_str(), costs.as_slice())));
        let mut args = activation(&src, index, x);
        let complete = !targets.is_empty() && modes.is_empty();
        let apart = !modes.is_empty() || !divisions.is_empty();
        let late = self.activation_targets(targets, groups, apart, &mut args)?;
        let named = self.cost_handles(costs)?;
        let from = self.zones_named(&named)?;
        let block = Held::new(*by, (each, late, divisions), (named, &src)).taken_from(from);
        let held = self.hold_activation(prep.as_ref(), mana, (at, *by), (source, index))?;
        let paid = self.computed_x(*by, &src, x, &mut args)?;
        let res = self
            .apply_activate(at, *by, (&src, block), args, prep.is_none())
            .map_err(|e| self.classify_activate_skew(*by, &src, index, e));
        self.settle_held(*by, held, res)?;
        if let Some(paid) = paid {
            self.comes_to(*by, &src, paid, (source.as_str(), costs.as_slice()))?;
        }
        let unsaid = named_x && self.has_a_colour_choice((source, granted.as_deref()), *ability);
        let mark = made.as_ref().map(|m| (m, row));
        if self.cost_left_open((at, *by), (producing, more), mark, unsaid)? {
            return Ok(());
        }
        // With modes or divisions the targets come later in the engine's own order.
        if complete || modes.is_empty() {
            self.targets_complete(at, *by)?;
        }
        if mana && prep.is_none() {
            self.mana_floor = (!*hold).then_some(before);
        }
        let no_prep = prep.is_none();
        self.finish_or_resolve(at, prep, res_to)?;
        if mana && !*hold && no_prep {
            self.triggers_of_mana(at, *by, before)?;
        }
        let bind = creating
            .as_deref()
            .zip(before_stack)
            .map(|(a, b)| (a, b, *hold));
        self.activated((at, *by, source), made, res_to.is_some() && no_prep, bind)
    }

    /// Whether the activation `args`, which says an X, is one with an X to say (CR 107.3a): with it
    /// left out, a fresh game asks for it or refuses.
    #[cold]
    #[inline(never)]
    fn announces_x(&self, by: usize, args: &[Arg]) -> bool {
        if let (Some(Arg::Handle(h)), Some(Arg::Int(index))) = (args.first(), args.get(2))
            && let Ok(index) = u8::try_from(*index)
        {
            let mut probe = self.probe();
            if probe.as_mut().is_some_and(|p| p.eng.announces_x(h, index)) {
                return true;
            }
        }
        let taken = |args: Vec<Arg>| {
            let mut probe = self.probe()?;
            probe.eng.set_autopay(false);
            probe.apply(by, Verb::Activate, args).ok()
        };
        taken(args.to_vec()).is_some() || taken([&args[..3], &args[5..]].concat()).is_none()
    }

    /// How many counters are on the permanent `src`.
    fn counters_of_source(&mut self, src: &Arg) -> Result<u32, Refusal> {
        let Arg::Handle(h) = src else {
            return Ok(0);
        };
        let read = self.read()?;
        let on = (read.zones.iter())
            .filter(|z| z.0 == crate::dsl::Zone::Battlefield)
            .flat_map(|z| &z.2)
            .find(|o| o.handles.contains(h));
        Ok(on.map_or(0, |o| o.counters.iter().map(|c| c.1).sum()))
    }

    pub(super) fn life_of(&mut self, by: usize) -> Result<u32, Refusal> {
        let r = self.read()?;
        Ok(r.seats
            .get(by)
            .map_or(0, |s| u32::try_from(s.life).unwrap_or(0)))
    }

    /// `index`, or the mana ability of the one mode named: "{W}{W}, {W}{U}, or {U}{U}" is one
    /// for each to the engine (CR 605.1a).
    fn mode_index(&mut self, src: &Arg, ability: u32, modes: &[u32], index: u8) -> u8 {
        let (Arg::Handle(h), &[m]) = (src, modes) else {
            return index;
        };
        if m == 0 || ability == 0 || !self.eng.is_mana_ability(h, index) {
            return index;
        }
        let (line, mode) = (ability as usize - 1, m as usize - 1);
        self.eng.mana_mode(h, line, mode).unwrap_or(index)
    }

    /// The targets come with the activation (CR 602.2b, 601.2c): a list that ends early is not
    /// completed by a guess, unless the case's next line goes on choosing.
    fn targets_complete(&mut self, at: usize, by: usize) -> Result<(), Refusal> {
        let asked = matches!(self.read()?.decision, Some((s, _)) if usize::from(s) == by)
            && (self.pending_choice()?).is_some_and(|p| p.topic == "target" && !p.done);
        if self.picks_follow(at, by) {
            return Ok(());
        }
        if asked {
            return Err(Refusal::illegal("too few targets"));
        }
        // "Up to one target" that the list leaves out has none.
        while matches!(self.read()?.decision, Some((s, _)) if usize::from(s) == by)
            && self.close_target_stage(by)?
        {}
        Ok(())
    }

    /// An object named where "do you?" is asked first is the yes, and then has to be one the
    /// next pick offers: a case that ends here has named what cannot be chosen (CR 115.1).
    fn named_under_yes_is_offered(&mut self, by: usize, value: &Target) -> Result<(), Refusal> {
        if self.next_chooses(by) {
            return Ok(());
        }
        let slots = self.object_slots(std::slice::from_ref(value));
        let refused = self.pending_choice()?.is_some_and(|p| {
            p.topic == "target" && !p.done && !slots.iter().any(|&s| super::ordinals::offers(&p, s))
        });
        if refused {
            return Err(Refusal::illegal("the object named is not offered"));
        }
        Ok(())
    }

    /// Settles what an activation left: a mana ability's mana gets its source, another one's
    /// combat runs on, and the alias it creates is bound.
    fn activated(
        &mut self,
        (at, by, source): (usize, usize, &str),
        made: Option<[u32; 6]>,
        settles: bool,
        bind: Option<(&str, Vec<usize>, bool)>,
    ) -> Result<(), Refusal> {
        if let Some(b) = made {
            self.made_by(by, source, &b)?;
        }
        if settles {
            self.settle_combat_after_cast(at)?;
        }
        if let Some((alias, before, hold)) = bind {
            self.bind_activated(alias, &before, hold)?;
        }
        Ok(())
    }

    /// The handles of the objects a cost names.
    pub(super) fn cost_handles(
        &mut self,
        costs: &[(&'static str, String)],
    ) -> Result<Vec<String>, Refusal> {
        let mut out = Vec::with_capacity(costs.len());
        for (_, o) in costs {
            let Arg::Handle(h) = self.handle(o)? else {
                return Err(Refusal::fault("a handle"));
            };
            out.push(h);
        }
        Ok(out)
    }

    /// Checks the mana of the ability just activated and whether its cost is
    /// still open, which only a `payment cancel` next backs out of (CR 602.2b).
    fn cost_left_open(
        &mut self,
        (at, by): (usize, usize),
        named: (&Option<String>, &[String]),
        made: Option<(&[u32; 6], u64)>,
        unsaid: bool,
    ) -> Result<bool, Refusal> {
        self.made_each(named, by, made, unsaid)?;
        let cancels = self.next_cancels(at, by);
        if cancels {
            self.owed = None;
        }
        if !self.cost_stage_pending()? {
            return Ok(false);
        }
        if !cancels {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        Ok(true)
    }

    /// Activates a mana ability while a `kind::PAY` ask is open (CR 605.3a)
    /// without consuming following payment actions or settling the stack.
    fn activate_during_pay_ask(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Activate {
            by,
            source,
            ability,
            granted,
            targets,
            costs,
            producing,
            more,
            ..
        } = a
        else {
            return Ok(());
        };
        let before = self.pool_of(*by)?;
        let one = only(producing, more);
        let index = self.printed((source, granted.as_deref()), *ability, one)?;
        let src = self.handle(source)?;
        let (each, x) = self.each_mana((producing, more), &[], (&src, index), None);
        let mut args = activation(&src, index, x);
        args.extend(self.target_args(targets)?);
        let held = Held::new(
            *by,
            (&each, Vec::new(), &[]),
            (self.cost_handles(costs)?, &src),
        );
        let row = self.eng.auto_choice_log().map_or(0, |(tail, _)| tail);
        self.apply_activate(at, *by, (&src, held), args, false)?;
        self.made_each((producing, more), *by, Some((&before, row)), false)?;
        if self.cost_stage_pending()? {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        self.note_pay_produced(*by, &before)?;
        self.made_by(*by, source, &before)
    }

    fn stack_slots(&mut self) -> Result<Vec<usize>, Refusal> {
        let r = self.read()?;
        Ok(r.zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map(|z| z.2.iter().map(|o| o.slot).collect())
            .unwrap_or_default())
    }

    pub(super) fn new_stack_slot(&mut self, before: &[usize]) -> Result<Option<usize>, Refusal> {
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

    pub(super) fn stack_count(&mut self) -> Result<usize, Refusal> {
        Ok(self
            .read()?
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Stack)
            .map_or(0, |z| z.2.len()))
    }

    /// Passes priority until the stack is back to `before` objects. A question stops it, and
    /// what was on the stack before the action (`depth`) then stays there.
    pub(super) fn resolve(&mut self, at: Option<usize>, before: usize) -> Result<(), Refusal> {
        let mut resolved = false;
        // The offer the case declines next may be one nobody could pay, which the engine
        // declines unasked (CR 118.12): what an ask would have left on the stack stays.
        let before = if at.is_some_and(|at| self.next_declines(at)) {
            before.max(self.depth)
        } else {
            before
        };
        for _ in 0..PASSES {
            let r = self.read()?;
            let stack = r
                .zones
                .iter()
                .find(|z| z.0 == crate::dsl::Zone::Stack)
                .map_or(0, |z| z.2.len());
            let passes = r.priority_passes;
            match r.decision {
                Some((p, "priority")) if stack > before || self.choice_awaited(at, stack)? => {
                    let log_before = self.eng.auto_choice_log().map_or(0, |(t, _)| t);
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                    if self.pass_started_resolution((stack, passes))? {
                        resolved = true;
                        if self.forced_discard_choose_follows(at, before, log_before)?
                            || self.copy_named_next(at)?
                        {
                            self.resume_to = Some(before);
                            return Ok(());
                        }
                    }
                }
                other => {
                    if resolved && self.pay_none()? {
                        self.auto_declined = true;
                    }
                    self.resume_to = (stack > before
                        && matches!(other, Some((_, k)) if k != "priority"))
                    .then_some(before.max(self.depth));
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
    pub(super) fn pass_until(&mut self, by: usize, kind: &str) -> Result<Reached, Refusal> {
        let mut window = DeclareStep::new(by, kind);
        for _ in 0..PASSES {
            self.answer_unscripted()?;
            let r = self.read()?;
            window.observe(r.turn, r.active, r.step);
            match r.decision {
                Some((p, k)) if usize::from(p) == by && k == kind => {
                    return Ok(Reached::Declaration);
                }
                Some((p, "priority")) => {
                    if window.passed(r.turn, r.step)? {
                        return Ok(Reached::Passed);
                    }
                    let before = self.pass_snapshot()?;
                    self.apply(usize::from(p), Verb::Pass, Vec::new())?;
                    // A cost nobody could pay is declined by the engine on the way
                    // (CR 118.12): the case's `payment cancel` accepts it once.
                    if self.pass_started_resolution(before)? {
                        self.auto_declined = true;
                    }
                }
                Some((p, k)) if kind == "attackers" => {
                    if let Some(end) = self.on_the_way_to_attack(by, usize::from(p), k)? {
                        return Ok(end);
                    }
                }
                // Nobody could block, so nobody was asked, and what that caused asks now (CR 509.1).
                Some((_, "choose" | "trigger-order")) if r.step == "blockers" => {
                    return Ok(Reached::Passed);
                }
                Some((p, "blockers"))
                    if let Some(end) = self.past_block(by, usize::from(p), r.active) =>
                {
                    return end;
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
}

/// Where [`Driver::pass_until`] stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reached {
    /// The declaration is asked.
    Declaration,
    /// The declare step passed without offering it (CR 508.8, 509.1).
    Passed,
    /// A payment of the player's own is asked first.
    Payment,
    /// A choice of the player's own is asked first.
    Question,
}

/// Whether `a` ends the payment window a `begin_cast` left open. A splice
/// pays nothing, so the cast stays open (CR 601.2b).
fn ends_begun_cast(a: &Act) -> bool {
    match a {
        Act::Payment { kind, .. } => !matches!(kind, Payment::Splice(_)),
        Act::Pass(_) | Act::Cancel(_) | Act::Concede(_) => true,
        _ => false,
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
