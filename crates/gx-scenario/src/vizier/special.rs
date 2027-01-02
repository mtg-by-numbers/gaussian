//! `gx-scenario::vizier::special`: driving keyword special actions named by
//! their printed line (`activate $x ability printed N`; CR 116.2b, 116.2f,
//! 116.2h, 116.2k, 702.37, 702.62a, 702.143a, 702.168, 702.170a;
//! [docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::engine::Special;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Act;

impl Driver<'_> {
    /// Drives `a` when its printed ability line names a keyword special action
    /// (`FaceDown`, `TurnUp`, `Suspend`, `Foretell`, `Plot`); returns `None`
    /// so [`Driver::activate`] handles every other printed line.
    pub(super) fn try_special(&mut self, at: usize, a: &Act) -> Option<Result<(), Refusal>> {
        let Act::Activate {
            by,
            source,
            ability,
            granted: None,
            creating,
            targets,
            modes,
            costs,
            producing,
            hold,
            x,
            ..
        } = a
        else {
            return None;
        };
        let Arg::Handle(h) = (match self.handle(source) {
            Ok(h) => h,
            Err(e) => return Some(Err(e)),
        }) else {
            return Some(Err(Refusal::fault("a handle")));
        };
        let Some(i) = (*ability as usize).checked_sub(1) else {
            return Some(Err(Refusal::invalid(format!(
                "${source} ability printed {ability}"
            ))));
        };
        let kind = self.eng.printed_special(&h, i)?;
        // What a permanent does as it is turned up asks at once, and the modes and targets said with the
        // action are its answers (CR 603.3c, 603.3d, 708.8).
        let asks = kind == Special::TurnUp && *hold;
        let driven = self.drive_special(
            (at, *by, kind, *hold, *x),
            (source, &h, creating.as_deref()),
            (
                targets.is_empty() || asks,
                costs.is_empty(),
                producing.is_some(),
            ),
        );
        Some(driven.and_then(|()| {
            if !asks {
                return Ok(());
            }
            for m in modes {
                self.choose_number(*by, i64::from(*m))?;
            }
            if targets.is_empty() {
                return Ok(());
            }
            self.choose_targets(*by, targets, false)
        }))
    }

    /// `take special_action`: the seat pays for the end of the one effect it may end so (CR 116.2c).
    pub(super) fn end_effect(&mut self, at: usize, by: usize) -> Result<(), Refusal> {
        let Some(slots) = self.eng.endable(by as u8) else {
            // No card of the game has such an effect: the case means another special action.
            return Err(Refusal::unsupported("action:take", "special_action"));
        };
        let slot = match slots[..] {
            [] => return Err(Refusal::illegal("no effect to pay the end of")),
            [slot] => slot,
            _ => return Err(super::never_asked("which of several effects ends")),
        };
        let known = self.handles.values().cloned().collect::<Vec<_>>();
        let named = (known.into_iter()).find(|h| self.eng.handle_slot(h) == Some(slot));
        let Some(h) = named else {
            return Err(Refusal::fault("an object with no name"));
        };
        let hold = self.next_pays_or_cancels(at, by);
        self.drive_special(
            (at, by, Special::EndEffect, hold, None),
            ("", &h, None),
            (true, true, false),
        )
    }

    fn drive_special(
        &mut self,
        (at, by, kind, hold, x): (usize, usize, Special, bool, Option<u32>),
        (source, h, creating): (&str, &str, Option<&str>),
        (no_targets, no_costs, has_producing): (bool, bool, bool),
    ) -> Result<(), Refusal> {
        if has_producing || !no_targets || !no_costs {
            return Err(super::never_asked(
                "targets, costs or a mana colour on a special action",
            ));
        }
        self.mana_floor = None;
        let before = self.stack_count()?;
        let prep = self.begin_pay(at, by)?;
        let res_to = (!hold).then_some(before);
        let hm = prep.is_some();
        let defer_mana = hm || self.next_pays_or_cancels(at, by);
        let (verb, mut args) = special_verb(kind, h);
        if let Some(x) = x {
            args.extend([Arg::Word("x".into()), Arg::Int(i64::from(x))]);
        }
        if hm {
            args.push(Arg::Word("hold-mana".into()));
        }
        let manual = !defer_mana;
        if manual {
            self.eng.set_autopay(false);
        }
        let res = self.apply(by, verb, args).and_then(|()| {
            if let Some(x) = x {
                self.answer_named_x(by, x)?;
            }
            if manual && self.mana_window_for(by)? {
                self.pay_auto(at, by)?;
            }
            Ok(())
        });
        if manual {
            self.eng.set_autopay(true);
        }
        res?;
        if kind == Special::FaceDown
            && let Some(alias) = creating
        {
            self.alias_spell(source, alias)?;
        }
        let prep = self.defer_mana_prep(prep, by, defer_mana)?;
        let no_prep = prep.is_none();
        self.finish_or_resolve(at, prep, res_to)?;
        if res_to.is_some() && no_prep {
            self.settle_combat_after_cast(at)?;
        }
        Ok(())
    }
}

impl Driver<'_> {
    /// The X a special action names answers the question the action asks for it
    /// (CR 107.3a, 702.37e); an action that asks for none has no X to name, and one
    /// that cannot be paid stays refused.
    fn answer_named_x(&mut self, by: usize, x: u32) -> Result<(), Refusal> {
        if self.pending_choice()?.is_none_or(|p| p.topic != "announce") {
            return Err(Refusal::illegal("no X is asked for"));
        }
        self.choose_x(by, i64::from(x))
    }
}

fn special_verb(kind: Special, h: &str) -> (Verb, Vec<Arg>) {
    let handle = Arg::Handle(h.to_string());
    match kind {
        Special::FaceDown => (
            Verb::Cast,
            vec![
                handle,
                Arg::Word("as".into()),
                Arg::Word("face-down".into()),
            ],
        ),
        Special::TurnUp => (Verb::Play, vec![handle, Arg::Word("up".into())]),
        Special::Suspend => (Verb::Play, vec![handle, Arg::Word("suspend".into())]),
        Special::Foretell => (Verb::Play, vec![handle, Arg::Word("foretell".into())]),
        Special::EndEffect => (Verb::Play, vec![handle, Arg::Word("end-effect".into())]),
        Special::Plot => (Verb::Play, vec![handle, Arg::Word("plot".into())]),
        Special::UnlockLeft => (Verb::Play, vec![handle, Arg::Word("unlock-left".into())]),
        Special::UnlockRight => (Verb::Play, vec![handle, Arg::Word("unlock-right".into())]),
    }
}
