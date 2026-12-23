//! `gx-scenario::vizier::cast`: alternate/multi-face `Cast` routing and
//! `choosing { choice ... }` driving (CR 601.2b-h, 702, 712, 716, 719).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::{CastInfo, CastPending as CP};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, CastChoice as CC, Payment, Target};
use gx_prog::spell::{FlexPip, GENERIC, Pips};
use gx_view::ce::part::layout as L;

fn plan(i: CastInfo, ms: &[u32]) -> (u8, u8, &[u32], Option<bool>) {
    let (lay, fl, m0) = (i.0, i.1, i.3);
    let (afm, gy, alt) = (fl & 1 != 0, fl & 2 != 0, fl & 4 != 0);
    let one = (ms.len() == 1).then(|| ms[0]);
    match (lay, one) {
        (L::BESTOW, Some(2)) => (1, 0, &[], None),
        (L::ADVENTURE | L::OMEN, Some(2)) => (1, 3, &[], None),
        (L::PROTOTYPE, Some(2)) => (1, 4, &[], None),
        (L::BESTOW | L::ADVENTURE | L::OMEN | L::PROTOTYPE, Some(1) | None) => (0, 0, &[], None),
        (L::SPLIT, Some(2)) if afm => (2, 11, &[], None),
        (L::SPLIT, None) if afm && gy => (2, 11, &[], None),
        (L::SPLIT | L::ROOM, Some(2)) => (2, 1, &[], None),
        (L::SPLIT, Some(3)) => (0, 2, &[], None),
        (L::SPLIT | L::ROOM, Some(1) | None) => (1, 1, &[], None),
        (L::MODAL, Some(m @ (1 | 2))) if m0 == 0 => ((m - 1) as u8, 0, &[], None),
        (L::MODAL, None) if m0 == 0 => (0, 0, &[], None),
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
        // A card that transforms is cast by its front face (CR 712.8); no card
        // with an ability that lets its back be cast is in the pool.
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
        let (mut face, mut mode, _, _) = plan(info, modes);
        if info.0 == L::NORMAL {
            (face, mode) = info.4;
        }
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
        let before = self.stack_count()?;
        let prep = self.begin_pay(at, *by)?;
        let res_to = (!*hold).then_some(before);
        let Arg::Handle(h) = self.handle(card)? else {
            return Err(Refusal::fault("a handle"));
        };
        let mut info = ok(self.eng.cast_info(*by as u8, &h))?;
        let modes = if *back {
            back_modes(info, modes, &[2])?
        } else {
            modes
        };
        let (mut face, mut mode, sp, alt) = plan(info, modes);
        let km = lone_cost_mode(info, modes, alt);
        if prep.is_none() && info.4 != (2, 12) {
            self.complete_mana(*by, card, face, sp.len(), *x)?;
            if info.0 == L::NORMAL {
                info = ok(self.eng.cast_info(*by as u8, &h))?;
            }
        }
        if info.0 == L::NORMAL {
            (face, mode) = info.4;
        }
        let mut args = cast_args(&h, (face, mode), *prepared);
        let hm = prep.is_some();
        let defer_mana = hm || self.next_pays_or_cancels(at, *by);
        if hm {
            args.push(Arg::Word("hold-mana".into()));
        }
        if choices.is_empty() && alt.is_none() && costs.iter().any(|(k, _)| *k == "exile") {
            self.cast_with_exile((at, *by, *x, defer_mana), (&h, args), sp, targets, costs)?;
        } else {
            // The engine's own automatic payment would sacrifice a source before a
            // free one it disables (CR 605.3b); the adapter orders the window itself.
            let manual = !defer_mana;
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
            let began = self.apply(*by, Verb::Cast, args);
            let res = began.and_then(|()| {
                self.answer_splices(at, *by)?;
                self.step_cast(
                    (at, *by, *x, &h, info, alt, defer_mana),
                    (sp, km, groups, divisions),
                    targets,
                    choices,
                    costs,
                )
            });
            let out = self.settle_held(*by, (held, named.is_some()), res);
            if manual {
                self.eng.set_autopay(true);
            }
            out?;
        }
        self.finish_cast(at, a, prep, defer_mana, res_to)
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

    fn cast_with_exile(
        &mut self,
        (at, by, x, defer_mana): (usize, usize, Option<u32>, bool),
        (h, mut args): (&str, Vec<Arg>),
        sp: &[u32],
        targets: &[Target],
        costs: &[(&'static str, String)],
    ) -> Result<(), Refusal> {
        for m in sp {
            args.extend([Arg::Word("mode".into()), Arg::Int(i64::from(*m) - 1)]);
        }
        if let Some(x) = x {
            args.extend([Arg::Word("x".into()), Arg::Int(i64::from(x))]);
        }
        if self.untargeted_player(h, targets, 0) == 0 {
            args.extend(self.target_args(targets)?);
        }
        for (k, o) in costs {
            args.extend([Arg::Word((*k).into()), self.handle(o)?]);
        }
        self.apply(by, Verb::Cast, args)?;
        self.answer_splices(at, by)?;
        if !defer_mana && self.mana_window_for(by)? {
            self.pay_auto(at, by)?;
        }
        Ok(())
    }

    pub(super) fn defer_mana_prep(
        &mut self,
        prep: Option<super::payment::Prep>,
        by: usize,
        defer_mana: bool,
    ) -> Result<Option<super::payment::Prep>, Refusal> {
        match prep {
            Some(p) => Ok(Some(p)),
            None if defer_mana && self.mana_window_for(by)? => {
                Ok(Some((by, self.pool_of(by)?, false, [0; 6])))
            }
            None => Ok(None),
        }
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
        (sp, km, groups, divisions): (&[u32], Option<bool>, &[usize], &[u32]),
        targets: &[Target],
        choices: &[(u32, CC)],
        costs: &[(&'static str, String)],
    ) -> Result<(), Refusal> {
        let (ks, m0) = (info.2, info.3);
        let (mut gi, mut gt, mut kmd, mut woff) = (0, 0, false, None);
        let mut used = vec![false; choices.len()];
        let (mut aok, mut ualt, mut mi, mut ti, mut ci) = (false, false, 0, 0, 0);
        let (mut inferred, mut di) = (false, 0);
        for _ in 0..64 {
            let (p, dn, _, ua) = ok(self.eng.cast_probe(h))?;
            ualt = ua;
            match p {
                CP::None => break,
                CP::AltCost => {
                    aok = true;
                    self.pick(by, Arg::Int(i64::from(alt == Some(true))))?;
                }
                CP::CostChoice => self.pick(by, Arg::Int(i64::from(costs.is_empty())))?,
                CP::Kick(_) | CP::Gift => {
                    let (i, g) = if let CP::Kick(k) = p {
                        (k, false)
                    } else {
                        (ks, true)
                    };
                    let v = kick_answer(choices, &mut used, (i, g), (info, sp, km))?;
                    kmd = true;
                    self.pick(by, Arg::Int(v))?;
                    if !g && v == 1 && mi == 0 && self.entwine_consumed(h, sp, m0)? {
                        mi = sp.len();
                    }
                }
                CP::Mode if sp.is_empty() && !targets.is_empty() && !inferred => {
                    inferred = true;
                    if let Some(m) = self.unique_mode(by, h, &targets[0])? {
                        self.pick(by, Arg::Int(i64::from(m)))?;
                    } else {
                        break;
                    }
                }
                CP::Mode if mi < sp.len() => {
                    mi += 1;
                    self.pick(by, Arg::Int(i64::from(sp[mi - 1]) - 1))?;
                }
                CP::Flex => self.pick_flex(at, by)?,
                CP::X => match xl.take() {
                    Some(v) => self.pick(by, Arg::Int(i64::from(v)))?,
                    None => break,
                },
                CP::Target
                    if groups.len() > 1
                        && self.group_step(by, dn, groups, (&mut gi, &mut gt, &mut woff))? => {}
                CP::Target if ti < targets.len() => {
                    ti += 1;
                    gt += 1;
                    let t = self.target(&targets[ti - 1])?;
                    self.apply(by, Verb::Choose, vec![Arg::Word("target".into()), t])?;
                }
                CP::Mode | CP::Target if dn => self.pick(by, Arg::Word("done".into()))?,
                CP::Share if self.share(by, divisions, &mut di)? => {}
                CP::CostLeg if ci < costs.len() => {
                    ci += 1;
                    let ch = self.handle(&costs[ci - 1].1)?;
                    self.pick(by, ch)?;
                }
                CP::Mana if !hold_mana => self.pay_auto(at, by)?,
                _ => break,
            }
        }
        if alt.is_some_and(|w| !aok && w != ualt) {
            return Err(Refusal::illegal("cast form illegal"));
        }
        if km == Some(true) && !kmd {
            return Err(Refusal::illegal("the extra cost cannot be paid"));
        }
        check_unused_choices(choices, &used, ks)?;
        let ti = self.untargeted_player(h, targets, ti);
        unused_spell_choice(mi < sp.len(), ti < targets.len(), xl.is_some())?;
        if ci < costs.len() {
            // No cost of the spell asked for the object: it cannot pay one (CR 601.2h).
            return Err(Refusal::illegal(
                "the named object pays no cost of the spell",
            ));
        }
        Ok(())
    }
}

/// A spell choice the fixture made and the spell never asked for: a lone value
/// for X is corpus skew, any other extra is illegal.
fn unused_spell_choice(modes: bool, targets: bool, x: bool) -> Result<(), Refusal> {
    match (modes || targets, x) {
        (false, true) => Err(Refusal::unsupported(
            "corpus:variable-x-unused",
            "a value for X on a spell with no X",
        )),
        (false, false) => Ok(()),
        _ => Err(Refusal::illegal("extra spell choice")),
    }
}

/// Ranks legal flex-pip options to prefer floating surplus mana over options
/// draining later-needed colours or battlefield sources, then engine order.
fn rank_flex_options(
    pip: FlexPip,
    committed: &Pips,
    legal: &[u8],
    pool: &[u32; 6],
    later: &[u32; 6],
) -> Vec<u8> {
    let avail: [u32; 6] = core::array::from_fn(|t| pool[t].saturating_sub(u32::from(committed[t])));
    let gen_c = u32::from(committed[GENERIC]);
    let avail_all = avail.iter().sum::<u32>().saturating_sub(gen_c);
    let sur_all = (0..6)
        .map(|t| avail[t].saturating_sub(later[t]))
        .sum::<u32>()
        .saturating_sub(gen_c);
    let mut ranked = legal.to_vec();
    ranked.sort_by_key(|&opt| {
        if pip.is_life(opt) {
            return (3u8, 0u32, 0i64, opt);
        }
        let (mut add, mut life) = ([0u8; 8], 0u16);
        pip.apply(opt, &mut add, &mut life);
        let (need, has_pool, surplus, is_sur) = match (0..5).find(|&t| add[t] > 0) {
            Some(c) => {
                let (n, s) = (u32::from(add[c]), i64::from(avail[c]) - i64::from(later[c]));
                (n, avail[c] >= n, s, s >= i64::from(n))
            }
            None => {
                let n = u32::from(add[GENERIC]);
                (
                    n,
                    avail_all >= n,
                    i64::from(sur_all) - i64::from(n),
                    sur_all >= n,
                )
            }
        };
        let tier = u8::from(!has_pool) + u8::from(!is_sur);
        (tier, need, -surplus, opt)
    });
    ranked
}

#[cfg(test)]
mod tests {
    use super::rank_flex_options;
    use gx_prog::spell::FlexPip;

    #[test]
    fn rank_flex_prefers_floating_surplus_over_sacrifice_and_scarce_colours() {
        let cases = [
            (FlexPip::hybrid(3, 4), [0, 0, 0, 0, 1, 0], [0; 6], [1, 0]),
            (
                FlexPip::hybrid(2, 3),
                [0, 0, 2, 2, 0, 0],
                [0, 0, 2, 0, 0, 0],
                [1, 0],
            ),
            (FlexPip::two_generic(0), [1, 0, 0, 0, 0, 4], [0; 6], [0, 1]),
            (
                FlexPip::two_generic(0),
                [1, 0, 0, 0, 0, 2],
                [1, 0, 0, 0, 0, 0],
                [1, 0],
            ),
            (FlexPip::phyrexian(4), [0; 6], [0; 6], [0, 1]),
        ];
        for (pip, pool, later, want) in cases {
            assert_eq!(
                rank_flex_options(pip, &[0; 8], &[0, 1], &pool, &later),
                want
            );
        }
    }
}
