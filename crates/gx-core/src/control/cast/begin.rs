//! `gx-core::control::cast::begin`: a cast starts (CR 601.2), split into
//! its checks and its writes so `apply`'s unguarded answer runs the checks
//! before `ChoiceMade` (04 "apply").
//!
//! Design: [04-control-stack.md](../../../../../docs/hld/04-control-stack.md).

use gx_state::event::emit::open_mark_logged;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;

use super::{FACE, FLAGS, FROM, H, MARK, OBJ, SEAT, faces, stage};
use crate::control::{Ctx, FrameKind, GameStore, StepError};
use crate::target;

/// Starts casting for `seat` the card the cast operand `arg` names (its
/// slot, face and cast-as mode, `faces::split`; CR 601.2, 601.2a): checks the
/// slot ([`prepare`]), opens the undo mark, then pushes the `Cast` frame at
/// stage 0 with the mark and the zone it is cast from in it ([`open`]). A
/// refused push rolls the mark back, so no error path leaves it open.
pub fn begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Result<(), StepError> {
    let r = chosen(cx, seat, arg)?;
    open(cx, r)
}

/// A cast [`prepare`] accepted: what [`open`] writes.
#[derive(Clone, Copy, Debug)]
pub struct Ready {
    seat: u8,
    obj: ObjRef,
    pub(super) from: u8,
    /// The frame's first `flags` (05-cast-frame.toml), written with the
    /// frame so no write follows the mark (F24).
    pub(super) flags: u8,
    pub(super) face: u8,
    /// The cast-as mode the frame and then `PushSpell` write (`faces::split`'s,
    /// or a mode past the operand's nibble such as `origin::MADNESS`).
    pub(super) cast_as: u8,
    /// The permanent type a graveyard permission spends, one more than its
    /// index (0 for none; `origin::top_permit`).
    burn: u8,
    /// What a permission on the card makes of its cost where `cast_as` is the face's own mode
    /// ([`super::price`]), and whether it gives the spell haste.
    pub(super) price: u16,
    /// The row of a permission to play one card of several that this cast uses up
    /// (`origin::permit::used`); only a player's own action has one ([`chosen`]).
    one: Option<u16>,
    /// What a standing exile permission has the permanent enter with (`enters::FINALITY`, CR
    /// 122.1h, 614.1c); only a player's own action has one ([`chosen`]).
    enters: u8,
}

impl Ready {
    /// Whether [`open`] spends a per-turn play-permission allowance (`LinkSet`),
    /// which may stall on link-table capacity.
    #[inline(always)]
    pub(in crate::control) fn burns(&self) -> bool {
        self.burn != 0 || self.one.is_some()
    }
}

/// [`prepare`] of the cast a player with priority chose, with the permission it uses up (CR 601.3). An
/// effect that has a player cast a card as it resolves uses none.
pub fn chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Result<Ready, StepError> {
    // Changed in place: a `Ready` is too large to be taken out of the result and put back for each cast.
    let mut made = prepare(cx, seat, arg);
    if let Ok(r) = &mut made {
        // CR 601.3c: whether the cast needs the card's own flash-for permission, read before the card moves. Only a
        // cast by priority is asked for its time (CR 608.2g).
        let top = by_top_rule(r.cast_as, r.burn, r.price);
        r.flags |= super::flash_for::begin_flag(cx, seat, (r.obj.slot, r.face), top)?;
    }
    if let Ok(r) = &mut made {
        let own = in_own_yard(cx, seat, r);
        let (_, nibble, mode) = faces::split(arg);
        let card =
            cx.g.regions()
                .slots
                .get(usize::from(r.obj.slot))
                .map(|s| s.card);
        if let Some(card) = card
            && super::origin::permit::may_be_by(cx.env.derive.prog, card, r.from, mode, nibble, own)
        {
            let how = (r.cast_as, nibble, r.price, r.flags & super::flag::FREE != 0);
            r.one = super::origin::permit::used(cx, seat, (r.obj.slot, r.face), Some(how)).one;
        }
    }
    // CR 601.3b, 614.1c: what the rules beside the top-of-library permission used have its permanent enter
    // with: the plain or `RIDER` way reads one permission, a limited or granting way its own (`Way::Own`).
    let top_enters = if let Ok(r) = &made
        && r.cast_as == super::origin::TOP
    {
        let way = if !by_top_rule(r.cast_as, r.burn, r.price) {
            super::origin::top_permit::Way::Own
        } else {
            let (_, _, mode) = faces::split(arg);
            if mode == super::origin::top_permit::RIDER {
                super::origin::top_permit::Way::Rider
            } else {
                super::origin::top_permit::Way::Plain
            }
        };
        cx.g.regions()
            .slots
            .get(usize::from(r.obj.slot))
            .map(|s| (r.seat, (r.obj.slot, s.card, r.face), way))
    } else {
        None
    };
    if let Some((seat, at, way)) = top_enters {
        let bits = super::origin::top_permit::enters_for(cx, seat, at, way)?;
        if let Ok(r) = &mut made {
            r.enters |= bits;
        }
    }
    // CR 122.1h, 614.1c: finality counter rider of a standing exile permission (covering printed,
    // multi-face, prototype, adventure, and face-down casts from exile, excluding unrelated exile
    // permissions and casts during resolution).
    if let Ok(r) = &mut made
        && r.from == crate::exec::zone_code::EXILE
        && !matches!(
            r.cast_as,
            super::origin::foretell::CAST_AS
                | super::origin::plot::CAST_AS
                | super::origin::exile_permit::HELD_CAST_AS_TWO
                | super::origin::MADNESS
        )
        && super::origin::exile_rule::finality(cx, seat, (r.obj.slot, r.face))
    {
        r.enters |= gx_prog::player_rule::enters::FINALITY;
    }
    made
}

/// Whether a cast of these parts is made by a permission over the library's top card that grants no keyword.
fn by_top_rule(cast_as: u8, burn: u8, price: u16) -> bool {
    cast_as == super::origin::TOP && burn == 0 && price & super::price::GAINS_HASTE == 0
}

/// Whether the card that `seat` casts by `r` is in their own graveyard.
fn in_own_yard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    r: &Ready,
) -> bool {
    let slot = cx.g.regions().slots.get(usize::from(r.obj.slot));
    slot.is_some_and(|s| s.zone == gx_state::zone::graveyard(usize::from(seat)))
}

/// What the operand `(slot, face nibble, mode)` of a cast names, each way of casting reading it in turn: the
/// face, the cast-as mode, the allowance it burns, the frame's first flags and its price bits.
fn read_operand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face, cast_as): (u16, u8, u8),
) -> Result<(u8, u8, u8, u8, u16), StepError> {
    // CR 118.9, 205.2a: a static play permission's mode makes its own frame flags.
    let (face, burn, flags, cast_as) =
        super::origin::top_permit::faces::begin(cx, seat, (slot, face, cast_as));
    // CR 702.170d: a plotted card's cast (face nibble 2 under the impulse
    // mode), without paying its mana cost.
    let (face, cast_as, free, price) = super::origin::faced::begin(cx, seat, (slot, face, cast_as));
    let flags = flags | free;
    // CR 611.2c: a permission that gives the spell haste.
    let (burn, price) = super::origin::top_permit::grant::begin(burn, price);
    // CR 702.143a: a foretold card's cast (face nibble 1 under the impulse mode).
    let (face, cast_as) = super::origin::foretell::begin(face, cast_as);
    // CR 609.4b: a held permission's cast that spends mana of any type (face
    // nibble 3 under the impulse mode).
    let (face, cast_as) = super::origin::exile_permit::begin(face, cast_as);
    // CR 723.3c: the copy of a prepared permanent's prepare spell, cast from exile.
    let (face, cast_as) = super::origin::prepared::begin(face, cast_as);
    // CR 702.81a: a retrace cast (face nibbles 1, 7 and 8 under the yard mode).
    let (face, cast_as, retraced) =
        super::origin::retrace::begin(cx.env.derive.prog, cx.g, (slot, face, cast_as));
    let price = price | retraced;
    // CR 702.133a: a jump-start cast (face nibbles 2, 9 and 10 under the yard mode).
    let (face, cast_as) = super::origin::jumpstart::begin(face, cast_as);
    // CR 702.138a: an escape cast (face nibble 3 under the yard mode).
    let (face, cast_as) = super::origin::escape::begin(face, cast_as);
    // CR 702.34a: a cast with a given flashback (face nibbles 4 to 6 under the yard mode).
    let (face, cast_as) = super::origin::given::begin(face, cast_as);
    // CR 702.138a, 702.180a, 702.187b: an escape, harmonize or mayhem it was given (face nibbles 1 to 12
    // under the flashback mode).
    let (face, cast_as, how) = super::origin::given::costed::begin(cx, (slot, face, cast_as))?;
    let price = price | how;
    Ok((face, cast_as, burn, flags, price))
}

/// [`begin`]'s checks, writing nothing: every refusal of [`begin`] that is
/// not a capacity one happens here.
pub fn prepare<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Result<Ready, StepError> {
    let (slot, face, cast_as) = faces::split(arg);
    // A cast in no mode names no permission and no other way to cast: nothing below reads its operand as
    // anything but the face. Every test run holds the two ways equal.
    let (face, cast_as, burn, flags, price) = if cast_as == gx_state::event::emit::cast_as::NORMAL {
        let plain = (face, cast_as, 0, 0, super::price::OWN);
        debug_assert_eq!(
            read_operand(cx, seat, (slot, face, cast_as)).ok(),
            Some(plain)
        );
        plain
    } else {
        read_operand(cx, seat, (slot, face, cast_as))?
    };
    // CR 609.4b, 702.162a: keep a held permission's any-type/any-colour spend on a mode of its own.
    let price = if super::price::alone(price) == super::price::OWN && flags & super::flag::FREE == 0
    {
        price | super::origin::exile_permit::held_price(cx, seat, (slot, face, cast_as))
    } else {
        price
    };
    let r = cx.g.regions();
    let s = r.slots.get(slot as usize).ok_or(StepError::OutOfRange)?;
    let from = target::code_of(s.zone, r.n).unwrap_or(crate::exec::zone_code::HAND);
    let (incarnation, obj) = (s.incarnation, slot);
    // Engine point (CR 608.2g): wrong, a cast during a resolution needs a permission for its time too.
    let flags = match gx_state::mutant::on("resolving-cast-uses-own-flash") {
        true => {
            let top = by_top_rule(cast_as, burn, price);
            flags | super::flash_for::begin_flag(cx, seat, (slot, face), top)?
        }
        false => flags,
    };
    let obj = ObjRef {
        slot: obj,
        incarnation,
    };
    Ok(Ready {
        seat,
        obj,
        from,
        flags,
        face,
        cast_as,
        burn,
        price,
        one: None,
        enters: 0,
    })
}

fn put(body: &mut [u8], at: usize, v: &[u8]) {
    if let Some(b) = body.get_mut(at..at + v.len()) {
        b.copy_from_slice(v);
    }
}

/// [`begin`]'s writes: the undo mark, then the `Cast` frame. Its only
/// refusals are capacity ones (a mark level, the frame stack).
pub fn open<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: Ready,
) -> Result<(), StepError> {
    let h = open_mark_logged::<J, L, G>(cx.g, cx.log).map_err(StepError::Stall)?;
    let mut body = [0u8; CastFrame::SIZE - H];
    put(&mut body, OBJ - H, &r.obj.to_u32().to_le_bytes());
    put(&mut body, SEAT - H, &[r.seat]);
    put(&mut body, MARK - H, &h.0.to_le_bytes());
    put(&mut body, FROM - H, &[r.from]);
    put(&mut body, FLAGS - H, &[r.flags]);
    put(&mut body, FACE - H, &[r.face, r.cast_as]);
    super::price::put(&mut body, r.price);
    if let Err(e) = cx.push(FrameKind::Cast, stage::PROPOSE, &body) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    if let Err(e) = spend(cx, &r) {
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}

/// Takes what the cast of `r` is by, under its mark: the cost that a permission names, and the permission's use.
fn spend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    r: &Ready,
) -> Result<(), StepError> {
    // CR 118.9: the cost that a permission over exile names, while the card still lies there.
    if super::price::for_cost(r.price) {
        super::origin::exile_permit::take_cost(cx, r.seat, (r.obj.slot, r.face))?;
    }
    // CR 118.9, 608.2g: or the cost that the effect names which has the card cast. Engine point: wrong, it is cast for
    // its mana cost.
    if let Some((slot, at)) = cx.env.cost_for
        && slot == r.obj.slot
        && !gx_state::mutant::on("named-cost-is-the-mana-cost")
    {
        super::origin::exile_permit::take_at(cx, at)?;
    }
    // CR 601.2b, 702.34a: the written cost of a flashback the card was given.
    if super::price::how_in(cx.g, r.obj.slot) == Some(super::origin::given::costed::How::Flashback)
    {
        super::origin::given::costed::taken(cx, r.obj.slot)?;
    }
    // CR 601.3: the allowance a graveyard permission spends, under the cast's mark.
    super::origin::top_permit::burn(cx, r.seat, r.obj, r.burn)?;
    if r.enters != 0 {
        super::price::give_enters(cx, r.enters)?;
    }
    // CR 601.3: the play of one card uses its permission up, also under the mark.
    super::origin::permit::use_up(cx, r.one)
}

/// The row that takes the card of the `PushSpell` row `ev` out of its zone: `ev`, but for a card in exile with the
/// Attraction back, which is never put on the stack (CR 718.6). That one is proposed as the move it is, and the
/// entry of the rule (`gx_view::repl_index::junkyard`) sends it to its owner's junkyard.
/// Cost: the zone of the card, and one flag test for a card cast from exile.
fn to_the_junkyard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    ev: gx_state::event::Event,
) -> gx_state::event::Event {
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    let prog = cx.env.derive.prog;
    let r = cx.g.regions();
    let there = |s: &gx_state::store::d01_store_identity_zones::Slot| {
        s.zone == zone::exile(r.n)
            && gx_view::attraction::any(prog)
            && gx_view::repl_index::junkyard::here(prog, s, r.n)
    };
    let si = usize::from(ObjRef::from_u32(ev.a).slot);
    // Engine point (CR 718.6): wrong, an Attraction card is put on the stack as any other.
    if !r.slots.get(si).is_some_and(there) || gx_state::mutant::on("attraction-is-put-on-the-stack")
    {
        return ev;
    }
    let stack = pack_dest(zone::stack(r.n), Pos::Top);
    // There is no cause for a cast: `Effect` stands for it, as in the fold of a `PushSpell`.
    gx_state::event::Event::zone_move(0, ev.a, stack, Cause::Effect)
}

/// Proposes a `PushSpell` row `ev` (CR 601.2a) through `act` for the `Cast`
/// frame at `at`. Only for `PushSpell` (not `CastCommitted`, which uses
/// `step::propose_one`): a commander cast from a graveyard or exile with its
/// 903.9a return pending also gets, in the same batch, the `Undesignate`
/// that clears it (CR 903.9a: once cast it is no longer offered the command
/// zone). A card face down in exile that is not cast face down is turned
/// face up first, in the same batch (CR 406.3a: just before it is played),
/// under the cast's mark: a cast that is not made takes it back with the
/// rest (CR 601.2e, 734.1), so the card stays hidden. Cost: the cast slot's
/// `cmdr`, `status` and `zone` bytes; a face-up non-commander adds nothing.
pub fn push_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    ev: gx_state::event::Event,
) -> Result<crate::control::step::Proposed, StepError> {
    use gx_state::event::emit::{cast_as, commander as cmdr};
    use gx_state::event::{EventKind as K, designation};
    use gx_state::zone::{self, status};
    let (up, undo) = {
        let r = cx.g.regions();
        let o = ObjRef::from_u32(ev.a);
        let s = r.slots.get(usize::from(o.slot));
        // CR 406.3a: `c`'s high byte is the cast-as mode (`PushSpell`).
        let up = s.is_some_and(|s| {
            s.status & status::FACE_DOWN != 0
                && s.zone == zone::exile(r.n)
                && (ev.c() >> 8) as u8 != cast_as::FACE_DOWN
        }) && !gx_state::mutant::on("played-exile-card-stays-face-down");
        let undo = s.and_then(|s| {
            let k = cmdr::index_of(s.cmdr)?;
            let owner = s.owner();
            let pending = r
                .seats
                .get(usize::from(owner))
                .is_some_and(|x| cmdr::flags(x) & cmdr::return_bit(k) != 0);
            (pending && cmdr::returns_from(s.zone, r.n)).then(|| {
                gx_state::event::Event::new(K::Undesignate, 0)
                    .with_seat(owner)
                    .with_c(u32::from(designation::CMDR_RETURN) | 1 << (8 + k))
            })
        });
        (up, undo)
    };
    // CR 601.2i: the permanent whose prepare-spell copy this is stops being
    // prepared as the copy becomes a spell, in the cast's own batch.
    let unprepare =
        super::origin::prepared::unprepare(cx.g, ObjRef::from_u32(ev.a), (ev.c() >> 8) as u8);
    let ev = to_the_junkyard(cx, ev);
    let step = crate::control::step::stage;
    let mut n = 0;
    if up {
        step(
            cx,
            n,
            gx_state::event::Event::new(K::TurnFaceUp, 0).with_a(ev.a),
        )?;
        n += 1;
    }
    step(cx, n, ev)?;
    n += 1;
    if let Some(u) = undo {
        step(cx, n, u)?;
        n += 1;
    }
    if let Some(u) = unprepare {
        step(cx, n, u)?;
        n += 1;
    }
    crate::control::step::propose(cx, at, n)
}
