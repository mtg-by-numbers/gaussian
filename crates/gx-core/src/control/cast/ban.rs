//! `gx-core::control::cast::ban`: "[a player] can't cast [some] spells" of a
//! permanent on the battlefield (CR 101.2, 601.3; `player_rule::kind::CANT_CAST`).
//!
//! "Can't" beats every permission, so the ban is asked in the few places every
//! cast goes through and never by one way of casting:
//!
//! - [`list`] stands in front of the priority listing (`list_help`), which holds
//!   the casts from every zone and by every permission, and drops the banned ones;
//! - [`price`] stands in the test of a cast during a resolution
//!   (`resolving::face_payable`, `origin::madness::payable`; CR 608.2g);
//! - [`could_begin`] in suspend's special action (CR 702.62a), which asks whether
//!   the card could begin to be cast;
//! - [`allows`] at the 601.2e check of every cast, over the finished spell.
//!
//! A choice made while casting can take the spell out of the ban (CR 601.3a):
//! each face, half and face-down cast is a listed action of its own, asked as the
//! spell it would be, and a spell with `{X}` may begin when some X that can be
//! paid escapes (CR 202.3e). A lower X is taken back at 601.2e. A copy of a spell
//! is not cast, so nothing here is asked of it (CR 707.10).
//!
//! Cost: one bit of `Program::rare` per listing and per check for a program with
//! no such permanent; otherwise one walk of the battlefield per seat.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{self, Candidate, FilterCx};
use gx_prog::player_rule::{PlayerRule, ban, kind};
use gx_prog::spell::{GENERIC, Spell};
use gx_state::event::emit::cast_as;
use gx_state::journal::{CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::ce::part::{layout, split};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId};

use super::{begin, costmods, faces, flag, origin, turn_bound};
use crate::control::activate::Afford;
use crate::control::{Ctx, GameStore, StepError, commander, player_rules};
use crate::legal::{Sink, arg_of};

/// Most different bans that bind one player at once; copies of one permanent
/// count once. One more is a counted capacity stall (D6), never a lost rule.
const MAX_BANS: usize = 8;

/// Most casts the filtered listing holds; a longer list reads the rest one by one.
const HELD: usize = 128;

/// The spell a cast would make: its card, the face and the cast-as mode.
type Asked = (u16, u8, u8);

/// Where one ban is: `Program::player_rules(card, face)[idx]`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Row {
    card: u16,
    face: u8,
    idx: u8,
}

/// The listing of a seat's casts as if no ban were there.
type Walk<J, L, G, C> = fn(&mut Ctx<'_, '_, J, L, G, C>, u8, &mut Sink, Option<&mut Afford>);

/// The bans that bind one player now, at least one.
pub(super) struct Bans<'p> {
    prog: &'p dyn Program,
    rows: [Row; MAX_BANS],
    n: usize,
}

/// The bans that bind `caster` now; `None` for none, with one program read when
/// no card of the program has one.
fn of<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    caster: u8,
) -> Result<Option<Bans<'p>>, StepError> {
    let prog = cx.env.derive.prog;
    if prog.rare() & gx_prog::rare::CAST_BAN == 0 || turn_bound::unrestricted() {
        return Ok(None);
    }
    walk(cx, prog, caster)
}

/// [`of`] for a program with such a card.
#[cold]
#[inline(never)]
fn walk<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn Program,
    caster: u8,
) -> Result<Option<Bans<'p>>, StepError> {
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    let mut out = Bans {
        prog,
        rows: [Row::default(); MAX_BANS],
        n: 0,
    };
    let mut need = 0;
    for ctl in 0..cx.g.regions().n as u8 {
        player_rules::walk(prog, cx.g, &v, ctl, |_, (card, face), list| {
            for (idx, r) in list.iter().enumerate() {
                // Wrong on purpose under a mutant: a ban binds every player.
                if r.kind != kind::CANT_CAST
                    || !(ban::binds(r.n, ctl, caster)
                        || gx_state::mutant::on("cast-ban-binds-everyone"))
                {
                    continue;
                }
                let idx = idx as u8;
                let row = Row { card, face, idx };
                if out.rows.iter().take(out.n).any(|x| *x == row) {
                    continue;
                }
                need += 1;
                if let Some(at) = out.rows.get_mut(out.n) {
                    *at = row;
                    out.n += 1;
                }
            }
        });
    }
    if need > out.n {
        return Err(StepError::Stall(CapacityExceeded {
            what: gx_state::journal::Capacity::Pool,
            need: need as u32,
            free: MAX_BANS as u32,
        }));
    }
    Ok((out.n != 0).then_some(out))
}

impl<'p> Bans<'p> {
    /// Whether some ban covers the spell `c`.
    fn cover(&self, c: &Candidate) -> bool {
        let rules = |r: &Row| -> Option<&'p PlayerRule> {
            let list = self.prog.player_rules(r.card, r.face);
            list.get(usize::from(r.idx))
        };
        // A ban's filter reads the spell alone (types, colours, mana value), so
        // whose permanent it is does not matter to it.
        let fx = FilterCx::default();
        let mut on = self.rows.iter().take(self.n).filter_map(rules);
        on.any(|r| filter::test(&r.filter, c, &fx))
    }

    /// The least X with which the cast `asked` makes a spell no ban covers (CR
    /// 601.3a, 202.3e), 0 for a cast without the choice; `None` when every one is
    /// covered. `x` is whether an X can be chosen: it is 0 when the mana cost is
    /// not paid (CR 107.3b).
    fn escape(&self, caster: u8, asked: Asked, x: bool) -> Option<u8> {
        let (card, face, mode) = asked;
        let mut c = candidate(self.prog, caster, asked);
        // The symbols count in the mana value of a spell that shows them.
        let per = match self.prog.spell(card, face) {
            Some(s) if x && mode != cast_as::FACE_DOWN => s.x,
            _ => 0,
        };
        // Wrong on purpose under a mutant: X is not looked at.
        let most = if per == 0 || gx_state::mutant::on("cast-ban-reads-x-as-zero") {
            0
        } else {
            u8::MAX
        };
        let base = c.mana_value;
        (0..=most).find(|&x| {
            c.mana_value = base.saturating_add(x.saturating_mul(per));
            !self.cover(&c)
        })
    }
}

/// The spell `asked` as it would be on the stack, with X at 0: the face's own
/// values, or the face-down ones (CR 708.4). The mana value of a double-faced
/// card's back is its front's (CR 202.3b).
fn candidate(prog: &dyn Program, caster: u8, (card, face, mode): Asked) -> Candidate {
    // Wrong on purpose under a mutant: the printed card is asked about.
    let down = mode == cast_as::FACE_DOWN && !gx_state::mutant::on("cast-ban-reads-printed");
    let profile = down.then(|| prog.face_down_profile(card));
    let mut c = costmods::face_candidate(prog, caster, (card, face), profile, None, false, false);
    if face != 0 && prog.layout(card) == layout::TRANSFORMING {
        c.mana_value = prog.face(card, 0).mana_value;
    }
    c
}

/// Whether a cast in mode `mode` pays the mana cost of the face it shows, so that
/// an X in it is chosen and priced as [`payable_at`] does.
const fn pays_printed(mode: u8) -> bool {
    !matches!(
        mode,
        origin::FLASHBACK
            | origin::FREE_HAND
            | origin::MADNESS
            | origin::escape::CAST_AS
            | origin::foretell::CAST_AS
            | origin::plot::CAST_AS
            | origin::exile_permit::HELD_CAST_AS_TWO
    )
}

/// Runs the listing `walk` into `sink` without the casts a ban on `seat` covers:
/// the one place all the casts of a priority decision go through. A ban that
/// cannot be read (a capacity stall) offers no cast.
#[cold]
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut af: Option<&mut Afford>,
    walk: Walk<J, L, G, C>,
) {
    let Ok(bans) = of(cx, seat) else {
        return;
    };
    // Wrong on purpose under a mutant: the listing does not ask.
    let Some(bans) = bans.filter(|_| !gx_state::mutant::on("cast-ban-not-listed")) else {
        return walk(cx, seat, sink, af);
    };
    let mut codes = [0; HELD];
    let mut all = Sink::all(&mut codes);
    walk(cx, seat, &mut all, af.as_deref_mut());
    let n = all.count();
    for i in 0..n {
        let code = match codes.get(i as usize) {
            Some(&c) => c,
            None => {
                let mut one = Sink::nth(i);
                walk(cx, seat, &mut one, af.as_deref_mut());
                let Some(c) = one.found() else {
                    return;
                };
                c
            }
        };
        if may_list(cx, &bans, seat, arg_of(code)).unwrap_or(false) && !sink.push(code) {
            return;
        }
    }
}

/// Whether the listed cast `arg` of `seat` can end as a spell no ban covers.
fn may_list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    bans: &Bans<'_>,
    seat: u8,
    arg: u32,
) -> Result<bool, StepError> {
    let (slot, _, _) = faces::split(arg);
    // The operand's face and mode as the cast itself reads them.
    let r = begin::prepare(cx, seat, arg)?;
    let Some(card) = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card) else {
        return Ok(false);
    };
    let x = r.flags & flag::FREE == 0 && pays_printed(r.cast_as);
    let Some(least) = bans.escape(seat, (card, r.face, r.cast_as), x) else {
        return Ok(false);
    };
    if least == 0 {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let Some(mut spell) = faces::spell_at(cx.g, prog, slot, r.face) else {
        return Ok(false);
    };
    if r.from == crate::exec::zone_code::COMMAND {
        add(&mut spell, commander::tax(cx.g, slot));
    }
    add_x(&mut spell, least);
    origin::testable(cx, seat, (slot, card), &spell, true, r.face)
}

/// Adds `n` generic mana to what `spell` costs beside its mana cost.
fn add(spell: &mut Spell<'_>, n: u8) {
    if let Some(g) = spell.additional.get_mut(GENERIC) {
        *g = g.saturating_add(n);
    }
}

/// Prices X = `x` into `spell`, once for each `{X}` (CR 107.3a).
fn add_x(spell: &mut Spell<'_>, x: u8) {
    add(spell, x.saturating_mul(spell.x));
}

/// Whether `seat` may cast `spell`, the spell `asked` priced for a cast during a
/// resolution (CR 608.2g), as one no ban covers. A spell that must be cast with an
/// X above 0 for that has the least such X added to its price (CR 601.3a).
pub(super) fn price<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    asked: Asked,
    spell: &mut Spell<'_>,
) -> Result<bool, StepError> {
    let Some(bans) = of(cx, seat)? else {
        return Ok(true);
    };
    // Wrong on purpose under a mutant: a cast during a resolution is not asked.
    if gx_state::mutant::on("cast-ban-spares-a-resolution") {
        return Ok(true);
    }
    let Some(least) = bans.escape(seat, asked, spell.x != 0) else {
        return Ok(false);
    };
    add_x(spell, least);
    Ok(true)
}

/// Whether `seat` could begin to cast `card` from the hand as far as the bans go
/// (CR 702.62a, 601.3a): some face, a face-down cast or some X escapes them.
/// What the cast would cost is not asked.
pub(super) fn could_begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
) -> Result<bool, StepError> {
    let Some(bans) = of(cx, seat)? else {
        return Ok(true);
    };
    // Wrong on purpose under a mutant: suspending a card does not ask.
    if gx_state::mutant::on("cast-ban-spares-suspend") {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let lay = prog.layout(card);
    let flags = if lay == layout::SPLIT {
        prog.split_flags(card) & (split::AFTERMATH | split::FUSE)
    } else {
        0
    };
    let down = prog
        .has_face_down_cast(card)
        .then_some((0, cast_as::FACE_DOWN));
    Ok(faces::options(lay, flags, false)
        .into_iter()
        .chain([down])
        .flatten()
        .any(|(face, mode)| bans.escape(seat, (card, face, mode), true).is_some()))
}

/// CR 601.2e: whether the finished proposal `o` of `seat` is a spell no ban
/// covers, read as it is on the stack (its X, colours and types included).
pub(super) fn allows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
) -> Result<bool, StepError> {
    let Some(bans) = of(cx, seat)? else {
        return Ok(true);
    };
    // Wrong on purpose under a mutant: the finished proposal is not checked again.
    if gx_state::mutant::on("cast-ban-unchecked-at-the-end") {
        return Ok(true);
    }
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    Ok(chars::get(&v, usize::from(o.slot)).is_none_or(|e| {
        !bans.cover(&Candidate {
            sig: u128::from_le_bytes(e.signature),
            mana_value: e.mana_value,
            ..Candidate::default()
        })
    }))
}
