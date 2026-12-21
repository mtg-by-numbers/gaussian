//! `gx-encode::rows::v3`: `rows/3` `u7` feature encoding over `rows/2`
//! observations and live [`SeatView`](crate::view::SeatView)s, enriched with
//! [`CardFacts`](crate::facts::CardFacts).
//!
//! Design: `docs/search-bot.md` ("rows/3 and attn/1").
//!
//! `rows/3` keeps `rows/2`'s wire/log schema (`ROWS_2`, hash unchanged) intact
//! so existing `.gxtrain` corpora and `v5.gxn` remain 100% compatible, while
//! upgrading the `u7` (`0..=127`) feature representation to:
//!
//! - `game`: [`GAME3_DIM`] = 8 features (same as `rows/2` front end)
//! - `seats`: [`SEAT3_DIM`] = 28 features (20 `rows/2` + 8 board/mana/rank features)
//! - `objects`: [`OBJ3_DIM`] = 72 features (48 `rows/2` with off-BF printed P/T
//!   fallback + 16 compiled-IR `effect_bits` + 2 mana production + 4 counter-kind
//!   splits + 2 expanded keyword summaries)
//! - `options`: [`OPT3_DIM`] = 32 features (16 `rows/2` + 16 option metadata,
//!   affordability, and tactical relation features)
//!
//! Both [`encode_obs_v3`] (from a `rows/2` observation buffer / `.gxtrain`
//! record) and [`encode_view_v3`] (fused from a live
//! [`SeatView`](crate::view::SeatView) and optional
//! [`Pending`](crate::view::Pending)) allocate nothing and produce
//! bit-identical features for every field carried by `rows/2`.

mod cardlib;
mod obs;
mod view;

pub use cardlib::{expand_objs_cardlib_obs_keyed, expand_objs_cardlib_view_fallback};
pub use obs::{
    encode_obs_v3, encode_obs_v3_edges, encode_obs_v3_edges_keyed, expand_objs_cardlib_obs,
};
pub use view::{
    encode_view_v3, encode_view_v3_edges, encode_view_v3_with, encode_view_v3_with_edges,
    encode_view_v3_with_edges_keys, expand_objs_cardlib_view, write_view_card_keys,
};

use gx_core::legal::class;
use gx_prog::subtype_kinds::ty;
use gx_view::chars::kw;
use gx_view::sba_cand::counter;

use crate::encoder::EncodeError;
use crate::facts::{FaceFacts, ability_effect, effect, kind};
use crate::rows::{OBJECT, SEAT};
use crate::view::MAX_SEATS;

/// Registry/display name for the `rows/3` feature representation.
pub const ROWS_3_NAME: &str = "rows/3";
/// Front-end version carried in `gxnet/2` `ARCH` headers for `rows/3`.
pub const FRONT_V3: u32 = 3;

/// `rows/3` game feature width (`u7`).
pub const GAME3_DIM: usize = 8;
/// `rows/3` seat feature width (`u7`, multiple of 4).
pub const SEAT3_DIM: usize = 28;
/// Index of the departed-seat boolean (`0` or `127`) inside a `rows/3` seat row.
pub const SEAT3_LEFT: usize = 5;
/// Index of the clamped life feature (`clamp7(life * 2)`) inside a `rows/3` seat row.
pub const SEAT3_LIFE: usize = 6;
/// Index of the commander-casts feature inside a `rows/3` seat row.
pub const SEAT3_CMD_CASTS: usize = 20;
/// Index of the untapped-lands count feature inside a `rows/3` seat row.
pub const SEAT3_UNTAPPED_LANDS: usize = 21;
/// Index of the untapped-mana-sources count feature inside a `rows/3` seat row.
pub const SEAT3_UNTAPPED_MANA: usize = 22;
/// Index of the total creature board-power feature (`clamp7(board_power * 4)`) inside a `rows/3` seat row.
pub const SEAT3_BOARD_POWER: usize = 23;
/// Index of the total creature board-toughness feature (`clamp7(board_tough * 4)`) inside a `rows/3` seat row.
pub const SEAT3_BOARD_TOUGH: usize = 24;
/// Index of the creature count feature (`clamp7(creatures * 12)`) inside a `rows/3` seat row.
pub const SEAT3_CREATURES: usize = 25;
/// Index of the relative life-rank feature (`0..=127`) inside a `rows/3` seat row.
pub const SEAT3_LIFE_RANK: usize = 26;
/// Index of the relative board-rank feature (`0..=127`) inside a `rows/3` seat row.
pub const SEAT3_BOARD_RANK: usize = 27;
/// `rows/3` object feature width (`u7`, multiple of 4).
pub const OBJ3_DIM: usize = 72;
/// `rows/3` + frozen 64D card-library object feature width (`u7`, multiple of 8).
pub const OBJ3_CARDLIB_DIM: usize = OBJ3_DIM + crate::facts::CARDLIB_DIM;
/// `rows/3` option feature width (`u7`, multiple of 4).
pub const OPT3_DIM: usize = 32;
/// Index of the attachments count feature inside an object's `rows/3` vector.
pub const ATTACHMENTS3: usize = 47;

/// Maximum seats tracked by `rows/3`.
pub const SEATS3: usize = MAX_SEATS;
/// Coarse place buckets (battlefield, hand, other) matching `mlp/1` pools.
pub const PLACES3: usize = 3;
/// Explicit place buckets (battlefield, hand, stack, command, graveyard, exile).
pub const PLACES3_6: usize = 6;
/// Pool groups for 3-bucket pooling: `(SEATS3 + 1) * PLACES3`.
pub const GROUPS3: usize = (SEATS3 + 1) * PLACES3;

/// Sentinel for an absent object reference in [`OutV3::opt_refs`].
pub const NO_OBJ: u16 = u16::MAX;
/// Sentinel for an absent seat reference in [`OutV3::opt_seats`].
pub const NO_SEAT: u8 = u8::MAX;

/// Evasion keywords mask (bits 0..47).
const KW_EVASION: u64 =
    kw::FLYING | kw::TRAMPLE | kw::MENACE | kw::FEAR | kw::INTIMIDATE | kw::SHADOW | kw::SKULK;

/// Protection / resilience keywords mask (bits 0..47).
const KW_PROTECTION: u64 = kw::HEXPROOF | kw::SHROUD | kw::WARD | kw::INDESTRUCTIBLE;

/// Versioned row-feature selector (`rows/2` vs `rows/3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowsVersion {
    /// Legacy `rows/2` front-end features (`front = 1`: 8 / 20 / 48 / 16).
    Rows2,
    /// `rows/3` enriched front-end features (`front = 3`: 8 / 28 / 72 / 32).
    Rows3,
}

impl RowsVersion {
    /// Human-readable version name (`"rows/2"` or `"rows/3"`).
    pub const fn name(self) -> &'static str {
        match self {
            RowsVersion::Rows2 => "rows/2",
            RowsVersion::Rows3 => ROWS_3_NAME,
        }
    }

    /// `gxnet/2` `ARCH` front-end version number.
    pub const fn front_version(self) -> u32 {
        match self {
            RowsVersion::Rows2 => 1,
            RowsVersion::Rows3 => FRONT_V3,
        }
    }

    /// Game feature dimension.
    pub const fn game_dim(self) -> usize {
        GAME3_DIM
    }

    /// Seat feature dimension.
    pub const fn seat_dim(self) -> usize {
        match self {
            RowsVersion::Rows2 => 20,
            RowsVersion::Rows3 => SEAT3_DIM,
        }
    }

    /// Object feature dimension.
    pub const fn obj_dim(self) -> usize {
        match self {
            RowsVersion::Rows2 => 48,
            RowsVersion::Rows3 => OBJ3_DIM,
        }
    }

    /// Option feature dimension.
    pub const fn opt_dim(self) -> usize {
        match self {
            RowsVersion::Rows2 => 16,
            RowsVersion::Rows3 => OPT3_DIM,
        }
    }
}

/// Caller-owned output slices for one `rows/3` encode. Zero heap allocation.
pub struct OutV3<'a> {
    /// Game features (`u7`).
    pub game: &'a mut [u8; GAME3_DIM],
    /// Seat features, [`SEAT3_DIM`] per seat row (`u7`).
    pub seats: &'a mut [u8],
    /// Object features, [`OBJ3_DIM`] per listed object (`u7`).
    pub objects: &'a mut [u8],
    /// Each object's 3-bucket pool group (`0..GROUPS3`).
    pub groups: &'a mut [u8],
    /// Option features, [`OPT3_DIM`] per option row (`u7`).
    pub options: &'a mut [u8],
    /// Each option's `[subject, target, attacker]` object row indices (`NO_OBJ` if none).
    pub opt_refs: &'a mut [[u16; 3]],
    /// Each option's `[named_seat_row, viewer_seat_row]` (`NO_SEAT` if none).
    pub opt_seats: &'a mut [[u8; 2]],
}

/// Caller-owned relation edge buffers populated alongside `rows/3` features.
/// Zero heap allocation.
pub struct EdgesV3<'a> {
    /// Host object row index for each listed object (`NO_OBJ` if unattached).
    pub obj_attached: &'a mut [u16],
    /// Attacked object row index for each blocking object (`NO_OBJ` if not blocking).
    pub obj_blocking: &'a mut [u16],
    /// Attacked relative seat id (`0..SEATS3`) for each attacking object
    /// (`NO_SEAT` if not attacking a seat).
    pub obj_attack_seat: &'a mut [u8],
    /// Stack-object to target-object pairs `(source_obj, target_obj)`.
    pub targets: &'a mut [(u16, u16)],
    /// Stack-object to target-seat pairs `(source_obj, target_seat)`.
    pub target_seats: &'a mut [(u16, u8)],
}

/// Caller-owned `rows/4` key buffers populated alongside `rows/3` features
/// during a single [`SeatView`](crate::view::SeatView) pass. Zero heap allocation.
pub struct KeysV3<'a> {
    /// Each listed object's stable card key (`v.facts().key(card)`, `0` when unknown/unkeyed).
    pub obj_keys: &'a mut [i32],
    /// Each option's `(subject_key, [class, ability, face, mode])` (`&mut []` if unneeded).
    pub opt_keys: &'a mut [(i32, [u8; 4])],
}

/// Row counts and decision/edge metadata written by [`encode_obs_v3`],
/// [`encode_view_v3`], [`encode_obs_v3_edges`], or [`encode_view_v3_edges`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodedV3 {
    /// Seat rows written.
    pub seats: usize,
    /// Object rows written.
    pub objects: usize,
    /// Option rows written.
    pub options: usize,
    /// Listed object row of the control frame posing the pending decision
    /// (`NO_OBJ` when none or when encoding from `rows/2`).
    pub posing_obj: u16,
    /// Relative seat id (`0..SEATS3`) for each encoded seat row (`NO_SEAT` if unused/invalid).
    pub seat_ids: [u8; SEATS3],
    /// Stack-to-object edges written into [`EdgesV3::targets`] (`0` when no edge buffer).
    pub n_targets: usize,
    /// Stack-to-seat edges written into [`EdgesV3::target_seats`] (`0` when no edge buffer).
    pub n_target_seats: usize,
    /// Whether any object-to-object edge (attachment, block, or stack target) was written.
    pub has_obj_edges: bool,
    /// Whether any creature-to-seat attack edge was written into [`EdgesV3::obj_attack_seat`].
    pub has_attack_edges: bool,
}

/// Maps a [`Place`](crate::view::Place) code (`1..=6`) to a 6-way place bucket (`0..6`).
#[inline(always)]
pub const fn place_bucket_6(place: i32) -> u8 {
    match place {
        1 => 0,
        6 => 1,
        2 => 2,
        4 => 3,
        5 => 4,
        _ => 5,
    }
}

/// Maps `(controller, place)` to the 3-bucket pool group (`0..GROUPS3`).
#[inline(always)]
pub const fn pool_group_3(controller: i32, place: i32) -> u8 {
    let ctrl = if controller >= 0 && (controller as usize) < SEATS3 {
        controller as usize
    } else {
        SEATS3
    };
    let pg = match place {
        1 => 0,
        6 => 1,
        _ => 2,
    };
    (ctrl * PLACES3 + pg) as u8
}

#[inline(always)]
pub(super) fn on(b: bool) -> u8 {
    if b { 127 } else { 0 }
}

#[inline(always)]
pub(super) fn clamp7(v: i64) -> u8 {
    v.clamp(0, 127) as u8
}

/// Stack-allocated per-seat summary accumulated during the single object pass.
#[derive(Clone, Copy, Debug)]
pub(super) struct SeatSummary {
    pub(super) life: [i32; SEATS3],
    pub(super) left: [bool; SEATS3],
    pub(super) mana_pool: [u16; SEATS3],
    pub(super) untapped_lands: [u16; SEATS3],
    pub(super) untapped_mana: [u16; SEATS3],
    pub(super) board_power: [i32; SEATS3],
    pub(super) board_tough: [i32; SEATS3],
    pub(super) creatures: [u16; SEATS3],
    pub(super) permanents: [u16; SEATS3],
    pub(super) life_rank: [u8; SEATS3],
    pub(super) board_rank: [u8; SEATS3],
    pub(super) leader_opp: u8,
}

impl Default for SeatSummary {
    fn default() -> Self {
        SeatSummary {
            life: [0; SEATS3],
            left: [false; SEATS3],
            mana_pool: [0; SEATS3],
            untapped_lands: [0; SEATS3],
            untapped_mana: [0; SEATS3],
            board_power: [0; SEATS3],
            board_tough: [0; SEATS3],
            creatures: [0; SEATS3],
            permanents: [0; SEATS3],
            life_rank: [0; SEATS3],
            board_rank: [0; SEATS3],
            leader_opp: NO_SEAT,
        }
    }
}

impl SeatSummary {
    pub(super) fn note_bf_object(
        &mut self,
        ctrl: usize,
        types: u16,
        tapped: bool,
        power: i16,
        toughness: i16,
        ff: Option<&FaceFacts>,
    ) {
        if ctrl >= SEATS3 {
            return;
        }
        self.permanents[ctrl] = self.permanents[ctrl].saturating_add(1);
        let is_land = types & ty::LAND != 0;
        let is_creature = types & ty::CREATURE != 0;
        if !tapped {
            if is_land {
                self.untapped_lands[ctrl] = self.untapped_lands[ctrl].saturating_add(1);
                self.untapped_mana[ctrl] = self.untapped_mana[ctrl].saturating_add(1);
            } else if ff.is_some_and(|f| f.produces != 0 || f.produces_any) {
                self.untapped_mana[ctrl] = self.untapped_mana[ctrl].saturating_add(1);
            }
        }
        if is_creature {
            self.creatures[ctrl] = self.creatures[ctrl].saturating_add(1);
            if power > 0 {
                self.board_power[ctrl] = self.board_power[ctrl].saturating_add(i32::from(power));
            }
            if toughness > 0 {
                self.board_tough[ctrl] =
                    self.board_tough[ctrl].saturating_add(i32::from(toughness));
            }
        }
    }

    pub(super) fn compute_ranks(&mut self, n_seats: usize) {
        let m = n_seats.min(SEATS3);
        let (mut min_life, mut max_life) = (i32::MAX, i32::MIN);
        let (mut min_board, mut max_board) = (i32::MAX, i32::MIN);
        let mut best_opp_score = i64::MIN;
        self.leader_opp = NO_SEAT;

        for r in 0..m {
            if self.left[r] {
                continue;
            }
            let l = self.life[r];
            let b = self.board_power[r].saturating_add(i32::from(self.permanents[r]));
            min_life = min_life.min(l);
            max_life = max_life.max(l);
            min_board = min_board.min(b);
            max_board = max_board.max(b);
            if r != 0 {
                let score = i64::from(l)
                    + 4 * i64::from(self.board_power[r])
                    + 2 * i64::from(self.permanents[r]);
                if score > best_opp_score {
                    best_opp_score = score;
                    self.leader_opp = r as u8;
                }
            }
        }

        let life_span = i64::from(max_life).saturating_sub(i64::from(min_life));
        let board_span = i64::from(max_board).saturating_sub(i64::from(min_board));
        for r in 0..m {
            if self.left[r] {
                self.life_rank[r] = 0;
                self.board_rank[r] = 0;
                continue;
            }
            self.life_rank[r] = if life_span <= 0 {
                64
            } else {
                clamp7((i64::from(self.life[r]) - i64::from(min_life)) * 127 / life_span)
            };
            let b = self.board_power[r].saturating_add(i32::from(self.permanents[r]));
            self.board_rank[r] = if board_span <= 0 {
                64
            } else {
                clamp7((i64::from(b) - i64::from(min_board)) * 127 / board_span)
            };
        }
    }
}

/// Writes the 24 `rows/3` object extension features (`out[48..72]`).
#[inline]
pub(super) fn write_object_ext(
    o: &mut [u8],
    ff: Option<&FaceFacts>,
    counters: [(u8, u32); 3],
    keywords: u64,
) {
    let eff = ff.map_or(0, |f| f.effects);
    if eff == 0 {
        o[48..64].fill(0);
    } else {
        o[48] = on(eff & effect::REMOVAL != 0);
        o[49] = on(eff & effect::COUNTER != 0);
        o[50] = on(eff & effect::TRICK != 0);
        o[51] = on(eff & effect::DRAW != 0);
        o[52] = on(eff & effect::RAMP != 0);
        o[53] = on(eff & effect::WIPE != 0);
        o[54] = on(eff & effect::TUTOR != 0);
        o[55] = on(eff & effect::TOKEN != 0);
        o[56] = on(eff & effect::LIFE_GAIN != 0);
        o[57] = on(eff & effect::LIFE_DRAIN != 0);
        o[58] = on(eff & effect::BUFF_PUMP != 0);
        o[59] = on(eff & effect::DISCARD_MILL != 0);
        o[60] = on(eff & effect::RECURSION != 0);
        o[61] = on(eff & effect::HAS_TRIGGER != 0);
        o[62] = on(eff & effect::HAS_ETB != 0);
        o[63] = on(eff & effect::HAS_STATIC != 0);
    }

    o[64] = on(ff.is_some_and(|f| f.produces_any));
    o[65] = clamp7(i64::from(ff.map_or(0, |f| f.produces.count_ones())) * 25);

    if (counters[0].1 | counters[1].1 | counters[2].1) == 0 {
        o[66..70].fill(0);
    } else {
        let (mut plus1, mut minus1, mut loyalty, mut other) = (0i64, 0i64, 0i64, 0i64);
        for (k, n) in counters {
            let n = i64::from(n);
            if n == 0 {
                continue;
            }
            match k {
                counter::PLUS_ONE => plus1 += n,
                counter::MINUS_ONE => minus1 += n,
                counter::LOYALTY => loyalty += n,
                _ => other += n,
            }
        }
        o[66] = clamp7(plus1 * 16);
        o[67] = clamp7(minus1 * 16);
        o[68] = clamp7(loyalty * 16);
        o[69] = clamp7(other * 16);
    }

    o[70] = on(keywords & KW_EVASION != 0);
    o[71] = on(keywords & KW_PROTECTION != 0);
}

/// Writes the 8 `rows/3` seat extension features (`out[20..28]`).
#[inline]
pub(super) fn write_seat_ext(out: &mut [u8], r: usize, commander_casts: u8, sum: &SeatSummary) {
    out[SEAT3_CMD_CASTS] = clamp7(i64::from(commander_casts) * 32);
    if r < SEATS3 {
        out[SEAT3_UNTAPPED_LANDS] = clamp7(i64::from(sum.untapped_lands[r]) * 12);
        out[SEAT3_UNTAPPED_MANA] = clamp7(i64::from(sum.untapped_mana[r]) * 12);
        out[SEAT3_BOARD_POWER] = clamp7(i64::from(sum.board_power[r]) * 4);
        out[SEAT3_BOARD_TOUGH] = clamp7(i64::from(sum.board_tough[r]) * 4);
        out[SEAT3_CREATURES] = clamp7(i64::from(sum.creatures[r]) * 12);
        out[SEAT3_LIFE_RANK] = sum.life_rank[r];
        out[SEAT3_BOARD_RANK] = sum.board_rank[r];
    } else {
        out[SEAT3_UNTAPPED_LANDS..SEAT3_DIM].fill(0);
    }
}

/// Per-option tactical/metadata context passed into [`write_option_v3`].
pub(super) struct OptCtx<'a> {
    pub(super) class: u8,
    pub(super) subject_kind: i32,
    pub(super) target_kind: i32,
    pub(super) ability: u8,
    pub(super) face: u8,
    pub(super) mode: u8,
    pub(super) value: i32,
    pub(super) topic: i32,
    pub(super) decision_kind: i32,
    pub(super) ff: Option<&'a FaceFacts>,
    pub(super) target_seat: Option<u8>,
    pub(super) block_kills: bool,
    pub(super) viewer_mana: i64,
    pub(super) leader_opp: u8,
}

/// Writes all 32 `rows/3` option features into `out[0..32]`.
#[inline]
pub(super) fn write_option_v3(ctx: &OptCtx<'_>, out: &mut [u8]) {
    let c = ctx.class;
    out[0] = on(c <= 0x0f);
    out[1] = on((0x10..=0x1f).contains(&c));
    out[2] = on((0x20..=0x2f).contains(&c));
    out[3] = on((0x30..=0x3f).contains(&c));
    out[4] = on((0x40..=0x4f).contains(&c));
    out[5] = on((0x50..=0x5f).contains(&c));
    out[6] = on((0x60..=0x6f).contains(&c));
    out[7] = on((0x70..=0x7f).contains(&c));
    out[8] = on((0x80..=0x8f).contains(&c));
    out[9] = on(c >= 0xf0);
    out[10] = on(ctx.subject_kind == OBJECT);
    out[11] = on(ctx.subject_kind == SEAT);
    out[12] = on(ctx.target_kind == OBJECT);
    out[13] = on(ctx.target_kind == SEAT);
    out[14] = clamp7(i64::from(ctx.value) * 8);
    out[15] = clamp7(i64::from(ctx.decision_kind) * 16);

    let is_cast = (0x30..=0x3f).contains(&c);
    let is_activate = (0x40..=0x4f).contains(&c);
    let is_mana = (0x20..=0x2f).contains(&c);
    let is_block = (0x80..=0x8f).contains(&c);
    let ab = if is_activate || is_mana {
        ctx.ff.and_then(|f| {
            let idx = usize::from(ctx.ability);
            (idx < usize::from(f.n_abilities)).then(|| &f.abilities[idx])
        })
    } else {
        None
    };

    out[16] = on(c == class::PASS);
    out[17] = on(c == class::KEEP);
    out[18] = on(c == class::MULLIGAN);
    out[19] = if is_activate || is_mana {
        clamp7((i64::from(ctx.ability).min(3) + 1) * 31)
    } else {
        0
    };
    out[20] = on(ctx.face > 0);
    out[21] = clamp7(i64::from(ctx.mode) * 32);
    out[22] = clamp7(i64::from(ctx.topic) * 14);

    let mana_cost: i64 = if is_cast {
        i64::from(ctx.ff.map_or(0, |f| f.mv))
    } else if is_activate || is_mana {
        i64::from(ab.map_or(0, |a| a.cost))
    } else {
        0
    };
    out[23] = clamp7(mana_cost * 12);
    out[24] = if is_cast || is_activate || is_mana {
        clamp7((ctx.viewer_mana - mana_cost).max(0) * 12)
    } else {
        0
    };
    out[25] = on(is_activate
        || is_mana
        || (is_cast
            && ctx
                .ff
                .is_some_and(|f| f.has(kind::INSTANT) || f.has(kind::FLASH))));
    out[26] = on(is_activate && ab.is_some_and(|a| a.loyalty > 0));
    out[27] = on(is_activate && ab.is_some_and(|a| a.loyalty < 0));

    let is_rem_or_ctr = if is_activate {
        ab.is_some_and(|a| a.has_effect(ability_effect::REMOVAL))
    } else if is_cast {
        ctx.ff
            .is_some_and(|f| f.effects & (effect::REMOVAL | effect::COUNTER | effect::WIPE) != 0)
    } else {
        false
    };
    let is_draw_or_ramp = if is_activate || is_mana {
        ab.is_some_and(|a| a.effects & (ability_effect::DRAW | ability_effect::RAMP) != 0)
    } else if is_cast {
        ctx.ff
            .is_some_and(|f| f.effects & (effect::DRAW | effect::RAMP | effect::TUTOR) != 0)
    } else {
        false
    };
    out[28] = on(is_rem_or_ctr);
    out[29] = on(is_draw_or_ramp);
    out[30] = on(ctx.target_seat == Some(0));
    out[31] = if is_block {
        on(ctx.block_kills)
    } else {
        on(ctx.leader_opp != NO_SEAT && ctx.target_seat == Some(ctx.leader_opp))
    };
}

/// Checks caller output buffer lengths for `rows/3`.
pub(super) fn check_out_v3(
    seats: usize,
    objects: usize,
    options: usize,
    out: &OutV3<'_>,
) -> Result<(), EncodeError> {
    if out.seats.len() < seats * SEAT3_DIM {
        return Err(EncodeError::CellsTooSmall {
            need: seats * SEAT3_DIM,
            have: out.seats.len(),
        });
    }
    if out.objects.len() < objects * OBJ3_DIM {
        return Err(EncodeError::CellsTooSmall {
            need: objects * OBJ3_DIM,
            have: out.objects.len(),
        });
    }
    if out.groups.len() < objects {
        return Err(EncodeError::CellsTooSmall {
            need: objects,
            have: out.groups.len(),
        });
    }
    if out.options.len() < options * OPT3_DIM {
        return Err(EncodeError::CellsTooSmall {
            need: options * OPT3_DIM,
            have: out.options.len(),
        });
    }
    if out.opt_refs.len() < options {
        return Err(EncodeError::CellsTooSmall {
            need: options,
            have: out.opt_refs.len(),
        });
    }
    if out.opt_seats.len() < options {
        return Err(EncodeError::CellsTooSmall {
            need: options,
            have: out.opt_seats.len(),
        });
    }
    Ok(())
}

/// Checks caller edge buffer lengths for `rows/3`.
pub(super) fn check_edges_v3(objects: usize, edges: &EdgesV3<'_>) -> Result<(), EncodeError> {
    if edges.obj_attached.len() < objects {
        return Err(EncodeError::CellsTooSmall {
            need: objects,
            have: edges.obj_attached.len(),
        });
    }
    if edges.obj_blocking.len() < objects {
        return Err(EncodeError::CellsTooSmall {
            need: objects,
            have: edges.obj_blocking.len(),
        });
    }
    if edges.obj_attack_seat.len() < objects {
        return Err(EncodeError::CellsTooSmall {
            need: objects,
            have: edges.obj_attack_seat.len(),
        });
    }
    Ok(())
}

/// Checks caller `rows/4` key buffer lengths for `rows/3`.
pub(super) fn check_keys_v3(
    objects: usize,
    options: usize,
    keys: &KeysV3<'_>,
) -> Result<(), EncodeError> {
    if keys.obj_keys.len() < objects {
        return Err(EncodeError::CellsTooSmall {
            need: objects,
            have: keys.obj_keys.len(),
        });
    }
    if !keys.opt_keys.is_empty() && keys.opt_keys.len() < options {
        return Err(EncodeError::CellsTooSmall {
            need: options,
            have: keys.opt_keys.len(),
        });
    }
    Ok(())
}
