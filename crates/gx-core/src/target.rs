//! `gx-core::target`: target legality and rechecks (CR 115, 608.2b).
//!
//! Design: [05-cast-resolve.md](../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A target is legal when it still exists as the same object (CR 400.7: a
//! stale ObjRef is illegal), is in a zone its spec names, and has one of the
//! spec's card types read from current `chars` (CR 115.1, 608.2b). A player
//! target is legal while the seat is in the game (CR 800.4a). A permanent
//! with no card types at all (a face-less program) passes the type test, the
//! same stand-in as exec's damage test.
//!
//! The rest of a target's description ("you control", "nonland",
//! "with power 2 or less") is the spec's compiled filter
//! (`gx_prog::filter`), tested last on the same `chars` entry.
//!
//! Keywords that limit targeting (702.11, 702.18), read from current `chars`:
//! shroud: no spell or ability targets the object; hexproof: none whose
//! controller is an opponent of the object's controller. Protection's "can't
//! be targeted" clause (702.16b) reads the colours in the `chars` entry's
//! `protection` byte against the source's colours. A spec with
//! [`Target::YOURS`] also needs the object's controller to be the source's
//! (CR 702.6a "creature you control").

pub(crate) mod ability_source;
pub(crate) mod ban;
pub(crate) mod quality;
mod source_face;

use gx_prog::filter::{self, Candidate, FilterCx};
use gx_prog::spell::Target;
use gx_state::event::EmitDerived;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

use crate::control::combat::defender_code;
use crate::control::{Ctx, GameStore, StepError, player_rules};
use crate::exec::{SEAT_LIMIT, zone_code};

/// The zone code (exec's `zone_code`) of zone number `z` at `n` seats.
pub(crate) fn code_of(z: u8, n: usize) -> Option<u8> {
    // Seat zones come first, three per seat (library, hand, graveyard), so
    // the code is the zone number mod 3: no walk over the seats.
    if (z as usize) < 3 * n {
        return Some(match z % 3 {
            0 => zone_code::LIBRARY,
            1 => zone_code::HAND,
            _ => zone_code::GRAVEYARD,
        });
    }
    if z == zone::battlefield(n) {
        return Some(zone_code::BATTLEFIELD);
    }
    if z == zone::stack(n) {
        return Some(zone_code::STACK);
    }
    if z == zone::exile(n) {
        return Some(zone_code::EXILE);
    }
    if z == zone::command(n) {
        return Some(zone_code::COMMAND);
    }
    None
}

/// Whether `v` (a seat below `SEAT_LIMIT`, else an ObjRef) is a legal
/// target for `spec` now, for a spell or ability controlled by seat `by`
/// (CR 115.1, 608.2b; hexproof and shroud, 702.11, 702.18). `colours` are
/// the source's colours (its `chars` colours byte, [`source_colours`]):
/// protection from one of them forbids the target (702.16b). `source` is
/// the spell's or ability's source as an `ObjRef` (0 for none), which both
/// a filter's "another" atom (CR 115.1 family) and "hexproof from
/// [quality]" (CR 702.11d) read; callers with a distinct stack object use
/// [`legal_from`].
#[inline]
pub fn legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    (by, source): (u8, u32),
    colours: u8,
) -> Result<bool, StepError> {
    legal_from(cx, spec, v, (by, source), colours, source)
}

/// Engine point (CR 109.2): a type word with no zone also names the graveyards.
#[inline]
pub(crate) fn widened(zones: u8) -> u8 {
    if zones & !Target::YOURS == 1 << zone_code::BATTLEFIELD
        && gx_state::mutant::on("type-word-names-graveyard")
    {
        zones | 1 << zone_code::GRAVEYARD
    } else {
        zones
    }
}

/// Resolves `v` to `(slot_index, zone, controller, layout_seats)` when it is a
/// live, phased-in object in a zone `spec` names.
#[inline]
fn resolve_candidate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
) -> Option<(usize, u8, u8, usize)> {
    let n = cx.layout_seats();
    let r = cx.g.regions();
    let si = store::resolve(r.slots, ObjRef::from_u32(v))? as usize;
    // CR 702.26b: a phased-out permanent is treated as though it does not
    // exist.
    let (z, st, ctl, no_card) = r.slots.get(si).map_or((zone::NONE, 0, 0, false), |s| {
        (s.zone, s.status, s.controller(), zone::no_card(s, n))
    });
    // CR 108.2, 707.12: a copy that waits in exile to be cast is no card there.
    if st & zone::status::PHASED_OUT != 0 || no_card {
        return None;
    }
    let code = code_of(z, n)?;
    if widened(spec.zones) & (1 << code) == 0 {
        return None;
    }
    // CR 800.4a: a spell or ability that only finishes its text is no object on the stack.
    if code == zone_code::STACK
        && (r.slots.get(si))
            .is_some_and(|s| zone::ceased(s, r.n, zone::left_seats(&r.header.seat_fields)))
    {
        return None;
    }
    Some((si, z, ctl, n))
}

/// Whether seat `v` is a legal target for `spec` of a spell or ability
/// controlled by `by` (CR 115.1, 702.11c): a live seat the spec takes, and
/// not a seat with hexproof that `by` does not control (its own spells and
/// abilities may still target it, CR 702.11c), nor one with shroud or protection from `q` (CR 702.18a,
/// 702.16b), nor one without the quality the spec asks
/// ([`quality`]).
#[inline]
fn player_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    (by, source, q): (u8, u32, u32),
    again: bool,
) -> Result<bool, StepError> {
    if !(spec.players && v < 8 && spec.seats(cx.live_mask(), by) & (1 << v) != 0) {
        return Ok(false);
    }
    Ok(!player_rules::warded(cx, v as u8, by, |_| q)?
        && (!spec.asks_seat()
            || quality::holds(cx, &spec.filter, v as u8, (by, source, q), None, again)?))
}

/// [`legal_from`] of a target asked again on resolution (CR 608.2b): a quality of a player that is
/// asked only as the target is chosen is not.
#[inline]
pub(crate) fn legal_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    by: (u8, u32),
    colours: u8,
    q: u32,
) -> Result<bool, StepError> {
    if v < SEAT_LIMIT {
        return player_legal(cx, spec, v, (by.0, by.1, q), true);
    }
    legal_from(cx, spec, v, by, colours, q)
}

/// Like [`legal`], except "hexproof from [quality]" (CR 702.11d) reads the
/// card types of `q` (typically the stack object on resolution, CR 608.2b)
/// while `source` keeps feeding `FilterCx.source` ("another" and attachment
/// atoms read the ability's source, not the stack object).
pub fn legal_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    (by, source): (u8, u32),
    colours: u8,
    q: u32,
) -> Result<bool, StepError> {
    if v < SEAT_LIMIT {
        return player_legal(cx, spec, v, (by, source, q), false);
    }
    let Some((si, z, ctl, n)) = resolve_candidate(cx, spec, v) else {
        return Ok(false);
    };
    cx.pull(ViewId::Chars)?;
    let fx = crate::filter_cx::prepare_target(cx, spec, by, source, q)?;
    legal_chars(cx, spec, (v, si, z, ctl, n), (by, colours, q), &fx)
}

/// Like [`legal_from`], assuming `ViewId::Chars` has already been pulled
/// (no events emitted since the pull) and the scan's filter context already
/// prepared ([`crate::filter_cx::prepare`] for the same `spec.filter`, `by`,
/// `source` and `q`). Candidate scans pull `Chars` and prepare once before
/// looping over slots and call this per candidate.
pub(crate) fn legal_pulled_prepared<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    by: u8,
    (colours, q): (u8, u32),
    fx: &FilterCx,
) -> Result<bool, StepError> {
    if v < SEAT_LIMIT {
        return player_legal(cx, spec, v, (by, fx.source, q), false);
    }
    let Some((si, z, ctl, n)) = resolve_candidate(cx, spec, v) else {
        return Ok(false);
    };
    debug_assert!(gx_view::derive::stamps_fresh(
        &cx.d.regions(),
        ViewId::Chars
    ));
    legal_chars(cx, spec, (v, si, z, ctl, n), (by, colours, q), fx)
}

/// What a candidate scan reads first, prepared once per scan for one spec,
/// controller `by` and prepared context: [`Quick::rejects`] answers whether
/// [`legal_pulled_prepared`] is surely false for a candidate before it runs.
pub(crate) struct Quick {
    types: u16,
    yours: bool,
    by: u8,
    /// Each used filter clause's mask and want, patched for the context
    /// ([`filter::patched`], what [`filter::test`] compares); `n` of them.
    clauses: [(u128, u128); filter::MAX_CLAUSES],
    n: usize,
}

impl Quick {
    /// The scan's tests for `spec`, controller `by` and context `fx` (the one
    /// the scan passes to [`legal_pulled_prepared`]).
    #[inline]
    pub(crate) fn new(spec: &Target, by: u8, fx: &FilterCx) -> Self {
        let f = &spec.filter;
        let mut clauses = [(0, 0); filter::MAX_CLAUSES];
        let mut n = 0;
        for (to, cl) in clauses
            .iter_mut()
            .zip(f.clauses.iter().take(usize::from(f.n)))
        {
            *to = filter::patched(cl, fx);
            n += 1;
        }
        // CR 113.7: a clause about an ability's source is not read on the ability.
        if f.reads_ability_source() {
            n = 0;
        }
        Self {
            types: spec.types,
            yours: spec.zones & Target::YOURS != 0,
            by,
            clauses,
            n,
        }
    }

    /// Whether [`legal_pulled_prepared`] is surely false for object `v` in
    /// slot `si`: a phased-out object (CR 702.26b), or one whose `chars`
    /// signature fails the spec's type test (CR 115.1), its "you control"
    /// test (CR 702.6a) or every clause of its filter (CR 115.1, 109.2).
    ///
    /// Exact: it reads only what [`legal_bits`] reads for those tests (the
    /// slot's status, the `chars` entry's signature and controller, under the
    /// same fresh-`chars` precondition), and [`legal_bits`]'s answer is a
    /// conjunction of pure tests (its protection and hexproof reads emit
    /// nothing, and their `Chars` pull returns at once on the fresh view). The
    /// filter test passes only through a clause whose patched mask and want
    /// match the candidate's signature, which [`chars::candidate`] copies from
    /// the entry; a filter with no clause is not judged here. A true answer is
    /// a false [`legal_pulled_prepared`]; a false one decides nothing. A value
    /// below [`SEAT_LIMIT`] is a seat to [`legal_pulled_prepared`], and a slot
    /// `chars` holds no entry for reads an empty candidate, so neither is
    /// judged here.
    #[inline(always)]
    pub(crate) fn rejects<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        v: u32,
        si: usize,
    ) -> bool {
        if v < SEAT_LIMIT {
            return false;
        }
        let phased =
            cx.g.regions()
                .slots
                .get(si)
                .map(|s| s.status & zone::status::PHASED_OUT != 0);
        if phased != Some(false) {
            return phased == Some(true);
        }
        let Some(e) = chars::get(&cx.d.view(), si) else {
            return false;
        };
        if self.types != 0 && chars::types(&e) & self.types == 0 {
            return true;
        }
        if self.yours && e.controller() != self.by {
            return true;
        }
        let sig = u128::from_le_bytes(e.signature);
        let mut k = 0;
        while k < self.n {
            if let Some(&(m, w)) = self.clauses.get(k)
                && sig & m == w
            {
                return false;
            }
            k += 1;
        }
        self.n != 0
    }
}

/// Post-pull target legality over current `chars`: protection, shroud,
/// hexproof, `YOURS`, types, and compiled filter.
#[inline]
fn legal_chars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    at: (u32, usize, u8, u8, usize),
    by: (u8, u8, u32),
    fx: &FilterCx,
) -> Result<bool, StepError> {
    legal_bits::<false, J, L, G, C>(cx, spec, at, by, (fx, 0)).map(|b| b != 0)
}

/// [`legal_chars`], answering with the X values (0 to 63) that leave the
/// candidate legal when `MASK` (the filter's [`filter::x_mask`], CR 107.3a),
/// else all of them or none.
#[inline]
fn legal_bits<const MASK: bool, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    (v, si, z, ctl, n): (u32, usize, u8, u8, usize),
    (by, colours, q): (u8, u8, u32),
    (fx, base): (&FilterCx, u16),
) -> Result<u64, StepError> {
    let e = chars::get(&cx.d.view(), si);
    let (t, k, prot, lc) = e.map_or((0, 0, 0, ctl), |e| {
        (
            chars::types(&e),
            chars::keywords(&e),
            chars::protection(&e),
            e.controller(),
        )
    });
    // CR 113.6: a card's static abilities work only on the battlefield, so shroud, hexproof and
    // protection guard only a permanent: a card in a graveyard with shroud is a legal target.
    if z == zone::battlefield(n)
        && battlefield_bars(cx, e, (si, k, prot, lc), (by, colours, q), fx)?
    {
        return Ok(0);
    }
    // CR 115.1, 101.2: "can't be the target of ..." of some permanent, a graveyard's cards included.
    if cx.env.derive.prog.rare() & gx_prog::rare::TARGET_BAN != 0
        && ban::bars(cx, (si, z), (by, q), fx.proposed_spell)?
    {
        return Ok(0);
    }
    // CR 702.6a, 115.1: "you control" names the source's controller, the
    // layer-2 one (613.1b).
    if spec.zones & Target::YOURS != 0 && lc != by {
        return Ok(0);
    }
    // CR 115.1: a typed target needs an object with one of the types.
    if spec.types != 0 && t & spec.types == 0 {
        return Ok(0);
    }
    // CR 115.1, 109.2, 109.5: the rest of the target's description, a
    // compiled filter over the same `chars` entry (02 "filter test"). A
    // spec with no filter pays one compare.
    if spec.filter.is_any() {
        return Ok(!0);
    }
    let prog = cx.env.derive.prog;
    // CR 115.9: what the spell or ability targets, as its targets are now.
    let aims = if spec.filter.reads_targets_of_stack() {
        ability_source::aims(cx.g, (&cx.d.view(), prog), (&spec.filter, fx), si)
    } else {
        0
    };
    // CR 113.7: a clause may ask for the source of an ability on the stack.
    let of_source = if spec.filter.reads_ability_source() {
        ability_source::bits(cx, spec, (v, si, aims), (fx, MASK.then_some(base)))?
    } else {
        0
    };
    let shared = {
        let at = (&cx.d.view(), prog);
        crate::filter_cx::shared::bit(&spec.filter, cx.g, at, (si, fx)) // CR 109.3
    };
    let regions = cx.g.regions();
    let slot = regions.slots.get(si);
    let mut c = e.map_or(Candidate::default(), |e| {
        chars::candidate_here(prog, &e, v, &spec.filter, slot)
    });
    // CR 122.1: the count of counters, read from the slot's cells.
    chars::fill_counters(&mut c, &spec.filter, regions.counter_spill, slot);
    // CR 700.9: the attachment state of the candidate.
    chars::fill_worn(
        &mut c,
        &spec.filter,
        (&cx.d.view(), prog),
        (regions.slots, regions.counter_spill),
        (si, fx.controller),
    );
    let (fl, spill) = (&spec.filter, cx.d.view().chars_spill);
    chars::fill_printed(&mut c, fl, prog, regions.patches, slot); // CR 702.29b
    if let Some(e) = &e {
        chars::fill_family(&mut c, fl, (spill, &*regions.patches), prog, e); // CR 702.51a
    }
    crate::trigger::suspend::fill_given(&mut c, fl, &regions, si);
    if fl.reads_defender() {
        let m = gx_state::mutant::on("target-defender-unblocked-only");
        if (m && fl.reads_unblocked()) || (!m && fl.reads_combat_defender()) {
            c.defender = defender_code(&regions, &cx.d.view(), si, by, fl);
            crate::control::combat::blocked_known(&regions, fl, q, fx.source)?;
            c.blocked_by = crate::control::combat::blocked_by_bits(&regions, fl, v, fx, q);
        }
        crate::facts::fill_object_facts(&mut c, &regions, si);
    }
    crate::facts::fill_damage_pair(&mut c, fl, &regions, fx, v);
    c.worn |= aims | shared;
    seat_bits::<MASK, J, L, G, C>(cx, &spec.filter, &c, (fx, base, of_source), (lc, by, q))
}

/// Evaluates `seat_checks` and the final filter test (or X mask) for an object target.
#[inline]
fn seat_bits<const MASK: bool, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
    c: &Candidate,
    (fx, base, of_source): (&FilterCx, u16, u64),
    (lc, by, q): (u8, u8, u32),
) -> Result<u64, StepError> {
    if !seat_checks(cx, f, lc, (by, fx.source, q))? {
        return Ok(0);
    }
    if MASK {
        return Ok(filter::x_mask_from(f, c, fx, base) | of_source);
    }
    Ok(if of_source != 0 || filter::test(f, c, fx) {
        !0
    } else {
        0
    })
}

/// Out-of-line controller checks (`SEAT_QUALITY`, `CONTROLLER_HAS`) for an object target.
#[inline]
fn seat_checks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &gx_prog::filter::Filter,
    lc: u8,
    (by, source, q): (u8, u32, u32),
) -> Result<bool, StepError> {
    if f.holds(gx_prog::filter::atom::SEAT_QUALITY)
        && !quality::holds(cx, f, lc, (by, source, q), None, false)?
    {
        return Ok(false);
    }
    if f.holds(gx_prog::filter::atom::CONTROLLER_HAS) {
        let r = cx.g.regions();
        let v = cx.d.view();
        let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
        if !chars::controller_has(cx.env.derive.prog, f, lc, bf, r.slots, |si| {
            chars::get(&v, si)
        }) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether protection, shroud or hexproof on battlefield permanent `si` bars targeting by `q`.
fn battlefield_bars<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    e: Option<gx_state::store::d06_layers::ChEntry>,
    (si, k, prot, lc): (usize, u64, u8, u8),
    (by, colours, q): (u8, u8, u32),
    fx: &FilterCx,
) -> Result<bool, StepError> {
    // CR 702.16b, 702.16j: protection from a quality the source has, or from everything.
    if prot & ((colours & 0x1f) | chars::PROTECTION_EVERYTHING) != 0 {
        return Ok(true);
    }
    // CR 702.16a: protection from a subtype, card type or mana value.
    if prot & chars::PROTECTION_FILTERED != 0
        && let Some(entry) = e
        && filter_protection_blocks(cx, &entry, (lc, by), (si, q), fx.proposed_spell)?
    {
        return Ok(true);
    }
    // CR 702.18a, 702.11a, 702.11d: shroud, hexproof, hexproof from [quality].
    const TARGET_KW: u64 = chars::kw::SHROUD | chars::kw::HEXPROOF | chars::kw::HEXPROOF_FROM;
    if k & TARGET_KW != 0 {
        // CR 609.4: hexproof alone is passed over, and "hexproof from" with it (ruling of 2018-07-13).
        let (prog, v) = (cx.env.derive.prog, cx.d.view());
        let k = if by != lc
            && k & (chars::kw::HEXPROOF | chars::kw::HEXPROOF_FROM) != 0
            && player_rules::despite_hexproof(prog, cx.g, &v, si, by)
        {
            // Engine point (CR 609.4, 702.18a): wrong, shroud is passed over too.
            let also = if gx_state::mutant::on("despite-hexproof-and-shroud") {
                chars::kw::SHROUD
            } else {
                0
            };
            k & !(chars::kw::HEXPROOF | chars::kw::HEXPROOF_FROM | also)
        } else {
            k
        };
        if shroud_or_hexproof_bars(k, by == lc) {
            return Ok(true);
        }
        // CR 702.11d: only objects an opponent controls (engine point
        // `hexproof-from-ignores-controller` blocks the controller's own).
        if k & chars::kw::HEXPROOF_FROM != 0
            && (by != lc || gx_state::mutant::on("hexproof-from-ignores-controller"))
            && let Some(entry) = e
            && hexproof_from_blocks(cx, &entry, q, colours)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The X values (0 to 63) for which the object or seat `v` is a legal target
/// of `spec` (CR 107.3a, 115.1, 601.2c): [`legal_pulled_prepared`]'s checks,
/// the filter's X atoms read as a mask. A seat does not read the filter.
pub(crate) fn legal_x_mask_prepared<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &Target,
    v: u32,
    by: u8,
    (colours, q): (u8, u32),
    fx: &FilterCx,
    base: u16,
) -> Result<u64, StepError> {
    if v < SEAT_LIMIT {
        let ok = spec.players && v < 8 && spec.seats(cx.live_mask(), by) & (1 << v) != 0;
        return Ok(if ok { !0 } else { 0 });
    }
    let Some((si, z, ctl, n)) = resolve_candidate(cx, spec, v) else {
        return Ok(0);
    };
    legal_bits::<true, J, L, G, C>(cx, spec, (v, si, z, ctl, n), (by, colours, q), (fx, base))
}

/// The seats `source` dealt combat damage this turn (CR 510.2) for a filter
/// that reads them ([`filter::Filter::reads_mark`]), else 0 with the store
/// untouched: the mask a [`FilterCx`] carries for the damage-history atom.
pub fn mark_of<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &filter::Filter,
    source: u32,
) -> u16 {
    if f.reads_mark() {
        crate::marks::combat_seats(g, f, source)
    } else {
        0
    }
}

/// The X stack object `q` announced (CR 107.3a): a spell's or an activated
/// ability's `cast_x`, or what a cost recorded there; 0 for a triggered ability, whose `cast_x` holds its
/// subject's row (D17), and for no object; [`filter::X_UNANNOUNCED`] for a
/// card not on the stack yet (a castability check before CR 601.2b).
pub(crate) fn stack_x(
    prog: &dyn gx_view::derive::Program,
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    n: usize,
    q: u32,
) -> i16 {
    use gx_state::event::push_ability::ACTIVATED;
    let Some(s) =
        store::resolve(slots, ObjRef::from_u32(q)).and_then(|si| slots.get(usize::from(si)))
    else {
        return 0;
    };
    if s.stack_source == 0 && s.zone != zone::stack(n) {
        return filter::X_UNANNOUNCED;
    }
    if s.stack_source == 0 || s.cast_flags & ACTIVATED != 0 {
        let x = crate::control::cast::paid_cost::recorded_x(prog, s);
        i16::try_from(x).unwrap_or(i16::MAX)
    } else {
        0
    }
}

/// Engine point (CR 702.16b): wrong, protection reads no colours for an
/// ability, so it stops spells only. Debug builds only.
#[inline(always)]
fn spells_only() -> bool {
    gx_state::mutant::on("protection-spells-only")
}

/// The colours protection reads for stack object `o` (CR 702.16b, 608.2b): a spell's own
/// ([`source_colours`]); an
/// ability's its source's (CR 113.7a, the stack object itself has none),
/// read live, or from the LKI image the ability holds once its source has
/// left (CR 608.2h, D17); 0 when neither is there. Cost: one slot read
/// beyond a spell's.
pub fn stack_colours<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<u8, StepError> {
    let found = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)).and_then(|si| {
        cx.g.regions()
            .slots
            .get(usize::from(si))
            .filter(|s| s.stack_source != 0)
            .map(|s| (usize::from(si), s.stack_source))
    });
    let Some((si, src)) = found else {
        return source_colours(cx, o);
    };
    // Engine point (CR 702.16b): wrong, an ability's source colours are not
    // read, so protection stops spells only.
    if spells_only() {
        return Ok(0);
    }
    if crate::act::lki::source_here(cx.g, (None, o), src).is_some() {
        return source_colours(cx, src);
    }
    Ok(crate::act::ability_source_lki(cx.g, si, src).map_or(0, |ch| chars::colours(&ch)))
}

/// Like [`stack_colours`], assuming `ViewId::Chars` is already fresh.
pub(crate) fn stack_colours_pulled<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> u8 {
    let found = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)).and_then(|si| {
        cx.g.regions()
            .slots
            .get(usize::from(si))
            .filter(|s| s.stack_source != 0)
            .map(|s| (usize::from(si), s.stack_source))
    });
    let Some((si, src)) = found else {
        return source_colours_pulled(cx, o);
    };
    if spells_only() {
        return 0;
    }
    if crate::act::lki::source_here(cx.g, (None, o), src).is_some() {
        return source_colours_pulled(cx, src);
    }
    crate::act::ability_source_lki(cx.g, si, src).map_or(0, |ch| chars::colours(&ch))
}

/// The colours of object `o` (an ObjRef) for [`legal`]'s protection test
/// (CR 702.16b): its `chars` colours byte; a card `chars` holds no entry
/// for (one in a hand, about to be cast) reads its face's colours (CR
/// 105.1); 0 when it does not resolve.
pub fn source_colours<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<u8, StepError> {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        return Ok(0);
    };
    cx.pull(ViewId::Chars)?;
    Ok(source_colours_entry(cx, si as usize))
}

/// Like [`source_colours`], assuming `ViewId::Chars` is already fresh.
pub(crate) fn source_colours_pulled<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> u8 {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        return 0;
    };
    debug_assert!(gx_view::derive::stamps_fresh(
        &cx.d.regions(),
        ViewId::Chars
    ));
    source_colours_entry(cx, si as usize)
}

#[inline]
fn source_colours_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
) -> u8 {
    if let Some(e) = source_face::entry(cx, si) {
        return chars::colours(&e);
    }
    let (card, face) =
        cx.g.regions()
            .slots
            .get(si)
            .map_or((0, 0), |s| (s.card, s.face));
    cx.env.derive.prog.face(card, face).colours & 0x1f
}

/// Whether `prot`'s protection from a printed quality filter (CR 702.16a)
/// forbids targeting by `q`, read as a stack object, an ability's source or
/// a card about to be cast ([`source_entry`]); `ctl` is the protected
/// permanent's controller, `by` the player who targets, and `protected` its slot (whose entry choice a
/// quality that asks for it reads, CR 607.2).
#[inline(never)]
fn filter_protection_blocks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prot: &gx_state::store::d06_layers::ChEntry,
    (ctl, by): (u8, u8),
    (slot, q): (usize, u32),
    proposed_spell: bool,
) -> Result<bool, StepError> {
    let Some((mut src, obj)) = source_entry(cx, q)? else {
        return Ok(false);
    };
    // CR 202.3e: the X supposed for the spell counts, though none is announced yet.
    src.mana_value = src.mana_value.saturating_add(cx.x_value);
    // CR 601.2a, 702.16b, 702.16k: the card to be cast is a spell of its caster once on the stack.
    if proposed_spell {
        // Engine point (wrong): it is a spell of its owner.
        if !gx_state::mutant::on("proposed-spell-is-its-owners") {
            chars::controlled_by(&mut src, by);
        }
        src.signature = (u128::from_le_bytes(src.signature)
            | 1 << (filter::sig::STATUS + filter::status::SPELL))
            .to_le_bytes();
    }
    let me = cx.g.regions().slots.get(slot).map_or(0, |s| {
        ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    let mut fx = FilterCx {
        controller: ctl,
        source: me,
        // CR 310.9e: a protection quality that names the protector reads it.
        protector: crate::chosen::protector_of(cx.g.regions().slots, me),
        ..FilterCx::default()
    };
    // CR 607.2: the protected permanent's own entry choice.
    // Engine point `back-face-reads-no-choice` (debug builds only, CR 607.1b):
    // the choice is read on the front face alone.
    let back_blind = gx_state::mutant::on("back-face-reads-no-choice")
        && cx.g.regions().slots.get(slot).is_some_and(|s| s.face != 0);
    if chars::protection(prot) & chars::PROTECTION_CHOSEN != 0 && !back_blind {
        crate::chosen::fill_cx(cx.g, &mut fx);
    }
    let (prog, view) = (cx.env.derive.prog, cx.d.view());
    let spill = (view.chars_spill, &*cx.g.regions().patches);
    // CR 702.16k, 113.8: an ability is its controller's too, whoever controls its source.
    Ok(chars::protected_from(prog, spill, prot, &src, obj, &fx)
        || src.controller() != by && chars::protected_from_player(prog, spill, prot, by, &fx))
}

/// The `chars` entry and object of targeting object `o`, as [`source_types`]
/// finds its types: an ability's source live or from last known information
/// (CR 113.7a, 608.2h), else its own entry, else its printed face; a departed
/// spell's from last known information.
pub(crate) fn source_entry<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<Option<(gx_state::store::d06_layers::ChEntry, u32)>, StepError> {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        // CR 608.2h: a spell that left the stack is judged as it last was, for a copy of it.
        let group = crate::act::lki::resolving_group(cx.g);
        return Ok(crate::act::held_lki(cx.g, group, o).map(|e| (e, o)));
    };
    let s = cx.g.regions().slots.get(si as usize).copied();
    if let Some(obj) = s.filter(|x| x.stack_source != 0) {
        let src = obj.stack_source;
        if let Some(ssi) = crate::act::lki::source_here(cx.g, (None, o), src) {
            cx.pull(ViewId::Chars)?;
            return Ok(chars::get(&cx.d.view(), ssi).map(|e| (e, src)));
        }
        return Ok(crate::act::ability_source_lki(cx.g, si as usize, src).map(|e| (e, src)));
    }
    cx.pull(ViewId::Chars)?;
    if let Some(e) = source_face::entry(cx, si as usize) {
        return Ok(Some((e, o)));
    }
    let prog = cx.env.derive.prog;
    Ok(s.map(|x| (chars::face_entry(prog, x.card, x.face), o)))
}

/// Whether `entry`'s "hexproof from [quality]", printed or granted (CR 702.11d, 613.1f), blocks targeting
/// by `source` with `colours`.
#[inline(never)]
fn hexproof_from_blocks<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    entry: &gx_state::store::d06_layers::ChEntry,
    source: u32,
    colours: u8,
) -> Result<bool, StepError> {
    let (given, printed) = if entry.granted == 0 {
        ((0, 0), true)
    } else {
        chars::granted_hexproofs(cx.d.view().chars_spill, entry.spill, entry.granted)
    };
    let (mut hf_colours, mut hf_types) = (0, 0);
    if printed {
        // CR 702.140e: of a merged permanent the qualities on every card count.
        let (prog, r) = (cx.env.derive.prog, cx.g.regions());
        for (card, face) in chars::value_faces(prog, r.patches, entry.copy) {
            let (colours, types) = hexproof_quality_points(prog.hexproof_from(card, face));
            (hf_colours, hf_types) = (hf_colours | colours, hf_types | types);
        }
    }
    hf_colours |= given.0;
    hf_types |= given.1;
    let w = colours & 0x1f;
    if hf_colours & w != 0 {
        return Ok(true);
    }
    // CR 702.11d, 105.2a-c: monocoloured, multicoloured and colourless qualities.
    if hf_colours & chars::HEXPROOF_COLOUR_COUNTS != 0
        && !gx_state::mutant::on("hexproof-from-colour-count-ignored")
    {
        let bit = match w.count_ones() {
            0 if source != 0 => chars::HEXPROOF_COLOURLESS,
            1 => chars::HEXPROOF_MONOCOLOURED,
            2.. => chars::HEXPROOF_MULTICOLOURED,
            _ => 0,
        };
        if hf_colours & bit != 0 {
            return Ok(true);
        }
    }
    if hf_types != 0 && hf_types & source_types(cx, source)? != 0 {
        return Ok(true);
    }
    Ok(false)
}

/// Whether shroud or hexproof in keywords `k` bars the target (CR 702.18a,
/// 702.11b); `own` when the targeting player controls it. Engine points
/// (wrong): a changed target may be a shroud object (CR 115.7a); shroud read
/// as hexproof (CR 702.18a); hexproof also bars its controller (CR 702.11b).
#[inline(always)]
fn shroud_or_hexproof_bars(k: u64, own: bool) -> bool {
    let shroud = k & chars::kw::SHROUD != 0
        && !gx_state::mutant::on("retarget-offers-shroud")
        && !(own && gx_state::mutant::on("shroud-read-as-hexproof"));
    let foe = !own || gx_state::mutant::on("hexproof-bars-its-controller");
    shroud || (k & chars::kw::HEXPROOF != 0 && foe)
}

/// Engine points (CR 702.11f, 702.11g): wrong, "hexproof from" keeps only
/// its first quality (colours before types), or "hexproof from each colour"
/// keeps only its last colour. Debug builds only.
#[inline(always)]
fn hexproof_quality_points((colours, types): (u8, u16)) -> (u8, u16) {
    if gx_state::mutant::on("hexproof-from-first-quality-only") {
        if colours != 0 {
            (colours.isolate_lowest_one(), 0)
        } else {
            (0, types.isolate_lowest_one())
        }
    } else if colours != 0 && gx_state::mutant::on("hexproof-from-last-colour-only") {
        (1 << (7 - colours.leading_zeros()), types)
    } else {
        (colours, types)
    }
}

/// Card types of targeting object `o` (CR 702.11d): its own `chars` types
/// (or face types when `chars` holds no entry), following `stack_source`
/// live or via [`crate::act::ability_source_lki`] (triggered LKI row or
/// activated `choices` snapshot, CR 113.7a, 608.2h) when `o` is an ability
/// on the stack.
fn source_types<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: u32,
) -> Result<u16, StepError> {
    let Some(si) = store::resolve(cx.g.regions().slots, ObjRef::from_u32(o)) else {
        return Ok(0);
    };
    let s = cx.g.regions().slots.get(si as usize).copied();
    if let Some(obj) = s.filter(|x| x.stack_source != 0) {
        let src = obj.stack_source;
        if let Some(ssi) = crate::act::lki::source_here(cx.g, (None, o), src) {
            cx.pull(ViewId::Chars)?;
            return Ok(chars::get(&cx.d.view(), ssi).map_or(0, |e| chars::types(&e)));
        }
        return Ok(crate::act::ability_source_lki(cx.g, si as usize, src)
            .map_or(0, |ch| chars::types(&ch)));
    }
    cx.pull(ViewId::Chars)?;
    if let Some(e) = source_face::entry(cx, si as usize) {
        return Ok(chars::types(&e));
    }
    Ok(s.map_or(0, |x| cx.env.derive.prog.face(x.card, x.face).types))
}
