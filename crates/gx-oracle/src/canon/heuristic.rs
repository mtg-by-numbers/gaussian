// Portable `canon-heuristic` bot policy: one pure function of `BotView`, sorted
// canonical options, and game seed. Included by `canon.rs` as `mod heuristic`;
// design in the portable-bot plan (section 2).
//
// This file imports nothing outside `core` and `super`, so standalone adapters
// can compile `canon.rs` directly. It is a plain `//` block (not `//!`)
// because `include!` cannot carry inner doc comments.
//
// # Rules (in order; the first that yields an index answers)
//
// - `MULLIGAN`: count `hand` entries with `LAND`; first `KEEP` if
//   `view.mulligans >= 1` or `2 <= lands <= 5`, else first `MULLIGAN`; else 0.
// - `PRIORITY`: `pass` = first `PASS`, else 0. Non-empty stack -> `pass`.
//   `active == me` and `PRECOMBAT_MAIN | POSTCOMBAT_MAIN`: first `PLAY_LAND`,
//   else `CAST` whose `fact(a)` lacks `INSTANT` with highest `mana_value`, else
//   `pass`. `active != me` and `END`: `CAST` whose `fact(a)` has `INSTANT` with
//   highest `mana_value`, else `pass`. Otherwise `pass`. Never `ACTIVATE`.
// - `ATTACK`: `na` = first `NO_ATTACK`, else 0. Focus `F`: live opponent with
//   lowest `life` (ties broken in ascending seat order by
//   `seed::draw(seed, me, turn, FOCUS_SALT, count)`). `ai` = first `ATTACK`
//   with `b == F`. If `c = row(options[0].a)` has `pw(c) > 0` and either lethal
//   untapped non-defender non-sick-or-haste friendly power >= `life(F)` or no
//   untapped `F` blocker can block, survive, and kill `c`, answer `ai`; else
//   `na`.
// - `BLOCK` (one pick list of `BLOCK` pairs, then `DONE`): `done` = first
//   `DONE`, else 0. Blockers are taken in ascending ref; for each, candidates
//   are its `BLOCK` options whose attacker has a row, is not in `declared`'s
//   `other`, and lacks `MENACE`. (1) candidate where blocker survives and
//   kills attacker, highest `pw`; (2) if unblocked incoming attacking `me` >=
//   `life(me)`, candidate with highest `pw`; (3) the next blocker. When no
//   blocker yields a candidate, `done`.
// - `CHOOSE`: if any `TARGET` option: (1) live opponent seat with lowest
//   `life`; (2) opponent creature with highest `pw`; (3) own creature with
//   highest `pw`; else 0.
// - `ORDER`, any other: 0.
//
// # Deliberately not done
//
// Activated abilities, responses on a non-empty stack, X and modes (index 0),
// trigger order, planeswalker or battle attacks, double blocks, first strike,
// double strike, trample, lifelink, indestructible, effect prediction, keeping
// blockers home, memory between decisions.

use super::{BotView, act, is_seat_ref, step, unpack, view_kw, view_status, view_types};

/// Canonical policy name for [`canon_heuristic`].
pub const CANON_HEURISTIC: &str = "canon-heuristic";

/// Domain-separation salt for `canon-heuristic`'s focus-opponent tiebreak
/// (the eight big-endian ASCII bytes `"tiebreak"`, matching
/// `gx_policy::seed::tag::TIEBREAK`).
pub const FOCUS_SALT: u64 = 0x7469_6562_7265_616b;

/// Stateless portable heuristic over a [`BotView`], sorted canonical `options`,
/// decision `kind`, unused `purpose` (kept for symmetry with
/// [`CanonPolicy::pick`](super::CanonPolicy::pick)), and game `seed`.
///
/// Integer only, no allocation, never panics. Returns `0` when `options` is
/// empty; otherwise always returns an index strictly below `options.len()`.
///
/// # Deliberately not done
///
/// Activated abilities, responses on a non-empty stack, X and modes (index 0),
/// trigger order, planeswalker or battle attacks, double blocks, first strike,
/// double strike, trample, lifelink, indestructible, effect prediction, keeping
/// blockers home, memory between decisions.
pub fn canon_heuristic(
    view: &BotView<'_>,
    options: &[u64],
    kind: u8,
    purpose: u64,
    seed: u64,
) -> u16 {
    let _ = purpose;
    if options.is_empty() {
        return 0;
    }
    match kind {
        super::kind::MULLIGAN => pick_mulligan(view, options),
        super::kind::PRIORITY => pick_priority(view, options),
        super::kind::ATTACK => pick_attack(view, options, seed),
        super::kind::BLOCK => pick_block(view, options),
        super::kind::CHOOSE => pick_choose(view, options),
        _ => 0,
    }
}

fn first_act(options: &[u64], target_act: u8) -> Option<u16> {
    for (i, &code) in options.iter().enumerate() {
        if unpack(code).act == target_act {
            return u16::try_from(i).ok();
        }
    }
    None
}

fn row_count(view: &BotView<'_>) -> usize {
    view.projection.battlefield.len().min(view.perm.len())
}

fn find_row(view: &BotView<'_>, obj_ref: u16) -> Option<usize> {
    let n = row_count(view);
    (0..n).find(|&i| view.projection.battlefield[i].obj_ref == obj_ref)
}

fn is_live(view: &BotView<'_>, seat: usize) -> bool {
    view.projection.seats.get(seat).is_some_and(|s| s.lost == 0)
}

fn pw(view: &BotView<'_>, i: usize) -> i32 {
    i32::from(view.perm[i].power)
}

fn rt(view: &BotView<'_>, i: usize) -> i32 {
    i32::from(view.perm[i].toughness) - i32::from(view.projection.battlefield[i].damage)
}

fn kw(view: &BotView<'_>, i: usize, mask: u8) -> bool {
    (view.perm[i].keywords & mask) != 0
}

fn is_creature(view: &BotView<'_>, i: usize) -> bool {
    (view.perm[i].types & view_types::CREATURE) != 0
}

fn is_untapped(view: &BotView<'_>, i: usize) -> bool {
    view.projection.battlefield[i].tapped == 0
}

fn ctl(view: &BotView<'_>, i: usize) -> u8 {
    view.projection.battlefield[i].controller
}

fn fact(view: &BotView<'_>, card: u16) -> (u8, u8) {
    for c in view.hand {
        if c.card == card {
            return (c.mana_value, c.types);
        }
    }
    for c in view.castable {
        if c.card == card {
            return (c.mana_value, c.types);
        }
    }
    (0, 0)
}

fn survives(view: &BotView<'_>, x: usize, y: usize) -> bool {
    let py = pw(view, y);
    py <= 0 || (!kw(view, y, view_kw::DEATHTOUCH) && py < rt(view, x))
}

fn kills(view: &BotView<'_>, x: usize, y: usize) -> bool {
    let px = pw(view, x);
    px > 0 && (kw(view, x, view_kw::DEATHTOUCH) || px >= rt(view, y))
}

fn is_declared_attacker(view: &BotView<'_>, attacker_ref: u16) -> bool {
    view.declared.iter().any(|p| p.other == attacker_ref)
}

fn pick_mulligan(view: &BotView<'_>, options: &[u64]) -> u16 {
    let lands = view
        .hand
        .iter()
        .filter(|c| (c.types & view_types::LAND) != 0)
        .count();
    let want = if view.mulligans >= 1 || (2..=5).contains(&lands) {
        act::KEEP
    } else {
        act::MULLIGAN
    };
    first_act(options, want).unwrap_or(0)
}

fn best_cast(view: &BotView<'_>, options: &[u64], want_instant: bool) -> Option<u16> {
    let mut best: Option<(u8, u16)> = None;
    for (i, &code) in options.iter().enumerate() {
        let u = unpack(code);
        if u.act != act::CAST {
            continue;
        }
        let Ok(idx) = u16::try_from(i) else {
            continue;
        };
        let (mv, types) = fact(view, u.a);
        let is_instant = (types & view_types::INSTANT) != 0;
        if is_instant == want_instant && best.is_none_or(|(b_mv, _)| mv > b_mv) {
            best = Some((mv, idx));
        }
    }
    best.map(|(_, idx)| idx)
}

fn pick_priority(view: &BotView<'_>, options: &[u64]) -> u16 {
    let pass = first_act(options, act::PASS).unwrap_or(0);
    let p = &view.projection;
    if !p.stack.is_empty() {
        return pass;
    }
    if p.active == view.seat && (p.step == step::PRECOMBAT_MAIN || p.step == step::POSTCOMBAT_MAIN)
    {
        if let Some(i) = first_act(options, act::PLAY_LAND) {
            return i;
        }
        return best_cast(view, options, false).unwrap_or(pass);
    }
    if p.active != view.seat && p.step == step::END {
        return best_cast(view, options, true).unwrap_or(pass);
    }
    pass
}

fn focus_opponent(view: &BotView<'_>, seed: u64) -> Option<usize> {
    let me = usize::from(view.seat);
    let mut min_life: Option<i32> = None;
    let mut count = 0u32;
    let mut first = 0usize;
    for (s, sp) in view.projection.seats.iter().enumerate() {
        if s == me || sp.lost != 0 {
            continue;
        }
        if min_life.is_none_or(|best| sp.life < best) {
            min_life = Some(sp.life);
            count = 1;
            first = s;
        } else if min_life == Some(sp.life) {
            count = count.saturating_add(1);
        }
    }
    let best_life = min_life?;
    if count == 1 {
        return Some(first);
    }
    let pick = super::seed::draw(
        seed,
        view.seat,
        u64::from(view.projection.turn),
        FOCUS_SALT,
        count,
    );
    let mut seen = 0u32;
    for (s, sp) in view.projection.seats.iter().enumerate() {
        if s == me || sp.lost != 0 || sp.life != best_life {
            continue;
        }
        if seen == pick {
            return Some(s);
        }
        seen += 1;
    }
    Some(first)
}

fn is_lethal_attack(view: &BotView<'_>, focus: usize) -> bool {
    let n = row_count(view);
    let mut total = 0i64;
    for i in 0..n {
        let ready = (view.perm[i].status & view_status::SICK) == 0 || kw(view, i, view_kw::HASTE);
        if ctl(view, i) == view.seat
            && is_creature(view, i)
            && is_untapped(view, i)
            && !kw(view, i, view_kw::DEFENDER)
            && ready
        {
            total += i64::from(pw(view, i).max(0));
        }
    }
    total >= i64::from(view.projection.seats[focus].life)
}

fn is_safe_attack(view: &BotView<'_>, c: usize, focus: usize) -> bool {
    let n = row_count(view);
    let atk_flying = kw(view, c, view_kw::FLYING);
    for j in 0..n {
        if usize::from(ctl(view, j)) != focus || !is_creature(view, j) || !is_untapped(view, j) {
            continue;
        }
        let can_block =
            !atk_flying || kw(view, j, view_kw::FLYING) || kw(view, j, view_kw::REACH);
        if can_block && survives(view, j, c) && kills(view, j, c) {
            return false;
        }
    }
    true
}

fn pick_attack(view: &BotView<'_>, options: &[u64], seed: u64) -> u16 {
    let na = first_act(options, act::NO_ATTACK).unwrap_or(0);
    let Some(focus) = focus_opponent(view, seed) else {
        return na;
    };
    let Ok(focus_ref) = u16::try_from(focus) else {
        return na;
    };
    let Some(ai) = options.iter().enumerate().find_map(|(i, &code)| {
        let u = unpack(code);
        (u.act == act::ATTACK && u.b == focus_ref)
            .then(|| u16::try_from(i).ok())
            .flatten()
    }) else {
        return na;
    };
    let Some(c) = find_row(view, unpack(options[0]).a) else {
        return na;
    };
    if pw(view, c) <= 0 {
        return na;
    }
    if is_lethal_attack(view, focus) || is_safe_attack(view, c, focus) {
        ai
    } else {
        na
    }
}

fn incoming_damage(view: &BotView<'_>) -> i64 {
    let me_ref = u16::from(view.seat);
    let n = row_count(view);
    let mut total = 0i64;
    for i in 0..n {
        if (view.perm[i].status & view_status::ATTACKING) != 0
            && view.perm[i].combat == me_ref
            && !is_declared_attacker(view, view.projection.battlefield[i].obj_ref)
        {
            total += i64::from(pw(view, i).max(0));
        }
    }
    total
}

/// The block pick list (BLOCK pairs sorted by blocker, then `DONE`): the
/// first blocker in ascending ref whose own pairs yield a block, else `DONE`.
fn pick_block(view: &BotView<'_>, options: &[u64]) -> u16 {
    let done = first_act(options, act::DONE).unwrap_or(0);
    let mut start = 0;
    while start < options.len() {
        let blocker = unpack(options[start]).a;
        let mut end = start + 1;
        while end < options.len() && unpack(options[end]).a == blocker {
            end += 1;
        }
        if unpack(options[start]).act == act::BLOCK
            && let Some(idx) = pick_block_of(view, options, start, end)
        {
            return idx;
        }
        start = end;
    }
    done
}

/// The pair of one blocker (`options[start..end]`) the heuristic takes, if
/// any.
fn pick_block_of(view: &BotView<'_>, options: &[u64], start: usize, end: usize) -> Option<u16> {
    let b = find_row(view, unpack(options[start]).a)?;
    let mut best_free: Option<(i32, u16)> = None;
    let mut best_any: Option<(i32, u16)> = None;
    for (i, &code) in options.iter().enumerate().take(end).skip(start) {
        let u = unpack(code);
        if u.act != act::BLOCK || is_declared_attacker(view, u.b) {
            continue;
        }
        let Ok(idx) = u16::try_from(i) else {
            continue;
        };
        let Some(t) = find_row(view, u.b) else {
            continue;
        };
        if kw(view, t, view_kw::MENACE) {
            continue;
        }
        let pt = pw(view, t);
        if survives(view, b, t) && kills(view, b, t) && best_free.is_none_or(|(bp, _)| pt > bp) {
            best_free = Some((pt, idx));
        }
        if best_any.is_none_or(|(bp, _)| pt > bp) {
            best_any = Some((pt, idx));
        }
    }
    if let Some((_, idx)) = best_free {
        return Some(idx);
    }
    if view
        .projection
        .seats
        .get(usize::from(view.seat))
        .is_some_and(|s| incoming_damage(view) >= i64::from(s.life))
        && let Some((_, idx)) = best_any
    {
        return Some(idx);
    }
    None
}

fn pick_choose(view: &BotView<'_>, options: &[u64]) -> u16 {
    let me = view.seat;
    let mut opp_seat: Option<(i32, u16)> = None;
    let mut opp_cre: Option<(i32, u16)> = None;
    let mut own_cre: Option<(i32, u16)> = None;
    for (i, &code) in options.iter().enumerate() {
        let u = unpack(code);
        if u.act != act::TARGET {
            continue;
        }
        let Ok(idx) = u16::try_from(i) else {
            continue;
        };
        if is_seat_ref(u.b) {
            let s = usize::from(u.b);
            if u.b != u16::from(me) && is_live(view, s) {
                let life = view.projection.seats[s].life;
                if opp_seat.is_none_or(|(bl, _)| life < bl) {
                    opp_seat = Some((life, idx));
                }
            }
        } else if let Some(r) = find_row(view, u.b)
            && is_creature(view, r)
        {
            let p = pw(view, r);
            let slot = if ctl(view, r) != me {
                &mut opp_cre
            } else {
                &mut own_cre
            };
            if slot.is_none_or(|(bp, _)| p > bp) {
                *slot = Some((p, idx));
            }
        }
    }
    opp_seat
        .or(opp_cre)
        .or(own_cre)
        .map_or(0, |(_, idx)| idx)
}
