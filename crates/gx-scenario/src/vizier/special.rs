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
            creating,
            targets,
            costs,
            producing,
            hold,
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
        Some(self.drive_special(
            (at, *by, kind, *hold),
            (source, &h, creating.as_deref()),
            (targets.is_empty(), costs.is_empty(), producing.is_some()),
        ))
    }

    fn drive_special(
        &mut self,
        (at, by, kind, hold): (usize, usize, Special, bool),
        (source, h, creating): (&str, &str, Option<&str>),
        (no_targets, no_costs, has_producing): (bool, bool, bool),
    ) -> Result<(), Refusal> {
        if has_producing || !no_targets || !no_costs {
            return Err(Refusal::illegal(
                "special action takes no targets, costs, or mana colour",
            ));
        }
        self.mana_floor = None;
        let before = self.stack_count()?;
        let prep = self.begin_pay(at, by)?;
        let res_to = (!hold).then_some(before);
        let hm = prep.is_some();
        let defer_mana = hm || self.next_pays_or_cancels(at, by);
        let (verb, mut args) = special_verb(kind, h);
        if hm {
            args.push(Arg::Word("hold-mana".into()));
        }
        let manual = !defer_mana;
        if manual {
            self.eng.set_autopay(false);
        }
        let res = self.apply(by, verb, args).and_then(|()| {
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
        Special::Plot => (Verb::Play, vec![handle, Arg::Word("plot".into())]),
        Special::UnlockLeft => (Verb::Play, vec![handle, Arg::Word("unlock-left".into())]),
        Special::UnlockRight => (Verb::Play, vec![handle, Arg::Word("unlock-right".into())]),
    }
}
