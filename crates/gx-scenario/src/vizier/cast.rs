//! `gx-scenario::vizier::cast`: alternate/multi-face `Cast` routing and
//! `choosing { choice ... }` driving (CR 601.2b-h, 702, 712, 716, 719).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use crate::run::engine::{CastInfo, CastPending as CP};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, CastChoice as CC, Target};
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
        (L::SPLIT, Some(2)) => (2, 1, &[], None),
        (L::SPLIT, Some(3)) => (0, 2, &[], None),
        (L::SPLIT, Some(1) | None) => (1, 1, &[], None),
        (L::MODAL, Some(m @ (1 | 2))) if m0 == 0 => ((m - 1) as u8, 0, &[], None),
        (L::MODAL, None) if m0 == 0 => (0, 0, &[], None),
        (_, Some(m @ (1 | 2))) if alt && m0 == 0 => (0, 0, &[], Some(m == 2)),
        _ => (0, 0, ms, None),
    }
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

    /// Answers a hybrid or Phyrexian symbol with the first payment the engine
    /// lists (CR 107.4e, 107.4f, 601.2b): it lists only those some completion
    /// of the cast pays.
    fn pick_flex(&mut self, by: usize) -> Result<(), Refusal> {
        for opt in 0..4 {
            match self.pick(by, Arg::Int(opt)) {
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

    pub(super) fn cast(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let Act::Cast {
            by,
            card,
            targets,
            modes,
            choices,
            costs,
            x,
            hold,
            ..
        } = a
        else {
            return Ok(());
        };
        let res_to = (!*hold).then(|| self.stack_count()).transpose()?;
        let prep = self.begin_pay(at, *by)?;
        let Arg::Handle(h) = self.handle(card)? else {
            return Err(Refusal::fault("a handle"));
        };
        let mut info = ok(self.eng.cast_info(*by as u8, &h))?;
        let (mut face, mut mode, sp, alt) = plan(info, modes);
        if prep.is_none() {
            self.complete_mana(*by, card, face, sp.len(), *x)?;
            if info.0 == L::NORMAL {
                info = ok(self.eng.cast_info(*by as u8, &h))?;
            }
        }
        if info.0 == L::NORMAL {
            (face, mode) = info.4;
        }
        let mut args = vec![Arg::Handle(h.clone())];
        for (k, v) in [("face", face), ("cast-as", mode)] {
            if v != 0 {
                args.extend([Arg::Word(k.into()), Arg::Int(i64::from(v))]);
            }
        }
        let hm = prep.is_some();
        let defer_mana = hm || self.next_pays_or_cancels(at, *by);
        if hm {
            args.push(Arg::Word("hold-mana".into()));
        }
        if choices.is_empty() && alt.is_none() && costs.iter().any(|(k, _)| *k == "exile") {
            self.cast_with_exile((*by, *x, defer_mana), args, sp, targets, costs)?;
        } else {
            // The engine's own automatic payment would sacrifice a source before a
            // free one it disables (CR 605.3b); the adapter orders the window itself.
            let manual = !defer_mana;
            if manual {
                self.eng.set_autopay(false);
            }
            let skip = defer_mana || !choices.is_empty();
            let held = self.hold_back(skip, (at, *by), (card, face, *x))?;
            let res = self.apply(*by, Verb::Cast, args).and_then(|()| {
                self.step_cast(
                    (*by, *x, &h, info, alt, defer_mana),
                    sp,
                    targets,
                    choices,
                    costs,
                )
            });
            if let Some(held) = held {
                self.put_back(*by, held)?;
            }
            if manual {
                self.eng.set_autopay(true);
            }
            res?;
        }
        self.finish_cast(a, prep, defer_mana, res_to)
    }

    /// What a cast leaves to settle once its payment is made: an incomplete
    /// announcement or payment is illegal, the spell takes its alias, and a
    /// cast not held resolves (then its combat settles).
    fn finish_cast(
        &mut self,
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
        self.finish_or_resolve(prep, res_to)?;
        if res_to == Some(0) {
            self.settle_combat_after_cast()?;
        }
        Ok(())
    }

    fn cast_with_exile(
        &mut self,
        (by, x, defer_mana): (usize, Option<u32>, bool),
        mut args: Vec<Arg>,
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
        args.extend(self.target_args(targets)?);
        for (k, o) in costs {
            args.extend([Arg::Word((*k).into()), self.handle(o)?]);
        }
        self.apply(by, Verb::Cast, args)?;
        if !defer_mana && self.mana_window_for(by)? {
            self.pay_auto(by)?;
        }
        Ok(())
    }

    fn defer_mana_prep(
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

    fn entwine_consumed(&mut self, h: &str, sp: &[u32], m0: u8) -> Result<bool, Refusal> {
        Ok(all_modes_listed(sp, m0) && ok(self.eng.cast_probe(h))?.0 != CP::Mode)
    }

    fn step_cast(
        &mut self,
        (by, mut xl, h, info, alt, hold_mana): (
            usize,
            Option<u32>,
            &str,
            CastInfo,
            Option<bool>,
            bool,
        ),
        sp: &[u32],
        targets: &[Target],
        choices: &[(u32, CC)],
        costs: &[(&'static str, String)],
    ) -> Result<(), Refusal> {
        let (ks, m0) = (info.2, info.3);
        let mut used = vec![false; choices.len()];
        let (mut aok, mut ualt, mut mi, mut ti, mut ci) = (false, false, 0, 0, 0);
        let mut inferred = false;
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
                    let v = pick_ch(choices, &mut used, u32::from(i), g)?;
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
                CP::Flex => self.pick_flex(by)?,
                CP::X => match xl.take() {
                    Some(v) => self.pick(by, Arg::Int(i64::from(v)))?,
                    None => break,
                },
                CP::Target if ti < targets.len() => {
                    ti += 1;
                    let t = self.target(&targets[ti - 1])?;
                    self.apply(by, Verb::Choose, vec![Arg::Word("target".into()), t])?;
                }
                CP::Mode | CP::Target if dn => self.pick(by, Arg::Word("done".into()))?,
                CP::CostLeg if ci < costs.len() => {
                    ci += 1;
                    let ch = self.handle(&costs[ci - 1].1)?;
                    self.pick(by, ch)?;
                }
                CP::Mana if !hold_mana => self.pay_auto(by)?,
                _ => break,
            }
        }
        if alt.is_some_and(|w| !aok && w != ualt) {
            return Err(Refusal::illegal("cast form illegal"));
        }
        check_unused_choices(choices, &used, ks)?;
        if let ([Target::Player(_)], 0) = (targets, ti)
            && self.eng.spell_target_slots(h) == Some(0)
        {
            return Err(Refusal::unsupported(
                "corpus:untargeted-spell-target",
                "a player target for a spell with no target",
            ));
        }
        unused_spell_choice(mi < sp.len(), ti < targets.len(), xl.is_some())?;
        if ci < costs.len() {
            return Err(Refusal::unsupported("action:cast-cost-choice", "cast cost"));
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
