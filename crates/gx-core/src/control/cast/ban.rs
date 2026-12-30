//! `gx-core::control::cast::ban`: "[a player] can't cast [some] spells" of a
//! permanent on the battlefield (CR 101.2, 601.3; `player_rule::kind::CANT_CAST`).
//!
//! "Can't" beats every permission, so the ban is asked in the few places every
//! cast goes through and never by one way of casting:
//!
//! - [`list`] stands in front of the priority listing (`list_help`), which holds
//!   the casts from every zone and by every permission, and drops the banned ones;
//! - [`casting`] stands in the test of a cast during a resolution
//!   (`resolving::face_payable`, `origin::madness::payable`; CR 608.2g);
//! - [`could_begin`] in suspend's special action (CR 702.62a), which asks whether
//!   the card could begin to be cast;
//! - [`allows`] at the 601.2e check of every cast, over the finished spell.
//!
//! A choice made while casting can take the spell out of the ban (CR 601.3a):
//! each face, half and face-down cast is a listed action of its own, asked as the
//! spell it would be. A spell with `{X}` has the X its mana value needs (CR
//! 202.3e): [`window`] is one more bound on X in `candidates::feasible::x`, beside
//! the targets and the cost legs, so one question, "is there an X that all of them
//! leave, and can it be paid", decides the listing, the modes, the alternative cost
//! and the X the announcement offers. The listing asks it by running again for that
//! one spell ([`listed`]), so with the permission and the costs of the cast itself.
//! A copy of a spell is not cast, so nothing here is asked of it (CR 707.10).
//!
//! Cost: one bit of `Program::rare` per listing and per check for a program with
//! no such permanent; otherwise one walk of the battlefield per seat.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::{self, Candidate, FilterCx};
use gx_prog::player_rule::{PlayerRule, ban, kind};
use gx_state::event::emit::cast_as;
use gx_state::journal::{CapacityExceeded, FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::{layout, split};
use gx_view::ce::sticker::card_name;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Facts, Program, ViewId};

use super::origin_sig::with_own_origin;
use super::{begin, costmods, faces, flag, origin, turn_bound};
use crate::chosen::Marks;
use crate::control::activate::Afford;
use crate::control::{Ctx, GameStore, StepError, player_rules};
use crate::legal::{Sink, arg_of};

/// Most different bans that bind one player at once; copies of one permanent count once, but each
/// choice of a name or a colour counts apart (CR 607.2d). At the ninth the listing offers every cast,
/// banned ones too, and the next cast stops the game with a counted capacity stall at 601.2e (D6): no
/// wrong play goes on.
const MAX_BANS: usize = 8;

/// Most casts the filtered listing holds; a longer list reads the rest one by one.
const HELD: usize = 128;

/// The 64-value windows of X that a byte spans.
const WINDOWS: u16 = 4;

/// The spell a cast would make: who casts it, its slot and card, the face, the
/// cast-as mode and the zone code it is cast from (`exec::zone_code`).
#[derive(Clone, Copy)]
pub(in crate::control) struct Asked {
    seat: u8,
    slot: u16,
    card: u16,
    face: u8,
    mode: u8,
    from: u8,
}

/// Where one ban is: `Program::player_rules(card, face)[idx]`, and what its permanent's controller
/// chose for it when the ban asks for that (CR 607.2).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Row {
    card: u16,
    face: u8,
    idx: u8,
    chosen: Marks,
    /// The mana value that the effect keeps, of a ban on the spells with it (CR 202.3).
    mana_value: Option<u16>,
}

impl Row {
    const NONE: Self = Self {
        card: 0,
        face: 0,
        idx: 0,
        chosen: Marks::EMPTY,
        mana_value: None,
    };
}

/// Whether the ban `r` asks about a name or a number that the record of its effect keeps (CR 608.2h).
fn keeps(r: &PlayerRule) -> bool {
    r.what() == kind::CANT_CAST && r.n & ban::KEPT != 0
}

/// Calls `each` for every ban of an effect given to `ctl` that keeps what it asks about.
fn kept<G: GameStore>(
    g: &mut G,
    prog: &dyn Program,
    ctl: u8,
    mut each: impl FnMut(&PlayerRule, Row),
) {
    let r = g.regions();
    for (c, routine, x) in player_rules::seat_records(prog, (r.ce, r.ce_free), ctl) {
        let v = c.regs[0] as u16;
        for (idx, rule) in x.player_rules.iter().enumerate().filter(|(_, r)| keeps(r)) {
            let number = !rule.filter.reads_chosen_name();
            let row = Row {
                card: routine,
                face: player_rules::GRANTED_FACE,
                idx: idx as u8,
                chosen: match number {
                    true => Marks::EMPTY,
                    false => Marks::EMPTY.with(gx_prog::chosen::kind::NAME, v),
                },
                mana_value: number.then_some(v),
            };
            each(rule, row);
        }
    }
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
/// no card of the program has one. `begins`: a cast would begin now, so one that asks whether a sorcery
/// could be cast ([`ban::NOT_SORCERY_TIME`]) is asked; the spell stands on the stack from then on (CR 601.2a, 601.3).
fn of<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    caster: u8,
    begins: bool,
) -> Result<Option<Bans<'p>>, StepError> {
    let prog = cx.env.derive.prog;
    if prog.rare() & gx_prog::rare::CAST_BAN == 0 || turn_bound::unrestricted() {
        return Ok(None);
    }
    walk(cx, prog, caster, begins)
}

/// Whether `caster` could cast a sorcery now as far as the time goes (CR 307.5, 307.1).
fn sorcery_time<G: GameStore>(g: &mut G, caster: u8) -> bool {
    // Engine points: wrong, that is so always, or in the whole of the player's own turn.
    crate::control::activate::targets::sorcery_now(g, caster)
        || gx_state::mutant::on("sorcery-time-ban-unread")
        || gx_state::mutant::on("sorcery-time-is-the-whole-turn")
            && crate::control::step::active(g) == caster
}

/// The cast-from zone code recorded on the live `Cast` frame for `slot`.
fn cast_from(frames: &[u8], (mut at, used): (u16, u16), slot: u16) -> u8 {
    while let Some(f) = crate::control::frame_at(frames, used, at) {
        let i = usize::from(f.at);
        if f.kind == crate::control::FrameKind::Cast
            && let Some(Ok(b)) = frames
                .get(i + super::OBJ..i + super::OBJ + 4)
                .map(<[u8; 4]>::try_from)
            && ObjRef::from_u32(u32::from_le_bytes(b)).slot == slot
        {
            return frames
                .get(i + super::FROM)
                .copied()
                .unwrap_or(crate::exec::zone_code::HAND);
        }
        if f.below >= f.at {
            break;
        }
        at = f.below;
    }
    crate::exec::zone_code::HAND
}

fn push_ban(out: &mut Bans<'_>, need: &mut usize, row: Row) {
    if out.rows.iter().take(out.n).any(|x| *x == row) {
        return;
    }
    *need += 1;
    if let Some(at) = out.rows.get_mut(out.n) {
        *at = row;
        out.n += 1;
    }
}

/// Calls `each` for every ban on the board that would bind `caster` if its
/// condition holds: the permanent's slot, its controller, the row, its `n` and whether it asks what
/// was chosen for the permanent. `shut`: `caster` could cast no sorcery now. Whether some ban,
/// binding or not, has a condition.
fn binding<G: GameStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    (caster, shut): (u8, bool),
    mut each: impl FnMut(u16, u8, Row, (u8, bool)),
) -> bool {
    let mut conditional = false;
    for ctl in 0..g.regions().n as u8 {
        if player_rules::can_give(prog) {
            kept(g, prog, ctl, |r, row| {
                if r.binds(ctl == caster) {
                    each(0, ctl, row, (0, false));
                }
            });
        }
        player_rules::walk(prog, g, v, ctl, |slot, (card, face), list| {
            for (idx, r) in list.iter().enumerate() {
                if r.what() != kind::CANT_CAST || keeps(r) {
                    continue;
                }
                let timed = r.n & ban::NOT_SORCERY_TIME != 0;
                conditional |= timed || ban::is_cond(r.n);
                if timed && !shut {
                    continue;
                }
                // Wrong on purpose under a mutant: a ban binds every player.
                if player_rules::bears(g, v, r, (slot, ctl == caster), caster)
                    || gx_state::mutant::on("cast-ban-binds-everyone")
                {
                    let idx = idx as u8;
                    let row = Row {
                        card,
                        face,
                        idx,
                        ..Row::NONE
                    };
                    each(slot, ctl, row, (r.n, r.filter.reads_chosen()));
                }
            }
        });
    }
    conditional
}

/// Whether the condition of a conditional ban holds now for `caster`: the row
/// `(slot, controller, row, n)` of the permanent that has it.
fn row_holds<G: GameStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn Program,
    (slot, ctl, row, n): (u16, u8, Row, u8),
    caster: u8,
) -> bool {
    let src = g
        .regions()
        .slots
        .get(usize::from(slot))
        .map_or(0, |s| u32::from(slot) | u32::from(s.incarnation) << 16);
    prog.repl_cond(row.card, row.face, ban::cond_idx(n))
        .is_some_and(|(c, _)| {
            crate::trigger::cond::holds_view_for(g, v, prog, c, ctl, src, Some(caster))
        })
}

/// What was chosen for the permanent in `slot` as it entered (CR 607.2, 607.5a).
fn chosen_for<G: GameStore>(g: &mut G, slot: u16) -> Marks {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Marks::EMPTY;
    };
    // Engine point (CR 607.2d): wrong, the ban knows nothing of the choice.
    if gx_state::mutant::on("cast-ban-reads-no-choice") {
        return Marks::EMPTY;
    }
    let obj = u32::from(slot) | u32::from(s.incarnation) << 16;
    crate::chosen::marks_of(&crate::chosen::choices(&r), obj)
}

/// Calls `each` for every name of each card that is in exile now and that the permanent in `slot` exiled with an
/// ability linked to its ban (CR 607.2a, 201.2a): both of a split card, none of a card that is face down.
#[cold]
fn exiled_names<G: GameStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    slot: u16,
    mut each: impl FnMut(u16),
) {
    let r = g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return;
    };
    let source = u32::from(slot) | u32::from(s.incarnation) << 16;
    let by = gx_view::ce::linked::Asker {
        source,
        link: 0,
        origin: gx_view::ce::linked::origin_now(&crate::chosen::choices(&r), source),
    };
    let cells = crate::facts::pair_cells(&r);
    // Engine point (CR 607.2a): wrong, every card in exile is one the permanent exiled.
    let every = gx_state::mutant::on("cast-ban-names-all-exile");
    let others = (r.slots.iter().enumerate())
        .filter(|(_, s)| every && s.zone == gx_state::zone::exile(r.n))
        .map(|(si, _)| si);
    let linked = gx_view::ce::linked::cards(cells, by).map(|c| usize::from(c.slot));
    for si in linked.chain(others) {
        let Some(e) = chars::get(v, si) else {
            continue;
        };
        // Engine point (CR 709.4b): wrong, the second name of a split card is not read.
        let second = match gx_state::mutant::on("cast-ban-reads-one-name") {
            true => 0,
            false => (e.name >> 16) as u16,
        };
        for name in [e.name as u16, second] {
            if name != 0 {
                each(name);
            }
        }
    }
}

/// Calls `each` for what a ban of the permanent in `slot` reads as chosen: nothing where `n` is `None`, the names of
/// the cards it exiled where `n` has [`ban::EXILED`], else what was chosen for it (CR 607.2a, 607.2d).
fn each_choice<G: GameStore>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    slot: u16,
    n: Option<u8>,
    mut each: impl FnMut(Marks),
) {
    match n {
        None => each(Marks::EMPTY),
        Some(n) if n & ban::EXILED != 0 => exiled_names(g, v, slot, |name| {
            each(Marks::EMPTY.with(gx_prog::chosen::kind::NAME, name));
        }),
        Some(_) => each(chosen_for(g, slot)),
    }
}

/// [`of`] for a program with such a card.
#[cold]
#[inline(never)]
fn walk<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn Program,
    caster: u8,
    begins: bool,
) -> Result<Option<Bans<'p>>, StepError> {
    cx.pull(ViewId::Chars)?;
    let v = cx.d.view();
    // No card says so itself, and nothing gives a player or an object a rule now.
    if !player_rules::ban_now(prog, cx.g, &v) {
        return Ok(None);
    }
    let whom = (caster, begins && !sorcery_time(cx.g, caster));
    let mut out = Bans {
        prog,
        rows: [Row::NONE; MAX_BANS],
        n: 0,
    };
    let (mut need, mut step_read, mut seen) = (0, false, 0usize);
    // The conditions and the choices are asked between walks, for the walk holds the store: a
    // round takes the next few such rows, so no board has too many.
    loop {
        let mut cands = [(0, 0, Row::NONE, (0, false)); MAX_BANS];
        let mut met = 0usize;
        step_read |= binding(cx.g, &v, prog, whom, |slot, ctl, row, (n, choice)| {
            if !ban::is_cond(n) && !choice {
                if seen == 0 {
                    push_ban(&mut out, &mut need, row);
                }
                return;
            }
            if let Some(at) = met.checked_sub(seen).and_then(|i| cands.get_mut(i)) {
                *at = (slot, ctl, row, (n, choice));
            }
            met += 1;
        });
        for &(slot, ctl, mut row, (n, choice)) in cands.iter().take(met.saturating_sub(seen)) {
            if ban::is_cond(n) && !row_holds(cx.g, &v, prog, (slot, ctl, row, n), caster) {
                continue;
            }
            let of = choice.then_some(n);
            each_choice(cx.g, &v, slot, of, |chosen| {
                row.chosen = chosen;
                push_ban(&mut out, &mut need, row);
            });
        }
        seen += MAX_BANS;
        if met <= seen {
            break;
        }
    }
    if step_read {
        cx.env.step_read = true;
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

/// What a ban reads of a spell, and whether it has every creature type (CR 205.3m, 702.73a), which no list of
/// subtypes holds.
#[derive(Clone, Copy)]
struct Spell {
    c: Candidate,
    every: bool,
    /// The owner of the card, whose hand it is cast from (CR 402.1).
    owner: Option<u8>,
}

impl Spell {
    /// Reads the keywords, colours, types and subtypes off `e`, the spell as it is.
    fn read(&mut self, prog: &dyn Program, e: &ChEntry) {
        self.c.sig = u128::from_le_bytes(e.signature);
        self.c.subtypes = chars::subtypes(prog, e);
        self.every = e.flags & ch_flag::ALL_CREATURE_TYPES != 0;
    }

    /// Whether the spell passes the filter `f` of a ban, read by `fx`.
    fn passes(&self, prog: &dyn Program, f: &filter::Filter, fx: &FilterCx) -> bool {
        // Engine point (CR 702.73a): wrong, a spell has the subtypes listed on it alone.
        let every = self.every && !gx_state::mutant::on("cast-ban-reads-listed-subtypes");
        if !every || !f.reads_subtypes() {
            return filter::test(f, &self.c, fx);
        }
        let subtypes = chars::filter_subtypes(prog, self.c.subtypes, true, f);
        let c = Candidate { subtypes, ..self.c };
        filter::test(f, &c, fx)
    }
}

impl<'p> Bans<'p> {
    /// Whether some ban covers the spell `s`.
    fn cover(&self, s: &Spell) -> bool {
        let rules = |r: &Row| -> Option<&'p PlayerRule> {
            let list = player_rules::rules_of(self.prog, r.card, r.face);
            list.get(usize::from(r.idx))
        };
        // A ban's filter reads the spell (name, types, subtypes, colours, mana value) and what was chosen for
        // the permanent, so whose permanent it is does not matter to it.
        self.rows.iter().take(self.n).any(|row| {
            let mut fx = FilterCx::default();
            crate::chosen::set_cx(&mut fx, row.chosen);
            // Engine point (CR 202.3): wrong, the ban is on every spell, whatever its mana value.
            let unread = gx_state::mutant::on("ban-of-a-mana-value-unread");
            let value = |v: u16| unread || v == u16::from(s.c.mana_value);
            row.mana_value.is_none_or(value)
                && rules(row).is_some_and(|r| s.passes(self.prog, &r.filter, &fx))
        })
    }

    /// The X of window `w` (64 values) with which the cast `asked` makes a spell no
    /// ban covers (CR 601.3a, 202.3e). `s` is what the spell would be, or is on the
    /// stack.
    fn escapes(&self, (asked, mut s): (Asked, Spell), w: u16) -> u64 {
        s.c.sig = with_own_origin(s.c.sig, asked.from, s.owner, asked.seat);
        let (per, base) = (symbols(self.prog, asked), s.c.mana_value);
        // Wrong on purpose under a mutant: only X = 0 is looked at.
        let zero = gx_state::mutant::on("cast-ban-reads-x-as-zero");
        (0..64u16).fold(0, |m, b| {
            let x = u8::try_from(w * 64 + b).unwrap_or(u8::MAX);
            s.c.mana_value = base.saturating_add(x.saturating_mul(per));
            m | u64::from(!self.cover(&s) && !(zero && x != 0)) << b
        })
    }

    /// Whether some X takes the cast `asked` out of every ban; X is 0 unless
    /// `x` (CR 107.3b).
    fn some(&self, asked: (Asked, Spell), x: bool) -> bool {
        self.escapes(asked, 0) & 1 != 0 || (x && (0..WINDOWS).any(|w| self.escapes(asked, w) != 0))
    }
}

/// The `{X}` symbols that count in the mana value of the spell `asked`: none of
/// a face-down one, which has no mana cost (CR 708.4).
fn symbols(prog: &dyn Program, asked: Asked) -> u8 {
    match prog.spell(asked.card, asked.face) {
        Some(s) if s.x != 0 && asked.mode != cast_as::FACE_DOWN => {
            // CR 107.3b, 118.9: X is 0 where the cost paid has none.
            let paid = !origin::x_unpaid(prog, (asked.card, asked.face, asked.mode));
            if paid { s.x } else { 0 }
        }
        _ => 0,
    }
}

/// [`candidate`] of a card not yet cast, with what the effects of the game would make of the
/// spell ([`costmods::as_spell`]).
fn would<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    asked: Asked,
) -> (Asked, Spell) {
    let prog = cx.env.derive.prog;
    let down = reads_down(asked).then(|| prog.face_down_profile(asked.card));
    let e = costmods::as_spell(cx, asked.seat, (asked.slot, asked.face), down);
    let mut s = candidate(&cx.g.facts(), prog, asked);
    if let Some(e) = e {
        s.read(prog, &e);
        (s.c.power, s.c.toughness) = (e.power, e.toughness);
    }
    (asked, s)
}

/// Whether the ban is asked about a face-down spell.
fn reads_down(asked: Asked) -> bool {
    // Wrong on purpose under a mutant: the printed card is asked about.
    asked.mode == cast_as::FACE_DOWN && !gx_state::mutant::on("cast-ban-reads-printed")
}

/// The spell `asked` as it would be on the stack, with X at 0: the face's own
/// values with the words of its name stickers, or the face-down ones (CR 708.4, 123.6c). The mana value of a double-faced
/// card's back is its front's (CR 202.3b).
fn candidate(f: &Facts<'_>, prog: &dyn Program, asked: Asked) -> Spell {
    let Asked { card, face, .. } = asked;
    let down = reads_down(asked);
    let profile = down.then(|| prog.face_down_profile(card));
    let at = (card, face);
    let mut c = costmods::face_candidate(prog, asked.seat, at, profile, None, false, true);
    if face != 0 && prog.layout(card) == layout::TRANSFORMING {
        c.mana_value = prog.face(card, 0).mana_value;
    }
    let printed = match profile {
        Some(p) => prog.face_down(p).name,
        None => prog.face(card, face).name,
    };
    // CR 123.5, 123.6c: a card keeps its stickers from any public zone to the stack.
    c.name = card_name((f, prog), usize::from(asked.slot), printed);
    c.family = families(prog, at, down);
    let every = c.sig & (u128::from(chars::kw::CHANGELING) << filter::sig::KEYWORDS) != 0;
    let owner = f.slots.get(usize::from(asked.slot)).map(|s| s.owner());
    Spell { c, every, owner }
}

/// The keyword families of the spell of face `at`, among them {X} in its mana cost; one that is
/// face down has none (CR 107.3, 708.4).
fn families(prog: &dyn Program, (card, face): (u16, u8), down: bool) -> u8 {
    // Engine point (CR 107.3): wrong, no spell has {X} for the ban.
    if down || gx_state::mutant::on("cast-ban-reads-no-x-symbol") {
        return 0;
    }
    // A ban asks for {X} only (`gx-front::lower::player_rule::ban`).
    chars::families(prog, card, face) as u8
}

/// The X of window `w` that the bans leave the spell in `slot` (CR 601.3a):
/// `None` when no ban bounds its X, which is so of every spell without `{X}`.
///
/// This is the ban's part of the one question about X
/// (`candidates::feasible::x`), beside the targets' and the cost legs'. The
/// spell is the one a listing asks about ([`Ctx::ban_for`]), or the one in
/// `slot` while it is cast.
pub(super) fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    w: u16,
) -> Result<Option<u64>, StepError> {
    let prog = cx.env.derive.prog;
    // Wrong on purpose under a mutant: the choice of X does not ask.
    if prog.rare() & gx_prog::rare::CAST_BAN == 0 || gx_state::mutant::on("cast-ban-bounds-no-x") {
        return Ok(None);
    }
    let r = cx.g.regions();
    let Some(s) = r.slots.get(usize::from(slot)) else {
        return Ok(None);
    };
    let on_stack = s.zone == gx_state::zone::stack(r.n) && s.stack_source == 0;
    let asked = match cx.ban_for.filter(|a| a.card == s.card) {
        Some(a) => a,
        None if on_stack => Asked {
            seat: s.controller(),
            slot,
            card: s.card,
            face: s.face,
            mode: s.cast_as,
            from: cast_from(r.frames, (r.control.top, r.control.used), slot),
        },
        None => return Ok(None),
    };
    if symbols(prog, asked) == 0 {
        return Ok(None);
    }
    let Some(bans) = of(cx, asked.seat, false)? else {
        return Ok(None);
    };
    let v = cx.d.view();
    let entry = on_stack
        .then(|| chars::get(&v, usize::from(slot)))
        .flatten();
    let spell = match entry {
        Some(e) => {
            let mut s = candidate(&cx.g.facts(), prog, asked);
            s.read(prog, &e);
            (asked, s)
        }
        None => would(cx, asked),
    };
    Ok(Some(bans.escapes(spell, w)))
}

/// Whether a ban leaves out some X of the spell in `slot` ([`window`]).
pub(super) fn bounds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<bool, StepError> {
    for w in 0..WINDOWS {
        match window(cx, slot, w)? {
            None => return Ok(false),
            Some(m) if m != !0 => return Ok(true),
            Some(_) => {}
        }
    }
    Ok(false)
}

/// Runs the listing `walk` into `sink` without the casts a ban on `seat` covers:
/// the one place all the casts of a priority decision go through. When the bans
/// cannot be read (more than [`MAX_BANS`] different ones) every cast is offered, and
/// the check at 601.2e stops with the same capacity error: no answer is invented.
#[cold]
#[inline(never)]
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut af: Option<&mut Afford>,
    walk: Walk<J, L, G, C>,
) {
    // Wrong on purpose under a mutant: the listing does not ask.
    let Some(bans) = of(cx, seat, true)
        .ok()
        .flatten()
        .filter(|_| !gx_state::mutant::on("cast-ban-not-listed"))
    else {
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
        let asked = asked_of(cx, seat, arg_of(code)).map(|(a, x)| (would(cx, a), x));
        let ok = match asked {
            // An X the ban bounds: the same listing says whether one of the X it
            // leaves has its targets and can be paid.
            Some((spell, true)) if bans.some(spell, true) => {
                (0..WINDOWS).all(|w| bans.escapes(spell, w) == !0)
                    || listed(cx, (seat, spell.0), code, af.as_deref_mut(), walk)
            }
            Some((spell, x)) => bans.some(spell, x),
            None => true,
        };
        if ok && !sink.push(code) {
            return;
        }
    }
}

/// The spell the listed cast `arg` of `seat` would make, its face and mode as the
/// cast itself reads them, and whether an X above 0 can be chosen for its mana
/// value (CR 107.3b); `None` when that is not known.
fn asked_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Option<(Asked, bool)> {
    let r = begin::prepare(cx, seat, arg).ok()?;
    let (slot, _, _) = faces::split(arg);
    let asked = Asked {
        seat,
        slot,
        card: cx.g.regions().slots.get(usize::from(slot))?.card,
        face: r.face,
        mode: r.cast_as,
        from: r.from,
    };
    let free = r.flags & flag::FREE != 0
        || matches!(r.price, super::price::TWO | super::price::MIRACLE)
        || matches!(
            r.cast_as,
            origin::FREE_HAND | origin::plot::CAST_AS | origin::exile_permit::HELD_CAST_AS_TWO
        );
    let x = !free && symbols(cx.env.derive.prog, asked) != 0;
    Some((asked, x))
}

/// Whether the listing `walk` still has `code` when only the X that the bans leave
/// `asked` may be chosen: by the same permission, the same alternative costs and the
/// same mana as the cast. True when the list is too long to say.
fn listed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, asked): (u8, Asked),
    code: u32,
    af: Option<&mut Afford>,
    walk: Walk<J, L, G, C>,
) -> bool {
    let mut codes = [0; HELD];
    let mut all = Sink::all(&mut codes);
    let was = cx.ban_for.replace(asked);
    // Wrong on purpose under a mutant: the cast is priced as one from the hand for its mana cost.
    if gx_state::mutant::on("cast-ban-prices-a-plain-cast") {
        let (slot, _, _) = faces::split(arg_of(code));
        let ok = faces::spell_at(cx.g, cx.env.derive.prog, slot, asked.face).is_some_and(|s| {
            origin::testable(cx, seat, (slot, asked.card), &s, false, asked.face).unwrap_or(false)
        });
        cx.ban_for = was;
        return ok;
    }
    walk(cx, seat, &mut all, af);
    cx.ban_for = was;
    let n = all.count() as usize;
    n > HELD || codes.iter().take(n).any(|&c| c == code)
}

/// `test`, whether `seat` can cast face `face` of `card` in `slot` in mode `mode` from
/// zone code `from` during a resolution (CR 608.2g), asked of the X that the
/// bans on that player leave (CR 101.2, 601.3a); X is 0 unless `x` (CR 107.3b).
pub(super) fn casting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face, mode, from): (u16, u16, u8, u8, u8),
    x: bool,
    test: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> Result<bool, StepError>,
) -> Result<bool, StepError> {
    // Wrong on purpose under a mutant: a cast during a resolution is not asked.
    let Some(bans) =
        of(cx, seat, true)?.filter(|_| !gx_state::mutant::on("cast-ban-spares-a-resolution"))
    else {
        return test(cx);
    };
    let asked = Asked {
        seat,
        slot,
        card,
        face,
        mode,
        from,
    };
    if !bans.some(would(cx, asked), x) {
        return Ok(false);
    }
    let was = cx.ban_for.replace(asked);
    let ok = test(cx);
    cx.ban_for = was;
    ok
}

/// Whether `seat` could begin to cast `card`, in `slot`, from the hand as far as the bans go
/// (CR 702.62a, 601.3a): some face, a face-down cast or some X escapes them.
/// What the cast would cost is not asked.
pub(super) fn could_begin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
) -> Result<bool, StepError> {
    let Some(bans) = of(cx, seat, true)? else {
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
        .any(|(face, mode)| {
            let asked = Asked {
                seat,
                slot,
                card,
                face,
                mode,
                from: crate::exec::zone_code::HAND,
            };
            bans.some(would(cx, asked), true)
        }))
}

/// CR 601.2e, the last check: whether the finished proposal `o` of `seat` is a spell
/// no ban covers, read as it is on the stack (its X, colours and types included).
/// The listing and the choice of X leave out every banned cast that is known to be
/// one, so no supported card is known to end here.
pub(super) fn allows<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    seat: u8,
    from: u8,
) -> Result<bool, StepError> {
    let Some(bans) = of(cx, seat, false)? else {
        return Ok(true);
    };
    cx.pull(ViewId::Chars)?;
    let prog = cx.env.derive.prog;
    let slot = cx.g.regions().slots.get(usize::from(o.slot)).copied();
    let owner = slot.map(|s| s.owner());
    let family = slot.map_or(0, |s| {
        families(prog, (s.card, s.face), s.cast_as == cast_as::FACE_DOWN)
    });
    let v = cx.d.view();
    Ok(chars::get(&v, usize::from(o.slot)).is_none_or(|e| {
        let c = Candidate {
            mana_value: e.mana_value,
            name: e.name,
            family,
            ..Candidate::default()
        };
        let mut s = Spell {
            c,
            every: false,
            owner,
        };
        s.read(prog, &e);
        s.c.sig = with_own_origin(s.c.sig, from, owner, seat);
        !bans.cover(&s)
    }))
}
