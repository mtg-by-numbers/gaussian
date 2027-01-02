//! What `hbot-v3` names when it is asked for a creature type or a colour.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | N1 | a creature type: the one most of the seat's creatures have | a card that asks mostly helps creatures of the type, and they are what it can help | 614.1c, 205.3m |
//! | N2 | a colour: likewise | likewise | 614.1c, 105.1 |
//! | N3 | between equals, and with no creature to go by, the first listed | nothing here draws | 117.3d |
//!
//! The seat's creatures are those it owns and knows in its hand, on the battlefield and in the
//! command zone. Its library is not read: a seat may not. A creature with every type counts for
//! none, since it adds the same to all. The types are the printed ones of what the creature is or
//! copies, or its own after an effect changed them (CR 613.1d); a token the facts table does not
//! hold counts only then.

use gx_compile::layout::types::CREATURE;
use gx_core::control::choose::kind;
use gx_core::legal::{arg_of, class, class_of};
use gx_encode::view::Place;
use gx_encode::{Pending, SeatView};
use gx_view::chars::ch_flag;

/// The different types counted; a seat with more leaves the last ones out.
const TYPES: usize = 64;

/// How many creatures have each of the numbers counted.
struct Tally {
    rows: [(u16, u16); TYPES],
    n: usize,
}

impl Tally {
    fn add(&mut self, id: u16) {
        let used = self.rows.get_mut(..self.n).unwrap_or_default();
        if let Some(row) = used.iter_mut().find(|r| r.0 == id) {
            row.1 += 1;
        } else if let Some(row) = self.rows.get_mut(self.n) {
            *row = (id, 1);
            self.n += 1;
        }
    }

    fn of(&self, id: u32) -> u16 {
        let used = self.rows.iter().take(self.n);
        used.filter(|r| u32::from(r.0) == id).map(|r| r.1).sum()
    }
}

/// N1 to N3; `None` for a decision that asks for neither.
pub(super) fn choose(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let colour = match v.posing_context(p).choose_kind & 0x0f {
        kind::TYPE => false,
        kind::COLOUR => true,
        _ => return None,
    };
    let mut tally = Tally {
        rows: [(0, 0); TYPES],
        n: 0,
    };
    for o in v.objects() {
        let known = matches!(o.place, Place::Hand | Place::Battlefield | Place::Command);
        if !known || o.owner != 0 || o.types & CREATURE == 0 {
            continue;
        }
        if colour {
            (0..5)
                .filter(|c| o.colours >> c & 1 != 0)
                .for_each(|c| tally.add(c));
        } else if let Some(x) = v.object_extra(o.at).filter(|x| !x.all_creature_types) {
            let changed = x.ch_flags & u16::from(ch_flag::SUBTYPES) != 0;
            let printed = p.facts.and_then(|f| f.get(x.copy_card, x.copy_face));
            let ids = match printed.filter(|_| !changed) {
                Some(f) => &f.subtypes[..],
                None => &x.subtypes[..],
            };
            ids.iter()
                .filter(|&&id| id != 0)
                .for_each(|&id| tally.add(id));
        }
    }
    let mut best: Option<(u16, usize)> = None;
    for (i, &c) in p.codes.iter().enumerate() {
        let n = tally.of(arg_of(c));
        if class_of(c) == class::CHOOSE && best.is_none_or(|(b, _)| n > b) {
            best = Some((n, i));
        }
    }
    best.map(|(_, i)| i)
}
