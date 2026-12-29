//! `gx-core::control::cast::convoke::assign`: pip matching and pick-list
//! delivery for convoke and improvise (CR 702.51a, 702.126a, 601.2h).

use super::*;
use crate::act::act;
use crate::control::activate::{Eats, SLOT_WORDS};
use crate::control::question::hand;
use crate::control::{pay, replace};
use crate::legal::operand::OBJECT_BASE;
use crate::replace::result::SKIPPED;
use gx_state::store::d04_control_stack::FrameChoose;

const SET: usize = FrameChoose::SIZE;
const MAX: usize = 255;
const OOR: StepError = StepError::OutOfRange;

fn dfs(u: usize, a: &[u8], pl: &Pips, us: &mut [u8; 8], m: &mut [u8; MAX], v: &mut u8) -> bool {
    let mut b = a.get(u).copied().unwrap_or(0) & 0x7f & !*v;
    while b != 0 {
        let k = b.trailing_zeros() as usize;
        b &= b - 1;
        *v |= 1 << k;
        let open = us.get(k).copied().unwrap_or(0) < pl.get(k).copied().unwrap_or(0);
        if open || (0..a.len()).any(|j| m.get(j) == Some(&(k as u8)) && dfs(j, a, pl, us, m, v)) {
            if open && let Some(d) = us.get_mut(k) {
                *d += 1;
            }
            if let Some(d) = m.get_mut(u) {
                *d = k as u8;
            }
            return true;
        }
    }
    false
}

/// Maximum matching of `a` to non-generic pips `0..7` of `plan`, rest to `GENERIC`.
pub(crate) fn assign_pips(plan: &Pips, a: &[u8]) -> Option<Pips> {
    let (mut us, mut m) = ([0u8; 8], [u8::MAX; MAX]);
    for col in [true, false] {
        for (u, &al) in a.iter().enumerate() {
            let can = al & (1 << GENERIC) != 0;
            if can != col && !dfs(u, a, plan, &mut us, &mut m, &mut 0) && col {
                return None;
            }
        }
    }
    let rem = m.get(..a.len())?.iter().filter(|&&x| x == u8::MAX).count();
    let g = usize::from(plan.get(GENERIC).copied().unwrap_or(0));
    (rem <= g).then(|| {
        if let Some(d) = us.get_mut(GENERIC) {
            *d = rem as u8;
        }
        us
    })
}

pub(crate) struct Ops<'a, 'b, 'c, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    pub(crate) &'a mut Ctx<'b, 'c, J, L, G, C>,
);

fn picked<G: GameStore>(g: &mut G, at: usize, i: usize) -> bool {
    g.regions()
        .frames
        .get(at + SET + i / 8)
        .is_some_and(|&b| b & (1 << (i % 8)) != 0)
}

/// The picks of a list so far.
struct Loaded {
    tp: TapPay,
    recs: ([Casting; MAX_PER_FACE], usize),
    plan: Pips,
    /// The pips each of the first `n` may pay.
    able: [u8; MAX + 1],
    n: usize,
    /// How many of them only a waterbend cost lets help ([`grant::limited`]).
    limited: u8,
}

impl Loaded {
    fn recs(&self) -> &[Casting] {
        self.recs.0.get(..self.recs.1).unwrap_or(&[])
    }

    /// Whether the permanent `e` may be picked beside them.
    fn takes(&mut self, e: &ChEntry) -> bool {
        let (al, one) = (allowed(self.recs(), e), self.limits(e));
        if let Some(d) = self.able.get_mut(self.n) {
            *d = al;
        }
        let able = self.able.get(..=self.n);
        al != 0
            && self.limited.saturating_add(one) <= grant::room(self.recs())
            && able.is_some_and(|a| assign_pips(&self.plan, a).is_some())
    }

    /// 1 for a permanent that counts towards the cap, else 0.
    fn limits(&self, e: &ChEntry) -> u8 {
        u8::from(grant::limited(self.recs(), chars::types(e)))
    }
}

fn add_ok(l: &mut Loaded, v: &gx_view::derive::View<'_>, i: usize) -> bool {
    !l.tp.keeps(i) && chars::get(v, i).is_some_and(|e| l.takes(&e))
}

/// CR 702.51c: records each creature among the first `n` staged taps as a
/// tag-valued `marks::link::CONVOKED` row (`LINK_BY_VALUE`) owned by the spell,
/// and each other permanent as a `marks::link::TAP_PAID` row, so the window
/// knows every permanent tapped to pay (CR 601.2g, 601.2h; [`super::spent`]).
fn record_convoked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    cf: FrameRef,
    (n, recs): (usize, &[Casting]),
) -> Result<(), StepError> {
    let mut tags = [(0u16, 0u16); MAX];
    let mut made = 0usize;
    {
        let v = cx.d.view();
        for e in cx.env.staged.get(..n).unwrap_or(&[]) {
            let slot = usize::from(ObjRef::from_u32(e.a).slot);
            // CR 702.51c: what helped only by a waterbend cost convoked nothing.
            let convoked = |c: ChEntry| {
                chars::types(&c) & CREATURE != 0 && !grant::limited(recs, chars::types(&c))
            };
            let link = if chars::get(&v, slot).is_some_and(convoked) {
                crate::marks::link::CONVOKED
            } else {
                crate::marks::link::TAP_PAID
            };
            if let Some(dst) = tags.get_mut(made) {
                *dst = (link, crate::marks::link::tag(e.a));
                made += 1;
            }
        }
    }
    if made == 0 {
        return Ok(());
    }
    let spell = spent::payer(cx, cf);
    let b = cx.batch()?;
    for &(link, t) in tags.get(..made).unwrap_or(&[]) {
        let w = u32::from(link) | u32::from(t) << 16;
        let ev = Event::new(EventKind::LinkSet, b)
            .with_a(spell)
            .with_b(w)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        cx.emit_with(&ev, &[])?;
    }
    Ok(())
}

/// How many creatures convoked `owner` (CR 702.51c): the number of live
/// `CONVOKED` link rows owned by `owner`.
pub(crate) fn convoked_count<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, owner: u32) -> u16 {
    let r = g.regions();
    if owner == 0 || crate::control::step::none_used(r.links_free, r.links.len()) {
        return 0;
    }
    let n = crate::marks::used_rows(r.links_free, r.links.len())
        .filter(|&i| {
            r.links
                .get(i)
                .is_some_and(|rec| rec.owner == owner && rec.link == crate::marks::link::CONVOKED)
        })
        .count();
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// Whether `obj` convoked `source` (CR 702.51c, 400.7): `source` owns a live
/// `CONVOKED` row whose 16-bit tag matches `obj`.
pub(crate) fn convoked_by<B: ?Sized>(
    r: &gx_state::event::emit::Regions<'_, B>,
    source: u32,
    obj: u32,
) -> bool {
    if gx_state::mutant::on("convoked-set-matches-every-tapped") {
        return gx_state::store::resolve(r.slots, ObjRef::from_u32(obj)).is_some_and(|si| {
            r.slots
                .get(usize::from(si))
                .is_some_and(|s| s.status & status::TAPPED != 0)
        });
    }
    if source == 0 || obj == 0 || crate::control::step::none_used(r.links_free, r.links.len()) {
        return false;
    }
    let want = crate::marks::link::tag(obj);
    let slot_only = gx_state::mutant::on("convoked-matches-slot-only");
    crate::marks::used_rows(r.links_free, r.links.len()).any(|i| {
        r.links.get(i).is_some_and(|rec| {
            rec.owner == source
                && rec.link == crate::marks::link::CONVOKED
                && if slot_only {
                    rec.value & 0x0FFF == want & 0x0FFF
                } else {
                    rec.value == want
                }
        })
    })
}

/// The creature card type bit (`chars::types` order).
const CREATURE: u16 = 1 << 3;

impl<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource> Ops<'_, '_, '_, J, L, G, C> {
    pub(crate) fn is_choose(&mut self, at: usize) -> Option<FrameRef> {
        let k = self.0.read(at + offset_of!(FrameChoose, ckind), 1) as u8;
        let d = self.0.read(at + offset_of!(FrameChoose, dest), 2) as u16;
        (k == choose::kind::OBJECT)
            .then(|| self.0.frame(d))?
            .filter(|f| match f.kind {
                FrameKind::Cast => f.pc != super::super::stage::COSTS,
                kind => kind == FrameKind::Activate && f.pc == activate::stage::MANA,
            })
    }

    fn load(&mut self, cf: FrameRef, at: usize, stage: bool) -> Option<Loaded> {
        let tp = grant::frame_info(self.0, cf, false).ok()??;
        let mut l = Loaded {
            tp,
            recs: grant::collect(self.0.env.derive.prog, tp),
            plan: self.0.read_plan(cf.at as usize).saturating_pips(),
            able: [0; MAX + 1],
            n: 0,
            limited: 0,
        };
        if l.recs().is_empty() {
            return None;
        }
        for i in 0..self.0.g.regions().slots.len() {
            if picked(self.0.g, at, i) {
                let e = chars::get(&self.0.d.view(), i)?;
                if stage {
                    let inc = self.0.g.regions().slots.get(i)?.incarnation;
                    *self.0.env.staged.get_mut(l.n)? =
                        Event::tap(0, (u32::from(inc) << 16) | i as u32);
                }
                *l.able.get_mut(l.n)? = allowed(l.recs(), &e);
                l.limited = l.limited.saturating_add(l.limits(&e));
                l.n += 1;
            }
        }
        Some(l)
    }

    pub(crate) fn can_add(&mut self, cf: FrameRef, at: usize, slot: usize) -> bool {
        self.load(cf, at, false)
            .is_some_and(|mut l| add_ok(&mut l, &self.0.d.view(), slot))
            && !self
                .lost(cf, at)
                .is_some_and(|l| hand::has(&l, slot as u16))
    }

    /// The permanents that surely lose the payment beside those picked ([`losing::lost`]).
    fn lost(&mut self, cf: FrameRef, at: usize) -> Option<[u32; SLOT_WORDS]> {
        let seat = pay::payer(self.0, cf);
        // Most payments stand whichever is picked.
        let (bar, own) = (pay::bar(self.0, cf).ok()?, pay::plenty::own(self.0, cf));
        let stands = pay::plenty::plenty(self.0, cf, seat, own, (&Eats::default(), &bar)).ok()?;
        #[cfg(debug_assertions)]
        let run = !stands || pay::losing::twin::runs();
        #[cfg(not(debug_assertions))]
        let run = !stands;
        if !run {
            return None;
        }
        let mut set = [0; SLOT_WORDS];
        let n = self.0.g.regions().slots.len();
        for i in (0..n).filter(|&i| picked(self.0.g, at, i)) {
            hand::mark(&mut set, i as u16);
        }
        let lost = losing::lost(self.0, cf, seat, &|s| hand::has(&set, s));
        let lost = lost.ok().flatten();
        debug_assert!(!stands || lost.is_none(), "a pick said to be free loses");
        lost
    }

    pub(crate) fn list_open(
        &mut self,
        (cf, at, st): (FrameRef, usize, u8),
        mut sk: Option<&mut Sink>,
    ) -> bool {
        let Some(mut l) = self.load(cf, at, false) else {
            return sk.is_some();
        };
        let lost = self.lost(cf, at).unwrap_or([0; SLOT_WORDS]);
        let (s, v) = (self.0.g.regions().slots.len(), self.0.d.view());
        for i in 0..s {
            if !picked(self.0.g, at, i)
                && !hand::has(&lost, i as u16)
                && choose::object::member(self.0.g, &v, at, st, i)
                && add_ok(&mut l, &v, i)
            {
                let Some(d) = sk.as_deref_mut() else {
                    return true;
                };
                if !d.push(code(class::CHOOSE, OBJECT_BASE + i as u32)) {
                    return false;
                }
            }
        }
        sk.is_some()
    }

    pub(crate) fn deliver(&mut self, f: FrameRef, cf: FrameRef) -> Result<(), StepError> {
        let l = self.load(cf, f.at as usize, true).ok_or(OOR)?;
        if l.n == 0 {
            return self.0.pop().map(|_| ());
        }
        let able = l.able.get(..l.n).ok_or(OOR)?;
        let first = assign_pips(&l.plan, able).ok_or(OOR)?;
        if l.limited > grant::room(l.recs()) {
            return Err(OOR);
        }
        self.0.pop()?;
        let c = &mut *self.0;
        // CR 701.67b: what tapped permanents paid of a waterbend cost, no other can pay again.
        let left = total::help(c.g.regions().frames, cf).saturating_sub(l.limited);
        total::set_help(c, cf, left)?;
        let b = c.env.staged.get(..l.n).ok_or(OOR)?;
        let res = act::<J, L, G>(c.g, c.d, c.log, &mut c.env.derive, b, &[], &[])
            .map_err(|e| replace::step_error(e, cf))?;
        match res {
            Acted::Done {
                emitted: 0, result, ..
            } if result & SKIPPED == 0 => Err(OOR),
            Acted::Done { .. } => {
                record_convoked(c, cf, (l.n, l.recs()))?;
                super::super::reserve::set_tap_paid(c, cf)?;
                let delta = split::choose(c, cf, (&l.plan, able), first)?;
                sub_plan_pips(c, cf, &delta)
            }
            Acted::Suspended { .. } => {
                let delta = split::choose(c, cf, (&l.plan, able), first)?;
                c.set(cf.at as usize + PENDING_PIPS, 8, u64::from_le_bytes(delta))?;
                super::super::reserve::set_tap_pending(c, cf, true)
            }
        }
    }
}
