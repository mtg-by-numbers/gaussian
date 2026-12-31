//! `gx-core::control::cast::convoke::grant`: static abilities granting convoke or improvise to spells their controller casts (CR 702.51a, 613.1f).

use gx_prog::casting::{Casting, MAX_PER_FACE, flag as cast_flag};
use gx_prog::costmod::{CostMod, flag as mod_flag, grant};
use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::{GENERIC, Leg};
use gx_prog::spell_legs::{EACH_MANA, HELPED, HELPED_X};
use gx_state::{
    event::emit::Regions,
    journal::{FullLog, Journal},
    rng::ChanceSource,
    store::{ObjRef, d01_store_identity_zones::Slot, d06_layers::ChEntry},
    zone::{self, status},
};
use gx_view::ce::part::level_src;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::super::costmods::typed::source_ctl;
use super::super::origin_sig::with_origin;
use super::super::{costs, stage, total};
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, activate};

/// The pile pool and its free mask (set = free).
pub(crate) type PatchPool<'a> = (&'a [gx_state::store::d11_copy_faces::Patch], &'a [u32]);

/// Engine point: static convoke grants are ignored (CR 702.51a).
pub(in crate::control::cast) fn grant_ignored() -> bool {
    gx_state::mutant::on("granted-tap-pay-ignored")
}

/// Engine point: static convoke grants skip their spell filter (CR 702.51a).
pub(in crate::control::cast) fn grant_any_spell() -> bool {
    gx_state::mutant::on("granted-tap-pay-any-spell")
}

/// Engine point: static convoke grants reach every player's spells (CR 702.51a, 613.1f).
pub(in crate::control::cast) fn grant_any_controller() -> bool {
    gx_state::mutant::on("granted-tap-pay-any-controller")
}

/// What lets permanents be tapped to pay for one spell or ability.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TapPay {
    /// The spell's card and face.
    face: (u16, u8),
    /// Whether that face's own records count.
    printed: bool,
    /// What a static ability gives it, [`grant`] bits.
    grants: u8,
    /// For how many generic mana an untapped artifact or creature each may still be tapped by a
    /// [`HELPED`] part of its cost (CR 701.67a, 701.67b).
    help: u8,
    /// The permanent that the ability's own {T} needs, which so can't be tapped to help (CR 602.2b).
    kept: Option<u16>,
}

impl TapPay {
    /// That of a spell which is not begun, with the additional cost its face makes it pay.
    pub(crate) fn of(prog: &dyn Program, face: (u16, u8), printed: bool, grants: u8) -> Self {
        let own: &[Casting] = if printed {
            prog.casting(face.0, face.1)
        } else {
            &[]
        };
        let due = own.iter().filter(|c| c.flags & cast_flag::ADDITIONAL != 0);
        Self {
            face,
            printed,
            grants,
            help: due.map(|c| helped(&c.alt)).max().unwrap_or(0),
            kept: None,
        }
    }

    /// That of an ability, or of a cost that an instruction makes, with the part [`HELPED`] of `help`; `slot`
    /// has its source, which `taps` as a part of the cost.
    pub(crate) fn ability(help: u8, (slot, taps): (u16, bool)) -> Self {
        // Engine point (CR 602.2b, wrong): that one helps too.
        let kept = taps && !gx_state::mutant::on("source-tapped-to-help-too");
        // Engine point (CR 602.2b, wrong): artifacts help by such a part as well.
        let each =
            u16::from(help) == EACH_MANA && !gx_state::mutant::on("artifacts-help-for-each-mana");
        let (grants, help) = if each { (grant::CONVOKE, 0) } else { (0, help) };
        Self {
            face: (0, 0),
            printed: false,
            grants,
            help,
            kept: kept.then_some(slot),
        }
    }

    /// Whether the permanent in `slot` is one that can't help.
    pub(super) fn keeps(self, slot: usize) -> bool {
        self.kept.is_some_and(|k| usize::from(k) == slot)
    }

    /// The same with the part `l` of its cost as well.
    pub(crate) fn with(self, l: Option<&Leg>) -> Self {
        let help = self.help.max(l.map_or(0, helped));
        Self { help, ..self }
    }

    pub(crate) fn has(self, prog: &dyn Program, delve: bool) -> bool {
        // Delve given counts only where delve is asked for (CR 702.66a).
        let given = if delve {
            self.grants
        } else {
            self.grants & !grant::DELVE
        };
        given != 0
            || self.help != 0
            || (self.printed
                && chars::casting_active(prog, self.face.0, self.face.1)
                    .any(|c| printed_tap_pay(c) || (delve && c.delve())))
    }

    /// Whether the spell's own or granted delve helps too (CR 702.66a).
    pub(crate) fn delves(self, prog: &dyn Program) -> bool {
        self.grants & grant::DELVE != 0 || self.own_delve(prog)
    }

    /// Whether the spell's own delve helps.
    pub(crate) fn own_delve(self, prog: &dyn Program) -> bool {
        self.printed && super::super::delve::has_delve(prog, self.face.0, self.face.1)
    }

    /// The spell's card and face.
    pub(crate) const fn face(self) -> (u16, u8) {
        self.face
    }

    /// How many permanents that only a [`HELPED`] part lets help do so at most (CR 701.67b); 0 without
    /// such a part.
    pub(crate) fn most(self) -> u8 {
        // Engine point (wrong): they pay for any generic mana of the total.
        if self.help != 0 && gx_state::mutant::on("waterbend-pays-any-generic") {
            return u8::MAX;
        }
        self.help
    }

    /// Whether [`Self::most`] is a limit where the total has `generic` generic mana.
    pub(crate) fn capped(self, generic: u16) -> bool {
        let n = self.most();
        n != 0 && u16::from(n) < generic
    }
}

/// How many generic mana permanents may help to pay for the cost part `l` ([`HELPED`]), 0 for any other, and
/// [`EACH_MANA`] for that one alone.
pub(in crate::control) fn helped(l: &Leg) -> u8 {
    // Engine point (CR 701.67a, wrong): nothing is tapped to help.
    if l.kind == HELPED && !gx_state::mutant::on("helpers-forgotten") {
        // CR 107.3a: an X of so many is held one below that.
        let most = if l.n == EACH_MANA && l.filter.is_any() {
            EACH_MANA
        } else {
            EACH_MANA - 1
        };
        l.n.min(most) as u8
    } else {
        0
    }
}

/// [`helped`] of the parts that the spell `o`, cast in frame `f`, pays (CR 601.2b: an additional cost the
/// player chose to pay counts too).
pub(in crate::control::cast) fn due<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> u8 {
    let prog = cx.env.derive.prog;
    let s = cx.g.regions().slots.get(usize::from(o.slot));
    let own = s.map_or(&[][..], |s| prog.casting(s.card, s.face));
    if own
        .iter()
        .all(|r| ![HELPED, HELPED_X].contains(&r.alt.kind))
    {
        return 0;
    }
    let legs = costs::own_legs(cx, f, o);
    legs.iter().flatten().map(helped).max().unwrap_or(0)
}

/// Whom a [`HELPED`] part lets help, each for a generic mana: an artifact or creature (CR 701.67a). No other
/// record names both.
const HELPERS: u16 = 1 | 1 << 3;

/// Whether a permanent of `types` helps by the record for [`HELPERS`] alone, if at all, so that it is one of
/// those a payment has [`room`] for.
pub(super) fn limited(recs: &[Casting], types: u16) -> bool {
    // Engine point (CR 701.67b, wrong): one that improvises too is limited.
    let any = gx_state::mutant::on("waterbend-limits-what-improvises");
    let other = |r: &&Casting| r.per_types != HELPERS;
    any || recs.iter().filter(other).all(|r| types & r.per_types == 0)
}

/// How many such permanents help at most ([`TapPay::most`]).
pub(super) fn room(recs: &[Casting]) -> u8 {
    let mine = recs.iter().find(|r| r.per_types == HELPERS);
    mine.map_or(0, |r| r.pips[GENERIC])
}

/// Whether the casting record `c` lets permanents help to pay for its spell.
pub(in crate::control::cast) fn helps(c: &Casting) -> bool {
    c.tap_pay() || c.flags & cast_flag::ADDITIONAL != 0 && helped(&c.alt) != 0
}

/// Whether printed casting record `c` is a convoke or improvise record
/// (CR 702.51a, 702.126a). Engine point (wrong): every such record is
/// ignored, so the spell has neither.
#[inline(always)]
fn printed_tap_pay(c: &Casting) -> bool {
    c.tap_pay() && !gx_state::mutant::on("convoke-ignored")
}

/// Active `TAP_PAY` records (printed + granted, deduplicated per CR 702.51d, 702.126c).
pub(super) fn collect(prog: &dyn Program, tp: TapPay) -> ([Casting; MAX_PER_FACE], usize) {
    let (mut recs, mut n) = ([Casting::NONE; MAX_PER_FACE], 0usize);
    let mut push = |r: Casting| {
        if !recs.get(..n).is_some_and(|s| s.contains(&r))
            && let Some(d) = recs.get_mut(n)
        {
            (*d, n) = (r, n + 1);
        }
    };
    if tp.printed {
        chars::casting_active(prog, tp.face.0, tp.face.1)
            .filter(|c| printed_tap_pay(c))
            .for_each(|&c| push(c));
    }
    let mk = |per_types, pips| Casting {
        flags: cast_flag::TAP_PAY,
        pips,
        per_types,
        ..Casting::NONE
    };
    if tp.grants & grant::CONVOKE != 0 {
        push(mk(1 << 3, [1, 1, 1, 1, 1, 0, 0, 1]));
    }
    if tp.grants & grant::IMPROVISE != 0 {
        push(mk(1, [0, 0, 0, 0, 0, 0, 0, 1]));
    }
    if tp.help != 0 {
        push(mk(HELPERS, [0, 0, 0, 0, 0, 0, 0, tp.most()]));
    }
    (recs, n)
}

fn row_grants<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    (si, s, cf, mods, ctl): (u16, &Slot, (u16, u8), &[CostMod], u8),
    (o, ss, e, from): (ObjRef, &Slot, &ChEntry, Option<u8>),
) -> u8 {
    let mine = if ctl == ss.controller() {
        mod_flag::YOU
    } else {
        mod_flag::OPPONENTS
    };
    let (level, id, mut out) = (
        chars::level_of(prog, s.ctl_base),
        (u32::from(s.incarnation) << 16) | u32::from(si),
        0u8,
    );
    for (at, m) in mods.iter().enumerate() {
        if m.grant == 0
            || (m.flags & mine == 0 && !grant_any_controller())
            || !chars::record_active(prog, level, cf, level_src::COST_MOD, at as u8)
        {
            continue;
        }
        let mut fx = FilterCx {
            controller: ctl,
            ..FilterCx::default()
        };
        if m.filter.reads_chosen() {
            crate::chosen::set_cx(
                &mut fx,
                crate::chosen::marks_of(&crate::chosen::choices(r), id),
            );
        }
        let ok = grant_any_spell() || {
            let mut c = chars::candidate(prog, e, o.to_u32(), &m.filter, Some(ss));
            if let Some(z) = from.filter(|_| m.filter.reads_cast_from()) {
                c.sig = with_origin(c.sig, z, None);
            }
            pf::test(&m.filter, &c, &fx)
        };
        if ok && !grant_ignored() {
            out |= m.grant;
        }
    }
    out
}

/// Whether a static ability gives the spell `o` convoke, whatever its face has (CR 702.51a,
/// 611.3a). `from` is the zone it was cast from. Expects fresh `chars`.
#[cold]
#[inline(never)]
pub(crate) fn has_granted_convoke<B: ?Sized>(
    r: &Regions<'_, B>,
    v: (&View<'_>, PatchPool<'_>),
    prog: &dyn Program,
    (o, from): (ObjRef, Option<u8>),
) -> bool {
    grants_on_stack(r, v, prog, o, from) & grant::CONVOKE != 0
}

/// The modifiers of face `cf` of the source `s` in slot `si` and the seat they count for, when one of them gives a spell a way to pay.
#[inline(always)]
fn granting<'p>(
    prog: &'p dyn Program,
    v: &View<'_>,
    (s, si): (&Slot, u16),
    cf: (u16, u8),
) -> Option<(&'p [CostMod], u8)> {
    let mods = prog.cost_mods(cf.0, cf.1);
    mods.iter()
        .any(|m| m.grant != 0)
        .then(|| source_ctl(v, (s, si), false).map(|ctl| (mods, ctl)))
        .flatten()
}

/// Whether some card of the program gives spells a way to pay at all ([`gx_prog::side::PAY_GRANT`]).
#[inline]
pub(in crate::control::cast) fn any_given(prog: &dyn Program) -> bool {
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::PAY_GRANT) != 0
}

fn grants_on_stack<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, (patches, patches_free)): (&View<'_>, PatchPool<'_>),
    prog: &dyn Program,
    o: ObjRef,
    from: Option<u8>,
) -> u8 {
    if !any_given(prog) {
        return 0;
    }
    let (copies, mut grants) = (chars::copies(v.ce_orders), 0u8);
    let (Some(ss), Some(e)) = (
        r.slots.get(usize::from(o.slot)),
        chars::get(v, usize::from(o.slot)),
    ) else {
        return 0;
    };
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        let Some((s, cf, mods, ctl)) = r
            .slots
            .get(usize::from(si))
            .filter(|s| s.status & status::PHASED_OUT == 0)
            .and_then(|s| {
                let cf = chars::ability_face(prog, copies, s, v.chars, usize::from(si))?;
                granting(prog, v, (s, si), cf).map(|(mods, ctl)| (s, cf, mods, ctl))
            })
        else {
            continue;
        };
        grants |= row_grants(r, prog, (si, s, cf, mods, ctl), (o, ss, &e, from));
    }
    if gx_state::event::emit::patch::any_part(patches_free) {
        // CR 702.140e: a merged permanent has the modifiers of every component.
        let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
        let merged = |&si: &u16| {
            let s = r.slots.get(usize::from(si))?;
            (s.status & status::PHASED_OUT == 0).then_some((s, si))
        };
        for (s, si) in field.iter().filter_map(merged) {
            let at = (copies, patches);
            for cf in chars::lower_ability_faces(prog, at, s, v.chars, usize::from(si)) {
                if let Some((mods, ctl)) = granting(prog, v, (s, si), cf) {
                    grants |= row_grants(r, prog, (si, s, cf, mods, ctl), (o, ss, &e, from));
                }
            }
        }
    }
    grants
}

/// Active `TAP_PAY` records (printed + granted) for stack spell `o` (CR 702.51a).
pub fn spell_records<G: GameStore>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    o: ObjRef,
) -> ([Casting; MAX_PER_FACE], usize) {
    let Some(s) = g.regions().slots.get(usize::from(o.slot)) else {
        return ([Casting::NONE; MAX_PER_FACE], 0);
    };
    let (c, f, p) = (s.card, s.face, s.status & status::FACE_DOWN == 0);
    let r = g.regions();
    let (patches, patches_free) = (&*r.patches, &*r.patches_free);
    let grants = grants_on_stack(&r, (v, (patches, patches_free)), prog, o, None);
    collect(prog, TapPay::of(prog, (c, f), p, grants))
}

/// [`TapPay`] of the payment of frame `f` (`pull`: pull `Chars` when `has_cost_mods` is set). From the
/// moment its total is locked the frame says what a [`HELPED`] part still allows ([`total::help`]).
#[inline]
pub(super) fn frame_info<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    pull: bool,
) -> Result<Option<TapPay>, StepError> {
    if f.kind == FrameKind::Activate {
        let help = match f.pc {
            activate::stage::MANA => total::help(cx.g.regions().frames, f),
            // CR 107.3a: as many as an X would be that is not announced yet.
            activate::stage::ANNOUNCE => activate::xcost::helped(cx, f),
            _ => 0,
        };
        if help == 0 {
            return Ok(None);
        }
        return Ok(activate::frame_ability(cx, f).map(|ab| {
            let slot = activate::costs::who(cx, f, &ab).1;
            TapPay::ability(help, (slot, ab.tap))
        }));
    }
    if (!cx.env.has_casting && !cx.env.has_cost_mods) || f.kind != FrameKind::Cast {
        return Ok(None);
    }
    if pull && cx.env.has_cost_mods {
        cx.pull(ViewId::Chars)?;
    }
    let o = super::super::obj(cx, f);
    let Some(s) = cx.g.regions().slots.get(usize::from(o.slot)) else {
        return Ok(None);
    };
    let (c, fa, p) = (
        s.card,
        s.face,
        cx.env.has_casting && s.status & status::FACE_DOWN == 0,
    );
    let from = cx.read(f.at as usize + super::super::FROM, 1) as u8;
    let grants = {
        let prog = cx.env.derive.prog;
        let r = cx.g.regions();
        let (patches, patches_free) = (&*r.patches, &*r.patches_free);
        grants_on_stack(
            &r,
            (&cx.d.view(), (patches, patches_free)),
            prog,
            o,
            Some(from),
        )
    };
    if !p && grants == 0 {
        return Ok(None);
    }
    let help = if f.pc >= stage::MANA {
        total::help(cx.g.regions().frames, f)
    } else if p {
        due(cx, f, o)
    } else {
        0
    };
    Ok(Some(TapPay {
        face: (c, fa),
        printed: p,
        grants,
        help,
        kept: None,
    }))
}
