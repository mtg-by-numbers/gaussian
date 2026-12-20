//! Frozen 64D `CardLib` row expansion helpers for `rows/3` object buffers
//! (keyed `rows/4` observations and live `SeatView` fallback lookup).

use super::{OBJ3_CARDLIB_DIM, OBJ3_DIM};
use crate::facts::CardFacts;
use crate::rows::{MAX_OBJECTS, OBJECT2_W, ROWS_2};
use crate::view::SeatView;

/// Like [`super::expand_objs_cardlib_obs`], for a `rows/4` observation whose
/// object column 2 carries a 31-bit [`crate::facts::card_key`]: looks up each
/// known object's frozen 64D card-library vector through
/// [`CardFacts::card_vec_by_key`] in `O(log N)` time with zero allocation.
pub fn expand_objs_cardlib_obs_keyed(
    cells: &[i32],
    objs: usize,
    facts: Option<&CardFacts>,
    objs_buf: &mut [u8],
) {
    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    for i in (0..objs).rev() {
        let r = &cells[objs_off + i * ow..objs_off + (i + 1) * ow];
        let card_key = r[2];
        let known = r[3] & 1 != 0;
        let (src0, dst0) = (i * OBJ3_DIM, i * OBJ3_CARDLIB_DIM);
        objs_buf.copy_within(src0..src0 + OBJ3_DIM, dst0);
        let tail = &mut objs_buf[dst0 + OBJ3_DIM..dst0 + OBJ3_CARDLIB_DIM];
        if known
            && card_key > 0
            && let Some(vec) = facts.and_then(|f| f.card_vec_by_key(card_key))
        {
            tail.copy_from_slice(vec);
        } else {
            tail.fill(0);
        }
    }
}

/// Like [`super::expand_objs_cardlib_view`], falling back to `fallback_facts`
/// when `view_facts` carries no `CardLib` (resolving via `view_facts.key(card)`
/// when keyed, or `fallback_facts.card_vec(card)` when unkeyed). Zero allocation.
pub fn expand_objs_cardlib_view_fallback(
    v: &SeatView<'_>,
    objs: usize,
    view_facts: Option<&CardFacts>,
    fallback_facts: Option<&CardFacts>,
    objs_buf: &mut [u8],
) {
    let mut cards = [0u16; MAX_OBJECTS as usize];
    v.for_each_v3_slot(objs, |i, _place, s, known, _ch, _attached| {
        if known && i < cards.len() {
            cards[i] = s.card;
        }
    });
    for i in (0..objs).rev() {
        let (src0, dst0) = (i * OBJ3_DIM, i * OBJ3_CARDLIB_DIM);
        objs_buf.copy_within(src0..src0 + OBJ3_DIM, dst0);
        let tail = &mut objs_buf[dst0 + OBJ3_DIM..dst0 + OBJ3_CARDLIB_DIM];
        let card = cards[i];
        let vec = if card == 0 {
            None
        } else {
            let key = view_facts
                .filter(|f| f.has_keys())
                .map_or(0, |f| f.key(card));
            view_facts
                .and_then(|f| {
                    f.card_vec(card)
                        .or_else(|| (key > 0).then(|| f.card_vec_by_key(key)).flatten())
                })
                .or_else(|| {
                    fallback_facts.and_then(|fb| {
                        if key > 0 {
                            fb.card_vec_by_key(key)
                        } else if view_facts.is_none() {
                            fb.card_vec(card)
                        } else {
                            None
                        }
                    })
                })
        };
        if let Some(vec) = vec {
            tail.copy_from_slice(vec);
        } else {
            tail.fill(0);
        }
    }
}
