//! A payment once one of its mana abilities is activated and the cost of that ability is still to be
//! paid (CR 602.2b, 605.3a): the question of what is left, for each object the cost could take.
//! Design: docs/hld/05-cast-resolve.md, "The judge".

use core::cell::Cell;

use gx_prog::spell::GENERIC;
use gx_state::event::mana::{CELLS, TYPES};

use super::{Asked, Change, OBJS, Step, USES};
use crate::judge::{Answer, How, MANY, TAKES, Take, Use, Why, Yield};

/// Questions one choice of mana may take ([`Used::steps`]).
const ASKS: u32 = 32;

/// Engine point (wrong): the object an ability's cost takes stays available for the rest of the
/// payment.
fn forgets_object_in_hand() -> bool {
    gx_state::mutant::on("judge-forgets-the-object-in-hand")
}

/// The sets of objects that a cost could take, as bits: tapped, gone. Of sets that differ only in
/// objects that are alike, one.
struct Sets {
    sets: [(u32, u32); ASKS as usize],
    n: usize,
    /// There are more.
    more: bool,
}

/// A payment and one of its mana abilities, activated once.
pub(in crate::control) struct Used {
    /// The ability's mana is to come, its use counted against its limit.
    asked: Asked,
    /// The life its cost takes, and what its effect takes besides, at most.
    life: u32,
    lost: u32,
    sets: Sets,
    /// Its cost takes graveyard cards, which are not held here: a yes says nothing.
    partial: bool,
    /// Delve could take what it puts in the graveyard (CR 702.66a): only [`Self::lost`] is to be read.
    feeds: bool,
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
        // One that is off now is not activated: its source is kept ([`Self::kept`]), or life is missing.
        // Engine point (wrong): it is.
        let off = |u: &&Use| u.most == 0 && !gx_state::mutant::on("judge-kept-source-is-used");
        self.uses.get(at).filter(|u| !off(u))?;
        self.used_at(at).filter(|u| !u.feeds)
    }

    /// Whether mana ability `i` of the permanent in `slot` takes all the life its player has (CR 119.4,
    /// 704.5a), as far as the amount is known.
    pub(in crate::control) fn takes_all_life(&self, slot: u16, i: u8) -> bool {
        let u = self.row(slot, i).and_then(|at| self.uses.get(at));
        let hurts = |u: &Use| Some(u.hurts).filter(|&h| h != u16::MAX).unwrap_or(0);
        u.is_some_and(|u| {
            let takes = u32::from(u.life) + u32::from(hurts(u));
            takes != 0 && takes >= self.q.life
        })
    }

    /// [`Self::used`] of the ability in place `at`, also where delve alone could take what it puts in
    /// the graveyard ([`Used::feeds`]).
    pub(super) fn used_at(&self, at: usize) -> Option<Used> {
        let u = *self.uses.get(at)?;
        let mut asked = self.spent(at, &u)?;
        let bit = 1u32 << (u.obj & 31);
        // The life it could give is still to come, though its source is tapped (CR 120.3f).
        asked.due = u.gives;
        let me = (if u.tap { bit } else { 0 }, if u.leaves { bit } else { 0 });
        let yard = u.takes.iter().any(|t| t.n != 0 && t.how == How::Yard);
        let buries = u.leaves || u.takes.iter().any(|t| t.n != 0 && t.how != How::Tap);
        let feeds = buries && self.digs();
        if feeds && self.asks_for_cards() {
            return None;
        }
        let forgets = forgets_object_in_hand();
        let mut sets = Sets {
            sets: [(0, 0); ASKS as usize],
            n: 0,
            more: false,
        };
        let takes: &[Take] = if yard || forgets { &[] } else { &u.takes };
        self.fill_sets(takes, me, &mut sets);
        if sets.n == 0 {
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
        Some(Used {
            asked,
            life: if no_life { 0 } else { u.life.into() },
            lost: if no_loss { 0 } else { lost },
            sets,
            partial: yard && !forgets,
            feeds,
            asks: Cell::new(0),
        })
    }

    /// How many questions [`Used::lost`] asks for row `at` once `add` is added as mana to come,
    /// without cloning `self` (matches `self.first(one).map_or(1, |u| u.asks())`).
    pub(super) fn count_asks(&self, at: usize, add: Yield) -> u32 {
        if add.units() != 0 {
            let has_slot = self.k < OBJS || self.slots().contains(&u16::MAX);
            if !has_slot || self.n >= USES {
                return 1;
            }
        }
        let Some(&u) = self.uses.get(at) else {
            return 1;
        };
        if at >= self.limits.len() {
            return 1;
        }
        let yard = u.takes.iter().any(|t| t.n != 0 && t.how == How::Yard);
        let buries = u.leaves || u.takes.iter().any(|t| t.n != 0 && t.how != How::Tap);
        if buries && self.digs() && self.asks_for_cards() {
            return 1;
        }
        let forgets = forgets_object_in_hand();
        let takes: &[Take] = if yard || forgets { &[] } else { &u.takes };
        if takes.iter().all(|t| t.n == 0) {
            return 1;
        }
        let bit = 1u32 << (u.obj & 31);
        let me = (if u.tap { bit } else { 0 }, if u.leaves { bit } else { 0 });
        let mut sets = Sets {
            sets: [(0, 0); ASKS as usize],
            n: 0,
            more: false,
        };
        self.fill_sets(takes, me, &mut sets);
        if sets.n == 0 { 1 } else { sets.n as u32 }
    }

    /// Fills `out` with the distinct ways to pay `takes` starting from `me`.
    fn fill_sets(&self, takes: &[Take], me: (u32, u32), out: &mut Sets) {
        if takes.iter().all(|t| t.n == 0) {
            if let Some(x) = out.sets.get_mut(out.n) {
                (*x, out.n) = (me, out.n + 1);
            }
            return;
        }
        let cand = takes
            .iter()
            .filter(|t| t.n != 0)
            .fold(0u32, |m, t| m | t.from);
        if cand == 0 {
            return;
        }
        let alike = self.alike_table(cand);
        self.fill(takes, (0, 0), me, &alike, out);
    }

    /// Adds to `out` the ways to take what `takes` ask for, once `did` is tapped and gone: of the
    /// first of them `got` are taken already, all of them objects before `from`.
    fn fill(
        &self,
        takes: &[Take],
        (got, from): (u8, u8),
        did: (u32, u32),
        alike: &[u32; OBJS],
        out: &mut Sets,
    ) {
        let Some((t, rest)) = takes.split_first() else {
            match out.sets.get_mut(out.n) {
                Some(x) => (*x, out.n) = (did, out.n + 1),
                None => out.more = true,
            }
            return;
        };
        // Engine point (wrong): of several objects only the first is given.
        let one = got > 0 && gx_state::mutant::on("judge-gives-one-object-of-several");
        if got >= t.n || one {
            return self.fill(rest, (0, 0), did, alike, out);
        }
        let open = self.open_mask(t, did);
        let mut iter = if from < OBJS as u8 {
            open & (!0u32 << from)
        } else {
            0
        };
        while iter != 0 {
            if out.more {
                return;
            }
            let o = iter.trailing_zeros() as u8;
            iter &= iter - 1;
            let before = open & ((1u32 << o) - 1);
            let same_tap = if did.0 >> o & 1 != 0 { did.0 } else { !did.0 };
            let eq = alike.get(usize::from(o)).copied().unwrap_or(0);
            // An object like it that is left out before: that set has been.
            if before & eq & same_tap != 0 {
                continue;
            }
            let bit = 1u32 << (o & 31);
            let next_did = match t.how {
                How::Tap => (did.0 | bit, did.1),
                _ => (did.0, did.1 | bit),
            };
            self.fill(takes, (got + 1, o + 1), next_did, alike, out);
        }
    }

    /// Precomputes `alike[o]` for every object in `cand`: bit `p` is set iff `self.alike(o, p)`.
    fn alike_table(&self, cand: u32) -> [u32; OBJS] {
        let mut table = [0u32; OBJS];
        let ignore_dups = gx_state::mutant::on("pay-window-source-is-like-any-other");
        let mut multi = 0u32;
        if !ignore_dups {
            let slots = self.slots();
            for (i, &si) in slots.iter().enumerate() {
                if slots.iter().enumerate().any(|(j, &sj)| j != i && sj == si) {
                    multi |= 1u32 << (i & 31);
                }
            }
        }
        let mut has_use = 0u32;
        let uses = self.uses.get(..self.n).unwrap_or(&[]);
        for u in uses {
            has_use |= 1u32 << (u.obj & 31);
        }
        let in_slots = if ignore_dups {
            u32::MAX
        } else if self.k == 0 {
            0
        } else {
            u32::MAX >> (OBJS - self.k.min(OBJS))
        };
        let eligible = cand & in_slots & !multi & !has_use;
        let mut rem = eligible;
        while rem != 0 {
            let o = rem.trailing_zeros() as usize;
            rem &= rem - 1;
            let mut rest = rem;
            while rest != 0 {
                let p = rest.trailing_zeros() as usize;
                rest &= rest - 1;
                if self.alike_masks_eq(o as u8, p as u8, uses) {
                    if let Some(m) = table.get_mut(o) {
                        *m |= 1u32 << p;
                    }
                    if let Some(m) = table.get_mut(p) {
                        *m |= 1u32 << o;
                    }
                }
            }
        }
        table
    }

    /// Whether `o` and `p` (already verified to have no uses and no duplicate slots) appear in the
    /// same state masks and cost-take sets.
    fn alike_masks_eq(&self, o: u8, p: u8, uses: &[Use]) -> bool {
        let two = |set: u32| set >> (o & 31) & 1 == set >> (p & 31) & 1;
        let rest = [
            self.q.tapped,
            self.q.gone,
            self.q.yard,
            self.q.delve,
            self.strays,
        ];
        // One that gives others an ability is not like one that gives none (CR 611.3b).
        let gives = |u: &Use| u.giver() & (1 << (o & 31) | 1 << (p & 31)) != 0;
        rest.into_iter().all(two)
            && !(self.q.given && uses.iter().any(gives))
            && self.own.iter().take(self.m).all(|t| two(t.from))
            && uses.iter().all(|u| {
                let sets: [bool; TAKES] = u.takes.map(|t| t.n == 0 || two(t.from));
                sets.iter().all(|&b| b)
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
    pub(super) fn spent(&self, at: usize, u: &Use) -> Option<Self> {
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
    pub(super) fn digs(&self) -> bool {
        self.q.delves || self.asks_for_cards()
    }

    /// Whether a cost still to pay, not delve, takes cards from the graveyard.
    pub(super) fn asks_for_cards(&self) -> bool {
        let digs = |t: &Take| t.n != 0 && t.how == How::Yard;
        self.unfed
            || self.own.iter().any(digs)
            || self
                .uses
                .iter()
                .take(self.n)
                .any(|u| u.takes.iter().any(digs))
    }

    /// The objects that `t` can take once `me` is tapped and gone, as a bitmask.
    #[inline]
    fn open_mask(&self, t: &Take, me: (u32, u32)) -> u32 {
        let out = self.q.gone
            | me.1
            | if t.how == How::Tap {
                self.q.tapped | me.0
            } else {
                0
            };
        t.from & !out
    }
}

/// Expands `gone` to every object index in `slots` sharing a slot with one in `gone`.
fn expand_gone(slots: &[u16], gone: u32) -> u32 {
    let mut expanded = gone;
    let mut m = gone;
    while m != 0 {
        let i = m.trailing_zeros() as usize;
        m &= m - 1;
        let Some(&slot) = slots.get(i) else {
            continue;
        };
        for (j, &s) in slots.iter().enumerate() {
            if s == slot {
                expanded |= 1u32 << (j & 31);
            }
        }
    }
    expanded
}

impl Used {
    pub(super) const fn feeds(&self) -> bool {
        self.feeds
    }

    /// Whether the payment surely can't be finished, whichever objects the ability's cost takes. What
    /// it loses besides is left out: a shield can prevent it (CR 615.1a), so a no has to stand without.
    /// So is one generic for each card it puts in the graveyard where delve could take it.
    pub(super) fn lost(&self) -> bool {
        let lost = |&(tapped, gone): &(u32, u32)| {
            let mut total = self.asked.q.total;
            // Engine point (wrong): what it puts there pays nothing.
            if self.feeds && !gx_state::mutant::on("pay-window-given-up-card-pays-nothing") {
                let cards = gone.count_ones() as u8;
                total[GENERIC] = total[GENERIC].saturating_sub(cards);
            }
            let after = Change {
                total: Some(total),
                life: self.life,
                tapped,
                // A source given up now has no ability begun, so none of its copies works on
                // ([`Asked::outlast`]).
                gone: expand_gone(self.asked.slots(), gone),
                ..Change::default()
            };
            self.asked.says(&after) == Answer::No
        };
        !self.sets.more && self.sets.sets.iter().take(self.sets.n).all(lost)
    }

    /// [`Asked::to_do`] once the mana for the ability's cost is `take`, with the first objects to
    /// give for it after which the payment can be finished. Not known past [`ASKS`] questions.
    pub(in crate::control) fn steps(&self, take: &[u16; CELLS]) -> Result<u32, Answer> {
        let mut out = Err(Answer::No);
        for &set in self.sets.sets.iter().take(self.sets.n) {
            match self.given(take, set) {
                Ok(_) if self.partial => out = Err(Answer::Unknown(Why::Partial)),
                Ok(n) => return Ok(n),
                Err(Answer::No) => {}
                Err(a) => out = Err(a),
            }
        }
        if self.sets.more && out == Err(Answer::No) {
            return Err(Answer::Unknown(Why::Budget));
        }
        out
    }

    /// The same with one set, which is with its own object. What the ability loses is at most `lost` (a shield can
    /// prevent damage, CR 615.1a), so a no has to stand without it.
    fn given(&self, take: &[u16; CELLS], (tapped, gone): (u32, u32)) -> Result<u32, Answer> {
        let ask = |lost: u32| {
            if self.asks.get() >= ASKS {
                return Err(Answer::Unknown(Why::Budget));
            }
            self.asks.set(self.asks.get() + 1);
            self.asked.to_do(&Change {
                take: Some(take),
                life: self.life.saturating_add(lost),
                tapped,
                gone,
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
