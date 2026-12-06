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
        let armed = gx_alloc::check::arm();
        // Only `control::game`'s deal and mulligans read a shuffle of any
        // seat; afterwards a shuffle is its asker's (F23).
        self.tape.deal = self.dealing && self.g.regions().turn_plan.turn_no == 0;
        let r = {
            let mut env = Env::new(&mut self.tape, &self.prog, &mut *self.walk);
            f(&mut self.g, &mut self.d, &mut self.log, &mut env)
        };
        self.tape.deal = false;
        let allocs = armed.disarm();
        if allocs != 0 {
            return Err(refused(format!("control allocated {allocs} times")));
        }
        r.map_err(|e| match e {
            StepError::Unbuilt(k) => not_impl(format!("the {k:?} frame needs gx-core::control")),
            other => refused(format!("{other:?}")),
        })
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
                            handles.push((h.clone(), id));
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
                        handles.push((h.clone(), id));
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
        self.commander_start_mutation().map_err(at(0))?;
        for (h, card) in handles {
            let r = self.g.regions();
            let slot = (0..r.slots.len())
                .find(|&i| !zone::bit(r.free, i) && r.slots[i].card == card)
                .ok_or_else(|| at(0)(refused("handle card not created")))?;
            let obj = ObjRef {
                slot: slot as u16,
                incarnation: r.slots[slot].incarnation,
            };
            self.handles.insert(h, Bound { obj, card });
        }
        self.mutate_deal().map_err(at(0))?;
        self.ext_dealt().map_err(at(0))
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
                // Exactly one argument: a trailing one is refused, as the
                // `pass-to` and combat verbs refuse theirs.
                match a.args.get(1..).unwrap_or(&[]) {
                    [Arg::Handle(h)] => code(class::CHOOSE, self.target_slot(h)?),
                    [Arg::Seat(s)] => code(class::CHOOSE, u32::from(s.0)),
                    other => return Err(refused(format!("choose target {other:?}"))),
                }
            }
            Verb::Choose => match a.args.first() {
                Some(Arg::Seat(s)) => code(class::CHOOSE, u32::from(s.0)),
                Some(Arg::Handle(h)) => {
                    // A milled card is a new object in the graveyard (CR 400.7j):
                    // its handle follows the card to the candidate list.
                    let slot = self
                        .live_slot(h)
                        .or_else(|| self.follow(h))
                        .ok_or_else(|| refused(format!("@{h} is gone")))?;
                    code(class::CHOOSE, OBJECT_BASE + slot as u32)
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
                Some(Arg::Int(i)) => code(class::CHOOSE, u32::try_from(*i).unwrap_or(u32::MAX)),
                // `choose Goblin` / `choose U`: the answer to an entering
                // permanent's "as this enters, choose ..." (CR 614.1c, 614.12).
                Some(Arg::Word(w)) if self.entry_choice_pending()?.is_some() => {
                    self.entry_choice_code(w)?
                }
                Some(Arg::Word(w)) if w == "yes" => code(class::CHOOSE, 1),
                Some(Arg::Word(w)) if w == "no" => code(class::CHOOSE, 0),
                Some(Arg::Word(w)) if w == "done" => code(class::DONE, 0),
                Some(Arg::Word(w)) if w == "abandon" => {
                    code(class::DONE, gx_core::control::cast::ABANDON)
                }
                other => return Err(refused(format!("choose {other:?}"))),
            },
            Verb::Attack | Verb::Block => self.combat_code(a)?,
            Verb::Convoke => match a.args.as_slice() {
                [Arg::Handle(h), Arg::Word(w)] => {
                    let slot = self
                        .live_slot(h)
                        .ok_or_else(|| refused(format!("@{h} is gone")))?
                        as u16;
                    let pip =
                        convoke_pip(w).ok_or_else(|| refused(format!("convoke pip {w:?}")))?;
                    code(
                        class::CHOOSE,
                        gx_core::control::cast::convoke::encode(slot, pip),
                    )
                }
                other => return Err(refused(format!("convoke {other:?}"))),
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
        let answers = match (self.ext_answers(a), a.verb) {
            (Some(answers), _) => answers?,
            (None, Verb::Cast) => self.cast_answers(a)?,
            (None, Verb::Activate) => self.activate_answers(a)?,
            (None, _) => vec![Answer {
                want: self.code_for(a)?,
                alt: None,
                kind: match (a.verb, a.args.first()) {
                    (Verb::Block, _) => Kind::Block,
                    (Verb::Choose, Some(Arg::Word(w))) if w == "target" => Kind::Target,
                    _ => Kind::Verb,
                },
            }],
        };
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
        for ans in answers {
            let r = self.answer(a, ans);
            if r.is_err() {
                self.tape.asker = None;
            }
            n += r?;
        }
        self.tape.asker = None;
        // CR 601.2h: with every mana ability named, the caster pays (a `play`
        // that fell through to a cast opens the same mana window).
        if matches!(a.verb, Verb::Cast | Verb::Play) && self.window_open()? {
            n += self.answer(a, Answer::done())?;
        }
        if a.verb == Verb::Cast {
            self.refund(a.seat.0, &pool);
            self.x_refund(a)?;
        }
        self.resolve_unchecked(recheck)?;
        self.priority_mutation(a.verb, stack)?;
        self.cr61_passes(a.verb, stack[0])?;
        self.cleanup_mutation()?;
        self.after(before)?;
        Ok(n)
    }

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
        let mut mask = 1u8 << seat;
        if self.mutation == super::Mutation::LeaveEndsGame && self.seats > 2 {
            // The wrong engine: the game ends, one seat stays (800.4 broken).
            let active = self.g.regions().turn_plan.active;
            mask = (((1u16 << self.seats) - 1) as u8) & !(1 << active);
        }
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
        let step = crate::dsl::STEPS
            .iter()
            .position(|x| x == w)
            .ok_or_else(|| refused(format!("no step {w}")))?;
        for n in 0..PASS_TO_LIMIT {
            let dec = self.pending()?.ok_or_else(|| refused("the game is over"))?;
            if dec.kind != ctl::DecisionKind::Priority {
                return Err(refused(format!(
                    "pass-to met a {} decision of p{}",
                    super::observe::kind_name(dec.kind),
                    dec.answerer + 1
                )));
            }
            let plan = self.g.regions().turn_plan;
            if plan.active == s.0 && usize::from(plan.cursor) == step {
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
            self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                ctl::turn::enter(&mut cx, cursor)
            })?;
        }
        let o = self
            .control(|g, d, log, env| ctl::step::<Full, Counts, G, ScenarioTape>(g, d, log, env))?;
        // CR 104.4a broken: the state-based check this step ran may have ended the game.
        self.draw_mutation();
        match o {
            Outcome::Decision(mut dec) => {
                self.cr_8_903_decision(&mut dec);
                Ok(Some(dec))
            }
            Outcome::Halt(k) => Err(not_impl(format!("the {k:?} frame needs gx-core::control"))),
            Outcome::Over => Ok(None),
        }
    }

    /// Whether the pending decision lists `want` (`castable`, 16).
    pub(super) fn listed(&mut self, want: u32) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if let Some(codes) = self.posed(&dec) {
            return Ok(codes.contains(&want));
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
            Ok((0..u32::from(dec.count))
                .any(|i| legal::nth(&mut cx, posing, dec.kind, i) == Some(want)))
        })
    }

    /// The pending decision when it is a `Choose` frame of an entry-choice
    /// kind (`kind::TYPE`, `kind::COLOUR`), else `None` (CR 614.1c, 614.12).
    pub(super) fn entry_choice_pending(&mut self) -> Result<Option<u8>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != ctl::DecisionKind::Choose {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame) else {
            return Ok(None);
        };
        if f.kind != FrameKind::Choose {
            return Ok(None);
        }
        let ckind_off =
            core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind);
        let ck = r.frames.get(usize::from(f.at) + ckind_off).copied();
        Ok(ck
            .filter(|&c| {
                matches!(
                    c & 0x0f,
                    ctl::choose::kind::TYPE | ctl::choose::kind::COLOUR | ctl::choose::kind::WORD
                )
            })
            .map(|c| c & 0x0f))
    }

    /// The `CHOOSE` code of the word `w` in the pending entry choice: a
    /// subtype id (CR 205.3m) or a colour index (CR 105.1).
    fn entry_choice_code(&mut self, w: &str) -> Result<u32, Refusal> {
        match self.entry_choice_pending()? {
            Some(ctl::choose::kind::COLOUR) => {
                let i = gx_core::chosen::colour::index(w)
                    .ok_or_else(|| refused(format!("choose {w:?}: W, U, B, R or G")))?;
                Ok(code(class::CHOOSE, u32::from(i)))
            }
            Some(_) => {
                let id = self
                    .prog
                    .subtype_id(w)
                    .ok_or_else(|| refused(format!("choose {w:?}: no def names that subtype")))?;
                Ok(code(class::CHOOSE, u32::from(id)))
            }
            None => Err(refused(format!("choose {w:?}: no entry choice is pending"))),
        }
    }

    /// The pending decision when it is a `Choose` frame of `kind::NAME`, else `None`.
    pub(super) fn name_choice_pending(&mut self) -> Result<Option<ctl::Decision>, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != ctl::DecisionKind::Choose {
            return Ok(None);
        }
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame) else {
            return Ok(None);
        };
        if f.kind != FrameKind::Choose {
            return Ok(None);
        }
        let ckind_off =
            core::mem::offset_of!(gx_state::store::d04_control_stack::FrameChoose, ckind);
        let is_name = r
            .frames
            .get(usize::from(f.at) + ckind_off)
            .is_some_and(|&c| c & 0x0f == ctl::choose::kind::NAME);
        Ok(is_name.then_some(dec))
    }

    /// The `CHOOSE` operand index for choosing card-name `id` in the pending
    /// `kind::NAME` decision: its shortlist index (`0..S`) if present in the
    /// game, else its universe index (`S + id - 1`) when `1 <= id <= Program::name_count()`.
    fn name_choice_index(&self, id: u32) -> Option<u32> {
        let shortlist = gx_view::ce::part::Program::choosable_names(&self.prog);
        if let Some(idx) = shortlist.iter().position(|&x| x == id) {
            return Some(idx as u32);
        }
        let u = gx_view::ce::part::Program::name_count(&self.prog);
        (id >= 1 && id <= u).then(|| shortlist.len() as u32 + id - 1)
    }

    /// Whether the pending `kind::NAME` decision offers the card named `name`.
    pub(super) fn name_choice_offered(&mut self, name: &str) -> Result<bool, Refusal> {
        if self.name_choice_pending()?.is_none() {
            return Ok(false);
        }
        let Some(id) = self.prog.name_id(name) else {
            return Ok(false);
        };
        let Some(idx) = self.name_choice_index(id) else {
            return Ok(false);
        };
        self.listed(code(class::CHOOSE, idx))
    }

    /// The pending decision's codes from the list `step` filled when it
    /// posed `dec` (`legal::posed`), read once instead of listed again
    /// entry by entry; `None` when the list did not fit the scratch.
    pub(super) fn posed(&self, dec: &ctl::Decision) -> Option<&[u32]> {
        legal::posed(&*self.walk, &*self.g, dec)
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
        // `choose @h` at a `Replace` frame names the replacement whose source
        // is `@h` (CR 616.1): its code is the candidate entry, not the slot.
        let source = match (a.verb, a.args.first()) {
            (Verb::Choose, Some(Arg::Handle(h))) => self.live_slot(h).or_else(|| self.follow(h)),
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
                Ok((0..u32::from(dec.count)).find(|&i| {
                    let c = legal::nth(&mut cx, posing, dec.kind, i);
                    c == Some(want) || (alt.is_some() && c == alt)
                }))
            })?,
        };
        let index = index.ok_or_else(|| {
            refused(format!(
                "{:?} is not legal at this {:?} decision",
                a.verb, dec.kind
            ))
        })?;
        let index = self.mutate_choice(index, u32::from(dec.count), source.is_some(), ans.kind);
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

    /// Pushes a `HAND` `Choose` frame for a bare `DISCARD` op that suspended
    /// on a choice (CR 701.9b): enters the turn first if no frame is live yet
    /// so the `Step` frame receives the discarded cards as one batch.
    pub(super) fn push_hand_choose(
        &mut self,
        seat: u8,
        min: u8,
        max: u8,
        reg: u8,
    ) -> Result<(), Refusal> {
        if self.g.regions().control.depth == 0 {
            let cursor = self.g.regions().turn_plan.cursor;
            self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                ctl::turn::enter(&mut cx, cursor)
            })?;
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let mut dest = None;
            let mut cur = cx.top();
            while let Some(f) = cur {
                if f.kind == FrameKind::Step {
                    dest = Some(f.at);
                    break;
                }
                cur = if f.below == gx_state::event::emit::frame::NONE_BELOW {
                    None
                } else {
                    cx.frame(f.below)
                };
            }
            let dest = dest.ok_or(StepError::BadSetup)?;
            let spec = ctl::choose::Spec {
                kind: ctl::choose::kind::HAND,
                seat,
                min,
                max,
                apnap: reg != 0,
                dest,
                reg,
            };
            ctl::choose::push(&mut cx, &spec).map(|_| ())
        })
    }
}

/// Pip index for `convoke @obj PIP` (W U B R G generic).
pub(super) fn convoke_pip(w: &str) -> Option<u8> {
    Some(match w {
        "W" => 0,
        "U" => 1,
        "B" => 2,
        "R" => 3,
        "G" => 4,
        "generic" => 7,
        _ => return None,
    })
}

/// The candidate entry of the open `Replace` frame `f` whose source is the
/// object in `slot`; `None` when no candidate comes from it (a refusal).
fn entry_of_source<G: Layout>(
    cx: &mut Ctx<'_, '_, Full, Counts, G, ScenarioTape>,
    f: ctl::FrameRef,
    slot: usize,
) -> Result<Option<usize>, StepError> {
    let mut m = ctl::replace::choices(&mut *cx.g, f);
    let idx = repl_index::pull(
        &*cx.g,
        &mut *cx.d,
        &cx.env.derive.prog,
        &mut cx.env.derive.work,
    )
    .map_err(|_| StepError::BadFrame(f.at))?;
    while let Some(i) = repl_index::first(&m) {
        repl_index::remove(&mut m, i);
        if usize::from(ObjRef::from_u32(idx.entry(i).source).slot) == slot {
            return Ok(Some(i));
        }
    }
    Ok(None)
}
