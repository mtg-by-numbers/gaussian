//! `gx-search::tree::pay`: a cast's payment plan as a macro edge.
//!
//! Owner decision 12-04: mana payment is a search option. Behind
//! [`Config::payment_plans`](crate::sim::Config::payment_plans) (off by
//! default) a searched priority point whose lead candidate is a `Cast` offers
//! up to two more plans beside it. A plan is a **set** of the seat's ready
//! mechanical mana sources, never a tap order: the macro activates each
//! source's mana ability at priority (CR 605.3a, which keeps priority and so
//! the same point), then casts the spell. When the cast reaches its mana
//! window the pool pays the locked total (CR 601.2g-h); a shortfall is paid by
//! automatic payment's rule and a surplus floats until the step ends
//! (CR 500.4).
//!
//! The plans come from the engine's own enumerator
//! ([`plan::each_minimal`]): the base plan is [`plan::best`], the engine's
//! canonical rule, and the alternatives are the remaining minimal paying
//! subsets. A plan's **signature** is an order-free wrapping sum over the
//! seat's sources of their public facts (card and face, creature, yield,
//! counters, damage, public status) and whether the plan taps them; no slot, so
//! two identical lands swap to one signature. Two plans of one cast whose
//! 16-bit signatures collide are one plan (the first kept, counted). Plans are
//! ranked by what they leave, larger better: instant or flash cards in hand
//! the leftover can pay, other hand cards it can pay, untapped creatures left,
//! total mana left, then the smaller signature.
//!
//! A plan edge is the cast's key with `(sig as u16) | 1` in bits 8-23, which
//! are zero for a cast object (a hand card carries no public-state digest), and
//! the cast's own class and object. The base plan keeps the plain cast key. The
//! node's cap is unchanged: plan edges displace the largest-key other
//! candidates, and [`Cands::cut`] counts them.
//!
//! Everything here is fixed-size and allocation-free: it runs inside a
//! simulation.

use gx_core::control::cast::autopay::plan::{self, Cand, Yield};
use gx_core::control::cast::locked_total;
use gx_core::control::{Ctx, Decision, Env, StoreRng};
use gx_core::legal::operand::{Action, decode};
use gx_core::mana::{self, Supply};
use gx_prog::spell::{Pips, Timing};
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::event::mana as unit;
use gx_state::journal::NoJournal;
use gx_state::play::scratch::Scratch;
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::seat_view::PUBLIC_STATUS;

use crate::determinise::{Dv, St};
use crate::sim::{Config, MAX_CANDIDATES};

use super::Outcome;
use super::key::{Cand as EdgeCand, Cands, EdgeKey, candidates_in};
use super::macros::Variant;
use super::rank::{self, Ranker};

/// The most payment plans one cast may have: the base plan and two more
/// ([`Config::payment_plans`](crate::sim::Config::payment_plans) clamps to
/// `1..=3`).
pub const MAX_PLANS: u8 = 3;
/// The most hand cards a rank reads. A hand is far smaller; the cap only
/// bounds the array.
pub const MAX_HELD: usize = 32;
/// The cost of a face-down cast (CR 708.4).
const FACE_DOWN_COST: Pips = [0, 0, 0, 0, 0, 0, 0, 3];
/// `mix`'s seed.
const MIX: u64 = 0x9e37_79b9_7f4a_7c15;

/// What a source's signature reads: card and face, the three inline counter
/// cells, damage and the public status bits.
pub type Facts = [u64; 6];
/// A hand card a rank reads: its locked total and whether it is instant or has
/// flash.
pub type Held = (Pips, bool);
/// A rank: the four leftover counts (instant, other, creatures, mana) and the
/// plan's signature.
pub type Rank = ((u16, u16, u16, u32), u64);

/// One source a plan taps: the permanent's slot and the mechanical mana
/// ability the plan activates (a flexible source's comes from [`plan::assign`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Source {
    /// The permanent's slot.
    pub slot: u16,
    /// The ability index to activate.
    pub ability: u8,
}

/// One alternative payment plan: the cast it pays for, its 16-bit leftover
/// signature, the mask over the collected sources, and the sources it taps in
/// ascending slot order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The cast: slot, face, cast-as mode.
    pub cast: (u16, u8, u8),
    /// The signature, truncated to the 16 bits an edge key carries.
    pub sig: u16,
    /// The plan's mask over the sources [`plan::collect`] returned.
    pub mask: u32,
    /// The total the plan was computed for.
    pub pips: Pips,
    /// How many of `src` are set.
    pub n: u8,
    /// The sources to tap, ascending by slot.
    pub src: [Source; plan::MAX_CANDS],
}

impl Plan {
    /// The key state a plan edge carries: `sig | 1`, never zero, so it never
    /// collides with the base plan's plain cast key.
    pub const fn state(&self) -> u16 {
        self.sig | 1
    }
}

/// The three working buffers a plan reads: the world's store, its derived and
/// the walk's scratch.
pub struct Buf<'a> {
    /// The world's store.
    pub g: &'a mut St,
    /// Its derived.
    pub d: &'a mut Dv,
    /// The walk's scratch.
    pub x: &'a mut Scratch,
}

/// A searched point's inputs for a candidate list: the posed decision, the
/// searching seat, its legal list, the base answer, the cap and whether edge
/// keys carry a public-state digest.
#[derive(Clone, Copy)]
pub struct Ask<'a> {
    /// The posed decision.
    pub dec: &'a Decision,
    /// The searching seat.
    pub searching: u8,
    /// The legal list.
    pub codes: &'a [u32],
    /// The base policy's answer.
    pub base: u16,
    /// Candidates, clamped to [`MAX_CANDIDATES`].
    pub cap: usize,
    /// Fold a public-zone object's public state into its key.
    pub edge_state: bool,
}

/// The alternative plans at one cast point, best rank first, and how many
/// plans one 16-bit signature merged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plans {
    /// How many of `p` are set (at most [`MAX_PLANS`] - 1).
    pub n: u8,
    /// The plans, in the order their edges are listed.
    pub p: [Plan; MAX_PLANS as usize - 1],
    /// Plans dropped because their 16-bit signature was already kept.
    pub merged: u8,
}

impl Plans {
    /// The plans set.
    pub fn as_slice(&self) -> &[Plan] {
        &self.p[..usize::from(self.n)]
    }

    /// The plan whose edge state is `state`.
    pub fn get(&self, state: u16) -> Option<&Plan> {
        self.as_slice().iter().find(|p| p.state() == state)
    }

    /// Copies only the live plans (`p[..n]`), skipping the array when empty.
    #[inline]
    pub fn copy_live_from(&mut self, src: &Plans) {
        self.n = src.n;
        self.merged = src.merged;
        let n = usize::from(src.n);
        if n > 0 {
            self.p[..n].copy_from_slice(&src.p[..n]);
        }
    }
}

/// A multiply-xorshift fold of one word into `h`.
pub fn mix(h: u64, w: u64) -> u64 {
    let mut h = (h ^ w.wrapping_add(MIX)).wrapping_mul(0x0000_0100_0000_01b3);
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^ (h >> 32)
}

/// The signature of a source, untapped and tapped: its public facts and yield,
/// no slot number.
pub fn source_sigs(cand: &Cand, facts: Facts) -> [u64; 2] {
    let mut h = mix(MIX, facts[0]);
    h = mix(h, u64::from(cand.creature));
    match cand.yield_ {
        Yield::Fixed { words, len, .. } => {
            for &x in words.iter().take(usize::from(len)) {
                h = mix(h, u64::from(x));
            }
        }
        Yield::Flex { rest, mask, .. } => {
            h = mix(mix(mix(h, 1), u64::from(rest)), u64::from(mask));
        }
    }
    for w in &facts[1..] {
        h = mix(h, *w);
    }
    [mix(h, 0), mix(h, 1)]
}

/// The order-free wrapping sum of the sources' untapped and tapped terms under
/// `mask`.
pub fn signature(sigs: &[[u64; 2]], mask: u32) -> u64 {
    sigs.iter().enumerate().fold(0u64, |h, (i, s)| {
        h.wrapping_add(s[usize::from(mask & (1 << i) != 0)])
    })
}

/// The rank of plan `mask`: what it leaves, over `cands` and the hand.
pub fn rank_of(cands: &[Cand], sigs: &[[u64; 2]], held: &[Held], mask: u32) -> Rank {
    let mut supply = Supply::of([0u32; unit::CELLS]);
    let mut creatures = 0u16;
    for (i, c) in cands.iter().enumerate() {
        if mask & (1 << i) != 0 {
            continue;
        }
        match c.yield_ {
            Yield::Fixed { words, len, .. } => {
                for &x in words.iter().take(usize::from(len)) {
                    mana::merge(&mut supply.cells, x);
                }
            }
            Yield::Flex { rest, mask, .. } => {
                supply.flex.push(rest, mask);
            }
        }
        creatures += u16::from(c.creature);
    }
    let pays = |instant_only: bool| {
        let it = held.iter().filter(|h| h.1 || !instant_only);
        it.filter(|h| mana::pays(&supply, &h.0, 0)).count() as u16
    };
    let (instant, all) = (pays(true), pays(false));
    (
        (instant, all - instant, creatures, supply.units()),
        signature(sigs, mask),
    )
}

/// The public facts `source_sigs` reads of `slot`, if it holds an object.
pub fn facts(g: &mut St, slot: u16) -> Option<Facts> {
    let s = g.regions().slots.get(usize::from(slot)).copied()?;
    Some([
        (u64::from(s.card) << 8) | u64::from(s.face),
        u64::from(s.counters_0),
        u64::from(s.counters_1),
        u64::from(s.counters_2),
        u64::from(s.damage),
        u64::from(s.status & PUBLIC_STATUS),
    ])
}

/// The cards in `seat`'s hand a rank reads, into `out`: each one's locked
/// total and whether it is instant or has flash. Returns how many were read.
pub fn held(g: &mut St, program: &dyn Program, seat: u8, out: &mut [Held; MAX_HELD]) -> usize {
    let r = g.regions();
    let mut n = 0;
    for &h in zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat))) {
        let Some(s) = r.slots.get(usize::from(h)) else {
            continue;
        };
        let Some(spell) = program.spell(s.card, 0) else {
            continue;
        };
        let flash = program.face(s.card, 0).keywords & gx_view::chars::kw::FLASH != 0;
        let Some(dst) = out.get_mut(n) else {
            break;
        };
        *dst = (
            locked_total(&spell, &[0; 8]),
            spell.timing == Timing::Instant || flash,
        );
        n += 1;
    }
    n
}

/// The mask a [`plan::best`] answer names.
fn mask_of(chosen: &[bool]) -> u32 {
    chosen
        .iter()
        .enumerate()
        .fold(0u32, |m, (i, &b)| m | (u32::from(b) << i))
}

/// Whether `a` ranks better than `b`: larger counts, ties to the smaller
/// signature.
fn better(a: Rank, b: Rank) -> bool {
    a.0 > b.0 || (a.0 == b.0 && a.1 < b.1)
}

/// The alternative payment plans at `code`'s cast, at most `max - 1`, best
/// rank first. Empty when the cast is not payable from the seat's sources, the
/// enumerator finds nothing else, or no alternative's sources are all listed
/// in `codes`.
pub fn plans(
    buf: &mut Buf<'_>,
    program: &dyn Program,
    seat: u8,
    code: u32,
    codes: &[u32],
    max: u8,
) -> Plans {
    let (g, d, x) = (&mut *buf.g, &mut *buf.d, &mut *buf.x);
    let mut out = Plans::default();
    let max = usize::from(max.clamp(1, MAX_PLANS));
    if max < 2 {
        return out;
    }
    let Action::Cast { slot, face, mode } = decode(code) else {
        return out;
    };
    let Some(cell) = g.regions().slots.get(usize::from(slot)).copied() else {
        return out;
    };
    let total = if mode == cast_as::FACE_DOWN {
        FACE_DOWN_COST
    } else {
        let Some(spell) = program.spell(cell.card, face) else {
            return out;
        };
        locked_total(&spell, &[0; 8])
    };
    // The seat's ready mechanical sources, and the pool it starts with.
    let mut cands = [Cand::EMPTY; plan::MAX_CANDS];
    let (pool, n) = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, program, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let pool = mana::pool(cx.g, seat);
        let Some(n) = plan::collect(&mut cx, seat, None, &mut cands) else {
            return out;
        };
        (pool, n)
    };
    let cands = &cands[..n];
    // The base plan: the engine's own rule, and the signature of what it
    // leaves.
    let mut chosen = [false; plan::MAX_CANDS];
    if plan::best(&pool, &total, cands, &mut chosen[..n]).is_none() {
        return out;
    }
    let base_mask = mask_of(&chosen[..n]);
    let mut sigs = [[0u64; 2]; plan::MAX_CANDS];
    for (i, c) in cands.iter().enumerate() {
        let Some(f) = u16::try_from(c.key).ok().and_then(|s| facts(&mut *g, s)) else {
            return Plans::default();
        };
        sigs[i] = source_sigs(c, f);
    }
    let base_sig = signature(&sigs[..n], base_mask) as u16;
    let mut heldbuf = [(FACE_DOWN_COST, false); MAX_HELD];
    let hn = held(&mut *g, program, seat, &mut heldbuf);
    // Every minimal paying subset, ranked.
    let mut masks = [0u32; plan::MAX_PLANS];
    let Some(found) = plan::each_minimal_tally(&pool, &total, cands, 0, &mut masks) else {
        return out;
    };
    let (kept, nk, merged) = keep(
        &masks[..found.plans],
        cands,
        &sigs[..n],
        &heldbuf[..hn],
        base_mask,
        base_sig,
        max - 1,
    );
    out.merged = merged;
    for &mask in &kept[..nk] {
        let mut plan = Plan {
            cast: (slot, face, mode),
            sig: signature(&sigs[..n], mask) as u16,
            mask,
            pips: total,
            ..Plan::default()
        };
        if source_plan(&mut plan, cands, &pool, codes) {
            out.p[usize::from(out.n)] = plan;
            out.n += 1;
        }
    }
    out
}

/// The masks kept as plans, best rank first: at most `want`, whose 16-bit
/// signatures differ from the base plan's and from each other. The returned
/// count is how many later plans collided with one kept signature.
fn keep(
    masks: &[u32],
    cands: &[Cand],
    sigs: &[[u64; 2]],
    held: &[Held],
    base_mask: u32,
    base_sig: u16,
    want: usize,
) -> ([u32; plan::MAX_PLANS], usize, u8) {
    let mut ranked = [((0u16, 0u16, 0u16, 0u32), 0u64, 0u32); plan::MAX_PLANS];
    let mut nr = 0usize;
    for &mask in masks {
        if mask == base_mask {
            continue;
        }
        let rank = rank_of(cands, sigs, held, mask);
        if rank.1 as u16 == base_sig {
            continue;
        }
        let Some(dst) = ranked.get_mut(nr) else {
            break;
        };
        *dst = (rank.0, rank.1, mask);
        nr += 1;
    }
    ranked[..nr].sort_unstable_by(|a, b| {
        if better((a.0, a.1), (b.0, b.1)) {
            core::cmp::Ordering::Less
        } else if better((b.0, b.1), (a.0, a.1)) {
            core::cmp::Ordering::Greater
        } else {
            a.2.cmp(&b.2)
        }
    });
    let mut kept = [0u32; plan::MAX_PLANS];
    let (mut nk, mut merged) = (0usize, 0u8);
    for &(_, _, mask) in &ranked[..nr] {
        let sig = signature(sigs, mask) as u16;
        // A repeat of a kept plan's signature counts as merged even once the
        // kept set is full (at two plans it holds one, so a repeat is the only
        // thing left to count).
        if kept[..nk].iter().any(|&m| signature(sigs, m) as u16 == sig) {
            merged += 1;
            continue;
        }
        if nk >= want {
            continue;
        }
        kept[nk] = mask;
        nk += 1;
    }
    (kept, nk, merged)
}

/// Fills `plan`'s sources for its mask: the ability [`plan::assign`] gives each
/// flexible source, ascending by slot, provided every one is listed in `codes`
/// (the macro can only activate what this decision offers).
fn source_plan(plan: &mut Plan, cands: &[Cand], pool: &[u32; unit::CELLS], codes: &[u32]) -> bool {
    let n = cands.len();
    let mut choose = [false; plan::MAX_CANDS];
    let mut types = [unit::NO_TYPE; plan::MAX_CANDS];
    for (i, dst) in choose[..n].iter_mut().enumerate() {
        *dst = plan.mask & (1 << i) != 0;
    }
    if !plan::assign(pool, &plan.pips, cands, &choose[..n], &mut types[..n]) {
        return false;
    }
    for (i, &pick) in choose[..n].iter().enumerate() {
        if !pick {
            continue;
        }
        let Some(ability) = cands[i].ability_for(types[i]) else {
            return false;
        };
        let Ok(slot) = u16::try_from(cands[i].key) else {
            return false;
        };
        if !codes.iter().any(|&c| {
            matches!(decode(c), Action::Mana { slot: s, ability: a } if s == slot && a == ability)
        }) {
            return false;
        }
        plan.src[usize::from(plan.n)] = Source { slot, ability };
        plan.n += 1;
    }
    true
}

/// The next code index of `plan` at the point `codes` lists in `g`: the next
/// source still untapped (its `Action::Mana` code here), else the cast's code.
/// `None` when a step's code is not listed: the macro finishes with the plain
/// cast.
pub fn plan_step(g: &mut St, codes: &[u32], plan: &Plan) -> Option<u16> {
    for s in plan.src[..usize::from(plan.n)].iter() {
        let tapped = g
            .regions()
            .slots
            .get(usize::from(s.slot))
            .is_some_and(|x| x.status & zone::status::TAPPED != 0);
        if tapped {
            continue;
        }
        return codes
            .iter()
            .position(|&c| {
                matches!(decode(c), Action::Mana { slot, ability }
                    if slot == s.slot && ability == s.ability)
            })
            .map(|i| i as u16);
    }
    let (slot, face, mode) = plan.cast;
    codes
        .iter()
        .position(|&c| {
            matches!(decode(c), Action::Cast { slot: s, face: f, mode: m }
                if s == slot && f == face && m == mode)
        })
        .map(|i| i as u16)
}

/// Counts what a plan's pre-tap left in the pool as the cast is reached: it
/// covers the plan's total exactly (`plan_exact`), with mana to spare
/// (`plan_float`, which floats until the step ends, CR 500.4) or it does not (`plan_short`, the rule pays
/// the rest).
pub fn count_pool(g: &mut St, seat: u8, p: &Plan, out: &mut Outcome) {
    let supply = Supply::of(mana::pool(g, seat));
    if mana::pays(&supply, &p.pips, 0) {
        let pips: u32 = p.pips.iter().map(|&x| u32::from(x)).sum();
        if supply.units() > pips {
            out.plan_float += 1;
        } else {
            out.plan_exact += 1;
        }
    } else {
        out.plan_short += 1;
    }
}

/// The candidates at a searched point that is not a declaration: the key of
/// the leading code first, then the lead cast's plan edges (behind
/// `payment_plans > 1`), then the other distinct keys ascending, cut to `cap`.
/// Plan edges displace the largest-key other candidates.
pub fn planned(
    buf: &mut Buf<'_>,
    program: &dyn Program,
    ask: &Ask<'_>,
    cfg: &Config,
    net: Option<&Ranker<'_>>,
) -> (Cands, Plans) {
    let (max, order) = (cfg.payment_plans, cfg.cand_order);
    let Ask {
        dec, codes, cap, ..
    } = *ask;
    let cap = cap.clamp(1, MAX_CANDIDATES);
    // A plan is made at a cast, never at a target decision, but the order is
    // passed through so the rest of the list reads the same facts.
    let ranked = rank::pull(order, dec, &*buf.g, &mut *buf.d, program, &mut *buf.x);
    let own = ranked.then(|| Ranker::new(order, dec, &*buf.d)).flatten();
    let first = candidates_in(&*buf.g, ask, net.or(own.as_ref()));
    if first.n == 0 || cap < 2 {
        return (first, Plans::default());
    }
    let lead = first.c[0];
    if !matches!(decode(codes[usize::from(lead.code)]), Action::Cast { .. }) {
        return (first, Plans::default());
    }
    let plans = plans(
        buf,
        program,
        dec.answerer,
        codes[usize::from(lead.code)],
        codes,
        max,
    );
    if plans.n == 0 {
        return (first, plans);
    }
    let k = usize::from(plans.n).min(cap - 1);
    // Re-list with room for the plan edges so `cut` counts what the cap left
    // out.
    let own = ranked.then(|| Ranker::new(order, dec, &*buf.d)).flatten();
    let narrow = Ask {
        cap: cap - k,
        ..*ask
    };
    let rest = candidates_in(&*buf.g, &narrow, net.or(own.as_ref()));
    let mut out = Cands {
        n: 1,
        c: rest.c,
        cut: rest.cut + u16::from(plans.n - k as u8),
        raw: rest.raw,
        held: None,
    };
    for plan in plans.as_slice().iter().take(k) {
        let state = plan.state();
        out.c[usize::from(out.n)] = EdgeCand {
            key: EdgeKey((lead.key.0 & !(0xFFFFu64 << 8)) | u64::from(state) << 8),
            code: lead.code,
            variant: Some(Variant::Plan),
        };
        out.n += 1;
    }
    for i in 1..usize::from(rest.n) {
        out.c[usize::from(out.n)] = rest.c[i];
        out.n += 1;
    }
    (out, plans)
}
