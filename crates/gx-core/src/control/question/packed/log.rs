//! `gx-core::control::question::packed::log`: the real steps of a payment, by what they are in the
//! game: slots, abilities, picks and types, whatever table the search found them on.
//!
//! The search names mana by kind and leaves types open. Here each plain unit gets its source, tapped
//! where the unit is needed, and a type that a later table settles is settled in the step that made
//! the unit. So the whole way can be made from its start at any time.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use super::*;
use crate::payment::search::{Ask, Move, Use as Spends};
use crate::payment::table::PLAIN;
use activate::rows::build;

/// Steps of a way, the plain sources among them.
const RECS: usize = 48;
/// Uses of mana of a way.
const PAYS: usize = 96;
/// Objects that one step picks.
const PICKED: usize = 8;

/// One mana ability used once.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Rec {
    pub slot: u16,
    /// The ability, or the first of those that differ in their type alone.
    pub ability: u8,
    /// Whether it is a source of plain mana: its abilities stand in no order then.
    pub plain: bool,
    /// The slots it picks, the first [`Self::n`].
    pub picks: [u16; PICKED],
    pub n: u8,
    /// The types its units can have, and how many units get each; any for the rest.
    pub mask: u8,
    pub types: [u8; mana::TYPES],
    /// The X it announces, if it has one.
    pub x: u8,
    /// How it answers what else it asks, for a step that the records do not hold.
    pub way: Option<u16>,
    /// Whether what it picks leaves, and its source does.
    pub goes: (bool, bool),
    /// Whether it can be begun, and be paid for once its source has left ([`Seat::begun`]).
    pub early: bool,
    /// Whether it is under way on the game's own frame, its mana cost paid: the rest of it is made.
    pub rest: bool,
}

impl Rec {
    /// One use of an ability that asks nothing.
    pub fn one(slot: u16, ability: u8) -> Self {
        Self {
            slot,
            ability,
            ..Self::default()
        }
    }

    /// The rest of an ability under way, which picks the object in `pick` next.
    pub fn rest(slot: u16, ability: u8, pick: u16) -> Self {
        let mut one = Self::one(slot, ability);
        (one.picks[0], one.n, one.rest) = (pick, 1, true);
        one
    }

    /// Whether the object in `slot` leaves for it.
    fn takes(&self, slot: u16) -> bool {
        let picks = self.picks.iter().take(self.n.into());
        self.goes.1 && self.slot == slot || self.goes.0 && picks.into_iter().any(|&p| p == slot)
    }
}

/// Units of a step whose type may still be chosen, or that nothing has used yet.
#[derive(Clone, Copy, Debug, Default)]
struct Rest {
    rec: u8,
    key: u16,
    mask: u8,
    n: u8,
    /// Of a plain source: they are named by their kind.
    plain: bool,
}

/// The steps from the start of the question on, and the mana that pays for each.
#[derive(Clone, Copy)]
pub(super) struct Log {
    rec: [Rec; RECS],
    n: u8,
    /// Which step it pays for, or [`Self::PLAY`], and the units as a mana word.
    pay: [(u8, u32); PAYS],
    m: u8,
    rest: [Rest; PLAIN],
    rests: u8,
    /// The objects whose abilities were left out of the table in force ([`loss::Terms`]).
    pub out: [u32; SLOT_WORDS],
    /// The kinds of plain mana of the table in force that are sources; those after them are
    /// [`Self::rest`].
    pub base: u8,
}

impl core::fmt::Debug for Log {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        for (r, i) in self.recs().iter().zip(0..) {
            let picks = r.picks.get(..usize::from(r.n)).unwrap_or(&[]);
            write!(f, "[slot {}", r.slot)?;
            match r.plain {
                true => write!(f, " plain")?,
                false => write!(f, " ability {}", r.ability)?,
            }
            write!(
                f,
                " picks {picks:?} types {:?} way {:?} paid",
                r.types, r.way
            )?;
            self.pays(i).try_for_each(|w| write!(f, " {w:x}"))?;
            write!(f, "]")?;
        }
        write!(f, " then")?;
        self.pays(Self::PLAY).try_for_each(|w| write!(f, " {w:x}"))
    }
}

impl Log {
    pub const NONE: Self = Self {
        rec: [Rec {
            slot: 0,
            ability: 0,
            plain: false,
            picks: [0; PICKED],
            n: 0,
            mask: 0,
            types: [0; mana::TYPES],
            x: 0,
            way: None,
            goes: (false, false),
            early: false,
            rest: false,
        }; RECS],
        n: 0,
        pay: [(0, 0); PAYS],
        m: 0,
        rest: [Rest {
            rec: 0,
            key: 0,
            mask: 0,
            n: 0,
            plain: false,
        }; PLAIN],
        rests: 0,
        out: [0; SLOT_WORDS],
        base: u8::MAX,
    };

    /// The step that a use of mana for the play itself is noted with.
    pub const PLAY: u8 = u8::MAX;

    /// The steps.
    pub fn recs(&self) -> &[Rec] {
        self.rec.get(..usize::from(self.n)).unwrap_or(&[])
    }

    /// The last step before `to` that has to be begun before step `i` is made, `i` itself if there is
    /// none: a step from `i` on gives up its source, or the source of one between them.
    pub fn outer(&self, i: usize, to: usize) -> usize {
        let (mut last, mut k) = (i, i);
        while k <= last {
            let after = self.recs().iter().enumerate().take(to).skip(last + 1);
            let needs = |r: &Rec| self.recs().get(k).is_some_and(|k| k.takes(r.slot));
            last = after
                .rev()
                .find(|(_, r)| r.early && needs(r))
                .map_or(last, |(j, _)| j);
            k += 1;
        }
        last
    }

    /// The mana that pays for step `i`.
    pub fn pays(&self, i: u8) -> impl Iterator<Item = u32> + Clone + '_ {
        let mine = self.pay.iter().take(self.m.into());
        mine.filter(move |p| p.0 == i).map(|p| p.1)
    }

    /// Adds `steps` of the table of `from` and what `uses` pays for them, and for the play after them
    /// if they are the last; the last step answers in the `way`-th way. `None` when it does not fit, or
    /// a plain source is not found.
    pub fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        from: &Ask,
        (steps, uses): (&[Move], &[Spends]),
        way: Option<u16>,
    ) -> Result<Option<()>, StepError> {
        let first = self.n;
        for (i, m) in steps.iter().enumerate() {
            let mine = uses.iter().filter(|u| usize::from(u.at) == i);
            if self.fund(cx, (from, first), mine.clone())?.is_none() {
                return Ok(None);
            }
            let last = i + 1 == steps.len();
            if last && self.floats(cx, (from, first), uses)?.is_none() {
                return Ok(None);
            }
            // Every plain source has its place now, so the next one is the step's.
            if self.paid(self.n, mine).is_none() {
                return Ok(None);
            }
            if self.step(from.seat, m, way.filter(|_| last)).is_none() {
                return Ok(None);
            }
        }
        let rest = uses.iter().filter(|u| usize::from(u.at) == steps.len());
        if self.fund(cx, (from, first), rest.clone())?.is_none() {
            return Ok(None);
        }
        Ok(self.paid(Self::PLAY, rest))
    }

    /// Notes what pays for step `at`, or for the play.
    fn paid<'u>(&mut self, at: u8, uses: impl Iterator<Item = &'u Spends>) -> Option<()> {
        for u in uses {
            *self.pay.get_mut(usize::from(self.m))? = (at, u.word);
            self.m += 1;
        }
        Some(())
    }

    /// Notes one step.
    fn step(&mut self, t: &Seat, m: &Move, way: Option<u16>) -> Option<()> {
        let r = t.row.get(usize::from(m.row))?;
        let y = t.adds(r).copied().unwrap_or_default();
        let mask = y.mask & !how::BITS;
        let slot = |x: usize| t.slots.get(x).copied();
        let mut rec = Rec {
            slot: slot(r.obj.into())?,
            ability: r.ability,
            mask,
            types: m.types,
            x: r.uses,
            way,
            goes: (
                !matches!(r.picked(), Goes::Stays),
                !matches!(r.own(), Goes::Stays),
            ),
            early: t.begun(r),
            ..Rec::default()
        };
        for x in (0..OBJS).filter(|x| m.picks >> x & 1 != 0) {
            *rec.picks.get_mut(usize::from(rec.n))? = slot(x)?;
            rec.n += 1;
        }
        let left = y.n.saturating_sub(m.types.iter().sum());
        if left != 0 {
            self.rests((y.key, mask, left), false)?;
        }
        self.push(rec)
    }

    pub fn push(&mut self, rec: Rec) -> Option<()> {
        *self.rec.get_mut(usize::from(self.n))? = rec;
        self.n += 1;
        Some(())
    }

    /// Notes units of the next step that nothing has used yet.
    pub fn rests(&mut self, (key, mask, n): (u16, u8, u8), plain: bool) -> Option<()> {
        *self.rest.get_mut(usize::from(self.rests))? = Rest {
            rec: self.n,
            key,
            mask,
            n,
            plain,
        };
        self.rests += 1;
        Some(())
    }

    /// Taps the plain sources for the next step, or for the play, and settles the types that it uses.
    fn fund<'u, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (from, first): (&Ask, u8),
        uses: impl Iterator<Item = &'u Spends>,
    ) -> Result<Option<()>, StepError> {
        for u in uses {
            let Some(i) = u.from.checked_sub(1) else {
                continue;
            };
            let (key, mut need) = (mana::key_of(u.word), mana::count(u.word) as u8);
            let ty = usize::from(mana::ty(key));
            while need != 0 {
                let kind = from.play.plain.get(usize::from(i)).copied();
                let Some(p) = kind else { return Ok(None) };
                let rests = self.rest.iter_mut().take(self.rests.into()).enumerate();
                let found = match i.checked_sub(self.base) {
                    Some(j) => rests.map(|r| r.1).nth(j.into()).filter(|r| r.n != 0),
                    None => rests
                        .map(|r| r.1)
                        .find(|r| r.plain && r.n != 0 && (r.key, r.mask) == (p.key, p.mask)),
                };
                let Some(r) = found else {
                    if i >= self.base
                        || self.tap(cx, (from.seat, first), (p.key, p.mask))?.is_none()
                    {
                        return Ok(None);
                    }
                    continue;
                };
                let n = need.min(r.n);
                (need, r.n) = (need - n, r.n - n);
                let types = self.rec.get_mut(usize::from(r.rec)).map(|r| &mut r.types);
                if r.mask.count_ones() > 1
                    && let Some(t) = types.and_then(|t| t.get_mut(ty))
                {
                    *t += n;
                }
            }
        }
        Ok(Some(()))
    }

    /// Makes the plain mana that the next step would take away and that nothing uses yet.
    fn floats<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (from, first): (&Ask, u8),
        uses: &[Spends],
    ) -> Result<Option<()>, StepError> {
        for u in uses.iter().filter(|u| u.at == Spends::FLOAT) {
            let i = u.from.wrapping_sub(1);
            let Some(p) = from.play.plain.get(usize::from(i)) else {
                return Ok(None);
            };
            if i >= self.base {
                // It is in the pool already.
                continue;
            }
            let of = (p.key, p.mask);
            let there = |log: &Self| {
                let rests = log.rest.iter().take(log.rests.into());
                let mine = rests.filter(|r| r.plain && (r.key, r.mask) == of);
                mine.map(|r| u16::from(r.n)).sum::<u16>()
            };
            while there(self) < mana::count(u.word) {
                if self.tap(cx, (from.seat, first), of)?.is_none() {
                    return Ok(None);
                }
            }
        }
        Ok(Some(()))
    }

    /// Taps a source of plain mana of the kind `of` that the table does not hold and no step since
    /// `first` has used.
    fn tap<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (t, first): (&Seat, u8),
        of: (u16, u8),
    ) -> Result<Option<()>, StepError> {
        let mut found = None;
        // What a trigger adds to it is in the rows alone (CR 106.12a, 605.4a).
        let (heard, mut rows) = (activate::heard_for_mana(cx)?, Built::NONE);
        if heard {
            build(cx, t.seat, true, &mut rows)?;
        }
        let used = |log: &Self, slot| {
            let mut since = log.recs().iter().skip(first.into());
            since.any(|r| r.slot == slot)
        };
        activate::each(cx, t.seat, true, |cx, slot| {
            let r = cx.g.regions();
            let status = r
                .slots
                .get(usize::from(slot))
                .map_or(u16::MAX, |s| s.status);
            let up = status & (status::TAPPED | status::PHASED_OUT) == 0;
            // One without rows is only in the table for the play.
            let mine = |x| t.rows().iter().any(|r| r.obj == x);
            let tabled = place(t, slot).is_some_and(mine) || hand::has(&self.out, slot);
            if !up || tabled || used(self, slot) {
                return Ok(true);
            }
            let units = if heard {
                all_of(&rows, slot)
            } else {
                plain(cx, t.seat, slot)?
            };
            let such = units.iter().any(|u| (u.0, u.1) == of && u.2 != 0);
            found = such.then_some((slot, units));
            Ok(!such)
        })?;
        let Some((slot, units)) = found else {
            return Ok(None);
        };
        for &u in units.iter().filter(|u| u.2 != 0) {
            if self.rests(u, true).is_none() {
                return Ok(None);
            }
        }
        Ok(self.push(Rec {
            slot,
            plain: true,
            mask: units.iter().fold(0, |m, u| m | u.1),
            ..Rec::default()
        }))
    }

    /// Puts the units whose type is still open beside the plain mana of `b`, the board after the last
    /// step, which has them in its pool as the first type each can have.
    pub fn seal(&mut self, b: &mut Board) -> Option<()> {
        let mut kept = [Rest::default(); PLAIN];
        let mut n = 0;
        let open = |r: &&Rest| r.n != 0 && r.mask.count_ones() > 1;
        for r in self.rest.iter().take(self.rests.into()).filter(open) {
            let key = r.key | (r.mask.trailing_zeros() as u16) << 8;
            let cell = |c: &&mut u32| mana::count(**c) != 0 && mana::key_of(**c) == key;
            let c = b.state.pool.iter_mut().find(cell)?;
            let left = mana::count(*c).checked_sub(r.n.into())?;
            *c = if left == 0 {
                0
            } else {
                u32::from(key) | u32::from(left) << 16
            };
            let at = b.plain.get_mut(usize::from(b.plains) + n)?;
            *at = crate::payment::table::Plain {
                key: r.key,
                mask: r.mask,
                n: r.n,
            };
            *kept.get_mut(n)? = Rest { plain: false, ..*r };
            n += 1;
        }
        self.base = b.plains;
        b.plains += n as u8;
        (self.rest, self.rests) = (kept, n as u8);
        Some(())
    }

    /// The first question's plain mana: all of it has sources.
    pub fn start(b: &Board, out: [u32; SLOT_WORDS]) -> Self {
        Self {
            out,
            base: b.plains,
            ..Self::NONE
        }
    }
}

/// Units of mana: their key without its type, the types each can have, how many.
pub(super) type Units = (u16, u8, u8);

/// Puts what one more ability of a source adds beside `out`, what those before it do: they differ in
/// their type alone.
pub(super) fn put(out: &mut [Units; 3], (words, key, mask, n): ([u32; 2], u16, u8, u8)) {
    let word = |w: u32| {
        let k = mana::key_of(w);
        let bare = mana::key(mana::class(k), 0, mana::attr(k));
        (bare, crate::mana::type_mask(k), mana::count(w) as u8)
    };
    // One word alone is a choice of one type: another ability of the source may have the next.
    let units = match (words, n) {
        ([w, 0], 0) => [(0, 0, 0), (0, 0, 0), word(w)],
        ([a, b], _) => [word(a), word(b), (key, mask & !how::BITS, n)],
    };
    for (o, u) in out.iter_mut().zip(units) {
        if u.2 != 0 {
            *o = (u.0, o.1 | u.1, u.2);
        }
    }
}

/// What the source of plain mana in `slot` adds by its rows in `b`; nothing if they don't tell.
fn all_of(b: &Built, slot: u16) -> [Units; 3] {
    let mut out = [(0, 0, 0); 3];
    let at = place(&b.t, slot);
    for r in b.t.rows().iter().filter(|r| Some(r.obj) == at) {
        match b.t.adds(r) {
            Some(y) if !r.has(flag::OPEN) => put(&mut out, (y.words, y.key, y.mask, y.n)),
            _ => return [(0, 0, 0); 3],
        }
    }
    out
}

/// What the source of plain mana in `slot` adds when it is tapped, where no trigger adds to it.
pub(super) fn plain<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<[Units; 3], StepError> {
    let mut out = [(0, 0, 0); 3];
    let mut want = activate::mana_mask(cx, slot)?;
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let ab = activate::ability_of(cx.g, &*cx.d, cx.env.derive.prog, slot, i);
        let Some(ab) = ab else { continue };
        if !activate::try_ready(cx, seat, slot, &ab, true)? {
            continue;
        }
        let Some(y) = activate::question::adds(cx, (seat, slot), i, true)? else {
            return Ok([(0, 0, 0); 3]);
        };
        put(&mut out, (y.words, y.key, y.mask, y.n));
    }
    Ok(out)
}
