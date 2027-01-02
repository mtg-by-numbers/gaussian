//! `gx-scenario::run::engine::snapshot::printed`: what a printed-ability line
//! of an object names now (docs/compliance.md "Driving").

use super::*;

impl<G: Layout> Game<G> {
    pub(super) fn printed_ability(
        &mut self,
        handle: &str,
        n: usize,
        producing: Option<u8>,
    ) -> super::super::Printed {
        use super::super::Printed;
        let Ok(slot) = self.slot_of(handle).map(|s| s as usize) else {
            return Printed::Missing;
        };
        let Some(cf) = self.ability_face(slot) else {
            // A face-down permanent has the abilities an effect gives it and no other (CR 708.2).
            let v = self.d.view();
            let i = u8::try_from(n).ok();
            let has = i.filter(|&i| {
                gx_view::act_sets::ability_at(&self.prog, &v, None, slot, i).is_some()
            });
            return has.map_or(Printed::Absent, Printed::Past);
        };
        let chosen = gx_core::chosen::chosen_colour(&mut *self.g, slot);
        let v = self.d.view();
        let got = super::super::oracle::printed::select_printed(
            &self.prog, &v, slot, cf, n, chosen, producing,
        );
        let granted = gx_view::chars::grants_at(v.chars, slot).1 != 0;
        if got == Printed::Absent
            && producing.is_none()
            && !granted
            && let super::super::Prog::Real(book) = &self.prog
            && let Some(one) = book.past_its_quotes(cf.0, cf.1, n)
        {
            return Printed::Activated(one);
        }
        if got == Printed::Absent
            && producing.is_none()
            && let Some(kept) = self.kept_by_a_copy(slot, cf)
        {
            return Printed::Past(kept);
        }
        match got {
            Printed::Activated(k) if producing.is_none() => {
                Printed::Activated(self.payable_way(slot, cf, n, k))
            }
            got => got,
        }
    }

    /// The `n`-th ability (from 0) that the object `by` gives the object `handle` (CR 113.10a).
    pub(super) fn given_ability(
        &mut self,
        (handle, by): (&str, &str),
        n: usize,
        producing: Option<u8>,
    ) -> super::super::Printed {
        use super::super::Printed;
        let (Ok(slot), Ok(giver)) = (self.slot_of(handle), self.slot_of(by)) else {
            return Printed::Missing;
        };
        let (slot, giver) = (slot as usize, giver as usize);
        let face = self.ability_face(slot);
        let Some(from) = self.ability_face(giver).map(|(card, _)| card) else {
            return Printed::Missing;
        };
        let chosen = gx_core::chosen::chosen_colour(&mut *self.g, slot);
        let v = self.d.view();
        super::super::oracle::printed::select_given_by(
            &self.prog,
            &v,
            (slot, face),
            (from, slot == giver),
            n,
            chosen,
            producing,
        )
    }

    /// The one activated ability a copy in `slot` has beyond those of the face `cf` it copies ("except it has this
    /// ability", CR 707.9a): a case names it by its number on the card the object is.
    fn kept_by_a_copy(&mut self, slot: usize, cf: (u16, u8)) -> Option<u8> {
        if self.g.regions().slots.get(slot)?.card == cf.0 {
            return None;
        }
        let v = self.d.view();
        let own = gx_view::act_sets::own_count(&self.prog, cf.0, cf.1);
        let has =
            |i: &u8| gx_view::act_sets::ability_at(&self.prog, &v, Some(cf), slot, *i).is_some();
        let mut more = (0..gx_view::act_sets::MAX_ABILITIES).filter(has);
        let first = more.nth(usize::from(own))?;
        more.next().is_none().then_some(first)
    }

    /// Of the abilities that printed line `n` of the face `cf` is, one for each cost it can have ("{3} or {B}"),
    /// the first that can be activated from `slot` now, else `k`.
    fn payable_way(&mut self, slot: usize, cf: (u16, u8), n: usize, k: u8) -> u8 {
        use super::super::oracle::PrintedLine;
        use gx_core::legal::{class, code};
        use gx_view::ce::part::Program as _;
        let super::super::Prog::Real(book) = &self.prog else {
            return k;
        };
        let Some(PrintedLine::Line(ways)) = book.printed_line(cf.0, cf.1, n) else {
            return k;
        };
        let ways: Vec<u8> = ways.filter_map(|i| u8::try_from(i).ok()).collect();
        let apart = |&i: &u8| self.prog.ability(cf.0, cf.1, i).is_some_and(|a| !a.mana);
        if ways.len() < 2 || !ways.iter().all(apart) {
            return k;
        }
        let at = |i: u8| gx_core::control::activate::operand(slot as u16, i);
        (ways.into_iter())
            .find(|&i| matches!(self.listed(code(class::ACTIVATE, at(i))), Ok(true)))
            .unwrap_or(k)
    }
}
