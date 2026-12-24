//! `gx-core::control::cast::costmods::eased`: a permanent that makes a spell cost less for a
//! target it has (`flag::TARGETING` without `flag::INCREASE`) before that target is chosen
//! (CR 601.2c, 601.2f, 601.2h; #7217).
//!
//! The total is locked after the targets are chosen, so a cast is legal when some choice of its
//! targets gives a total that can be paid. Until they are chosen the modifier has nothing to
//! read: whoever prices the cast earlier asks here what its targets could make of it.
//!
//! - [`ahead`]: the most the targets still to be chosen can take off, for the choices a cast
//!   makes before them (X, the way to pay a symbol).
//!
//! The walk over the targets leaves out what cannot do better than a way it has. It looks at most
//! at [`LOOKS`] objects and keeps at most [`WAYS`] ways; past either the targets count as if they
//! took all off that some could, so that nothing payable is hidden. A word whose number of targets
//! is chosen first is not read, as if it took nothing off.
//!
//! Cost: one bit of the collected modifiers and the spell's own records, once for what a cast
//! announces; nothing at a priority decision.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#target-dependent-costs).

use core::ops::Range;

use gx_prog::filter::{MAX_TARGET_REFS, needs};
use gx_prog::spell::{Pips, Spell, Target};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::derive::ViewId;

use super::super::announce::{kicks_of, mode_of};
use super::super::candidates::feasible::{joint, x as feasible_x};
use super::super::candidates::{candidates_with, named_slots, upto};
use super::super::modes::target_range;
use super::super::origin::inactive_alt_mask_for;
use super::super::origin::target_match::{Records, passes, records};
use super::super::{FLAGS, MAX_MODES, SLOT_BASE, flag};
use super::targeting::{Gain, Hits, mana};
use super::taxed::Set;
use super::{Active, MAX_ACTIVE};
use crate::control::activate::{SLOT_WORDS, bits};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// The most objects looked at in one walk, one more for each place.
const LOOKS: u32 = 1536;

/// The most different ways the targets change the cost that are kept.
const WAYS: usize = 8;

/// One way the targets change the cost: how often each modifier applies, which of the spell's own
/// reductions by its target hold (a bit each), and the X at which its targets are legal, a bit
/// each (CR 107.3a, 601.2c).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Way {
    hits: Hits,
    own: u8,
    x: u64,
}

impl Way {
    /// Whether `w` changes the cost alike, whatever the X its targets are legal at.
    fn like(&self, w: &Self) -> bool {
        self.hits == w.hits && self.own == w.own
    }
}

/// The different ways found, each with every X at which some targets change the cost so.
struct Ways {
    found: [Option<Way>; WAYS],
    gains: [Gain; MAX_ACTIVE],
}

impl Ways {
    /// Whether `f` takes as much off as `w` and adds no more, at each X of `w`.
    fn beats(&self, f: &Way, w: &Way) -> bool {
        let mut rows = self.gains.iter().zip(f.hits.iter().zip(&w.hits));
        w.x & !f.x == 0
            && w.own & !f.own == 0
            && rows.all(|(gain, (f, w))| if *gain == Gain::Adds { f <= w } else { f >= w })
    }

    /// Whether a way found [`Ways::beats`] `w`.
    fn beat(&self, w: &Way) -> bool {
        self.found.iter().flatten().any(|f| self.beats(f, w))
    }

    /// Notes `w`; false when there is no room for another.
    fn note(&mut self, mut w: Way) -> bool {
        if self.beat(&w) {
            return true;
        }
        if let Some(f) = self.found.iter().flatten().find(|f| f.like(&w)) {
            w.x |= f.x;
        }
        self.found = self.found.map(|f| f.filter(|f| !self.beats(&w, f)));
        let free = self.found.iter_mut().find(|f| f.is_none());
        free.map(|f| *f = Some(w)).is_some()
    }

    /// `way` with all that `left` more targets could take off, the first target of the spell
    /// among them if `first`.
    fn most(&self, mut way: Way, left: usize, first: bool) -> Way {
        for (h, gain) in way.hits.iter_mut().zip(self.gains) {
            *h = match gain {
                Gain::Once if left != 0 => 1,
                Gain::Each => h.saturating_add(left as u8),
                _ => *h,
            };
        }
        if first {
            way.own = !0;
        }
        way
    }
}

/// The targets chosen so far: as a filter reads them, all of them, and what they change.
#[derive(Clone, Copy)]
struct Chosen {
    refs: [u32; MAX_TARGET_REFS],
    all: [u32; 8],
    way: Way,
}

impl Chosen {
    const NONE: Self = Self {
        refs: [0; MAX_TARGET_REFS],
        all: [u32::MAX; 8],
        way: Way {
            hits: [0; MAX_ACTIVE],
            own: 0,
            x: !0,
        },
    };

    fn with(mut self, k: usize, v: u32, way: Way) -> Self {
        if let Some(r) = self.refs.get_mut(k) {
            *r = v;
        }
        if let Some(r) = self.all.get_mut(k) {
            *r = v;
        }
        self.way = way;
        self
    }
}

/// How a cast is made: the places it does not fill (a bit each), and the one mode asked about.
#[derive(Clone, Copy)]
struct Made {
    skip: u8,
    mode: Option<u32>,
}

/// One walk over the targets a cast could take.
struct Walk<'a> {
    active: &'a Active,
    recs: Records,
    who: (u8, u16),
    spell: &'a Spell<'a>,
    up_to: u16,
    skip: u8,
    left: u32,
    ways: Ways,
}

/// The ways the targets of `spell`, cast by `seat` from `slot`, can change its cost.
fn ways<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (seat, slot, card, face): (u8, u16, u16, u8),
    spell: &Spell<'_>,
    made: Made,
) -> Result<Ways, StepError> {
    let prog = cx.env.derive.prog;
    let mut w = Walk {
        active,
        recs: records(prog, card, face),
        who: (seat, slot),
        spell,
        up_to: prog.up_to_targets(spell.routine),
        skip: made.skip,
        left: LOOKS,
        ways: Ways {
            found: [None; WAYS],
            gains: active.gains(prog),
        },
    };
    // The number of targets of such a word is not known yet (CR 601.2b, 601.2c).
    if prog.target_counts(spell.routine) != 0 || prog.run_word(spell.routine) != 0 {
        return Ok(w.ways);
    }
    let n = spell.targets.len().min(8);
    let offsets = prog.mode_targets(spell.routine);
    let mut whole = true;
    if spell.modes == 0 {
        whole = w.fill(cx, 0..n, Chosen::NONE)?;
    }
    for m in 0..u32::from(spell.modes).min(MAX_MODES) {
        if whole && made.mode.is_none_or(|only| only == m) {
            whole = w.fill(cx, target_range(offsets, n, m), Chosen::NONE)?;
        }
    }
    if !whole {
        // Not all was looked at: nothing that some choice might pay is hidden.
        let best = w.ways.most(Chosen::NONE.way, n, true);
        w.ways.found = [None; WAYS];
        w.ways.note(best);
    }
    Ok(w.ways)
}

impl Walk<'_> {
    /// Notes the ways the places `at` can be filled after `so`, less those that are no better than
    /// one it has; false when it did not look at all of them.
    fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        at: Range<usize>,
        so: Chosen,
    ) -> Result<bool, StepError> {
        let Some(k) = at.clone().find(|&k| self.skip >> k & 1 == 0) else {
            return Ok(self.ways.note(so.way));
        };
        let Some(t) = self.spell.targets.get(k) else {
            return Ok(true);
        };
        // CR 115.6: left empty, with the rest of its word.
        if upto::optional(self.up_to, k)
            && !self.fill(cx, upto::word_end(self.up_to, k, at.end)..at.end, so)?
        {
            return Ok(false);
        }
        if self.ways.beat(&self.ways.most(so.way, at.end - k, k == 0)) {
            return Ok(true);
        }
        let layout = cx.layout_seats();
        let named = named_slots(cx, t.zones, layout);
        let looks = 1 + named.iter().map(|w| w.count_ones()).sum::<u32>();
        let Some(left) = self.left.checked_sub(looks) else {
            return Ok(false);
        };
        self.left = left;
        let (objects, seats) = if t.filter.reads_x() && !t.players {
            (named, 0)
        } else {
            self.takes(cx, t, &so)?
        };
        let rest = k + 1..at.end;
        // Where no later place reads this one, one object of those that change the cost alike will do.
        let read = rest.clone().any(|j| self.reads(j, k));
        let mut met = Ways {
            found: [None; WAYS],
            gains: self.ways.gains,
        };
        for slot in bits(&objects) {
            let Some(s) = cx.g.regions().slots.get(usize::from(slot)) else {
                continue;
            };
            let v = ObjRef {
                slot,
                incarnation: s.incarnation,
            };
            if slot == self.who.1 || self.word(&so, k).contains(&v.to_u32()) {
                continue;
            }
            let Some(way) = self.way(cx, t, (k, v), &so)? else {
                continue;
            };
            let known = !read
                && met
                    .found
                    .iter()
                    .flatten()
                    .any(|f| f.like(&way) && way.x & !f.x == 0);
            if known || self.ways.beat(&self.ways.most(way, rest.len(), false)) {
                continue;
            }
            met.note(way);
            if !self.fill(cx, rest.clone(), so.with(k, v.to_u32(), way))? {
                return Ok(false);
            }
        }
        for p in (0..32).filter(|p| seats >> p & 1 != 0) {
            if !self.fill(cx, rest.clone(), so.with(k, p, so.way))? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The objects and the players `t` takes after the targets `so`.
    fn takes<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: &Target,
        so: &Chosen,
    ) -> Result<(Set, u32), StepError> {
        let mut out = Out::NONE;
        candidates_with(cx, t, self.who.1, (self.who.0, 0), Some(&so.refs), |c| {
            out.add(c);
            true
        })?;
        Ok((out.objects, out.seats))
    }

    /// Whether it matters to the later place `j` which of the objects that change the cost alike is
    /// at place `k`. A place of the same word takes another object (CR 115.3); where it takes the
    /// same ones, as many of each kind are left whichever is taken.
    fn reads(&self, j: usize, k: usize) -> bool {
        let of = |i: usize| self.spell.targets.get(i);
        let (Some(late), Some(t)) = (of(j), of(k)) else {
            return false;
        };
        late.filter.needs & needs::TARGETS != 0
            || (j < upto::word_end(self.up_to, k, 8) && late != t)
    }

    /// The targets before place `k` of the same word, which are other objects (CR 115.3).
    fn word<'s>(&self, so: &'s Chosen, k: usize) -> &'s [u32] {
        let mut lo = k;
        while lo > 0 && upto::continues(self.up_to, lo) {
            lo -= 1;
        }
        so.all.get(lo..k).unwrap_or(&[])
    }

    /// What the targets `so` change with `v` at place `k` beside them; `None` when no X makes
    /// them legal together.
    fn way<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: &Target,
        (k, v): (usize, ObjRef),
        so: &Chosen,
    ) -> Result<Option<Way>, StepError> {
        let (seat, me) = self.who;
        let mut way = so.way;
        if t.filter.reads_x() {
            way.x &= feasible_x::at_which(cx, t, (me, seat, 0), v)?;
            if way.x == 0 {
                return Ok(None);
            }
        }
        // A target counts once, however often it is chosen (CR 601.2f).
        if !so.all.contains(&v.to_u32()) {
            (_, way.hits) = self.active.added_by(cx, v, &so.way.hits)?;
        }
        // The spell's own words read its first target (`origin::target_match`).
        if k == 0 {
            for (i, rec) in self.recs.recs.iter().take(self.recs.n).enumerate() {
                way.own |= u8::from(passes(cx, seat, v.to_u32(), &rec.alt.filter)) << i;
            }
        }
        Ok(Some(way))
    }
}

/// The way a listed cast is made, which says what places it fills (CR 118.9, 702.33g).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control::cast) enum Branch {
    Printed,
    Alternative,
    Kicked,
}

impl Branch {
    /// The places of `spell` a cast made so leaves out, a bit each.
    fn skips<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        self,
        cx: &Ctx<'_, '_, J, L, G, C>,
        (card, face): (u16, u8),
        spell: &Spell<'_>,
    ) -> u8 {
        let prog = cx.env.derive.prog;
        let of = |alt, kicked| {
            let skip = if cx.env.has_casting {
                inactive_alt_mask_for(prog, card, face, alt)
            } else {
                0
            };
            joint::inactive_mask(spell.targets, true, kicked, skip)
        };
        match self {
            Self::Printed => of(false, false),
            Self::Alternative => of(true, false),
            Self::Kicked => of(false, true),
        }
    }
}

/// What one choice of the targets still to come takes off the cost of a cast.
#[derive(Clone, Copy)]
pub(super) struct Taken {
    /// How often each modifier applies.
    pub hits: Hits,
    /// By the spell's own words.
    pub own: Pips,
}

/// The choices of targets that take something off, each with the X it is legal at and how much
/// mana it takes off.
pub(super) struct Ahead {
    found: [Option<(u64, i32, Taken)>; WAYS],
}

impl Ahead {
    /// The choice legal at X = `x` that takes the most off.
    pub(super) fn at(&self, x: u16) -> Taken {
        let mut most = Taken {
            hits: [0; MAX_ACTIVE],
            own: [0; 8],
        };
        let mut best = 0;
        // Engine point (CR 601.2c, wrong): a target counts at an X at which it is not legal.
        let any = gx_state::mutant::on("target-reduction-at-any-x");
        for (legal, off, taken) in self.found.iter().flatten() {
            if (any || legal >> x.min(63) & 1 != 0) && *off > best {
                (best, most) = (*off, *taken);
            }
        }
        most
    }

    /// The least X from which each choice stays legal, or stays not, to X = 63.
    pub(super) fn steady(&self) -> u8 {
        let ends = self.found.iter().flatten().map(|(legal, ..)| {
            64 - if legal >> 63 != 0 {
                legal.leading_ones()
            } else {
                legal.leading_zeros()
            }
        });
        ends.max().unwrap_or(0).min(63) as u8
    }
}

/// What the targets of the spell `o`, cast in frame `f`, can take off its cost (CR 601.2b, 601.2c,
/// 601.2f): by the modifiers in play, and by the spell's own words. What those targets add counts
/// against it, and nothing is taken off where they add as much. `None` when no target can take
/// something off.
#[inline]
pub(super) fn ahead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (FrameRef, ObjRef),
    spell: &Spell<'_>,
) -> Result<Option<Ahead>, StepError> {
    if spell.targets.is_empty() || !(cx.env.has_casting || cx.env.has_cost_mods) {
        return Ok(None);
    }
    let Some(s) = cx.g.regions().slots.get(usize::from(at.1.slot)).copied() else {
        return Ok(None);
    };
    let own = cx.env.has_casting
        && s.status & status::FACE_DOWN == 0
        && records(cx.env.derive.prog, s.card, s.face).n != 0;
    let mut active = Active::NONE;
    if cx.env.has_cost_mods {
        Active::collect(cx, s.controller(), &mut active)?;
    }
    // Engine point (CR 601.2b, 601.2f, wrong): a choice before the targets does not count them.
    if !(own || active.eases()) || gx_state::mutant::on("target-reduction-not-announced") {
        return Ok(None);
    }
    ahead_slow(cx, &active, at, spell, own).map(Some)
}

/// [`ahead`] where a target can take something off. `own`: the spell's own words are read.
#[cold]
#[inline(never)]
fn ahead_slow<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    active: &Active,
    (f, o): (FrameRef, ObjRef),
    spell: &Spell<'_>,
    own: bool,
) -> Result<Ahead, StepError> {
    let mut out = Ahead {
        found: [None; WAYS],
    };
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)).copied() else {
        return Ok(out);
    };
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    let alt = cx.read(usize::from(f.at) + FLAGS, 1) as u8 & flag::ALT != 0;
    let kicked = gx_prog::casting::kick::total(kicks_of(cx.g, o)) != 0;
    let branch = match (alt, kicked) {
        (true, _) => Branch::Alternative,
        (_, true) => Branch::Kicked,
        _ => Branch::Printed,
    };
    let word = mode_of(cx.g, o);
    let made = Made {
        skip: branch.skips(cx, (s.card, s.face), spell),
        mode: (word.count_ones() == 1).then(|| word.trailing_zeros()),
    };
    let who = (s.controller(), o.slot, s.card, s.face);
    let ways = ways(cx, active, who, spell, made)?;
    let recs = records(prog, s.card, s.face);
    let takes = active.takes_off(prog);
    for (w, out) in ways.found.into_iter().flatten().zip(&mut out.found) {
        let hits = w.hits.iter().zip(takes);
        let off: i32 = hits.map(|(h, off)| i32::from(*h) * off).sum();
        let by = if own { own_less(&recs, w.own) } else { [0; 8] };
        let taken = Taken {
            hits: w.hits,
            own: by,
        };
        *out = Some((w.x, off + mana(&by), taken));
    }
    Ok(out)
}

/// What the reductions `hold` (a bit each) of a spell's own take off (CR 601.2f).
fn own_less(recs: &Records, hold: u8) -> Pips {
    let mut own = [0; 8];
    for (i, rec) in recs.recs.iter().take(recs.n).enumerate() {
        if hold >> i & 1 != 0 {
            add(&mut own, &rec.pips);
        }
    }
    own
}

/// Candidates of a target decision: the slots of the objects, and the players, a bit each.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct Out {
    objects: Set,
    seats: u32,
}

impl Out {
    const NONE: Self = Self {
        objects: [0; SLOT_WORDS],
        seats: 0,
    };

    fn add(&mut self, c: u32) {
        match c.checked_sub(SLOT_BASE) {
            None => self.seats |= 1 << (c & 31),
            Some(s) => {
                if let Some(w) = self.objects.get_mut(s as usize / 32) {
                    *w |= 1 << (s % 32);
                }
            }
        }
    }
}

/// Adds `b` to `a`, symbol by symbol.
fn add(a: &mut Pips, b: &Pips) {
    a.iter_mut()
        .zip(b)
        .for_each(|(a, b)| *a = a.saturating_add(*b));
}
