//! CoreEngine's decision verbs through `gx-core::control` (W3-1): `start
//! game`, `pass`, `keep`, `mulligan` and `choose` run `step` and `apply`
//! over one `Env` on the scenario tape (docs/hld/16-scenarios.md, 04).

use super::verbs::{Answer, Kind};
use super::{Bound, Counts, Game, Layout, ScenarioTape, at, not_impl, refused};
use crate::dsl::{Action, Arg, Lined, Scenario, Setup, Verb, Zone};
use crate::run::Refusal;
use gx_core::control::{self as ctl, Ctx, Env, FrameKind, Outcome, StepError};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class, code};
use gx_state::journal::Full;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::repl_index;

mod choices;

/// Passes a `pass-to` answers before it gives up.
const PASS_TO_LIMIT: u32 = 256;

impl<G: Layout> Game<G> {
    /// Runs `f` over the store with an [`Env`] on the scenario tape and the
    /// walk `Scratch`, armed: an allocation refuses the action.
    pub(super) fn control<R>(
        &mut self,
        f: impl FnOnce(
            &mut G,
            &mut G::Derived,
            &mut Counts,
            &mut Env<'_, ScenarioTape>,
        ) -> Result<R, StepError>,
    ) -> Result<R, Refusal> {
        self.tape.unmet();
        let armed = gx_alloc::check::arm();
        // Only `control::game`'s deal and mulligans read a shuffle of any
        // seat; afterwards a shuffle is its asker's (F23).
        self.tape.deal = self.dealing && self.g.regions().turn_plan.turn_no == 0;
        #[cfg(debug_assertions)]
        let was = {
            let tries = crate::run::trials::on() && self.mutation == super::Mutation::None;
            gx_state::mutant::trial::listing();
            gx_state::mutant::trial::arm(tries)
        };
        let r = {
            let mut env = Env::new(&mut self.tape, &self.prog, &mut *self.walk);
            f(&mut self.g, &mut self.d, &mut self.log, &mut env)
        };
        #[cfg(debug_assertions)]
        gx_state::mutant::trial::arm(was);
        self.tape.deal = false;
        let allocs = armed.disarm();
        #[cfg(debug_assertions)]
        super::lists::check(self);
        if allocs != 0 {
            return Err(refused(format!("control allocated {allocs} times")));
        }
        r.map_err(|e| match e {
            StepError::Unbuilt(k) => not_impl(format!("the {k:?} frame needs gx-core::control")),
            other => refused(self.tape.unmet().unwrap_or_else(|| format!("{other:?}"))),
        })
    }

    /// Binds each handle to a card of its seat: a seat may hold a card another holds, or two of one
    /// card, and each handle has its own.
    fn bind_dealt(&mut self, handles: Vec<(String, u16, u8)>) -> Result<(), Refusal> {
        for (h, card, owner) in handles {
            let r = self.g.regions();
            let slot = (0..r.slots.len())
                .find(|&i| {
                    let s = &r.slots[i];
                    !zone::bit(r.free, i)
                        && s.card == card
                        && s.owner() == owner
                        && !self.handles.values().any(|b| usize::from(b.obj.slot) == i)
                })
                .ok_or_else(|| refused("handle card not created"))?;
            let obj = ObjRef {
                slot: slot as u16,
                incarnation: r.slots[slot].incarnation,
            };
            self.handles.insert(h, Bound { obj, card });
        }
        Ok(())
    }

    /// `start game` (16, CR 103): every `card pN library` line is that seat's
    /// deck, in file order; `control::game` deals from the tape, and the run
    /// stops at the first mulligan decision. A statement's refusal carries
    /// its line; the deal's, the header's (0). Starting life comes from
    /// `control::game` via `Format::life` when `life == 0` (CR 103.4, 119.1,
    /// F11); a nonzero `life` is an explicit mutation override. Handles bind
    /// after the deal, whose shuffles give every library card a new
    /// incarnation (CR 400.7, F23).
    pub(super) fn start_game(
        &mut self,
        sc: &Scenario,
        format: u8,
        life: u32,
    ) -> Result<(), Lined<Refusal>> {
        let n = sc.seats as usize;
        let mut decks: Vec<Vec<u16>> = vec![Vec::new(); n];
        let mut handles = Vec::new();
        let mut cmdrs: Vec<Vec<u16>> = vec![Vec::new(); n];
        // CR 903.4b: the colours each seat's commanders chose before the game.
        let mut picked: Vec<u8> = vec![0; n];
        for st in &sc.setup {
            match &st.item {
                Setup::Card {
                    owner,
                    zone: Zone::Library,
                    name,
                    copies,
                    handle,
                    flags,
                } if flags.is_empty() => {
                    for i in 0..(*copies).max(1) {
                        // The card table binds as for any setup card (F25).
                        let id = self.card_id(name).map_err(at(st.line))?;
                        decks
                            .get_mut(owner.0 as usize)
                            .ok_or_else(|| at(st.line)(refused("seat past the game")))?
                            .push(id);
                        if let (0, Some(h)) = (i, handle) {
                            handles.push((h.clone(), id, owner.0));
                        }
                    }
                }
                // CR 903.6: each commander starts in the command zone,
                // through `control::commander::start`.
                Setup::Commander {
                    owner,
                    name,
                    handle,
                    zone: Zone::Command,
                    chosen,
                } => {
                    let id = self.card_id(name).map_err(at(st.line))?;
                    let pick = picked
                        .get_mut(owner.0 as usize)
                        .ok_or_else(|| at(st.line)(refused("seat past the game")))?;
                    *pick |= super::mutant::cr_8_903::chosen(self.mutation, *chosen);
                    cmdrs
                        .get_mut(owner.0 as usize)
                        .ok_or_else(|| at(st.line)(refused("seat past the game")))?
                        .push(id);
                    if let Some(h) = handle {
                        handles.push((h.clone(), id, owner.0));
                        self.cmdr_handles.push(h.clone());
                    }
                }
                // A sideboard card is outside the game (CR 100.4, `deck`).
                Setup::Tape(_) => {}
                Setup::Ext(f) if super::deck::deck_only(f.word) => {}
                other => {
                    return Err(at(st.line)(not_impl(format!(
                        "start game with {other:?}: only library cards, commanders and tape"
                    ))));
                }
            }
        }
        let refs: Vec<&[u16]> = decks.iter().map(Vec::as_slice).collect();
        let lists: Vec<&[u16]> = cmdrs.iter().map(Vec::as_slice).collect();
        let setup = ctl::game::Setup {
            decks: &refs,
            life,
            format,
        };
        // The `Game` frame deals at its first step.
        self.tape.deal_next = Some(0);
        let dealt = self
            .control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                if cmdrs.iter().all(Vec::is_empty) {
                    ctl::game::start(&mut cx, &setup)
                } else {
                    ctl::commander::start_chosen(
                        &mut cx,
                        &setup,
                        &lists,
                        &picked,
                        ctl::game::Options::DEFAULT,
                    )
                }
            })
            .and_then(|()| {
                self.control(|g, d, log, env| {
                    ctl::step::<Full, Counts, G, ScenarioTape>(g, d, log, env)
                })
            });
        self.tape.deal_next = None;
        dealt.map_err(at(0))?;
        self.bind_dealt(handles).map_err(at(0))?;
        self.mutate_deal(sc).map_err(at(0))?;
        self.ext_dealt().map_err(at(0))
    }

    /// The code of `choose target @h|SEAT`: exactly one argument; a trailing one
    /// is refused, as the `pass-to` and combat verbs refuse theirs.
    fn target_answer(&mut self, args: &[Arg]) -> Result<u32, Refusal> {
        match args {
            [Arg::Handle(h)] => Ok(code(class::CHOOSE, self.target_slot(h)?)),
            [Arg::Seat(s)] => self.listed_code(s.0),
            other => Err(refused(format!("choose target {other:?}"))),
        }
    }

    /// [`Game::player_code`] for an action: a player the question does not list is refused.
    fn listed_code(&mut self, seat: u8) -> Result<u32, Refusal> {
        self.player_code(seat)?
            .ok_or_else(|| refused(format!("choose p{}: not on the list", seat + 1)))
    }

    /// A target handle's code operand: its slot + 16, as `cast`'s. The
    /// handle follows its card only to the stack or exile (`slot_of`; 16
    /// "Handles"); a card that died or moved elsewhere is
    /// a new object, and a target naming it is refused (CR 400.7).
    fn target_slot(&mut self, h: &str) -> Result<u32, Refusal> {
        self.slot_of(h).map(|s| s + 16)
    }

    /// The action code a decision verb names (04 action classes).
    pub(super) fn code_for(&mut self, a: &Action) -> Result<u32, Refusal> {
        Ok(match a.verb {
            Verb::Pass => code(class::PASS, 0),
            Verb::Keep => code(class::KEEP, 0),
            Verb::Mulligan => code(class::MULLIGAN, 0),
            // `choose target @h|SEAT`: a triggered ability's target (603.3d).
            Verb::Choose if matches!(a.args.first(), Some(Arg::Word(w)) if w == "target") => {
                self.target_answer(a.args.get(1..).unwrap_or(&[]))?
            }
            Verb::Choose => match a.args.first() {
                Some(Arg::Seat(s)) => self.listed_code(s.0)?,
                Some(Arg::Handle(h)) => {
                    // A milled card is a new object in the graveyard (CR 400.7j):
                    // its handle follows the card to the candidate list.
                    let slot = self
                        .chosen_slot(h)
                        .ok_or_else(|| refused(format!("@{h} is gone")))?;
                    let of_list = self.defender_code(slot)?;
                    of_list.unwrap_or(code(class::CHOOSE, OBJECT_BASE + slot as u32))
                }
                Some(Arg::Name(name)) if a.args.len() == 1 => {
                    if self.name_choice_pending()?.is_none() {
                        return Err(refused(format!(
                            "choose {name:?}: no card-name choice is pending"
                        )));
                    }
                    let id = self
                        .prog
                        .name_id(name)
                        .ok_or_else(|| refused(format!("choose {name:?}: no def")))?;
                    let idx = self
                        .name_choice_index(id)
                        .ok_or_else(|| refused(format!("choose {name:?}: not choosable")))?;
                    code(class::CHOOSE, idx)
                }
                Some(Arg::Int(i)) => self.number_code(u32::try_from(*i).unwrap_or(u32::MAX))?,
                // `choose Goblin` / `choose U`: the answer to an entering
                // permanent's "as this enters, choose ..." (CR 614.1c, 614.12).
                Some(Arg::Word(w)) if self.entry_choice_pending()?.is_some() => {
                    self.entry_choice_code(w)?
                }
                // `choose shield`: a kind among the counters on something (CR 608.2d).
                Some(Arg::Word(w)) if self.counter_kind_code(w)?.is_some() => {
                    self.counter_kind_code(w)?.unwrap_or_default()
                }
                Some(Arg::Word(w)) if w == "yes" || w == "no" => {
                    self.number_code(u32::from(w == "yes"))?
                }
                Some(Arg::Word(w)) if w == "done" => code(class::DONE, 0),
                Some(Arg::Word(w)) if w == "abandon" => {
                    code(class::DONE, gx_core::control::cast::ABANDON)
                }
                other => return Err(refused(format!("choose {other:?}"))),
            },
            Verb::Attack | Verb::Block => self.combat_code(a)?,
            Verb::Convoke => match a.args.as_slice() {
                [] => code(class::CHOOSE, gx_core::control::cast::convoke::OPEN),
                other => return Err(refused(format!("convoke {other:?}"))),
            },
            Verb::Delve => match a.args.as_slice() {
                [] => code(class::CHOOSE, gx_core::control::cast::delve::OPEN),
                other => return Err(refused(format!("delve {other:?}"))),
            },
            other => {
                return Err(not_impl(format!(
                    "the {other:?} verb needs gx-core::control frames"
                )));
            }
        })
    }

    /// A decision verb through `control`: a game set up at a position enters
    /// it on the first decision verb (`turn::enter`); the pending decision
    /// must be the acting seat's, and its legal list must hold the verb's
    /// code (04 "Algorithms": `step`, `apply`). `cast` and `activate` then
    /// answer each decision their pairs name ([`super::verbs`]).
    pub(super) fn decide(&mut self, a: &Action) -> Result<u32, Refusal> {
        // An optional `op` held at its choice takes the verb first (`may`).
        if let Some(r) = self.may_answer(a) {
            return r;
        }
        if let Some(n) = self.mutate_decide(a) {
            return Ok(n);
        }
        if let Some(n) = self.ext_decide(a) {
            return Ok(n);
        }
        if a.verb == Verb::Concede {
            return self.concede(a.seat.0);
        }
        if a.verb == Verb::PassTo {
            return self.pass_to(a);
        }
        // A lane's verb, or its look at `cast` and `activate` first (a
        // lane may answer them itself; cr2-seams2).
        let plan = self.action_answers(a)?;
        let (answers, follow_bottom, cast_costs) =
            (plan.answers, plan.follow_bottom, plan.cast_costs);
        let pool = self.pool_cells(a.seat.0 as usize);
        let stack = [
            self.stack_len(),
            self.log.of(gx_state::event::EventKind::StepBegin as u8) as usize,
        ];
        let before = self.before(None, &[0; 8]);
        let recheck = self.unchecked_targets(a.verb);
        let mut n = 0;
        // CR 103.5: a mulligan shuffles the mulliganing seat's library; a
        // library search choice (CR 701.23) may shuffle the searching seat's
        // library when the choice finishes and resolution continues.
        if matches!(a.verb, Verb::Mulligan | Verb::Choose) {
            self.tape.asker = Some(a.seat.0);
        }
        let mut answers = answers.into_iter().peekable();
        let in_window = self.activation_window();
        while let Some(ans) = answers.next() {
            n += self.before_answer(a, ans.kind, in_window)?;
            let r = match ans.want {
                super::verbs::DONE_IF_OPEN => self.done_if_open(a, ans.alt),
                super::verbs::DONE_OF_LIST => self.done_of_list(a),
                _ => self.answer(a, ans),
            };
            if r.is_err() {
                self.tape.asker = None;
            }
            n += r?;
            // CR 107.3a, 602.2b: the activator announces X before any hybrid or
            // Phyrexian symbol (601.2b); with an X named next, the symbols wait for it.
            let x_next = a.verb == Verb::Activate
                && answers.peek().is_some_and(|n| n.kind == Kind::Announce);
            if matches!(a.verb, Verb::Activate | Verb::Play) && self.auto_flex && !x_next {
                n += self.answer_activate_flex(a)?;
            }
        }
        let follow = if let Some(bottom) = follow_bottom {
            self.apply_or_stash_scry_bottom(a, bottom)
        } else if a.verb == Verb::Choose && choices::is_ordered_choose(&a.args) {
            self.drain_stashed_scry_bottom(a)
        } else {
            self.pending_scry_bottom = None;
            Ok(0)
        };
        self.tape.asker = None;
        n += follow?;
        n += self.pay_activation(a, in_window)?;
        // CR 601.2h: with every mana ability named, the caster pays (a `play`
        // that fell through to a cast opens the same mana window).
        n += self.finish_cast_window(a, cast_costs)?;
        // A pick that ends a cast (a spliced card's cost leg, CR 702.47a) pays
        // its mana in the `choose`, so the wrong engine gives it back there too.
        if matches!(a.verb, Verb::Cast | Verb::Choose) {
            self.refund(a.seat.0, &pool);
        }
        if a.verb == Verb::Cast {
            self.x_refund(a)?;
        }
        self.resolve_unchecked(recheck)?;
        self.priority_mutation(a.verb, stack)?;
        self.cr61_passes(a.verb, stack[0])?;
        self.cleanup_mutation()?;
        self.after(before)?;
        Ok(n)
    }

    /// The mana `a` pays before its next answer, of kind `kind` (CR 601.2g, 602.2b): an activation's
    /// open window, and, before a cost it names, the question which mana is spent (CR 118.3a).
    fn before_answer(&mut self, a: &Action, kind: Kind, in_window: bool) -> Result<u32, Refusal> {
        let mut n = 0;
        if kind != Kind::Pay {
            n += self.pay_activation(a, in_window)?;
        }
        if kind == Kind::Cost {
            n += self.spend_as_the_engine(a.seat.0)?;
        }
        Ok(n)
    }

    /// Closes a target stage the picks left open with `DONE`; nothing when
    /// the picks filled it (CR 601.2c, 603.3d). `place` is where they began
    /// ([`Self::trigger_place`]): another ability's targets stay open.
    fn done_if_open(&mut self, a: &Action, place: Option<u32>) -> Result<u32, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(0);
        };
        if let Some(from) = place
            && let Some(now) =
                self.trigger_place(&dec, from & choices::ANY_WORD == choices::ANY_WORD)
            && now != from
        {
            return Ok(0);
        }
        let open = dec.answerer == a.seat.0
            && dec.topic == ctl::Topic::Target
            && self.legal_codes(&dec)?.contains(&code(class::DONE, 0));
        if open {
            self.answer(a, Answer::done())
        } else {
            Ok(0)
        }
    }

    /// Closes the list whose picks were just made; nothing when it ended by itself, so that the
    /// question open now is another's or has no pick yet (CR 608.2d).
    fn done_of_list(&mut self, a: &Action) -> Result<u32, Refusal> {
        let asks = self.pending()?.is_some_and(|dec| {
            dec.answerer == a.seat.0 && self.choose_frame_bounds(&dec).is_some_and(|b| b.2 != 0)
        });
        if asks {
            self.answer(a, Answer::done())
        } else {
            Ok(0)
        }
    }

    fn action_answers(&mut self, a: &Action) -> Result<ActionPlan, Refusal> {
        let ext = self.ext_answers(a);
        let cast_costs =
            ext.is_none() && a.verb == Verb::Cast && super::verbs::cast_costs::has_costs(a);
        let (answers, follow_bottom) = match (ext, a.verb) {
            (Some(answers), _) => (answers?, None),
            (None, Verb::Cast) if cast_costs => (Vec::new(), None),
            (None, Verb::Cast) => (self.cast_answers(a)?, None),
            (None, Verb::Activate) => (self.activate_answers(a)?, None),
            (None, Verb::Choose) if choices::is_choose_list(&a.args) => {
                self.choose_list_answers(a)?
            }
            (None, _) => (
                vec![Answer {
                    want: self.code_for(a)?,
                    alt: None,
                    kind: match (a.verb, a.args.first()) {
                        (Verb::Block, _) => Kind::Block,
                        (Verb::Choose, Some(Arg::Word(w))) if w == "target" => Kind::Target,
                        _ => Kind::Verb,
                    },
                }],
                None,
            ),
        };
        Ok(ActionPlan {
            answers,
            follow_bottom,
            cast_costs,
        })
    }

    fn finish_cast_window(&mut self, a: &Action, cast_costs: bool) -> Result<u32, Refusal> {
        if cast_costs {
            self.cast_with_costs(a)
        } else if matches!(a.verb, Verb::Cast | Verb::Play)
            && !a
                .args
                .iter()
                .any(|x| matches!(x, Arg::Word(w) if w == "hold-mana"))
            && self.window_open()?
        {
            self.answer(a, Answer::done())
        } else {
            Ok(0)
        }
    }
}

struct ActionPlan {
    answers: Vec<Answer>,
    follow_bottom: Option<Vec<u32>>,
    cast_costs: bool,
}

impl<G: Layout> Game<G> {
    /// `concede` (CR 104.3a): the seat leaves the game at once, whatever
    /// decision is pending, through `control::game::leave` (800.4a: its
    /// objects leave after its `SeatLeaves`; 104.2a: `GameOver` once one
    /// seat is left), unless another seat's cast or activation is open:
    /// then the concession waits and is asked again after every action
    /// until that closes (#433, [`Game::leave_deferred`]).
    fn concede(&mut self, seat: u8) -> Result<u32, Refusal> {
        if let Some(n) = self.ext_concede(seat) {
            return Ok(n);
        }
        let mask = 1u8 << seat;
        self.leave_seats(mask)?;
        self.defer(mask)?;
        Ok(1)
    }

    /// `pass-to SEAT STEP`: each seat asked passes priority until a
    /// priority decision in that step of that seat's turn is pending; any
    /// other decision on the way is refused (it would be answered blindly).
    fn pass_to(&mut self, a: &Action) -> Result<u32, Refusal> {
        let [Arg::Seat(s), Arg::Word(w)] = a.args.as_slice() else {
            return Err(refused("pass-to SEAT STEP"));
        };
        // `pass-to SEAT empty`: until the stack is empty and SEAT holds priority (CR 117.3b, 405.5).
        let empty = w == "empty";
        let step = if empty {
            0
        } else {
            crate::dsl::STEPS
                .iter()
                .position(|x| x == w)
                .ok_or_else(|| refused(format!("no step {w}")))?
        };
        for n in 0..PASS_TO_LIMIT {
            let Some(dec) = self.pending()? else {
                // A game that ended with the stack's last object has nothing left to resolve.
                return if empty {
                    Ok(n)
                } else {
                    Err(refused("the game is over"))
                };
            };
            // A choice on the way ends this pass-to: the scenario answers it, then says it again.
            if empty && dec.kind != ctl::DecisionKind::Priority {
                return Ok(n);
            }
            if dec.kind != ctl::DecisionKind::Priority {
                return Err(refused(format!(
                    "pass-to met a {} decision of p{}",
                    super::observe::kind_name(dec.kind),
                    dec.answerer + 1
                )));
            }
            let plan = self.g.regions().turn_plan;
            let there = if empty {
                self.stack_len() == 0 && dec.answerer == s.0
            } else {
                plan.active == s.0 && usize::from(plan.cursor) == step
            };
            if there {
                return Ok(n);
            }
            let pass = Action {
                seat: crate::dsl::Seat(dec.answerer),
                verb: Verb::Pass,
                args: Vec::new(),
            };
            self.decide(&pass)?;
        }
        Err(refused(format!(
            "pass-to {w}: not reached in {PASS_TO_LIMIT} passes"
        )))
    }

    /// The decision the game poses next, entering the turn at a written
    /// position as the next verb would: `None` when the game is over.
    pub(super) fn pending(&mut self) -> Result<Option<ctl::Decision>, Refusal> {
        if self.g.regions().control.depth == 0 {
            let cursor = self.g.regions().turn_plan.cursor;
            let (passes, choices) = std::mem::take(&mut self.initial);
            self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                ctl::turn::enter(&mut cx, cursor)?;
                if passes > 0
                    && let Some(top) = cx.top().filter(|t| t.kind == FrameKind::Priority)
                {
                    let off = core::mem::offset_of!(
                        gx_state::store::d04_control_stack::FramePriority,
                        passes
                    );
                    cx.set(top.at as usize + off, 1, u64::from(passes))?;
                }
                if choices > 0 {
                    let at = gx_state::store::d04_control_stack::FrameGame::SIZE
                        + core::mem::offset_of!(
                            gx_state::store::d04_control_stack::FrameTurn,
                            choices
                        );
                    cx.set(at, 2, u64::from(choices))?;
                }
                Ok(())
            })?;
        }
        let o = self
            .control(|g, d, log, env| ctl::step::<Full, Counts, G, ScenarioTape>(g, d, log, env))?;
        // CR 104.4a broken: the state-based check this step ran may have ended the game.
        self.draw_mutation();
        match o {
            Outcome::Decision(dec) => Ok(Some(dec)),
            Outcome::Halt(k) => Err(not_impl(format!("the {k:?} frame needs gx-core::control"))),
            Outcome::Over => Ok(None),
        }
    }

    /// Whether the pending decision lists `want` (`castable`, 16).
    pub(super) fn listed(&mut self, want: u32) -> Result<bool, Refusal> {
        let found = self.listed_by_legal(want)?;
        Ok(self.ext_listed(want, found))
    }

    /// Whether the legal listing holds `want`, before any wrong engine's read.
    fn listed_by_legal(&mut self, want: u32) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if let Some(codes) = self.posed(&dec) {
            return Ok(codes.contains(&want));
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
            Ok(find_code(&mut cx, posing, dec, want, None).is_some())
        })
    }

    /// The pending decision's codes from the list `step` filled when it
    /// posed `dec` (`legal::posed`), read once instead of listed again
    /// entry by entry; `None` when the list did not fit the scratch.
    pub(super) fn posed(&self, dec: &ctl::Decision) -> Option<&[u32]> {
        legal::posed(&*self.walk, &*self.g, dec)
    }

    /// What an activation that was refused could have asked for: the
    /// `mana` and `activate` entries of the pending list as `slot.index`
    /// operands (`gx_core::control::activate::split`), so a wrong index
    /// names the ones the engine offers (CR 602.2).
    fn offered_abilities(&mut self, dec: &ctl::Decision) -> Result<String, Refusal> {
        let mut out = String::new();
        for (cls, name) in [(class::MANA, "mana"), (class::ACTIVATE, "activate")] {
            let ops: Vec<String> = self
                .legal_codes(dec)?
                .into_iter()
                .filter(|&c| legal::class_of(c) == cls)
                .map(|c| {
                    let (slot, i) = gx_core::control::activate::split(c & 0x00ff_ffff);
                    format!("{slot}.{i}")
                })
                .collect();
            if !ops.is_empty() {
                out.push_str(&format!(
                    "; offered {name} (slot.ability): {}",
                    ops.join(" ")
                ));
            }
        }
        Ok(out)
    }

    /// Enters the turn if need be, finds the pending decision and answers it.
    pub(super) fn answer(&mut self, a: &Action, ans: Answer) -> Result<u32, Refusal> {
        let (want, alt) = (ans.want, ans.alt);
        let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
        if dec.answerer != a.seat.0 {
            return Err(refused(format!(
                "p{} acts but p{} decides",
                a.seat.0 + 1,
                dec.answerer + 1
            )));
        }
        self.note_library_pick(&dec);
        // `choose @h` at a `Replace` frame names the replacement whose source
        // is `@h` (CR 616.1): its code is the candidate entry, not the slot.
        let source = match (a.verb, a.args.as_slice()) {
            (Verb::Choose, [Arg::Handle(h)]) => self.chosen_slot(h),
            _ => None,
        };
        let want = match (dec.topic, source) {
            (ctl::Topic::Library, Some(slot)) => code(class::CHOOSE, slot as u32),
            _ => want,
        };
        let fast = match (dec.topic, source) {
            (ctl::Topic::Replacement, Some(_)) => None,
            _ => self.posed(&dec).map(|codes| {
                codes
                    .iter()
                    .position(|&c| c == want || alt == Some(c))
                    .map(|i| i as u32)
            }),
        };
        let index = match fast {
            Some(i) => i,
            None => self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
                let want = match (posing.kind, source) {
                    (FrameKind::Replace, Some(slot)) => {
                        match entry_of_source(&mut cx, posing, slot)? {
                            Some(i) => code(class::CHOOSE, i as u32),
                            None => return Ok(None),
                        }
                    }
                    _ => want,
                };
                Ok(find_code(&mut cx, posing, dec, want, alt))
            })?,
        };
        let Some(index) = index else {
            let offered = if a.verb == Verb::Activate {
                self.offered_abilities(&dec)?
            } else {
                String::new()
            };
            return Err(refused(format!(
                "{:?} is not legal at this {:?} decision{offered}",
                a.verb, dec.kind
            )));
        };
        let index = self.mutate_choice(&dec, index, source.is_some(), ans.kind);
        let index = if dec.topic == ctl::Topic::Replacement {
            let index = self.mutate_shield_choice(index, u32::from(dec.count));
            self.mutate_shield_amount(&dec, index)?
        } else {
            index
        };
        let index = self.mutate_assign(&dec, index)?;
        // A replacement choice an `op` met at a written position (no turn
        // entered) is the only frame on the stack: once it is answered the
        // stack is empty again, which `apply`'s next step reports as
        // `NoGame`. The answer is written by then; the next decision verb
        // enters the turn as at any written position. The same holds for an
        // entry choice (a `Choose` frame) posed above such a frame
        // (CR 303.4f, 614.12).
        let depth = self.g.regions().control.depth;
        self.control(|g, d, log, env| {
            let posing = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env)
                .frame(dec.frame)
                .map(|f| f.kind);
            match ctl::apply::<Full, Counts, G, ScenarioTape>(g, d, log, env, dec.tag, index as u16)
            {
                Err(StepError::NoGame)
                    if (depth == 1 && posing == Some(FrameKind::Replace))
                        || (depth == 2 && posing == Some(FrameKind::Choose)) =>
                {
                    Ok(())
                }
                r => r.map(|_| ()),
            }
        })?;
        Ok(1)
    }
}

/// Binary search for `want` (or `alt`) in the canonical ascending legal list.
fn find_code<G: Layout>(
    cx: &mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>,
    posing: ctl::FrameRef,
    dec: ctl::Decision,
    want: u32,
    alt: Option<u32>,
) -> Option<u32> {
    let mut hit = None;
    for target in [Some(want), alt].into_iter().flatten() {
        let (mut lo, mut hi) = (0u32, u32::from(dec.count));
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match legal::nth(cx, posing, dec.kind, mid)? {
                c if c < target => lo = mid + 1,
                c if c > target => hi = mid,
                _ => {
                    hit = Some(hit.map_or(mid, |i: u32| i.min(mid)));
                    break;
                }
            }
        }
    }
    hit.or_else(|| scan_code(cx, posing, dec, [Some(want), alt]))
}

/// The entry of `want` (or `alt`) when the list is not in ascending order: an
/// "up to" target stage offers `DONE` before its targets (CR 601.2c, 603.3d),
/// which a binary search over the list cannot find.
#[cold]
#[inline(never)]
fn scan_code<G: Layout>(
    cx: &mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>,
    posing: ctl::FrameRef,
    dec: ctl::Decision,
    wanted: [Option<u32>; 2],
) -> Option<u32> {
    (0..u32::from(dec.count))
        .find(|&i| legal::nth(cx, posing, dec.kind, i).is_some_and(|c| wanted.contains(&Some(c))))
}

/// Candidate of `Replace` frame `f` whose source is `slot` (or `OWN_ENTRY`).
fn entry_of_source<G: Layout>(
    cx: &mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>,
    f: ctl::FrameRef,
    slot: usize,
) -> Result<Option<usize>, StepError> {
    let mut m = ctl::replace::choices(&mut *cx.g, f);
    let d = &mut cx.env.derive;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &d.prog, &mut d.work)
        .map_err(|_| StepError::BadFrame(f.at))?;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        // The effect of a spell or ability that is over names whom it shields, a seat or an object: a seat is no slot.
        let source = idx.entry(i).source;
        if source >= gx_core::exec::SEAT_LIMIT && usize::from(ObjRef::from_u32(source).slot) == slot
        {
            return Ok(Some(i));
        }
    }
    Ok((ctl::replace::has_own_cand(&mut *cx.g, f)
        && ctl::replace::cursor_event(&mut *cx.g, f)
            .is_some_and(|ev| usize::from(ObjRef::from_u32(ev.a).slot) == slot))
    .then_some(usize::from(gx_core::replace::OWN_ENTRY)))
}
