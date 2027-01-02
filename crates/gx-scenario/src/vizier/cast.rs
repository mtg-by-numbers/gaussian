//! `gx-scenario::vizier::cast`: alternate/multi-face `Cast` routing and
//! `choosing { choice ... }` driving (CR 601.2b-h, 702, 712, 716, 719).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::{CastInfo, CastPending as CP, Options, PaymentPending, rank_flex_options};
use gx_core::control::cast::delve;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, CastChoice as CC, Payment, Target};
use gx_view::ce::part::layout as L;

/// The mode number a fixture gives a cast made without paying its mana cost,
/// by the rule of a permanent (CR 118.9), and the one it gives the ordinary
/// cast where such a rule offers the other.
const FOR_NOTHING: u32 = 701_600;
const FOR_ITS_COST: u32 = 701_591;

/// The mode numbers a fixture gives a card with web-slinging cast for its mana
/// cost and for its web-slinging cost (CR 702.188a).
const WEB_PRINTED: u32 = 7_021_881;
const WEB_SLUNG: u32 = 7_021_882;

/// How the fixture says the cast is paid, where a rule offers a choice of it,
/// and the modes left for the spell itself.
fn paid_how(modes: &[u32]) -> (Option<u32>, &[u32]) {
    match modes {
        [how @ (FOR_NOTHING | FOR_ITS_COST), rest @ ..] => (Some(*how), rest),
        _ => (None, modes),
    }
}

/// The face and mode of a cast of a one-faced card said to be paid `how`, and
/// whether a rule-given alternative cost (`Some(true)`) or the printed cost
/// (`Some(false)`) must be verified at the announce stage when no separate
/// free cast-as mode is listed.
fn normal_cast(
    i: CastInfo,
    how: Option<u32>,
    has_cost_instead: bool,
) -> Result<((u8, u8), Option<bool>), Refusal> {
    match (how, i.6) {
        (Some(FOR_NOTHING), Some(free)) => Ok((free, None)),
        (Some(FOR_NOTHING), None) if has_cost_instead => Ok((i.4, Some(true))),
        (Some(FOR_NOTHING), None) => Err(Refusal::illegal(
            "no permission casts the card without paying its mana cost",
        )),
        (Some(_), Some(free)) if free == i.4 => Err(Refusal::illegal(
            "the card cannot be cast for its mana cost",
        )),
        (Some(FOR_ITS_COST), None) if has_cost_instead => Ok((i.4, Some(false))),
        _ => Ok((i.4, None)),
    }
}

/// The face and mode of a cast said to be paid `how`, `planned` for a card of several faces,
/// and whether a rule-given alternative cost must be chosen/refused at announce.
fn face_cast(
    i: CastInfo,
    how: Option<u32>,
    planned: (u8, u8),
    has_cost_instead: bool,
) -> Result<((u8, u8), Option<bool>), Refusal> {
    match (i.0 == L::NORMAL, how) {
        (true, _) => normal_cast(i, how, has_cost_instead),
        (false, Some(FOR_NOTHING)) if has_cost_instead => Ok((planned, Some(true))),
        (false, Some(FOR_NOTHING)) => Err(Refusal::unsupported(
            "action:face",
            "a card of several faces cast without paying its mana cost",
        )),
        (false, Some(FOR_ITS_COST)) if has_cost_instead => Ok((planned, Some(false))),
        _ => Ok((planned, None)),
    }
}

fn plan(i: CastInfo, ms: &[u32]) -> (u8, u8, &[u32], Option<bool>) {
    let (lay, fl, m0) = (i.0, i.1, i.3);
    let (afm, gy, alt) = (fl & 1 != 0, fl & 2 != 0, fl & 4 != 0);
    let one = (ms.len() == 1).then(|| ms[0]);
    match (lay, one) {
        (_, Some(m @ (WEB_PRINTED | WEB_SLUNG))) if alt => (0, 0, &[], Some(m == WEB_SLUNG)),
        // Bestow, or mutate: the second way to cast it is for that cost (CR 702.103a, 702.140a).
        (L::BESTOW | L::MUTATE, Some(2)) => (1, 0, &[], None),
        (L::ADVENTURE | L::OMEN, Some(2)) => (1, 3, &[], None),
        (L::PROTOTYPE, Some(2)) => (1, 4, &[], None),
        (L::BESTOW | L::MUTATE | L::ADVENTURE | L::OMEN | L::PROTOTYPE, Some(1) | None) => {
            (0, 0, &[], None)
        }
        (L::SPLIT, Some(2)) if afm => (2, 11, &[], None),
        (L::SPLIT, None) if afm && gy => (2, 11, &[], None),
        (L::SPLIT | L::ROOM, Some(2)) => (2, 1, &[], None),
        (L::SPLIT, Some(3)) => (0, 2, &[], None),
        (L::SPLIT | L::ROOM, Some(1) | None) => (1, 1, &[], None),
        (L::MODAL, Some(m @ (1 | 2))) if m0 == 0 => ((m - 1) as u8, 0, &[], None),
        (L::MODAL, None) if m0 == 0 => (0, 0, &[], None),
        // Disturb: the back face cast transformed from the graveyard (CR 702.146a, 712.8c).
        (L::TRANSFORMING, Some(2)) if gy => (1, 5, &[], None),
        (_, Some(m @ (1 | 2))) if alt && m0 == 0 => (0, 0, &[], Some(m == 2)),
        (L::NORMAL, Some(1 | 2)) if m0 == 0 && i.2 == 1 => (0, 0, &[], None),
        _ => (0, 0, ms, None),
    }
}

/// The modes `plan` reads for a cast that says `face back`: the form `mode 2`
/// names on an adventure, omen, modal double-faced or prototype card (CR 712.8b,
/// 715.3, 719.3). A card with one face, or one that transforms, has no back to
/// cast; a back that is not cast by name (split, room) stays unsupported.
fn back_modes<'a>(i: CastInfo, ms: &[u32], buf: &'a [u32; 1]) -> Result<&'a [u32], Refusal> {
    match i.0 {
        _ if !ms.is_empty() => Err(Refusal::unsupported("action:face", "face with mode")),
        L::ADVENTURE | L::OMEN | L::PROTOTYPE | L::MODAL => Ok(&buf[..]),
        // CR 702.146a, 712.8c: a transforming card in a graveyard may be cast
        // transformed (disturb) by its back face.
        L::TRANSFORMING if i.1 & 2 != 0 => Ok(&buf[..]),
        L::NORMAL | L::TRANSFORMING => Err(Refusal::illegal("the card has no back face to cast")),
        _ => Err(Refusal::unsupported("action:face", "back")),
    }
}

/// The `cast` verb's arguments: the card, and the copy of a prepared permanent's
/// prepare spell named `as prepared` (CR 723.3c) or the face and mode `plan` chose.
fn cast_args(h: &str, (face, mode): (u8, u8), prepared: bool) -> Vec<Arg> {
    let mut args = vec![Arg::Handle(h.to_string())];
    if prepared {
        args.extend([Arg::Word("as".into()), Arg::Word("prepared".into())]);
        return args;
    }
    for (k, v) in [("face", face), ("cast-as", mode)] {
        if v != 0 {
            args.extend([Arg::Word(k.into()), Arg::Int(i64::from(v))]);
        }
    }
    args
}

fn ok<T>(r: Option<Result<T, RunRefusal>>) -> Result<T, Refusal> {
    r.ok_or_else(|| Refusal::fault("no game"))?
        .map_err(|e| match e {
            RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
            RunRefusal::Refused(m) => Refusal::fault(m),
        })
}

fn pick_ch(cs: &[(u32, CC)], used: &mut [bool], idx: u32, gift: bool) -> Result<i64, Refusal> {
    let Some(pos) = cs.iter().position(|(i, _)| *i == idx) else {
        return Ok(0);
    };
    used[pos] = true;
    match (gift, &cs[pos].1) {
        (true, CC::Player(p)) => Ok(*p as i64 + 1),
        (true, CC::Bool(false)) => Ok(0),
        (false, CC::Bool(b)) => Ok(i64::from(*b)),
        (false, CC::Count(k)) => Ok(i64::from(*k)),
        _ => Err(Refusal::unsupported("action:choosing-choice", "choice")),
    }
}

/// The answer a lone optional cost takes from the mode a fixture names on a
/// spell with no modes: mode 1 declines it, mode 2 pays it (CR 702.175a).
fn lone_cost_mode(i: CastInfo, ms: &[u32], alt: Option<bool>) -> Option<bool> {
    match (
        i.0 == L::NORMAL && i.3 == 0 && i.2 == 1 && alt.is_none(),
        ms,
    ) {
        (true, [m @ (1 | 2)]) => Some(*m == 2),
        _ => None,
    }
}

/// Whether extra cost `i` is paid where the case does not say it: a cost of objects is not when none is named
/// (CR 601.2b), and the modes may tell.
fn kick_unsaid(
    (info, i): (CastInfo, u8),
    silent: bool,
    modes: &[u32],
    targets: &[Target],
) -> Option<bool> {
    let unpaid = silent && info.7 >> i & 1 != 0;
    let told = || modes_say(info.8, modes.len(), targets.is_empty());
    unpaid.then_some(false).or_else(told)
}

/// Whether the number of modes named, `n`, says that the extra cost is paid which alone allows it: more than one
/// chooses without it, or none and no target (CR 702.33d).
fn modes_say(picks: Option<[(u8, u8); 2]>, n: usize, bare: bool) -> Option<bool> {
    let [paid, not] = picks?;
    let more = n > usize::from(not.1) && n <= usize::from(paid.1);
    let none = n == 0 && bare && paid.0 == 0 && not.0 > 0;
    (more || none).then_some(true)
}

/// The answer to a kicker, entwine or gift question: the fixture's `choice`,
/// else the mode a lone cost is named by (CR 702.175a), else, for the cost that
/// takes every mode, yes when every mode is listed (CR 702.42a).
fn kick_answer(
    choices: &[(u32, CC)],
    used: &mut [bool],
    (i, gift): (u8, bool),
    (info, sp, km): (CastInfo, &[u32], Option<bool>),
) -> Result<i64, Refusal> {
    let v = pick_ch(choices, used, u32::from(i), gift)?;
    if gift {
        return Ok(v);
    }
    if !choices.iter().any(|(c, _)| *c == u32::from(i)) {
        if let Some(w) = km {
            return Ok(i64::from(w));
        }
        return Ok(i64::from(
            info.5 >> i & 1 != 0 && all_modes_listed(sp, info.3),
        ));
    }
    match km {
        Some(w) if v != i64::from(w) => Err(Refusal::illegal("mode and choice disagree")),
        _ => Ok(v),
    }
}

fn all_modes_listed(sp: &[u32], modes: u8) -> bool {
    if modes < 2 || sp.len() != usize::from(modes) {
        return false;
    }
    let mut seen = 0u32;
    sp.iter().all(|&m| {
        m >= 1 && m <= u32::from(modes) && {
            let b = 1u32 << (m - 1);
            let ok = seen & b == 0;
            seen |= b;
            ok
        }
    })
}

fn alt_cost_pick(
    given: Option<bool>,
    alt: Option<bool>,
    ways: u16,
) -> Result<(i64, bool), Refusal> {
    match given {
        Some(true) => {
            let g = ways & !0b11;
            if g == 0 {
                return Err(Refusal::illegal(
                    "no permission casts the card without paying its mana cost",
                ));
            }
            if g.count_ones() > 1 {
                return Err(super::never_asked(
                    "more than one alternative cost is offered",
                ));
            }
            Ok((i64::from(g.trailing_zeros()), true))
        }
        Some(false) => {
            if ways & 1 == 0 {
                return Err(Refusal::illegal(
                    "the card cannot be cast for its mana cost",
                ));
            }
            Ok((0, false))
        }
        None => Ok((i64::from(alt == Some(true)), false)),
    }
}

fn check_given_result(given: Option<bool>, used_given: bool) -> Result<(), Refusal> {
    match given {
        Some(true) if !used_given => Err(Refusal::illegal(
            "no permission casts the card without paying its mana cost",
        )),
        Some(false) if used_given => Err(Refusal::illegal(
            "the card cannot be cast for its mana cost",
        )),
        _ => Ok(()),
    }
}

fn check_unused_choices(choices: &[(u32, CC)], used: &[bool], ks: u8) -> Result<(), Refusal> {
    for (_, &(idx, ref ch)) in choices.iter().enumerate().filter(|(i, _)| !used[*i]) {
        if idx >= u32::from(ks) {
            return Err(Refusal::unsupported("action:choosing-choice", "choice"));
        }
        if !matches!(ch, CC::Bool(false) | CC::Count(0)) {
            return Err(Refusal::illegal("kicker cost cannot be paid"));
        }
    }
    Ok(())
}

impl Driver<'_> {
    fn pick(&mut self, by: usize, a: Arg) -> Result<(), Refusal> {
        self.apply(by, Verb::Choose, vec![a])
    }

    /// Answers a hybrid or Phyrexian symbol (CR 107.4e, 107.4f, 601.2b),
    /// preferring floating surplus mana over sacrifice/scarce options before
    /// falling back to canonical engine order.
    fn pick_flex(&mut self, at: usize, by: usize) -> Result<(), Refusal> {
        let mut order: Vec<u8> = if let Some((pip, com, legal)) = ok(self.eng.pending_flex())? {
            let (pool, later) = (self.pool_of(by)?, self.later_pips(at, by));
            rank_flex_options(pip, &com, &legal, &pool, &later)
        } else {
            Vec::new()
        };
        for opt in 0..4u8 {
            if !order.contains(&opt) {
                order.push(opt);
            }
        }
        for opt in order {
            match self.pick(by, Arg::Int(i64::from(opt))) {
                Err(e) if e.code == gx_oracle::vizier::Code::Illegal => {}
                r => return r,
            }
        }
        Err(Refusal::illegal("no payment for the symbol"))
    }

    /// The one mode whose first target accepts the fixture's first target, when
    /// the fixture names no mode (CR 601.2b, 700.2a); none when two modes or
    /// none do.
    fn unique_mode(&mut self, by: usize, h: &str, t: &Target) -> Result<Option<u32>, Refusal> {
        let arg = self.target(t)?;
        let modes = ok(self.eng.modes_accepting(by as u8, h, &arg))?;
        Ok(match modes[..] {
            [m] => Some(m),
            _ => None,
        })
    }

    /// The `(handle, (face, mode))` a `Cast` action targets, or `None` when
    /// `card` is not bound or readable yet.
    pub(super) fn cast_face_mode(
        &mut self,
        by: usize,
        card: &str,
        (modes, back): (&[u32], bool),
    ) -> Option<(String, (u8, u8))> {
        let h = self.handles.get(card)?.clone();
        let info = self.eng.cast_info(by as u8, &h)?.ok()?;
        let modes = if back {
            back_modes(info, modes, &[2]).ok()?
        } else {
            modes
        };
        let (how, modes) = paid_how(modes);
        let (mut face, mut mode, _, _) = plan(info, modes);
        if info.0 == L::NORMAL {
            ((face, mode), _) = normal_cast(info, how, self.eng.has_cost_instead()).ok()?;
        }
        let (face, mode) = (self.eng).cast_permitted(&h, (face, mode))?.ok()?;
        Some((h, (face, mode)))
    }

    /// `P begin_cast $card`: the cast opened and left at its first decision;
    /// the fixture's choices and payment follow as actions of their own
    /// (CR 601.2).
    pub(super) fn begin_cast(&mut self, at: usize, by: usize, card: &str) -> Result<(), Refusal> {
        self.mana_floor = None;
        let prep = self.begin_pay(at, by)?;
        let Arg::Handle(h) = self.handle(card)? else {
            return Err(Refusal::fault("a handle"));
        };
        let mut info = ok(self.eng.cast_info(by as u8, &h))?;
        let (mut face, mut mode, sp, _) = plan(info, &[]);
        if prep.is_none() && info.4 != (2, 12) {
            self.complete_mana(by, card, face, sp.len(), None)?;
            if info.0 == L::NORMAL {
                info = ok(self.eng.cast_info(by as u8, &h))?;
            }
        }
        if info.0 == L::NORMAL {
            (face, mode) = info.4;
        }
        (face, mode) = ok(self.eng.cast_permitted(&h, (face, mode)))?;
        let mut args = vec![Arg::Handle(h)];
        for (k, v) in [("face", face), ("cast-as", mode)] {
            if v != 0 {
                args.extend([Arg::Word(k.into()), Arg::Int(i64::from(v))]);
            }
        }
        // A later `payment` of the fixture's own keeps the mana window open.
        let pays = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .find(|a| {
                !matches!(
                    a,
                    Act::Checkpoint
                        | Act::AssertReplay
                        | Act::Choose { .. }
                        | Act::ChooseMany { .. }
                        | Act::ChooseNumber { .. }
                        | Act::ChooseWord { .. }
                        | Act::ChooseWords { .. }
                        | Act::ChooseDivision { .. }
                        | Act::ChooseDungeon { .. }
                        | Act::ChooseOrdered { .. }
                        | Act::Payment {
                            kind: Payment::Splice(_),
                            ..
                        }
                )
            })
            .is_some_and(|a| matches!(a, Act::Payment { by: p, .. } if *p == by));
        if prep.is_some() || pays {
            args.push(Arg::Word("hold-mana".into()));
        }
        // The engine's own payment waits for the fixture's `payment` action;
        // `act` turns it back on once a payment, pass or cancel ends the cast.
        self.eng.set_autopay(false);
        self.begun = true;
        self.apply(by, Verb::Cast, args)?;
        self.answer_splices(at, by)
    }

    pub(super) fn cast(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Cast {
            by,
            card,
            targets,
            groups,
            modes,
            choices,
            costs,
            x,
            divisions,
            hold,
            back,
            prepared,
            ..
        } = a
        else {
            return Ok(());
        };
        self.depth = self.stack_count()?;
        let prep = self.begin_pay(at, *by)?;
        let res_to = (!*hold).then_some(0);
        let Arg::Handle(h) = self.handle(card)? else {
            return Err(Refusal::fault("a handle"));
        };
        let mut info = ok(self.eng.cast_info(*by as u8, &h))?;
        let modes = if *back {
            back_modes(info, modes, &[2])?
        } else {
            modes
        };
        let (how, modes) = paid_how(modes);
        let (face, mode, sp, alt) = plan(info, modes);
        let km = lone_cost_mode(info, modes, alt);
        if prep.is_none() && info.4 != (2, 12) && how != Some(FOR_NOTHING) {
            self.complete_mana(*by, card, face, sp.len(), *x)?;
            if info.0 == L::NORMAL {
                info = ok(self.eng.cast_info(*by as u8, &h))?;
            }
        }
        let ((face, mode), given) =
            face_cast(info, how, (face, mode), self.eng.has_cost_instead())?;
        let (face, mode) = ok(self.eng.cast_permitted(&h, (face, mode)))?;
        let mut args = cast_args(&h, (face, mode), *prepared);
        let hm = prep.is_some();
        let defer_mana = hm || self.next_pays_or_cancels(at, *by);
        args.extend((hm || given.is_some()).then(|| Arg::Word("hold-mana".into())));
        // The engine pays by itself, unless a later step of the case needs a permanent that
        // could pay here: then the adapter picks the sources (CR 601.2g). It waits for a lone
        // `payment auto` too, which is for this cast where the pool does not pay.
        let manual = given.is_some()
            || !costs.is_empty()
            || self.pays_by_hand(at, *by, prep.is_none(), defer_mana);
        let was_autopay = self.eng.autopay();
        if manual {
            self.eng.set_autopay(false);
        }
        let skip = defer_mana || !choices.is_empty();
        // Named units (`payment spend` lines) are the only ones the engine may spend.
        let named = prep.as_ref().filter(|p| !p.2).map(|p| p.3);
        let held = match &named {
            Some(n) => self.hold_unnamed(*by, n)?,
            None => self.hold_back(skip, (at, *by), (card, face, *x))?,
        };
        let auto_given = self.auto_given(*by, &h, (face, mode), given)?;
        let res = self.apply(*by, Verb::Cast, args).and_then(|()| {
            self.answer_splices(at, *by)?;
            self.step_cast(
                (at, *by, *x, &h, info, alt, defer_mana),
                (given, auto_given),
                (sp, km, groups, divisions),
                targets,
                choices,
                costs,
            )
        });
        let out = self.settle_held(*by, (held, named.is_some()), res);
        self.eng.set_autopay(was_autopay);
        out?;
        self.finish_cast(at, a, prep, defer_mana, res_to)
    }

    /// Whether the engine will auto-take a rule-given alternative cost for this cast.
    fn auto_given(
        &mut self,
        by: usize,
        h: &str,
        fm: (u8, u8),
        given: Option<bool>,
    ) -> Result<bool, Refusal> {
        if given.is_none() {
            return Ok(false);
        }
        ok(self.eng.would_auto_take_given(by as u8, h, fm))
    }

    /// Whether the adapter picks the sources of a cast's payment.
    fn pays_by_hand(&mut self, at: usize, by: usize, no_prep: bool, defer_mana: bool) -> bool {
        if defer_mana {
            no_prep && self.auto_follows(at, by)
        } else {
            !self.future_avoid_slots(at, by).is_empty()
        }
    }

    /// What a cast leaves to settle once its payment is made: an incomplete
    /// announcement or payment is illegal, the spell takes its alias, and a
    /// cast not held resolves (then its combat settles).
    fn finish_cast(
        &mut self,
        at: usize,
        a: &Act,
        prep: Option<super::payment::Prep>,
        defer_mana: bool,
        res_to: Option<usize>,
    ) -> Result<(), Refusal> {
        let Act::Cast {
            by, card, alias, ..
        } = a
        else {
            return Ok(());
        };
        if self.open_stage()?.0 {
            return Err(Refusal::illegal("incomplete cast announcement"));
        }
        if self.cost_stage_pending()? {
            return Err(Refusal::illegal("incomplete cost payment"));
        }
        if let Some(spell) = alias {
            self.alias_spell(card, spell)?;
        }
        let prep = self.defer_mana_prep(prep, *by, defer_mana)?;
        let no_prep = prep.is_none();
        self.finish_or_resolve(at, prep, res_to)?;
        if res_to.is_some() && no_prep {
            self.settle_combat_after_cast(at)?;
        }
        Ok(())
    }

    pub(super) fn defer_mana_prep(
        &mut self,
        prep: Option<super::payment::Prep>,
        by: usize,
        defer_mana: bool,
    ) -> Result<Option<super::payment::Prep>, Refusal> {
        let lone = prep.is_none() && defer_mana && self.auto_follows(self.at, by);
        // A payment block that only activates sources and commits belongs to what asks next when
        // the pool alone pays this cast and the game does ask for a payment before the case's
        // next action (CR 601.2g, 601.2h): the cast closes at once and leaves those steps to the
        // later payment. Otherwise the block pays this cast as it stands.
        let sources_only = prep.as_ref().is_some_and(|p| p.3 == [0; 6]);
        let defer_pool = (lone || sources_only)
            && self.pool_pays(by)?
            && (!sources_only || !self.pool_defer_off && self.payment_asks_later(by)?);
        if defer_pool {
            // The pool pays: the payment steps are for what asks next.
            self.pay_done(by, false)?;
            return Ok(None);
        }
        match prep {
            Some(p) => Ok(Some(p)),
            None if defer_mana && self.mana_window_for(by)? => {
                if lone {
                    self.eng.set_autopay(false);
                }
                Ok(Some((by, self.pool_of(by)?, lone, [0; 6])))
            }
            None => Ok(None),
        }
    }

    /// Whether paying the action at `self.at` from the pool leaves the game asking another
    /// payment before the case's next action (CR 601.2g, 601.2h, 603.12). A probe pays this
    /// action's own payment as before, lets it resolve, and reads what the engine asks then.
    #[cold]
    #[inline(never)]
    fn payment_asks_later(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(a) = self.case.actions.get(self.at).cloned() else {
            return Ok(false);
        };
        let Some(mut probe) = self.probe() else {
            return Ok(false);
        };
        probe.pool_defer_off = true;
        let before = probe.stack_count()?;
        if probe.act(self.at, &a).is_err() || !probe.pool_pays(by)? {
            return Ok(false);
        }
        probe.pay_done(by, false)?;
        probe.pay = None;
        let res_to = match a {
            Act::Cast { hold, .. } => (!hold).then_some(0),
            Act::Activate { hold, .. } => (!hold).then_some(before),
            _ => None,
        };
        probe.finish_or_resolve(self.at, None, res_to)?;
        Ok(!matches!(probe.pay_state()?, PaymentPending::None)
            || probe
                .pending_choice()?
                .is_some_and(|p| p.options == Some(Options::Payment)))
    }

    /// Keeps the fixture's target groups in step with the engine's target
    /// words: a group left short is closed with the open `DONE` before the next
    /// group's target (CR 601.2c). True when it answered, so the loop probes again.
    fn group_step(
        &mut self,
        by: usize,
        dn: bool,
        groups: &[usize],
        (gi, gt, woff): (&mut usize, &mut usize, &mut Option<usize>),
    ) -> Result<bool, Refusal> {
        let Some(Ok(Some(w))) = self.eng.target_word() else {
            return Ok(false);
        };
        let off = *woff.get_or_insert(w);
        let w = w.max(off);
        if w - off > *gi {
            (*gi, *gt) = ((w - off).min(groups.len() - 1), 0);
        }
        if w - off == *gi && *gt >= groups[*gi] && *gi + 1 < groups.len() && dn {
            self.pick(by, Arg::Word("done".into()))?;
            (*gi, *gt) = (*gi + 1, 0);
            return Ok(true);
        }
        Ok(false)
    }

    /// The place in `left` of the target for the open word of a spell whose words come under one name in the case
    /// ("up to one white card, up to one blue card", CR 601.2c): one the word offers, and of several the one with
    /// the fewest colours, as the other may be for a later word. `None` where the word offers none of them.
    fn fits_word(&mut self, left: &[&Target]) -> Result<Option<usize>, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(Some(0));
        };
        let slots: Vec<Option<usize>> = (left.iter())
            .map(|t| self.object_slots(std::slice::from_ref(t)).first().copied())
            .collect();
        if slots.iter().any(Option::is_none) {
            return Ok(Some(0));
        }
        let read = self.read()?;
        let colours = |slot: usize| {
            let mut all = read.zones.iter().flat_map(|z| &z.2);
            all.find(|o| o.slot == slot)
                .map_or(0, |o| o.colours.count_ones())
        };
        let offered = slots
            .iter()
            .enumerate()
            .filter_map(|(i, s)| Some((i, (*s)?)));
        Ok(offered
            .filter(|&(_, s)| super::ordinals::offers(&p, s))
            .min_by_key(|&(_, s)| colours(s))
            .map(|(i, _)| i))
    }

    /// Answers the next share of a divided amount, when the fixture gave one
    /// (CR 601.2d); true when it answered, so the loop probes again.
    fn share(&mut self, by: usize, divisions: &[u32], at: &mut usize) -> Result<bool, Refusal> {
        let Some(&n) = divisions.get(*at) else {
            return Ok(false);
        };
        *at += 1;
        self.pick(by, Arg::Int(i64::from(n)))?;
        Ok(true)
    }

    /// A lone player target for a spell with no target slot is never posed:
    /// there is nothing to choose (CR 601.2c) and it changes no game state, so
    /// the fixture's extra word is counted as used.
    fn untargeted_player(&mut self, h: &str, targets: &[Target], ti: usize) -> usize {
        match (targets, ti) {
            ([Target::Player(_)], 0) if self.eng.spell_target_slots(h) == Some(0) => 1,
            _ => ti,
        }
    }

    fn entwine_consumed(&mut self, h: &str, sp: &[u32], m0: u8) -> Result<bool, Refusal> {
        Ok(all_modes_listed(sp, m0) && ok(self.eng.cast_probe(h))?.0 != CP::Mode)
    }

    /// Answers the delve action in a mana window and picks the named exiles the
    /// graveyard list offers, closing the list so the rest is auto-paid (CR 702.66a).
    fn pick_delve_costs(
        &mut self,
        by: usize,
        costs: &[(&'static str, String)],
        ci: &mut usize,
    ) -> Result<(), Refusal> {
        self.apply(by, Verb::Delve, Vec::new())?;
        while let Some(&(kind, ref alias)) = costs.get(*ci) {
            if kind != "exile" {
                break;
            }
            let ch = self.handle(alias)?;
            let slot = match &ch {
                Arg::Handle(h) => self.eng.handle_slot(h),
                _ => None,
            };
            let offered = self
                .pending_choice()?
                .is_some_and(|pc| slot.is_some_and(|s| super::ordinals::offers(&pc, s)));
            self.pick(by, ch)?;
            if !offered {
                return Ok(());
            }
            *ci += 1;
        }
        if self.pending_choice()?.is_some() {
            self.pick(by, Arg::Word("done".into()))?;
        }
        Ok(())
    }

    /// The next object the case names for a cost; `done` when it names no more.
    fn pick_cost(
        &mut self,
        by: usize,
        costs: &[(&'static str, String)],
        ci: &mut usize,
    ) -> Result<(), Refusal> {
        let Some(c) = costs.get(*ci) else {
            return self.pick(by, Arg::Word("done".into()));
        };
        *ci += 1;
        let ch = self.handle(&c.1)?;
        self.pick(by, ch)
    }

    /// The objects that no cost of the spell has asked for by the end of the cast.
    fn unpaid_objects(
        &mut self,
        by: usize,
        costs: &[(&'static str, String)],
        hold_mana: bool,
    ) -> Result<(), Refusal> {
        if costs.is_empty() {
            return Ok(());
        }
        if hold_mana && self.mana_window_for(by)? {
            // The mana is asked for first, the case's own lines pay it, and the object comes after.
            let late = self.cost_handles(costs)?;
            self.held = Some(super::held::Held::cast_costs(by, late));
            return Ok(());
        }
        // No cost of the spell asked for the object: it cannot pay one (CR 601.2h).
        Err(Refusal::illegal(
            "the named object pays no cost of the spell",
        ))
    }

    /// Answers a mode asked for that the case leaves out by the only one its first target fits; `false` when
    /// several do.
    fn mode_by_target(&mut self, by: usize, h: &str, target: &Target) -> Result<bool, Refusal> {
        let mode = self.unique_mode(by, h, target)?;
        if let Some(m) = mode {
            self.pick(by, Arg::Int(i64::from(m)))?;
        }
        Ok(mode.is_some())
    }

    /// Answers a kicker or gift question with `v`; the modes named that a cost which takes every mode used up,
    /// where it `may` have.
    fn kick(
        &mut self,
        by: usize,
        v: i64,
        (h, modes, m0): (&str, &[u32], u8),
        may: bool,
    ) -> Result<Option<usize>, Refusal> {
        self.pick(by, Arg::Int(v))?;
        let used = may && self.entwine_consumed(h, modes, m0)?;
        Ok(used.then_some(modes.len()))
    }

    /// Names the next of the targets `left`, or, of a list for several words, the next that fits the open one.
    /// `false`, and the word closed, when none does.
    fn next_target(
        &mut self,
        by: usize,
        several: bool,
        left: &mut Vec<&Target>,
    ) -> Result<bool, Refusal> {
        let next = if several {
            self.fits_word(left)?
        } else {
            Some(0)
        };
        let Some(next) = next else {
            self.pick(by, Arg::Word("done".into()))?;
            return Ok(false);
        };
        let t = self.target(left.remove(next))?;
        self.apply(by, Verb::Choose, vec![Arg::Word("target".into()), t])?;
        Ok(true)
    }

    /// The answer to the optional cost `p` that is open, and whether it is a gift. X of a spell that has none is
    /// how often the cost is paid (CR 601.2b).
    fn optional_cost(
        &mut self,
        (h, p): (&str, CP),
        x: &mut Option<u32>,
        (choices, used): (&[(u32, CC)], &mut [bool]),
        rest: (CastInfo, &[u32], Option<bool>),
    ) -> Result<(i64, bool), Refusal> {
        let (i, gift) = match p {
            CP::Kick(k) => (k, false),
            _ => (rest.0.2, true),
        };
        if let Some(n) = *x
            && !gift
            && choices.is_empty()
            && !self.eng.costs_x(h)
        {
            *x = None;
            return Ok((i64::from(n), gift));
        }
        Ok((kick_answer(choices, used, (i, gift), rest)?, gift))
    }

    /// The number that pays a `CP::CostChoice`: the way the case names (CR 601.2b, 118.8). For a
    /// cost that is a yes/no or a count only, the default way, unless the case names no object
    /// for a cost it may decline (CR 118.12), sets the count with `variable x` on a spell with
    /// no X (CR 601.2b, 118.8), or names one object per payment (CR 118.8).
    fn cost_choice_value(
        &mut self,
        h: &str,
        xl: &mut Option<u32>,
        costs: &[(&'static str, String)],
    ) -> Result<i64, Refusal> {
        let chosen = ok(self.eng.cost_way(costs.first().map(|(k, _)| *k)))?.unwrap_or_default();
        let mut v = chosen.way.map_or(i64::from(costs.is_empty()), i64::from);
        if chosen.special {
            let legal = self.pending_choice()?.map_or_else(Vec::new, |p| p.choices);
            if costs.is_empty() && legal.contains(&0) {
                v = 0;
            } else if !costs.is_empty() && !self.eng.costs_x(h) {
                if let Some(n) = xl.take() {
                    v = i64::from(n);
                }
            } else if !costs.is_empty() {
                let n = costs.len() as i64;
                if legal.contains(&(n as u32)) && (v == 0 || !legal.contains(&(v as u32))) {
                    v = n;
                }
            }
        }
        Ok(v)
    }

    fn step_kick(
        &mut self,
        (by, h, p, info, km): (usize, &str, CP, CastInfo, Option<bool>),
        (xl, choices, used): (&mut Option<u32>, &[(u32, CC)], &mut [bool]),
        (sp, targets, mi): (&[u32], &[Target], usize),
        costs: &[(&'static str, String)],
    ) -> Result<usize, Refusal> {
        let silent = costs.is_empty() && choices.is_empty();
        let km = match p {
            CP::Kick(k) => km.or_else(|| kick_unsaid((info, k), silent, sp, targets)),
            _ => km,
        };
        let (v, g) = self.optional_cost((h, p), xl, (choices, used), (info, sp, km))?;
        Ok(self
            .kick(by, v, (h, sp, info.3), !g && v == 1 && mi == 0)?
            .unwrap_or(mi))
    }

    /// Names X: the script's, or 0 where nothing else can be picked; false where neither is there.
    fn step_x(&mut self, by: usize, xl: &mut Option<u32>) -> Result<bool, Refusal> {
        let only_zero = self
            .pending_choice()?
            .is_some_and(|p| p.choices.as_slice() == [0]);
        let Some(v) = xl.take().or_else(|| only_zero.then_some(0)) else {
            return Ok(false);
        };
        self.pick(by, Arg::Int(i64::from(v)))?;
        Ok(true)
    }

    /// Whether the payment asks for the cards to exile as delve and the script names them next.
    fn delve_open(&mut self, costs: &[(&'static str, String)], ci: usize) -> Result<bool, Refusal> {
        Ok(costs.get(ci).is_some_and(|c| c.0 == "exile")
            && self
                .pending_choice()?
                .is_some_and(|pc| pc.topic == "mana" && pc.choices.contains(&delve::OPEN)))
    }

    fn step_cast(
        &mut self,
        (at, by, mut xl, h, info, alt, hold_mana): (
            usize,
            usize,
            Option<u32>,
            &str,
            CastInfo,
            Option<bool>,
            bool,
        ),
        (given, auto_given): (Option<bool>, bool),
        (sp, km, groups, divisions): (&[u32], Option<bool>, &[usize], &[u32]),
        targets: &[Target],
        choices: &[(u32, CC)],
        costs: &[(&'static str, String)],
    ) -> Result<(), Refusal> {
        let ks = info.2;
        let (mut gi, mut gt, mut kmd, mut woff) = (0, 0, false, None);
        let mut used = vec![false; choices.len()];
        let (mut aok, mut ualt, mut mi, mut ti, mut ci) = (false, false, 0, 0, 0);
        let (mut inferred, mut closed, mut di, mut used_given) = (false, false, 0, auto_given);
        let mut left: Vec<&Target> = targets.iter().collect();
        for _ in 0..64 {
            let (p, dn, ua) = ok(self.eng.cast_probe(h))?;
            ualt = ua;
            match p {
                CP::None => break,
                CP::AltCost(ways) => {
                    aok = true;
                    let (pick, took_given) = alt_cost_pick(given, alt, ways)?;
                    used_given |= took_given;
                    self.pick(by, Arg::Int(pick))?;
                }
                CP::CostChoice => {
                    let v = self.cost_choice_value(h, &mut xl, costs)?;
                    self.pick(by, Arg::Int(v))?;
                }
                CP::Kick(_) | CP::Gift => {
                    kmd = true;
                    let call = (by, h, p, info, km);
                    let said = (&mut xl, choices, &mut used[..]);
                    mi = self.step_kick(call, said, (sp, targets, mi), costs)?;
                }
                CP::Mode if sp.is_empty() && !targets.is_empty() && !inferred => {
                    inferred = true;
                    if !self.mode_by_target(by, h, &targets[0])? {
                        break;
                    }
                }
                CP::Mode if mi < sp.len() => {
                    mi += 1;
                    self.pick_open_mode(by, sp[mi - 1])?;
                }
                CP::Flex => self.pick_flex(at, by)?,
                CP::X => {
                    if !self.step_x(by, &mut xl)? {
                        break;
                    }
                }
                CP::Target
                    if groups.len() > 1
                        && self.group_step(by, dn, groups, (&mut gi, &mut gt, &mut woff))? => {}
                CP::Target if ti < targets.len() => {
                    let named = self.next_target(by, dn && groups.len() < 2, &mut left)?;
                    ti += usize::from(named);
                    gt += usize::from(named);
                    closed |= !named;
                }
                CP::Mode | CP::Target | CP::CostLeg if dn => {
                    self.pick(by, Arg::Word("done".into()))?
                }
                CP::Share if self.share(by, divisions, &mut di)? => {}
                CP::CostLeg if ci < costs.len() => self.pick_cost(by, costs, &mut ci)?,
                // CR 702.180b: the creature the case names with the cast, or none.
                CP::Harmonize => self.pick_cost(by, costs, &mut ci)?,
                CP::Mana if !hold_mana && self.delve_open(costs, ci)? => {
                    self.pick_delve_costs(by, costs, &mut ci)?
                }
                CP::Mana if !hold_mana => self.pay_auto(at, by)?,
                _ => break,
            }
        }
        self.close_said_modes(by, h, sp)?;
        check_form_and_extra_cost((alt, aok, ualt), (km, kmd))?;
        check_given_result(given, used_given)?;
        check_unused_choices(choices, &used, ks)?;
        self.finish_step_cast(
            (by, h, hold_mana),
            (sp, targets, costs),
            (mi, ti, gt, ci, closed, xl),
        )
    }

    /// Ends a choice of modes the script has said all of.
    fn close_said_modes(&mut self, by: usize, h: &str, sp: &[u32]) -> Result<(), Refusal> {
        if !sp.is_empty() && matches!(ok(self.eng.cast_probe(h))?.0, CP::Mode) {
            self.pick(by, Arg::Word("done".into()))?;
        }
        Ok(())
    }

    fn finish_step_cast(
        &mut self,
        (by, h, hold_mana): (usize, &str, bool),
        (sp, targets, costs): (&[u32], &[Target], &[(&'static str, String)]),
        (mi, ti, gt, ci, closed, xl): (usize, usize, usize, usize, bool, Option<u32>),
    ) -> Result<(), Refusal> {
        let ti = self.untargeted_player(h, targets, ti);
        let mode_left = (mi < sp.len()).then_some(mi > 0);
        // A target that fits none of the words is no target of the spell (CR 601.2c, 115.1).
        let target_left = (ti < targets.len()).then_some(closed || ti + gt > 0);
        // An X nothing asks for is 0 (CR 107.3b); one said with objects that pay no cost is refused with them.
        let x_left = xl.is_some_and(|n| n > 0) && ci == costs.len();
        unused_spell_choice(mode_left, target_left, x_left)?;
        self.unpaid_objects(by, &costs[ci..], hold_mana)
    }
}

/// A spell choice the fixture made and the spell did not take: a lone value
/// for X is corpus skew. A mode or target is illegal when the spell asked for
/// that kind and stopped; where it never asked, the engine judged nothing.
/// `modes` and `targets` hold whether the kind was asked, when one is left.
fn unused_spell_choice(modes: Option<bool>, targets: Option<bool>, x: bool) -> Result<(), Refusal> {
    match (modes, targets, x) {
        (None, None, true) => Err(Refusal::unsupported(
            "corpus:variable-x-unused",
            "a value for X on a spell with no X",
        )),
        (None, None, false) => Ok(()),
        _ if modes == Some(true) || targets == Some(true) => {
            Err(Refusal::illegal("extra spell choice"))
        }
        _ => Err(super::never_asked(
            "a mode or target on a spell that asks none",
        )),
    }
}

/// The cast is in the form the case says, and the extra cost it names was asked for.
fn check_form_and_extra_cost(
    (alt, asked, taken): (Option<bool>, bool, bool),
    (kicked, kick_asked): (Option<bool>, bool),
) -> Result<(), Refusal> {
    if alt.is_some_and(|w| !asked && w != taken) {
        return Err(Refusal::illegal("cast form illegal"));
    }
    if kicked == Some(true) && !kick_asked {
        return Err(Refusal::illegal("the extra cost cannot be paid"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{alt_cost_pick, check_given_result};

    #[test]
    fn check_given_result_is_illegal_when_engine_offers_no_given_cost() {
        assert!(check_given_result(Some(true), true).is_ok());
        assert!(check_given_result(Some(false), false).is_ok());
        assert!(check_given_result(None, false).is_ok());
        let err = check_given_result(Some(true), false).unwrap_err();
        assert_eq!(
            err.code,
            gx_oracle::vizier::Code::Illegal,
            "expected illegal when engine offered no given alternative cost, got {err:?}"
        );
        let err = check_given_result(Some(false), true).unwrap_err();
        assert_eq!(
            err.code,
            gx_oracle::vizier::Code::Illegal,
            "expected illegal when engine auto-took given cost but printed cost was claimed, got {err:?}"
        );
    }

    #[test]
    fn alt_cost_pick_requires_unique_given_cost() {
        // One given cost offered alongside the printed cost: picks it.
        assert_eq!(alt_cost_pick(Some(true), None, 0b101).unwrap(), (2, true));
        // Printed cost chosen when offered.
        assert_eq!(alt_cost_pick(Some(false), None, 0b101).unwrap(), (0, false));
        // Two given costs offered: ambiguous -> unsupported (never picks the first).
        let err = alt_cost_pick(Some(true), None, 0b1101).unwrap_err();
        assert_eq!(
            err.code,
            gx_oracle::vizier::Code::Unsupported,
            "expected unsupported for two given costs, got {err:?}"
        );
        // No given cost offered -> illegal.
        let err = alt_cost_pick(Some(true), None, 0b01).unwrap_err();
        assert_eq!(
            err.code,
            gx_oracle::vizier::Code::Illegal,
            "expected illegal when no given cost offered, got {err:?}"
        );
    }
}
