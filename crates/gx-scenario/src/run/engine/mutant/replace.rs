//! `gx-scenario::run::engine::mutant::replace`: [`Mutation::AppliedSetsDropped`]
//! (CR 614.5, 616.1f) and [`Mutation::RestartSkipsOp`] (CR 608.2c). After a decision verb, the open `Replace` frame's
//! waiting rows lose their applied sets, as an engine whose `load` dropped
//! them would: a replacement that already modified an event may then apply
//! to its children again. The byte positions follow gx-core's `replace`
//! frame (07-replace-frame.toml through `ReplaceFrame`); a fixture, never a game.

use super::super::{Counts, Game, Layout, ScenarioTape};
use super::{Before, Mutation};
use crate::run::Refusal;
use core::mem::offset_of;
use gx_core::control::{Ctx, Decision, FrameKind, StepError, replace_run};
use gx_core::legal::{self, arg_of, class, class_of, code};
use gx_core::replace::DECLINE;
use gx_state::journal::Full;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::zone;
use gx_view::repl_index::{self, stub};

group! {
    Replace;
    /// No card is a replacement or prevention source (CR 614.1, 614.1a,
    /// 614.6, 614.17c, 615.1, 615.6).
    NoReplacements,
    /// Only the first replacement source is one: a modified event meets no
    /// new replacement (CR 616.2).
    OneReplacementOnly,
    /// A replacement choice takes another candidate than the one chosen (CR 616.1, 616.1e).
    ReplaceChoiceIgnored,
    /// The waiting rows of a replacement choice lose their applied sets: a
    /// replacement applies again to an event it already modified (CR 614.5, 616.1f).
    AppliedSetsDropped,
    /// A resolving op that suspended at a replacement choice restarts at the
    /// next op: its remaining batches are lost (CR 608.2c).
    RestartSkipsOp,
    /// A replacement that modifies how an event happens is no source; "instead"
    /// and the other kinds still are (CR 614.1).
    ModifyIgnored,
    /// An "instead" replacement is no source (CR 614.1a).
    InsteadIgnored,
    /// A "skip" replacement is no source, its "instead" form included (CR 614.10, 614.10b).
    SkipIgnored,
    /// A "can't" effect is no source (CR 614.17c).
    CantIgnored,
    /// A prevention effect is no source (CR 615.1).
    PreventionIgnored,
    /// A shield split across sources is answered the other way (CR 615.7).
    ShieldChoiceIgnored,
    /// A contested finite shield ignores the chosen split amount and takes the
    /// full greedy `min(left, n)` on the first row (CR 615.7).
    ShieldAmountIgnored,
    /// A replacement a resolution created is no source: its row is indexed
    /// with no definition (CR 615.1).
    BodyDefIgnored,
    /// A "next time" shield does not end at its first use: it serves every
    /// source of the batch (CR 615.8).
    ShieldNeverOnce,
    /// The choices of one batch are asked from the wrong seat first, as if
    /// the active player were another (CR 101.4).
    AskedFromWrongSeat,
    /// A regeneration shield is ignored: destruction is not replaced (CR 701.19, 701.19a).
    RegenIgnored,
    /// A regeneration shield is not consumed on its first use (CR 701.19a).
    RegenNeverOnce,
    /// Regenerating a permanent does not tap it (CR 701.19a).
    RegenStaysUntapped,
    /// Regenerating a permanent does not remove damage marked on it (CR 701.19a).
    RegenKeepsDamage,
    /// Regenerating an attacking or blocking creature does not remove it from combat (CR 701.19a).
    RegenStaysInCombat,
    /// A regeneration shield an effect makes never ends at cleanup: it is written
    /// with no clock (CR 514.2, 701.19a).
    RegenerateShieldNeverEnds,
    /// Regenerating a permanent taps it even when it is already tapped (CR 701.26a).
    RegenTapsTapped,
    /// An exile-instead replacement with a rider exiles the card but creates
    /// no token: the token is part of the modified event (CR 614.1a, 614.6, 111.1).
    ExileInsteadNoToken,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::InsteadIgnored, &["121.6"]),
    (M::InsteadIgnored, &["121.7"]),
    (M::NoReplacements, &["614.6", "615.6"]),
    (M::OneReplacementOnly, &["616.2"]),
    (M::ReplaceChoiceIgnored, &["616.1", "616.1e"]),
    (M::AppliedSetsDropped, &["614.5", "616.1f"]),
    (M::RestartSkipsOp, &["608.2c"]),
    (M::ModifyIgnored, &["614.1"]),
    (M::InsteadIgnored, &["614.1a", "121.6", "121.7", "400.6"]),
    (M::SkipIgnored, &["614.10", "614.10b"]),
    (M::SkipIgnored, &["614.1b"]),
    (M::CantIgnored, &["614.17c"]),
    (M::CantIgnored, &["614.17"]),
    (M::PreventionIgnored, &["615.1"]),
    (M::ShieldChoiceIgnored, &["615.7"]),
    (M::ShieldNeverOnce, &["615.8"]),
    (M::AskedFromWrongSeat, &["101.4"]),
    (M::RegenIgnored, &["701.19", "701.19a", "614.8"]),
];

/// Claim-scoped wrong engines of this group: `ShieldAmountIgnored` targets
/// only scenarios that pass a non-greedy split amount (the `owner624` "next
/// time" shield scenarios never pass an amount and must stay unaffected), and
/// each per-effect regeneration mutant targets the scenarios exercising its
/// specific part of CR 701.19a.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::ExileInsteadNoToken,
        &["614.1a"],
        &["opponents-creatures-are-exiled-instead-and-leave-a-zombie"],
    ),
    (
        M::ShieldAmountIgnored,
        &["615.7"],
        &["owner569-a-finite-shield-is-split-by-the-players-amounts"],
    ),
    (
        M::BodyDefIgnored,
        &["615.1"],
        &[
            "a-created-shield-prevents-combat-damage-only",
            "a-real-spell-prevents-all-combat-damage-this-turn",
            "a-real-activated-ability-prevents-all-combat-damage-this-turn",
            "a-real-triggered-ability-prevents-all-combat-damage-this-turn",
            "a-real-activated-ability-prevents-combat-damage-to-and-by-target-creature",
        ],
    ),
    (
        M::RegenNeverOnce,
        &["701.19a"],
        &["regeneration-shield-is-used-up-by-the-first-destruction"],
    ),
    (
        M::RegenStaysUntapped,
        &["701.19a"],
        &[
            "regeneration-replaces-destruction-with-tap",
            "regeneration-removes-all-damage",
        ],
    ),
    (
        M::RegenKeepsDamage,
        &["701.19a"],
        &["regeneration-removes-all-damage"],
    ),
    (
        M::RegenStaysInCombat,
        &["701.19a"],
        &["regeneration-removes-an-attacker-from-combat"],
    ),
    (
        M::RegenerateShieldNeverEnds,
        &["701.19a"],
        &["a-regeneration-shield-wears-off-at-cleanup"],
    ),
    (
        M::RegenTapsTapped,
        &["701.26a"],
        &["regenerating-a-tapped-creature-does-not-tap-it-again"],
    ),
];

/// A field's place after the applied-set bytes, as `replace::Off` reads it.
const fn rel(field: usize) -> usize {
    field - offset_of!(ReplaceFrame, decider)
}

impl<G: Layout> Game<G> {
    /// A shield split choice (a `Replace` decision over `count` answers) as
    /// the mutation answers it: `ShieldChoiceIgnored` takes the next answer.
    pub(in crate::run::engine) fn mutate_shield_choice(&self, index: u32, count: u32) -> u32 {
        if self.mutation == Mutation::ShieldChoiceIgnored && count > 1 {
            (index + 1) % count
        } else {
            index
        }
    }

    /// Under `ShieldAmountIgnored`, a chosen split amount `i | a << 16` on a
    /// contested finite shield is replaced by the maximum listed amount for
    /// entry `i` (`min(left, n)` — greedy prevention as before #569).
    pub(in crate::run::engine) fn mutate_shield_amount(
        &mut self,
        dec: &Decision,
        index: u32,
    ) -> Result<u32, Refusal> {
        if self.mutation != Mutation::ShieldAmountIgnored {
            return Ok(index);
        }
        let codes: Vec<u32> = if let Some(list) = self.posed(dec) {
            list.to_vec()
        } else {
            self.control(|g, d, log, env| {
                let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
                Ok((0..u32::from(dec.count))
                    .filter_map(|i| legal::nth(&mut cx, posing, dec.kind, i))
                    .collect())
            })?
        };
        let Some(&chosen) = codes.get(index as usize) else {
            return Ok(index);
        };
        if class_of(chosen) != class::CHOOSE {
            return Ok(index);
        }
        let arg = arg_of(chosen);
        let entry = (arg & 0xffff) as u16;
        let amount = (arg >> 16) as u8;
        if amount == 0 || entry & DECLINE != 0 {
            return Ok(index);
        }
        let greedy = codes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                class_of(**c) == class::CHOOSE
                    && (arg_of(**c) & 0xffff) as u16 == entry
                    && (arg_of(**c) >> 16) != 0
            })
            .map(|(i, _)| i as u32)
            .next_back();
        Ok(greedy.unwrap_or(index))
    }

    /// A game set up at a position, as `AskedFromWrongSeat` reads it: the
    /// next seat is the active player, so APNAP starts there (CR 101.4).
    pub(in crate::run::engine) fn replace_setup(&mut self) {
        if self.mutation == Mutation::AskedFromWrongSeat {
            let seats = self.seats.max(1);
            let r = self.g.regions();
            let next = (r.turn_plan.active + 1) % seats;
            r.turn_plan.active = next;
            r.header.seat_fields[2] = next;
        }
    }

    /// `AskedFromWrongSeat`: a choice the scenario scripts is answered with a
    /// legal answer of the seat the wrong engine is asking, instead of being
    /// refused: the action's own answer when that seat may give it, else the
    /// seat's first listed answer (a pass at a priority decision). The run
    /// then reaches the fact the wrong order breaks (CR 101.4) instead of
    /// stopping at "p2 acts but p3 decides" or "cast is not legal".
    pub(in crate::run::engine) fn wrong_seat_answers(
        &mut self,
        a: &crate::dsl::Action,
    ) -> Option<u32> {
        if self.mutation != Mutation::AskedFromWrongSeat {
            return None;
        }
        let dec = self.pending().ok()??;
        let codes: Vec<u32> = match self.posed(&dec) {
            Some(c) => c.to_vec(),
            None => self
                .control(|g, d, log, env| {
                    let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
                    let posing = cx.frame(dec.frame).ok_or(StepError::BadFrame(dec.frame))?;
                    Ok((0..u32::from(dec.count))
                        .filter_map(|i| legal::nth(&mut cx, posing, dec.kind, i))
                        .collect())
                })
                .ok()?,
        };
        let asked = dec.answerer == a.seat.0;
        if asked {
            // Only a cast or a choose can be listed for the seat and still be
            // refused as illegal (the wrong engine's active seat makes a
            // sorcery uncastable): a verb whose legality is not a single code
            // runs as the scenario wrote it.
            let offered = match a.verb {
                crate::dsl::Verb::Cast => match a.args.first() {
                    Some(crate::dsl::Arg::Handle(h)) => self.live_slot(h).is_some_and(|si| {
                        self.listed(code(
                            class::CAST,
                            gx_core::control::cast::operand(si as u16, 0, 0),
                        ))
                        .unwrap_or(false)
                    }),
                    _ => false,
                },
                crate::dsl::Verb::Choose => self
                    .code_for(a)
                    .ok()
                    .is_some_and(|c| codes.contains(&c)),
                _ => return None,
            };
            if offered {
                return None;
            }
        }
        let own = self.code_for(a).ok();
        let want = own
            .filter(|c| !asked && codes.contains(c))
            .or_else(|| codes.first().copied())?;
        let play = crate::dsl::Action {
            seat: crate::dsl::Seat(dec.answerer),
            verb: a.verb,
            args: Vec::new(),
        };
        let ans = super::super::verbs::Answer {
            want,
            alt: None,
            kind: super::super::verbs::Kind::Verb,
        };
        self.answer(&play, ans).ok()
    }

    /// After an action, applies the active `replace` group's post-action
    /// mutation (`AppliedSetsDropped` or one of the regeneration mutants).
    pub(super) fn replace_after(&mut self, b: &Before) -> Result<(), Refusal> {
        if self.mutation == Mutation::AppliedSetsDropped && b.decided {
            self.drop_applied()?;
        }
        self.regen_after(b);
        Ok(())
    }

    /// Undoes one of regeneration's three replacement actions on any permanent
    /// that regenerated during the action (CR 701.19a).
    fn regen_after(&mut self, b: &Before) {
        use gx_state::event::EventKind;
        use gx_state::zone::status;
        const IN_COMBAT: u16 = status::ATTACKING | status::BLOCKING;
        if !matches!(
            self.mutation,
            Mutation::RegenStaysUntapped
                | Mutation::RegenKeepsDamage
                | Mutation::RegenStaysInCombat
        ) || self.log.of(EventKind::ShieldUse as u8) <= b.shield_uses
        {
            return;
        }
        let edits: Vec<(usize, u16, u16)> = self
            .g
            .regions()
            .slots
            .iter()
            .zip(&b.slots)
            .enumerate()
            .filter_map(|(si, (s, o))| {
                if s.zone != o.zone || s.incarnation != o.incarnation {
                    return None;
                }
                match self.mutation {
                    Mutation::RegenStaysUntapped
                        if o.status & status::TAPPED == 0 && s.status & status::TAPPED != 0 =>
                    {
                        Some((si, s.status & !status::TAPPED, s.damage))
                    }
                    Mutation::RegenKeepsDamage if o.damage > 0 && s.damage == 0 => {
                        Some((si, s.status, o.damage))
                    }
                    Mutation::RegenStaysInCombat
                        if o.status & IN_COMBAT != 0 && s.status & IN_COMBAT == 0 =>
                    {
                        Some((si, s.status | (o.status & IN_COMBAT), s.damage))
                    }
                    _ => None,
                }
            })
            .collect();
        for (si, st, dmg) in edits {
            self.write_slot(si, |s| {
                s.status = st;
                s.damage = dmg;
            });
        }
    }

    /// The wrong engine stages regeneration's `Tap` for a permanent that is
    /// already tapped: it reads the permanent as untapped first, so the shield
    /// taps it again and "whenever this becomes tapped" triggers fire for a
    /// permanent that never becomes tapped (CR 701.26a).
    pub(in crate::run::engine) fn regen_untap_tapped(&mut self) {
        use gx_state::zone::status;
        let bf = zone::battlefield(self.g.regions().n);
        let live: Vec<usize> = {
            let r = self.g.regions();
            (0..r.slots.len())
                .filter(|&i| {
                    !zone::bit(r.free, i)
                        && r.slots[i].zone == bf
                        && r.slots[i].status & status::TAPPED != 0
                })
                .collect()
        };
        for si in live {
            self.write_slot(si, |s| s.status &= !status::TAPPED);
        }
    }

    /// Clears every waiting run's applied set in the top `Replace` frame.
    pub(in crate::run::engine) fn drop_applied(&mut self) -> Result<(), Refusal> {
        if self.mutation != Mutation::AppliedSetsDropped || self.g.regions().control.depth == 0 {
            return Ok(());
        }
        let s = self.g.regions().slots.len();
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let Some(f) = cx.top() else { return Ok(()) };
            if f.kind != FrameKind::Replace {
                return Ok(());
            }
            let sets = gx_core::control::replace_set(s);
            let tail = offset_of!(ReplaceFrame, applied) + 2 * sets;
            let base = f.at as usize;
            let k = cx.read(base + tail + rel(offset_of!(ReplaceFrame, count)), 2) as usize;
            let m = cx.read(base + tail + rel(offset_of!(ReplaceFrame, runs)), 1) as usize;
            let rows = tail + rel(offset_of!(ReplaceFrame, rows));
            let set = offset_of!(ReplaceFrame, run_applied) - offset_of!(ReplaceFrame, run_first);
            for j in 0..m {
                let at = base + rows + 16 * k + j * replace_run(s) + set;
                for b in 0..sets {
                    cx.set(at + b, 1, 0)?;
                }
            }
            Ok(())
        })
    }

    /// Before a choice at a `Replace` frame posed by a resolving op that
    /// suspended part-way (`iter` batches done): the `Resolve` frame below
    /// restarts at the next op, as the engine did before restarts landed,
    /// so the op's remaining batches are lost.
    pub(in crate::run::engine) fn skip_restart(&mut self) -> Result<(), Refusal> {
        if self.mutation != Mutation::RestartSkipsOp || self.g.regions().control.depth < 2 {
            return Ok(());
        }
        self.control(|g, d, log, env| {
            let mut cx = Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            let Some(top) = cx.top() else { return Ok(()) };
            let Some(below) = cx.frame(top.below) else {
                return Ok(());
            };
            if top.kind != FrameKind::Replace || below.kind != FrameKind::Resolve {
                return Ok(());
            }
            let iter = below.at as usize + offset_of!(FrameResolve, iter);
            if cx.read(iter, 2) == 0 {
                return Ok(());
            }
            cx.set(iter, 2, 0)?;
            cx.set_pc(below.at, below.pc.saturating_add(1))
        })
    }
}

impl<G: Layout> Game<G> {
    /// The stub id a card name keeps, as the mutation allows (07's stubs).
    pub(in crate::run::engine) fn stub_id(&mut self, name: &str) -> Option<u16> {
        let id = self.trig_stub(stub::by_name(name)?)?;
        if self.cr613_hides(name) {
            return None;
        }
        let names: &[&str] = match self.mutation {
            Mutation::ModifyIgnored => &["Stub Gain Plus One", "Stub Double Counters"],
            Mutation::InsteadIgnored => &[
                "Stub Draw Two",
                "Stub Draw To Life",
                "Stub May Draw Two",
                "Stub Die To Exile",
                "Stub Die To Hand",
                "Stub Destroy To Exile",
                "Stub Destroy Self To Exile",
            ],
            Mutation::SkipIgnored => &["Stub Skip Step", "Stub Skip Step Gain"],
            Mutation::CantIgnored => &["Stub Opponents Cant Gain"],
            Mutation::CantEnterStillCreatesToken => &["Stub Cant Enter"],
            Mutation::PreventionIgnored => &[
                "Stub Prevent Self",
                "Stub Prevent From Opponents",
                "Stub Double Prevent One",
            ],
            _ => &[],
        };
        if names.contains(&name) {
            return None;
        }
        let first = match self.mutation {
            Mutation::NoReplacements => return None,
            Mutation::OneReplacementOnly => {
                let r = self.g.regions();
                !(0..r.slots.len()).any(|i| {
                    !zone::bit(r.free, i)
                        && r.slots.get(i).is_some_and(|s| {
                            !repl_index::defs(&self.prog, s.card, s.face).is_empty()
                        })
                })
            }
            _ => true,
        };
        first.then_some(id)
    }
}

impl Mutation {
    /// A routine's text under a regeneration mutant that breaks the
    /// `REGENERATE` op's own part (CR 701.19a): `RegenIgnored` makes no shield
    /// (the op becomes an `UNTAP`), `RegenerateShieldNeverEnds` writes it with
    /// the static duration code (`shield_dur::STATIC`, 2) in place of the turn's end.
    pub(in crate::run::engine) fn regenerate_text(self, t: &str) -> Option<String> {
        let (from, to): (&str, fn(&str) -> String) = match self {
            Self::Replace(M::RegenIgnored) => ("REGENERATE ", |o| {
                format!("UNTAP {}", o.split(',').next().unwrap_or(o).trim())
            }),
            Self::Replace(M::RegenerateShieldNeverEnds) => {
                ("REGENERATE ", |o| format!("REGENERATE {}, #2", o.split(',').next().unwrap_or(o).trim()))
            }
            _ => return None,
        };
        if !t.contains(from) {
            return None;
        }
        Some(
            t.split(';')
                .map(|s| match s.trim_start().strip_prefix(from) {
                    Some(rest) => format!(" {}", to(rest)),
                    None => s.to_string(),
                })
                .collect::<Vec<_>>()
                .join(";"),
        )
    }
}
