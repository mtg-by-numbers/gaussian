//! `gx-core::control::activate::question::most`: a question in which each mana ability that counts the
//! cards of a graveyard adds the most it can while its player pays (CR 106.4, 601.2g, 608.2h).
//!
//! What a payment gives up can raise such a count, so the question holds the least it adds, and a no
//! is then not known. For a caller who reads a no alone, all that some cost of the question could take
//! is put into its owner's graveyard under an undo mark, the counts are read there, and it is taken
//! back: a payment that still cannot be made with those cannot be made in the game (CR 601.2h).
//!
//! Not told where anything else is left out, where a condition or an effect could change with what
//! moves, and where a source that counts could be given up itself.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use super::*;

/// Has `a`, the question of `seat`, say a no that the counts of a graveyard would leave open. Its yes
/// is worth nothing then. Nothing past one test where no ability counts a graveyard.
#[inline(always)]
pub(in crate::control) fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    if a.yards().is_empty() || !a.leaves_yard() {
        return Ok(());
    }
    put(cx, seat, a)
}

#[cold]
#[inline(never)]
fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    a: &mut Asked,
) -> Result<(), Skip> {
    // Engine point (CR 601.2h, wrong): with a card to discard nothing is told of a count.
    if gx_state::mutant::on("judge-most-of-a-count-unread") || unread() {
        return Ok(());
    }
    let mut b = a.less().map_or(*a, |(b, _)| b);
    let Some(gone) = yard::gone(cx, seat, &b)? else {
        return Ok(());
    };
    if b.blind || b.left != left::AMOUNT || b.yards().iter().any(|&s| marked(&gone, s)) {
        return Ok(());
    }
    b.left = 0;
    let mut reads = counted::Reads::new(true, [0; SLOT_WORDS], false);
    reads.yard = true;
    let all = fall::with_all(cx, &gone, |cx| {
        cx.env.judge.count(true);
        let read = yard::rows(cx, seat, &mut b, &reads);
        cx.env.judge.count(false);
        read.ok()
    });
    // Too many to hold, or not all read: the question stays as it was.
    if matches!(all, Ok(Some(()))) && b.left == 0 {
        b.sort();
        *a = b;
    }
    all.map(|_| ()).map_err(|_| Skip::Stall)
}

fn marked(set: &[u32; SLOT_WORDS], slot: u16) -> bool {
    super::super::super::question::hand::has(set, slot)
}
