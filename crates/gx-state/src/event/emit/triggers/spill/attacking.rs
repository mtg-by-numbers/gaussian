//! What a departed object was attacking as it left (CR 608.2h, 508.1b, 508.7a), kept for an
//! ability of it that reads the player or permanent it is attacking.
//!
//! Layout: `layouts/06-lki-spill.toml`, kind [`lki_spill_kind::FACTS`]: the entry's two spare
//! `items` words after the facts word, low u16 first, hold the attack target plus 1; 0 says
//! nothing is known. An attacker's facts word is never zero (it was declared, or it entered,
//! this turn), so its row has the entry and the pool gives out none for this. Only a row whose
//! event says that such an ability waits gets the word (`gx-core::act::lki`), and it is zeroed
//! with the entry, so a game with no such ability holds the bytes it always held. A row of a
//! game saved before the word existed says "nothing is known": the reader answers nothing.

use super::*;
use crate::event::emit::unpaid;

/// Where the target's two words are in a `FACTS` entry's `items`.
const AT: usize = WORDS;

/// What `obj` is attacking now, plus 1; 0 when it is no attacking creature (CR 506.4), as one
/// chosen to attack whose cost is not yet paid (CR 508.1k), or when the permanent it attacked
/// was itself removed from combat, so that it attacks nothing (CR 506.4c).
pub fn combat_attacked<B: ?Sized>(r: &Regions<'_, B>, obj: u32) -> u32 {
    let (rows, _) = attached::live_combat(r.combat, r.combatants, r.block_pairs);
    let hit = rows
        .iter()
        .find(|c| obj != 0 && c.obj == obj && c.flags & combat_role::MASK == combat_role::ATTACKER);
    let unpaid = || {
        unpaid::of(r.control, r.frames)
            .is_some_and(|(bit, _)| bit == crate::zone::status::ATTACKING)
            // Engine point (CR 508.1k): wrong, one whose cost is not yet paid attacks already.
            && !crate::mutant::on("departed-attack-kept-before-its-cost")
    };
    let there = |t: u32| {
        (t as usize) < r.n
            || rows
                .iter()
                .any(|c| c.obj == t && c.flags & combat_role::MASK == combat_role::ATTACKED)
    };
    match hit {
        None => 0,
        Some(c) if !there(c.target) || unpaid() => 0,
        // Engine point (CR 508.7a): wrong, what it was declared to attack is kept.
        Some(c) if crate::mutant::on("departed-attack-kept-as-declared") => c.declared_target + 1,
        Some(c) => c.target + 1,
    }
}

/// The target word of a `FACTS` entry, 0 for none.
fn word(e: &LkiSpill) -> u32 {
    match e.items.get(AT..) {
        // A fifth word pair is a counter cell of an object that was no attacker (`kept`).
        Some(&[lo, hi]) if e.kind == lki_spill_kind::FACTS && usize::from(e.count) == WORDS => {
            u32::from(lo) | u32::from(hi) << 16
        }
        _ => 0,
    }
}

/// Writes the target word of a `FACTS` entry; any other entry keeps its words.
pub(super) fn set_word(e: &mut LkiSpill, w: u32) {
    if e.kind == lki_spill_kind::FACTS
        && let Some([lo, hi]) = e.items.get_mut(AT..)
    {
        (*lo, *hi) = (w as u16, (w >> 16) as u16);
    }
}

/// What the departed object of LKI row `l` was attacking as it left: a seat, or a
/// planeswalker's or battle's `ObjRef` word. `None` when it attacked nothing, or nothing is
/// known of it; never what it was declared to attack.
pub fn lki_row_attacked(l: &Lki, spill: &[LkiSpill]) -> Option<u32> {
    let kept = spill
        .get(usize::from(chain_head(l)))
        .and_then(|e| word(e).checked_sub(1));
    // Engine point (CR 506.4, 508.7a): wrong, a row that does not say it answers the player
    // the object was declared to attack.
    if kept.is_none() && crate::mutant::on("departed-attack-read-as-declared") {
        let w = lki_row_facts(l, spill).unwrap_or(0);
        return (reg::get(w, reg::ATTACKED_SEAT) as u32).checked_sub(1);
    }
    kept
}

/// Rewrites with `f` the object row `l` says was attacked, in place: the canonical form
/// renumbers object references (`gx-blob`). A player is a small number and `f` leaves it.
pub fn lki_row_attacked_retarget(l: &Lki, spill: &mut [LkiSpill], f: impl Fn(u32) -> u32) {
    if let Some(e) = spill.get_mut(usize::from(chain_head(l)))
        && let Some(t) = word(e).checked_sub(1)
    {
        set_word(e, f(t).wrapping_add(1));
    }
}

/// Engine point (CR 608.2h): wrong, the target is kept for any ability that waits, read or not,
/// in an entry of its own ([`takes_an_entry`]).
pub fn attacked_kept_unread() -> bool {
    crate::mutant::on("departed-attack-kept-unread")
}

/// Engine point (CR 608.2h): wrong, the target takes an entry of the pool for itself, and is
/// lost when the pool is full.
fn takes_an_entry() -> bool {
    attacked_kept_unread() || crate::mutant::on("departed-attack-takes-an-entry")
}

impl<B: MarkOps> Regions<'_, B> {
    /// The target word of `obj`, which is about to leave, when `ev` has cause bit `asked`, else
    /// 0; journalled as [`Self::attacked_save`] does.
    pub(in crate::event::emit) fn attacked_now(
        &mut self,
        at: (usize, bool),
        (ev, asked): (&Event, u8),
        obj: u32,
    ) -> Result<u32, EmitError> {
        if ev.cause & asked == 0 {
            return Ok(0);
        }
        let w = combat_attacked(self, obj);
        self.attacked_save(at, w, ev.batch)?;
        Ok(w)
    }

    /// Journals what [`Self::attacked_put`] writes for target word `w` on row `row`. A fresh
    /// row's entry is journalled with it ([`Self::spill_reserve`]); a row another holder of
    /// this departure made is written behind it.
    pub(in crate::event::emit) fn attacked_save(
        &mut self,
        (row, fresh): (usize, bool),
        w: u32,
        ev: u16,
    ) -> Result<(), EmitError> {
        if w == 0 {
            return Ok(());
        }
        if fresh || !self.mb.is_open() {
            return Ok(());
        }
        let id = self.lki.get(row).map_or(END, chain_head);
        let Some(b) = self.lki_spill.get(usize::from(id)).map(entry_to_bytes) else {
            return Ok(());
        };
        self.save::<{ region::LKI }>(target::LKI_SPILL, LkiSpill::SIZE * usize::from(id), &b, ev)
    }

    /// Writes target word `w` on row `row`, which [`Self::lki_hold`] holds.
    pub(in crate::event::emit) fn attacked_put(&mut self, row: usize, w: u32) {
        if w == 0 {
            return;
        }
        let id = self.lki.get(row).map_or(END, chain_head);
        let free = self.lki_spill_pool.free;
        if takes_an_entry() {
            if free == END {
                return;
            }
            let next = self
                .lki_spill
                .get(usize::from(free))
                .map_or(END, |e| e.next);
            self.lki_spill_pool.free = next;
        }
        if let Some(e) = self.lki_spill.get_mut(usize::from(id))
            && usize::from(e.count) == WORDS
        {
            set_word(e, w);
        }
    }
}
