//! `gx-core::control::question::packed::window::pick`: which objects the cost of a mana ability may take
//! while another cost is being paid (CR 601.2g, 602.2b, 605.3a, 118.3).
//!
//! The ability is under way: its mana cost, its `{T}` and the parts of its cost before this one are paid.
//! What is left of it is a row of its own, which is used first and once. The question for each object is
//! whether everything can be paid for in some way that begins with that row and takes the object.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "The way out".

use super::*;

/// Objects by slot, a bit each.
type Slots = [u32; SLOT_WORDS];

/// Of `cands`, the objects that part `part` of the cost of the mana ability `ab` in frame `f` can take
/// next with `done` taken: those after which the payment around it surely cannot be finished, and those of
/// which the search does not know. `None` where it is not asked: `f` stands in no payment, or what is left
/// of the ability is no row.
pub(in crate::control) fn dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (part, done): (u8, u16),
    cands: &Slots,
) -> Option<(Slots, Slots)> {
    around(cx, f).ok()??;
    let me = announced(cx, f).ok()?;
    let rest = Rest {
        slot: me.slot,
        ability: me.ability,
        part,
        done: u8::try_from(done).ok()?,
    };
    let w = Window::read_under(
        cx,
        f,
        Known {
            rest: Some(rest),
            ..Known::default()
        },
    )
    .ok()?;
    if w.b.rest == 0 {
        return None;
    }
    let (mut no, mut open) = ([0; SLOT_WORDS], [0; SLOT_WORDS]);
    for slot in (0..32 * SLOT_WORDS as u16).filter(|&s| hand::has(cands, s)) {
        match w.begins(cx, &me, slot) {
            Some(true) => {}
            Some(false) => hand::mark(&mut no, slot),
            None => hand::mark(&mut open, slot),
        }
    }
    Some((no, open))
}

impl Window {
    /// Whether everything can be paid for in a way that begins with what is left of the ability under way
    /// and takes the object in `slot` for it; `None` where the search does not know, or no row takes it.
    /// Where the records leave a step open the rules code makes the rest of the ability.
    fn begins<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        me: &Under,
        slot: u16,
    ) -> Option<bool> {
        let (b, x) = (&self.b, bit(place(&self.b.seat, slot)?));
        let mut mine = b.seat.rows().iter().enumerate();
        if !mine.any(|(k, r)| b.rest >> k & 1 != 0 && b.seat.can_pick(r, &b.state) & x != 0) {
            return None;
        }
        let first = First {
            rows: b.rest,
            with: x,
        };
        let mut told = self.ask_records(b, Some(first));
        // Engine point (wrong): what else ends as the object leaves is not looked at.
        let alone = gx_state::mutant::on("mana-pick-asks-the-records-alone");
        if told == Answer::Limit(Why::Open)
            && !alone
            && cx.top().is_some_and(|top| top.at == self.f.at)
        {
            let rec = Rec::rest(me.slot, me.ability, slot);
            told = ask_after(cx, (self.seat, self.of), b, rec, self.way_out()).ok()?;
        }
        match told {
            Answer::Yes => Some(true),
            Answer::No => Some(false),
            Answer::Limit(_) => None,
        }
    }
}
