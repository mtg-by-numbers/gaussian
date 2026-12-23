//! A payment once one of its mana abilities is activated and the cost of that ability is still to be
//! paid (CR 602.2b, 605.3a): the question of what is left, for each object the cost could take.
//! Design: docs/hld/05-cast-resolve.md, "The judge".

use core::cell::Cell;

use gx_state::event::mana::{CELLS, TYPES};

use super::{Asked, Change, OBJS, Step};
use crate::judge::{Answer, How, MANY, TAKES, Take, Use, Why};

/// Questions one choice of mana may take ([`Used::steps`]).
const ASKS: u32 = 32;

/// A payment and one of its mana abilities, activated once.
pub(in crate::control) struct Used {
    /// The ability's mana is to come, its use counted against its limit.
    asked: Asked,
    /// The life its cost takes, and what its effect takes besides, at most.
    life: u32,
    lost: u32,
    /// Its own object, as bits: tapped, gone.
    me: (u32, u32),
    /// The objects its cost could take, one of each kind, and what it does to one.
    objs: [u8; OBJS],
    n: usize,
    takes: Option<How>,
    /// Its cost takes more than is held here: a yes says nothing.
    partial: bool,
    asks: Cell<u32>,
}

impl Asked {
    /// How many mana abilities are still to be activated to pay after `c`, without those of no
    /// permanent (mana to come); else the answer that is no yes.
    pub fn to_do(&self, c: &Change<'_>) -> Result<u32, Answer> {
        let way = self.way(c)?;
        let named = |s: &&Step| {
            let u = self.uses.get(usize::from(s.by));
            u.and_then(|u| self.objs.get(usize::from(u.obj))) != Some(&u16::MAX)
        };
        let steps = way.plan().steps().iter().filter(named);
        Ok(steps.map(|s| u32::from(s.times)).sum())
    }

    /// The payment after ability `i` of the permanent in `slot` is activated: this question holds
    /// the ability, and its mana as mana to come. `None` where it is not to be asked: the question
    /// does not hold the ability, a cost could take the card it puts in the graveyard, or nothing
    /// is left for its cost to take.
    pub(in crate::control) fn used(&self, slot: u16, i: u8) -> Option<Used> {
        let at = self.row(slot, i)?;
        let u = *self.uses.get(at)?;
        let asked = self.spent(at, &u)?;
        let bit = 1u32 << (u.obj & 31);
        let me = (if u.tap { bit } else { 0 }, if u.leaves { bit } else { 0 });
        let mut parts = u.takes.iter().filter(|t| t.n != 0);
        let (first, more) = (parts.next(), parts.next().is_some());
        let single = first.filter(|t| t.n == 1 && !more && t.how != How::Yard);
        let buries = u.leaves || u.takes.iter().any(|t| t.n != 0 && t.how != How::Tap);
        if buries && self.digs() {
            return None;
        }
        let (mut objs, mut n) = ([0u8; OBJS], 0);
        for o in single.into_iter().flat_map(|t| self.open(t, me)) {
            let kept = objs.get(..n).unwrap_or(&[]);
            if !kept.iter().any(|&p| self.alike(o, p))
                && let Some(x) = objs.get_mut(n)
            {
                (*x, n) = (o, n + 1);
            }
        }
        if single.is_some() && n == 0 {
            return None;
        }
        // A loss needs no life to be there (CR 119.3), unless the play still owes some.
        let left = self.q.life.saturating_sub(u32::from(u.life));
        let lost = u32::from(u.hurts);
        let lost = if self.owes { lost } else { lost.min(left) };
        // Engine points (wrong): the life, or the object, that the ability's own cost takes is there
        // for the rest of the payment (CR 119.4, 602.2b); so is the life that it loses.
        let no_life = gx_state::mutant::on("judge-forgets-the-life-in-hand");
        let no_loss = gx_state::mutant::on("judge-forgets-the-loss-in-hand");
        let forgets = gx_state::mutant::on("judge-forgets-the-object-in-hand");
        Some(Used {
            asked,
            life: if no_life { 0 } else { u.life.into() },
            lost: if no_loss { 0 } else { lost },
            me,
            objs,
            n: if forgets { 0 } else { n },
            takes: single.map(|t| t.how).filter(|_| !forgets),
            partial: !forgets && first.is_some() && single.is_none(),
            asks: Cell::new(0),
        })
    }

    /// The row of ability `i` of the permanent in `slot`.
    fn row(&self, slot: u16, i: u8) -> Option<usize> {
        let mut held = self.uses.iter().zip(&self.rows).take(self.n);
        held.position(|(u, by): (&Use, &[u8; TYPES])| {
            self.objs.get(usize::from(u.obj)) == Some(&slot)
                && (u.tag == i || u.tag == MANY && by.contains(&i))
        })
    }

    /// The question with one use of `u`, the row `at`, spent.
    fn spent(&self, at: usize, u: &Use) -> Option<Self> {
        let mut asked = *self;
        // CR 602.5b: this use counts against the limit of every row that shares it. Engine point
        // (wrong): it does not.
        let limit = *self.limits.get(at)?;
        if limit != 0 && !gx_state::mutant::on("judge-forgets-the-use-in-hand") {
            let rows = asked.uses.iter_mut().zip(&self.limits).take(self.n);
            for (v, _) in rows.filter(|(v, l)| (v.obj, **l) == (u.obj, limit)) {
                v.most = v.most.saturating_sub(1);
            }
        }
        Some(asked)
    }

    /// Whether something still to pay takes cards from the graveyard (CR 702.66a).
    fn digs(&self) -> bool {
        let digs = |t: &Take| t.n != 0 && t.how == How::Yard;
        self.q.delves
            || self.unfed
            || self.own.iter().any(digs)
            || self
                .uses
                .iter()
                .take(self.n)
                .any(|u| u.takes.iter().any(digs))
    }

    /// The objects that `t` can take once `me` is tapped and gone.
    fn open(&self, t: &Take, me: (u32, u32)) -> impl Iterator<Item = u8> + use<> {
        let out = self.q.gone
            | me.1
            | if t.how == How::Tap {
                self.q.tapped | me.0
            } else {
                0
            };
        let from = t.from & !out;
        (0..OBJS as u8).filter(move |i| from >> i & 1 != 0)
    }

    /// Whether the question tells `o` and `p` apart in nothing: neither has a mana ability, and
    /// every cost could take both or neither.
    fn alike(&self, o: u8, p: u8) -> bool {
        let two = |set: u32| set >> (o & 31) & 1 == set >> (p & 31) & 1;
        let uses = self.uses.get(..self.n).unwrap_or(&[]);
        let own = self.own.iter().take(self.m).all(|t| two(t.from));
        let rest = [
            self.q.tapped,
            self.q.gone,
            self.q.yard,
            self.q.delve,
            self.strays,
        ];
        own && rest.into_iter().all(two)
            && uses.iter().all(|u| {
                let sets: [bool; TAKES] = u.takes.map(|t| t.n == 0 || two(t.from));
                u.obj != o && u.obj != p && sets.iter().all(|&b| b)
            })
    }
}

impl Used {
    /// [`Asked::to_do`] once the mana for the ability's cost is `take`, with the first object to
    /// give for it after which the payment can be finished. Not known past [`ASKS`] questions.
    pub(in crate::control) fn steps(&self, take: &[u16; CELLS]) -> Result<u32, Answer> {
        let mut out = Err(Answer::No);
        for k in 0..self.n.max(1) {
            match self.given(take, k) {
                Ok(_) if self.partial => out = Err(Answer::Unknown(Why::Partial)),
                Ok(n) => return Ok(n),
                Err(Answer::No) => {}
                Err(a) => out = Err(a),
            }
        }
        out
    }

    /// The same with the `k`th object. What the ability loses is at most `lost` (a shield can
    /// prevent damage, CR 615.1a), so a no has to stand without it.
    fn given(&self, take: &[u16; CELLS], k: usize) -> Result<u32, Answer> {
        let bit = self.objs.get(k).map_or(0, |&o| 1u32 << (o & 31));
        let (tapped, gone) = match self.takes {
            None => (0, 0),
            Some(How::Tap) => (bit, 0),
            Some(_) => (0, bit),
        };
        let ask = |lost: u32| {
            if self.asks.get() >= ASKS {
                return Err(Answer::Unknown(Why::Budget));
            }
            self.asks.set(self.asks.get() + 1);
            self.asked.to_do(&Change {
                take: Some(take),
                life: self.life.saturating_add(lost),
                tapped: self.me.0 | tapped,
                gone: self.me.1 | gone,
                ..Change::default()
            })
        };
        let said = ask(self.lost);
        if self.lost == 0 || said != Err(Answer::No) {
            return said;
        }
        match ask(0) {
            Err(Answer::No) => said,
            _ => Err(Answer::Unknown(Why::Hurt)),
        }
    }
}
