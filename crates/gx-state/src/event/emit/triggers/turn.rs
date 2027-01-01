//! The trigger records a `TriggerPend` writes besides `on_stack`: the
//! once-each-turn `last_turn` stamp (CR 603.2h). `TurnBegin`'s spent sweep
//! frees the row next turn.

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// Journals a once-each-turn stamp (CR 603.2h) before
    /// [`Self::mark_turn_put`]: the trigger record of (`source`, `ability`),
    /// taking a free row when it has none, or when its record already has this
    /// turn: each use of a turn is a row, for the object may have the ability
    /// more than once (CR 113.2c). The row's `on_stack` stays clear;
    /// `TurnBegin`'s spent sweep frees it next turn.
    pub(super) fn mark_turn_save(
        &mut self,
        source: u32,
        ability: u16,
        ev: u16,
    ) -> Result<MarkPlan, EmitError> {
        let now = self.turn_plan.turn_no as u16 & (u16::MAX >> 1);
        let row = used_rows(self.trig_free, self.trig_records.len()).find(|&i| {
            self.trig_records.get(i).is_some_and(|m| {
                m.source == source && m.ability == ability && (now == 0 || m.last_turn() != now)
            })
        });
        let (row, take) = match row {
            Some(r) => (r, false),
            None => (
                lowest_free(self.trig_free, self.trig_records.len()).ok_or(trig_full())?,
                true,
            ),
        };
        let prior = self.trig_records.get(row).copied().ok_or(trig_full())?;
        self.mark_src_save(source, ev)?;
        if take {
            self.free_word::<{ region::PENDING }>(target::MARKS_FREE, row / 32, ev)?;
        }
        self.save_row::<{ region::PENDING }, _>(
            target::MARKS,
            TrigMark::SIZE * row,
            &mark_to_bytes(&prior),
            ev,
        )?;
        Ok(Some((row, take)))
    }

    /// The trigger-record plans of pending record `p`: a state trigger's
    /// `on_stack` mark (CR 603.8) and a once-each-turn `last_turn` stamp
    /// (CR 603.2h), each journaled before the fold writes anything.
    pub(super) fn record_marks(
        &mut self,
        p: &Pending,
        ev: u16,
    ) -> Result<(MarkPlan, MarkPlan), EmitError> {
        let state = p.flags & pflag::STATE != 0;
        let mark = if state {
            self.mark_save(p.source, p.ability, true, ev)?
        } else {
            None
        };
        let turn = if p.flags & pflag::ONCE_EACH_TURN != 0 && !state {
            self.mark_turn_save(p.source, p.ability, ev)?
        } else {
            None
        };
        Ok((mark, turn))
    }

    /// Writes the once-each-turn stamp [`Self::mark_turn_save`] planned: the
    /// turn this trigger last fired, with `on_stack` clear.
    pub(super) fn mark_turn_put(&mut self, plan: MarkPlan, source: u32, ability: u16) {
        let Some((row, take)) = plan else {
            return;
        };
        if take {
            self.set_bit(region::PENDING, target::MARKS_FREE, row, false);
        }
        if let Some(m) = self.trig_records.get_mut(row) {
            if m.source != source {
                *m = TrigMark::ZERO;
            }
            m.source = source;
            m.ability = ability;
            m.set_on_stack(0);
            m.set_last_turn(self.turn_plan.turn_no as u16 & (u16::MAX >> 1));
        }
        self.mark_src_put(source);
    }
}
