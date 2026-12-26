//! `gx-core::payment::search::divide`: a cost that is paid from two zones.
//!
//! Craft exiles so many permanents or cards of the graveyard, some of each if need be (CR 702.167a). A
//! forage exiles three cards or gives up one permanent (CR 701.61a). Such a cost is two parts of the
//! play ([`Split`]), and the question is asked once for each way to divide it between them: a yes to any
//! is a yes, and only a no to all is a no. Cards of the graveyard are asked for first: they cost least.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::{Answer, Ask, Told};
use crate::payment::table::{OWN, Own, Play, Split};

impl<'a> Play<'a> {
    /// The play whose divided cost takes `n` permanents; `own` is room for its parts.
    pub(super) fn divided<'b>(&self, n: u8, own: &'b mut [Own; OWN]) -> Play<'b>
    where
        'a: 'b,
    {
        let Some(s) = self.split else {
            return *self;
        };
        own.iter_mut().zip(self.own).for_each(|(to, p)| *to = *p);
        if let Some([field, yard]) = own.get_mut(usize::from(s.at)..usize::from(s.at) + 2) {
            yard.n = match s.either && n != 0 {
                true => 0,
                false => yard.n.saturating_sub(n),
            };
            field.n = n;
        }
        Play {
            own: own.get(..self.own.len()).unwrap_or(&[]),
            split: Some(Split {
                field: Some(n),
                ..s
            }),
            ..*self
        }
    }
}

/// What `one` says of `ask`, with its cost divided in every way there is until one is a yes.
pub(super) fn each(ask: &Ask, mut one: impl FnMut(&Ask) -> Told) -> Told {
    let whole = |s: &Split| s.field.is_none() && ask.play.own.len() <= OWN;
    let Some(s) = ask.play.split.filter(whole) else {
        return one(ask);
    };
    let field = ask.play.own.get(usize::from(s.at));
    let most = field.map_or(0, |p| {
        // No permanent comes while a cost is paid: what is not there now cannot pay.
        let there = (p.set & ask.state.there(p.from)).count_ones();
        p.n.min(u8::try_from(there).unwrap_or(u8::MAX))
    });
    let mut said = Told {
        answer: Answer::No,
        positions: 0,
    };
    for n in 0..=most {
        let mut own = [Own::default(); OWN];
        let play = ask.play.divided(n, &mut own);
        let told = one(&Ask {
            play: &play,
            ..*ask
        });
        said.positions = said.positions.saturating_add(told.positions);
        match told.answer {
            Answer::Yes => {
                said.answer = Answer::Yes;
                break;
            }
            Answer::No => {}
            limit => said.answer = limit,
        }
    }
    said
}
