//! `mlp/1`'s front end 1: `rows/2`'s cells to `u7` features, one table per
//! block ([`GAME`], [`SEAT`], [`OBJECT`], [`OPTION`]), each feature a rule
//! ([`F`]) over the cells of one row, clamped to `0..=127`, so the trainer
//! and inference read the rows through this one code.
//!
//! What it reads of `rows/2`'s relations: the counts `rows/2` writes on the
//! row a relation points at (a seat's `attackers` and `targeted`, an
//! object's `blockers` and `targeted`), `stack_index` as a position, and one
//! relation it follows itself, `attached` (the attachments an object
//! carries, counted onto it). An option follows its `subject`, `target` and
//! `attacker` references to the objects' embeddings and a named seat to its
//! trunk output. Deferred to a later architecture (attention over the edge
//! block): the `targets` edges themselves (who targets whom), whom an
//! attacker attacks (`attack_kind`, `attacks`) and whom a blocker blocks
//! (`blocking`), beyond the counts. Never read: `card` (the program's card
//! number, not stable across decks), `zone_seat`, `owner` past "not its
//! controller", the counter kinds, `keywords_hi`, and an option's `ability`,
//! `face`, `mode` and `topic`.
//!
//! A seat reference resolves through the `seat` cell of the seat rows, not
//! the row number: in `rows/2` they are equal, and so a model that turns the
//! seat rows turns its per-seat outputs (the model kit's rotation check)
//! however the other blocks refer to them.

use crate::model::Obs;
use gx_encode::rows::{GAME_W, OBJECT2_W, OPTION2_W, ROWS_2, SEAT2_W};

/// One feature: a rule over the cells of one row, to `0..=127`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum F {
    /// 127 when cell `.0` equals `.1`.
    Is(u8, i32),
    /// 127 when cell `.0` is in `.1..=.2`.
    In(u8, i32, i32),
    /// 127 when cell `.0` has a bit of mask `.1`.
    Any(u8, i32),
    /// Cell `.0` times `.1`.
    Num(u8, i32),
    /// Cell `.0` shifted down `.1` bits.
    Shr(u8, u8),
    /// `.1` cells from `.0`, `.2` apart, summed, times `.3`.
    Sum(u8, u8, u8, i32),
    /// A stack position at cell `.0`: `127 - 16 * p` for `p` in `0..=7` (0 the
    /// top), else 0.
    Depth(u8),
    /// 127 when the game row's cell `.0` equals this seat row's `seat` cell.
    Game(u8),
    /// 0 here; the front end fills it from another row (attachments).
    Zero,
}

impl F {
    /// This feature of `row` (`game`: the game row, for [`F::Game`]).
    pub fn of(self, row: &[i32], game: &[i32]) -> u8 {
        let c = |i: u8| i64::from(row.get(usize::from(i)).copied().unwrap_or(0));
        let on = |b: bool| if b { 127 } else { 0 };
        let v = match self {
            F::Is(i, v) => on(c(i) == i64::from(v)),
            F::In(i, lo, hi) => on((i64::from(lo)..=i64::from(hi)).contains(&c(i))),
            F::Any(i, m) => on(c(i) & i64::from(m) != 0),
            F::Num(i, k) => c(i) * i64::from(k),
            F::Shr(i, s) => c(i) >> s,
            F::Sum(i, n, step, k) => (0..n).map(|j| c(i + j * step)).sum::<i64>() * i64::from(k),
            F::Depth(i) => match c(i) {
                p @ 0..=7 => 127 - 16 * p,
                _ => 0,
            },
            F::Game(i) => on(game.get(usize::from(i)).map(|&g| i64::from(g)) == Some(c(0))),
            F::Zero => 0,
        };
        v.clamp(0, 127) as u8
    }
}

/// `game`'s features: turn, step, stack and listed objects, the seat count,
/// and whether the viewer is active and holds priority.
#[rustfmt::skip]
pub const GAME: [F; 8] = [
    F::Num(0, 4), F::Num(1, 8), F::Num(5, 16), F::Shr(6, 2), F::Num(4, 16),
    F::Is(2, 0), F::Is(3, 0), F::Zero,
];

/// A `seats` row's features: the relative seat (0 to 3 one-hot, then 4 to
/// 7), left, life, poison, hand, library, graveyard, lands played, mana in
/// pool, commander damage, a designation, attackers on it, stack targets
/// naming it, whether it is active and holds priority, rad and energy.
#[rustfmt::skip]
pub const SEAT: [F; 20] = [
    F::Is(0, 0), F::Is(0, 1), F::Is(0, 2), F::Is(0, 3), F::In(0, 4, 7),
    F::Any(1, 1), F::Num(2, 2), F::Num(3, 12), F::Num(8, 12), F::Num(9, 1), F::Num(10, 4),
    F::Num(7, 64), F::Sum(11, 7, 1, 16), F::Num(18, 6), F::Any(6, 0xff),
    F::Num(19, 32), F::Num(20, 32), F::Game(2), F::Game(3), F::Sum(4, 2, 1, 8),
];

/// An `objects` row's features: place (battlefield, stack, exile, command,
/// graveyard, hand), known, the viewer's, a commander, attached; types
/// (creature, land, artifact, enchantment, planeswalker, instant or
/// sorcery); status (tapped, summoning sick, attacking, blocking, token or
/// copy); power, toughness, damage, mana value, counters, more counters;
/// colours W U B R G; keywords 0 to 11 (flying to indestructible); blockers
/// on it, stack targets naming it, stack position, attachments on it.
#[rustfmt::skip]
pub const OBJECT: [F; 48] = [
    F::Is(0, 1), F::Is(0, 2), F::Is(0, 3), F::Is(0, 4), F::Is(0, 5), F::Is(0, 6),
    F::Any(3, 1), F::Is(5, 0), F::Any(12, 1), F::In(20, 0, i32::MAX),
    F::Any(8, 1 << 3), F::Any(8, 1 << 8), F::Any(8, 1), F::Any(8, 1 << 5), F::Any(8, 1 << 11),
    F::Any(8, 1 << 6 | 1 << 13),
    F::Any(6, 1), F::Any(6, 1 << 6), F::Any(6, 1 << 8), F::Any(6, 1 << 9), F::Any(6, 3 << 4),
    F::Num(9, 8), F::Num(10, 8), F::Num(7, 8), F::Num(11, 12), F::Sum(14, 3, 2, 8),
    F::In(19, 1, i32::MAX),
    F::Any(21, 1), F::Any(21, 1 << 1), F::Any(21, 1 << 2), F::Any(21, 1 << 3), F::Any(21, 1 << 4),
    F::Any(22, 1), F::Any(22, 1 << 1), F::Any(22, 1 << 2), F::Any(22, 1 << 3),
    F::Any(22, 1 << 4), F::Any(22, 1 << 5), F::Any(22, 1 << 6), F::Any(22, 1 << 7),
    F::Any(22, 1 << 8), F::Any(22, 1 << 9), F::Any(22, 1 << 10), F::Any(22, 1 << 11),
    F::Num(27, 32), F::Num(29, 32), F::Depth(28), F::Zero,
];

/// [`OBJECT`]'s attachments feature, filled by [`objects`]: 32 for each
/// listed object attached to this one.
pub const ATTACHMENTS: usize = 47;

/// An option row's features: class (pass, keep or mulligan; special;
/// mana; cast; activate; choose; order; attack; block; done), subject an
/// object, subject a seat, target an object, target a seat, value, the
/// decision kind.
#[rustfmt::skip]
pub const OPTION: [F; 16] = [
    F::In(0, 0x00, 0x0f), F::In(0, 0x10, 0x1f), F::In(0, 0x20, 0x2f), F::In(0, 0x30, 0x3f),
    F::In(0, 0x40, 0x4f), F::In(0, 0x50, 0x5f), F::In(0, 0x60, 0x6f), F::In(0, 0x70, 0x7f),
    F::In(0, 0x80, 0x8f), F::In(0, 0xf0, 0xff),
    F::Is(1, 2), F::Is(1, 1), F::Is(3, 2), F::Is(3, 1), F::Num(8, 8), F::Num(10, 16),
];

/// The most seat ids a pool is kept for (`rows/2`'s seat bound).
pub const SEATS: usize = 8;
/// Place groups an object pools into: battlefield, hand, anywhere else.
pub const PLACES: usize = 3;
/// Pools: one per (controller 0 to 7, or none) and place group.
pub const GROUPS: usize = (SEATS + 1) * PLACES;

/// Where `rows/2`'s blocks start in an observation's cells.
#[derive(Clone, Copy, Debug)]
pub struct At {
    seats: usize,
    objects: usize,
}

impl Default for At {
    fn default() -> At {
        At {
            seats: ROWS_2.offset(1),
            objects: ROWS_2.offset(2),
        }
    }
}

/// The cells of row `r` of a block `w` wide starting at `at`.
fn row(cells: &[i32], at: usize, w: u16, r: usize) -> &[i32] {
    let w = usize::from(w);
    cells.get(at + r * w..at + (r + 1) * w).unwrap_or(&[])
}

impl At {
    /// The game row.
    pub fn game<'a>(&self, x: &Obs<'a>) -> &'a [i32] {
        row(x.cells, 0, GAME_W, 0)
    }

    /// Seat row `r`.
    pub fn seat<'a>(&self, x: &Obs<'a>, r: usize) -> &'a [i32] {
        row(x.cells, self.seats, SEAT2_W, r)
    }

    /// Object row `i`.
    pub fn object<'a>(&self, x: &Obs<'a>, i: usize) -> &'a [i32] {
        row(x.cells, self.objects, OBJECT2_W, i)
    }

    /// A seat row's id: its `seat` cell when in `0..8`.
    pub fn id(&self, x: &Obs<'_>, r: usize) -> Option<usize> {
        let v = *self.seat(x, r).first()?;
        usize::try_from(v).ok().filter(|&v| v < SEATS)
    }

    /// The first of the first `m` seat rows whose id is `id`.
    pub fn seat_row(&self, x: &Obs<'_>, m: usize, id: i32) -> Option<usize> {
        (0..m).find(|&r| self.seat(x, r).first() == Some(&id))
    }
}

/// Writes `x`'s game features directly; matches `GAME[k].of(g, g)` bit for bit.
pub fn game(at: &At, x: &Obs<'_>, out: &mut [u8]) {
    let g = at.game(x);
    if g.len() < usize::from(GAME_W) || out.len() < GAME.len() {
        for (o, f) in out.iter_mut().zip(&GAME) {
            *o = f.of(g, g);
        }
        return;
    }
    let on = |b: bool| if b { 127u8 } else { 0u8 };
    let clamp7 = |v: i64| v.clamp(0, 127) as u8;
    out[0] = clamp7(i64::from(g[0]) * 4);
    out[1] = clamp7(i64::from(g[1]) * 8);
    out[2] = clamp7(i64::from(g[5]) * 16);
    out[3] = clamp7(i64::from(g[6]) >> 2);
    out[4] = clamp7(i64::from(g[4]) * 16);
    out[5] = on(g[2] == 0);
    out[6] = on(g[3] == 0);
    out[7] = 0;
}

/// Writes seat row `r`'s features directly; matches `SEAT[k].of(s, g)` bit for bit.
pub fn seat(at: &At, x: &Obs<'_>, r: usize, out: &mut [u8]) {
    let (s, g) = (at.seat(x, r), at.game(x));
    if s.len() < usize::from(SEAT2_W) || g.len() < 4 || out.len() < SEAT.len() {
        for (o, f) in out.iter_mut().zip(&SEAT) {
            *o = f.of(s, g);
        }
        return;
    }
    let on = |b: bool| if b { 127u8 } else { 0u8 };
    let clamp7 = |v: i64| v.clamp(0, 127) as u8;
    let s0 = s[0];
    out[0] = on(s0 == 0);
    out[1] = on(s0 == 1);
    out[2] = on(s0 == 2);
    out[3] = on(s0 == 3);
    out[4] = on((4..=7).contains(&s0));
    out[5] = on(s[1] & 1 != 0);
    out[6] = clamp7(i64::from(s[2]) * 2);
    out[7] = clamp7(i64::from(s[3]) * 12);
    out[8] = clamp7(i64::from(s[8]) * 12);
    out[9] = clamp7(i64::from(s[9]));
    out[10] = clamp7(i64::from(s[10]) * 4);
    out[11] = clamp7(i64::from(s[7]) * 64);
    let mana = i64::from(s[11])
        + i64::from(s[12])
        + i64::from(s[13])
        + i64::from(s[14])
        + i64::from(s[15])
        + i64::from(s[16])
        + i64::from(s[17]);
    out[12] = clamp7(mana * 16);
    out[13] = clamp7(i64::from(s[18]) * 6);
    out[14] = on(s[6] & 0xff != 0);
    out[15] = clamp7(i64::from(s[19]) * 32);
    out[16] = clamp7(i64::from(s[20]) * 32);
    out[17] = on(g[2] == s0);
    out[18] = on(g[3] == s0);
    out[19] = clamp7((i64::from(s[4]) + i64::from(s[5])) * 8);
}

/// An object row's pool: `controller * PLACES + place group`, controller 8
/// for none of 0 to 7.
pub fn group(obj: &[i32]) -> u8 {
    let ctrl = obj.get(5).map_or(SEATS, |&c| {
        usize::try_from(c)
            .ok()
            .filter(|&c| c < SEATS)
            .unwrap_or(SEATS)
    });
    let place = match obj.first() {
        Some(1) => 0,
        Some(6) => 1,
        _ => 2,
    };
    (ctrl * PLACES + place) as u8
}

/// Writes one object row's 48 features directly without dispatching through
/// the `OBJECT` enum table; matches `OBJECT[k].of(r, &[])` bit for bit.
#[inline(always)]
fn write_object(r: &[i32], o: &mut [u8]) {
    if r.len() < usize::from(OBJECT2_W) {
        for (c, f) in o.iter_mut().zip(&OBJECT) {
            *c = f.of(r, &[]);
        }
        return;
    }
    let on = |b: bool| if b { 127u8 } else { 0u8 };
    let clamp7 = |v: i64| v.clamp(0, 127) as u8;
    let r0 = r[0];
    o[0] = on(r0 == 1);
    o[1] = on(r0 == 2);
    o[2] = on(r0 == 3);
    o[3] = on(r0 == 4);
    o[4] = on(r0 == 5);
    o[5] = on(r0 == 6);
    o[6] = on(r[3] & 1 != 0);
    o[7] = on(r[5] == 0);
    o[8] = on(r[12] & 1 != 0);
    o[9] = on(r[20] >= 0);
    let r8 = r[8];
    o[10] = on(r8 & (1 << 3) != 0);
    o[11] = on(r8 & (1 << 8) != 0);
    o[12] = on(r8 & 1 != 0);
    o[13] = on(r8 & (1 << 5) != 0);
    o[14] = on(r8 & (1 << 11) != 0);
    o[15] = on(r8 & ((1 << 6) | (1 << 13)) != 0);
    let r6 = r[6];
    o[16] = on(r6 & 1 != 0);
    o[17] = on(r6 & (1 << 6) != 0);
    o[18] = on(r6 & (1 << 8) != 0);
    o[19] = on(r6 & (1 << 9) != 0);
    o[20] = on(r6 & (3 << 4) != 0);
    o[21] = clamp7(i64::from(r[9]) * 8);
    o[22] = clamp7(i64::from(r[10]) * 8);
    o[23] = clamp7(i64::from(r[7]) * 8);
    o[24] = clamp7(i64::from(r[11]) * 12);
    o[25] = clamp7((i64::from(r[14]) + i64::from(r[16]) + i64::from(r[18])) * 8);
    o[26] = on(r[19] >= 1);
    let r21 = r[21];
    o[27] = on(r21 & 1 != 0);
    o[28] = on(r21 & (1 << 1) != 0);
    o[29] = on(r21 & (1 << 2) != 0);
    o[30] = on(r21 & (1 << 3) != 0);
    o[31] = on(r21 & (1 << 4) != 0);
    let r22 = r[22];
    o[32] = on(r22 & 1 != 0);
    o[33] = on(r22 & (1 << 1) != 0);
    o[34] = on(r22 & (1 << 2) != 0);
    o[35] = on(r22 & (1 << 3) != 0);
    o[36] = on(r22 & (1 << 4) != 0);
    o[37] = on(r22 & (1 << 5) != 0);
    o[38] = on(r22 & (1 << 6) != 0);
    o[39] = on(r22 & (1 << 7) != 0);
    o[40] = on(r22 & (1 << 8) != 0);
    o[41] = on(r22 & (1 << 9) != 0);
    o[42] = on(r22 & (1 << 10) != 0);
    o[43] = on(r22 & (1 << 11) != 0);
    o[44] = clamp7(i64::from(r[27]) * 32);
    o[45] = clamp7(i64::from(r[29]) * 32);
    o[46] = match r[28] {
        p @ 0..=7 => (127 - 16 * p) as u8,
        _ => 0,
    };
    o[47] = 0;
}

/// Writes the features of the first `n` objects of `x`, [`OBJECT`]`.len()`
/// each, and each one's pool into `groups`; then counts attachments onto the
/// object each attached object names (order free: a saturating count).
pub fn objects(at: &At, x: &Obs<'_>, n: usize, out: &mut [u8], groups: &mut [u8]) {
    let w = OBJECT.len();
    for (i, (o, gr)) in out
        .chunks_exact_mut(w)
        .zip(groups.iter_mut())
        .take(n)
        .enumerate()
    {
        let r = at.object(x, i);
        write_object(r, o);
        *gr = group(r);
    }
    for i in 0..n {
        if let Some(a) = obj_ref(at.object(x, i).get(20).copied(), n) {
            let c = &mut out[a * w + ATTACHMENTS];
            *c = c.saturating_add(32).min(127);
        }
    }
}

/// An object reference: `v` when it is a counted row.
pub fn obj_ref(v: Option<i32>, n: usize) -> Option<usize> {
    usize::try_from(v?).ok().filter(|&i| i < n)
}

/// What an option row refers to: its subject, target and attacker objects,
/// and the seat it names (its subject's, else its target's id).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refs {
    /// The subject's object row.
    pub subject: Option<usize>,
    /// The target's object row.
    pub target: Option<usize>,
    /// The attacker a block option blocks.
    pub attacker: Option<usize>,
    /// A seat id the option names.
    pub seat: Option<i32>,
}

/// The cells of option row `j`.
pub fn option_cells<'a>(x: &Obs<'a>, j: usize) -> &'a [i32] {
    row(x.options, 0, OPTION2_W, j)
}

/// Option row `j` of `x`'s features into `out`, and what it refers to among
/// `n` objects.
pub fn option(x: &Obs<'_>, j: usize, n: usize, out: &mut [u8]) -> Refs {
    let r = option_cells(x, j);
    if r.len() >= usize::from(OPTION2_W) && out.len() >= OPTION.len() {
        let on = |b: bool| if b { 127u8 } else { 0u8 };
        let clamp7 = |v: i64| v.clamp(0, 127) as u8;
        let r0 = r[0];
        out[0] = on((0x00..=0x0f).contains(&r0));
        out[1] = on((0x10..=0x1f).contains(&r0));
        out[2] = on((0x20..=0x2f).contains(&r0));
        out[3] = on((0x30..=0x3f).contains(&r0));
        out[4] = on((0x40..=0x4f).contains(&r0));
        out[5] = on((0x50..=0x5f).contains(&r0));
        out[6] = on((0x60..=0x6f).contains(&r0));
        out[7] = on((0x70..=0x7f).contains(&r0));
        out[8] = on((0x80..=0x8f).contains(&r0));
        out[9] = on((0xf0..=0xff).contains(&r0));
        out[10] = on(r[1] == 2);
        out[11] = on(r[1] == 1);
        out[12] = on(r[3] == 2);
        out[13] = on(r[3] == 1);
        out[14] = clamp7(i64::from(r[8]) * 8);
        out[15] = clamp7(i64::from(r[10]) * 16);
        return Refs {
            subject: if r[1] == 2 {
                obj_ref(Some(r[2]), n)
            } else {
                None
            },
            target: if r[3] == 2 {
                obj_ref(Some(r[4]), n)
            } else {
                None
            },
            attacker: obj_ref(Some(r[11]), n),
            seat: if r[1] == 1 {
                Some(r[2])
            } else if r[3] == 1 {
                Some(r[4])
            } else {
                None
            },
        };
    }
    for (o, f) in out.iter_mut().zip(&OPTION) {
        *o = f.of(r, &[]);
    }
    let c = |i: usize| r.get(i).copied();
    let named =
        |kind: usize, val: usize, want: i32| (c(kind) == Some(want)).then(|| c(val)).flatten();
    Refs {
        subject: obj_ref(named(1, 2, 2), n),
        target: obj_ref(named(3, 4, 2), n),
        attacker: obj_ref(c(11), n),
        seat: named(1, 2, 1).or_else(|| named(3, 4, 1)),
    }
}
