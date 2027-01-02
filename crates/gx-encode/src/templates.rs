//! `gx-encode::templates`: static per-`(card, face)` ability and casting
//! templates precomputed once from a compiled [`Program`] and [`CardFacts`].
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md); module map row
//! in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Each card face receives deterministic [`AbilityTemplate`] records carrying
//! hashed `(feature_id, value)` leaves for zero-allocation lookup. Like
//! [`CardFacts`], the table is card data, never an observation; a viewer
//! reaches it only for known objects via [`crate::view::SeatView::templates_of`].

use gx_core::control::activate::MAX_ABILITIES;
use gx_core::exec::entry_key;
use gx_prog::casting::{Casting, flag as cast_flag};
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::part::{self, Does};
use gx_prog::spell::{Ability, Leg, On, Pips, Spell, Target, Timing, Trigger};
use gx_prog::subtype_kinds::ty;
use gx_view::ce::part::{Op as CeOp, Part, Program, Rel, Static, layout, zone_bit};

use crate::facts::{CardFacts, FaceFacts, card_key};

const MAX_TRIGGERS: u8 = 16;

/// Deterministic SplitMix64 feature hash mapped into `2..=i32::MAX` (reserving `0` and `1`).
#[inline]
pub const fn hash_feature(tag: u64, a: u64, b: u64) -> i32 {
    const RANGE: u64 = (i32::MAX as u64) - 1;
    let mut z = tag
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add(a.wrapping_mul(0xbf58_476d_1ce4_e5b9))
        .wrapping_add(b.wrapping_mul(0x94d0_49bb_1331_11eb));
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (2 + (z % RANGE)) as i32
}

macro_rules! define_tags {
    ($($name:ident = $val:literal),* $(,)?) => { $(pub const $name: u64 = $val;)* };
}

/// Hash domain tags (`100..=148`) for [`AbilityTemplate::leaves`].
pub mod tag {
    #[rustfmt::skip]
    define_tags!(
        TEMPLATE_KIND = 100, MANA_VALUE = 101, PIP_LANE = 102, HAS_X = 103, FLEX_PIPS = 104,
        TIMING = 105, MODES = 106, GIFT = 107, DIVIDE = 108, UNCOUNTERABLE = 109, REBOUND = 110,
        FACE_KIND_BIT = 111, FACE_EFFECT_BIT = 112, FACE_DAMAGE = 113, TARGET_COUNT = 114,
        TARGET_FLAG = 115, ROUTINE_OPCODE = 116, ALT_CAST_FLAG = 117, ALT_CAST_RIDER = 118,
        ALT_SPECIAL = 119, ABILITY_TAP = 120, ABILITY_MANA = 121, ABILITY_ZONE = 122,
        ABILITY_ANY_PLAYER = 123, ABILITY_LEG_KIND = 124, ABILITY_EFFECT_BIT = 125,
        ABILITY_LOYALTY = 126, ABILITY_ATTACH = 127, ABILITY_GRANT = 128, PRODUCES_BIT = 129,
        PRODUCES_ANY = 130, TRIGGER_ON = 131, TRIGGER_STEP = 132, TRIGGER_SEAT = 133,
        TRIGGER_THIS = 134, TRIGGER_ZONE = 135, STATIC_ZONES = 136, STATIC_COND = 137,
        PART_LAYER = 138, PART_OP = 139, PART_PT = 140, PART_SCOPE = 141, PART_KW_BIT = 142,
        TRIGGER_ARG = 143, LEG_FILTER_BIT = 144, LEG_FILTER_ATOM = 145, LEG_FILTER_SUBTYPE = 146,
        PAY_PIP = 147, PAY_LEG_KIND = 148,
    );
}

/// Structural category of a precomputed static ability template.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TemplateKind {
    SpellCast = 0,
    AltCast = 1,
    ManaAbility = 2,
    ActivatedAbility = 3,
    TriggeredAbility = 4,
    StaticAbility = 5,
}

/// Lookup key naming one [`AbilityTemplate`] within [`CardTemplates`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TemplateKey {
    pub card: u16,
    pub face: u8,
    pub kind: TemplateKind,
    pub ordinal: u8,
}

/// One precomputed ability or casting template for a `(card, face)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AbilityTemplate {
    pub kind: TemplateKind,
    pub index: u8,
    /// Precomputed 1-bit property flags (see [`AbilityTemplate::STRATEGIC_MANA`]).
    pub flags: u8,
    pub routine: u16,
    pub leaves: Vec<(i32, i32)>,
}

impl AbilityTemplate {
    /// Precomputed flag bit: this [`TemplateKind::ManaAbility`] is strategically
    /// non-redundant with `AUTOPAY` (sacrifice-cost, special non-tap/non-mana
    /// cost, or variable board-counted mana production).
    pub const STRATEGIC_MANA: u8 = 1 << 0;

    /// Returns `true` when this template is a strategically non-redundant
    /// Priority mana ability (O(1) precomputed bit test).
    #[inline]
    pub const fn is_strategic_mana(&self) -> bool {
        self.flags & Self::STRATEGIC_MANA != 0
    }
}

/// Precomputed [`AbilityTemplate`] table indexed by `(card, face)` (`1..=cards`).
#[derive(Clone, Debug, Default)]
pub struct CardTemplates {
    faces: Vec<Vec<AbilityTemplate>>,
    index: Vec<u32>,
}

impl CardTemplates {
    /// Precomputes static ability templates for card ids `1..=cards` of `p`.
    pub fn build(p: &dyn Program, cards: u16, facts: &CardFacts) -> Self {
        let mut faces = Vec::with_capacity(usize::from(cards) + 1);
        let mut index = Vec::with_capacity(usize::from(cards) + 2);
        index.push(0);
        for card in 0..=cards {
            if card != 0 {
                let n = faces_of_layout(p.layout(card));
                faces.extend((0..n).map(|f| build_face(p, card, f, facts.get(card, f))));
            }
            index.push(faces.len() as u32);
        }
        Self { faces, index }
    }

    /// Returns all templates for `(card, face)`, or an empty slice.
    #[inline]
    pub fn get(&self, card: u16, face: u8) -> &[AbilityTemplate] {
        let i = usize::from(card);
        let (Some(&start), Some(&end)) = (self.index.get(i), self.index.get(i + 1)) else {
            return &[];
        };
        let Some(at) = start.checked_add(u32::from(face)).filter(|&a| a < end) else {
            return &[];
        };
        self.faces.get(at as usize).map_or(&[], Vec::as_slice)
    }

    /// Returns the template matching `key`, or `None`.
    pub fn get_key(&self, key: TemplateKey) -> Option<&AbilityTemplate> {
        self.get(key.card, key.face)
            .iter()
            .find(|t| t.kind == key.kind && t.index == key.ordinal)
    }
    /// Returns `true` when `(card, face, ability_idx)` is a precomputed
    /// strategic Priority mana ability (O(1) bit check on the matching
    /// [`AbilityTemplate`]).
    #[inline]
    pub fn is_strategic_mana(&self, card: u16, face: u8, ability_idx: u8) -> bool {
        card != 0
            && self
                .get(card, face)
                .iter()
                .find(|t| t.kind == TemplateKind::ManaAbility && t.index == ability_idx)
                .is_some_and(AbilityTemplate::is_strategic_mana)
    }

    /// Finds the index within `self.get(card, face)` of activated or mana ability `ability_idx`.
    pub fn find_activated(&self, card: u16, face: u8, ability_idx: u8) -> Option<usize> {
        self.get(card, face).iter().position(|t| {
            matches!(
                t.kind,
                TemplateKind::ManaAbility | TemplateKind::ActivatedAbility
            ) && t.index == ability_idx
        })
    }
    /// Finds the index within `self.get(card, face)` matching `routine`.
    pub fn find_by_routine(&self, card: u16, face: u8, routine: u16) -> Option<usize> {
        (routine != 0).then(|| {
            self.get(card, face)
                .iter()
                .position(|t| t.routine == routine)
        })?
    }
    /// Builds a template for a Layer-6 dynamically granted routine (CR 113.10, 613.1f).
    pub fn build_granted_routine(p: &dyn Program, routine: u16) -> Option<AbilityTemplate> {
        if routine == 0 {
            return None;
        }
        let mut tpl = p
            .ability_by_routine(routine)
            .map(|ab| build_ability(p, 0, &ab, None))
            .or_else(|| {
                p.trigger_by_routine(routine)
                    .map(|tr| build_trigger(p, 0, &tr, 0))
            })?;
        if tpl.routine == 0 {
            tpl.routine = routine;
        }
        Some(tpl)
    }
    /// Number of cards covered (`1..=cards`).
    pub fn cards(&self) -> u16 {
        u16::try_from(self.index.len().saturating_sub(2)).unwrap_or(u16::MAX)
    }
    /// Total number of `(card, face)` entries stored.
    pub fn face_count(&self) -> usize {
        self.faces.len()
    }
}

impl crate::view::SeatView<'_> {
    /// Static ability templates of `o`'s card for `face`, fenced on what this
    /// seat knows (`&[]` when `!o.known || o.card == 0`).
    #[inline]
    pub fn templates_of<'t>(
        &self,
        o: &crate::view::Object,
        face: u8,
        t: &'t CardTemplates,
    ) -> &'t [AbilityTemplate] {
        if !o.known || o.card == 0 {
            &[]
        } else {
            t.get(o.card, face)
        }
    }
}

/// Number of faces to index for a card layout.
pub const fn faces_of_layout(card_layout: u8) -> u8 {
    use layout::*;
    match card_layout {
        SPLIT | ROOM => 3,
        MODAL | ADVENTURE | OMEN | PROTOTYPE | BESTOW | TRANSFORMING | FLIP | MELD => 2,
        _ => 1,
    }
}

struct Leaves(Vec<(i32, i32)>);

impl Leaves {
    fn new(kind: TemplateKind, cap: usize) -> Self {
        let mut l = Self(Vec::with_capacity(cap));
        l.put(tag::TEMPLATE_KIND, kind as u64, 1);
        l
    }
    fn put(&mut self, t: u64, a: u64, v: i32) {
        self.0.push((hash_feature(t, a, 0), v));
    }
    fn put2(&mut self, t: u64, a: u64, b: u64, v: i32) {
        self.0.push((hash_feature(t, a, b), v));
    }
    fn nz_key(&mut self, t: u64, a: u8) {
        if a != 0 {
            self.put(t, u64::from(a), 1);
        }
    }
    fn timing(&mut self, timing: Timing) {
        self.put(tag::TIMING, u64::from(matches!(timing, Timing::Sorcery)), 1);
    }
    fn nz(&mut self, pairs: &[(u64, i32)]) {
        for &(t, v) in pairs {
            if v != 0 {
                self.put(t, 0, v);
            }
        }
    }
    fn bits(&mut self, t: u64, mask: u64, range: core::ops::Range<u64>) {
        for bit in range {
            if mask & (1 << bit) != 0 {
                self.put(t, bit, 1);
            }
        }
    }
    fn pips(&mut self, pips: Pips) {
        self.nz(&[(tag::MANA_VALUE, pips.iter().map(|&c| i32::from(c)).sum())]);
        for (lane, &count) in pips.iter().enumerate() {
            if count > 0 {
                self.put(tag::PIP_LANE, lane as u64, i32::from(count));
            }
        }
    }
    fn targets(&mut self, targets: &[Target]) {
        if targets.is_empty() {
            return;
        }
        self.put(tag::TARGET_COUNT, 0, targets.len() as i32);
        let flags = targets.iter().fold(0u64, |acc, t| {
            acc | u64::from(t.players)
                | (u64::from(t.types & Target::OPPONENTS != 0) << 1)
                | (u64::from(t.types & ty::CREATURE != 0) << 2)
                | (u64::from(t.types & (ty::ARTIFACT | ty::ENCHANTMENT) != 0) << 3)
                | (u64::from(t.types & ty::LAND != 0) << 4)
                | (u64::from(t.zones & Target::YOURS != 0) << 5)
                | (u64::from(t.zones & zone_bit::GRAVEYARD != 0) << 6)
                | (u64::from(t.zones & zone_bit::STACK != 0) << 7)
        });
        self.bits(tag::TARGET_FLAG, flags, 0..8);
    }
    /// Cost part `leg` under tag `t`: its kind with its amount, then what it may take (CR 118.3).
    /// `j` numbers the payment it is of, 0 for a cost of the template itself.
    fn leg(&mut self, p: &dyn Program, t: u64, j: u64, leg: &Leg) {
        let key = u64::from(leg.kind) | j << 8;
        self.put(t, key, leg.n.max(1).into());
        let f = &leg.filter;
        for c in f.clauses.iter().take(usize::from(f.n)) {
            let mut mask = c.mask;
            while mask != 0 {
                let bit = mask.trailing_zeros();
                let wanted = (c.want >> bit & 1) as i32;
                self.put2(tag::LEG_FILTER_BIT, key, bit.into(), 2 * wanted - 1);
                mask &= mask - 1;
            }
        }
        for a in f.atoms.iter().take(usize::from(f.atoms_n)) {
            let test = u64::from(a.kind) | u64::from(a.cmp) << 8 | u64::from(a.value as u16) << 16;
            self.put2(tag::LEG_FILTER_ATOM, key, test, 1);
        }
        // Subtype ids are one program's numbers: the name is the same in every program.
        for &id in f.subs.iter().take(usize::from(f.subs_n)) {
            let name = p.subtype_name(id).map_or(i32::from(id), card_key);
            self.put2(tag::LEG_FILTER_SUBTYPE, key, name as u64, 1);
        }
    }
    /// What the payments that routine `eff` makes as it resolves cost (CR 118.12): each `PAY_COST`
    /// names its cost by the routine and its number in it, 0 or 1.
    fn payments(&mut self, p: &dyn Program, eff: &Spell<'_>) {
        if !eff.ops.iter().any(|op| op.is(Opcode::PayCost)) {
            return;
        }
        for j in 0..2u16 {
            let Some(cost) = p.cost_ability(entry_key(eff.routine, j)) else {
                continue;
            };
            for (lane, &count) in cost.cost.iter().enumerate() {
                if count > 0 {
                    self.put2(tag::PAY_PIP, j.into(), lane as u64, count.into());
                }
            }
            for leg in cost.costs {
                self.leg(p, tag::PAY_LEG_KIND, j.into(), leg);
            }
        }
    }
    fn opcodes(&mut self, ops: &[ProgOp]) {
        let mut seen = [0u64; 4];
        for &op in ops {
            let (word, bit) = (usize::from(op.opcode >> 6), 1u64 << (op.opcode & 63));
            if seen[word] & bit == 0 {
                seen[word] |= bit;
                self.put(tag::ROUTINE_OPCODE, u64::from(op.opcode), 1);
            }
        }
    }
    fn finish_with_flags(
        self,
        kind: TemplateKind,
        index: u8,
        flags: u8,
        routine: u16,
    ) -> AbilityTemplate {
        AbilityTemplate {
            kind,
            index,
            flags,
            routine,
            leaves: self.0,
        }
    }
    fn finish(self, kind: TemplateKind, index: u8, routine: u16) -> AbilityTemplate {
        self.finish_with_flags(kind, index, 0, routine)
    }
    fn finish_effect(
        self,
        p: &dyn Program,
        kind: TemplateKind,
        index: u8,
        eff: &Spell<'_>,
    ) -> AbilityTemplate {
        self.finish_effect_flags(p, kind, index, 0, eff)
    }
    fn finish_effect_flags(
        mut self,
        p: &dyn Program,
        kind: TemplateKind,
        index: u8,
        flags: u8,
        eff: &Spell<'_>,
    ) -> AbilityTemplate {
        self.targets(eff.targets);
        self.opcodes(eff.ops);
        self.payments(p, eff);
        self.finish_with_flags(kind, index, flags, eff.routine)
    }
}

fn build_face(p: &dyn Program, c: u16, f: u8, ff: Option<&FaceFacts>) -> Vec<AbilityTemplate> {
    let mut out = Vec::new();
    let face = p.face(c, f);
    if face.types & ty::LAND == 0
        && let Some(s) = p.spell(c, f)
    {
        out.push(build_spell(p, c, f, &s, face.mana_value, ff));
    }
    push_alt_casts(&mut out, p, c, f);
    out.extend(
        (0..MAX_ABILITIES).map_while(|i| p.ability(c, f, i).map(|a| build_ability(p, i, &a, ff))),
    );
    out.extend((0..MAX_TRIGGERS).map_while(|i| {
        p.trigger(c, f, i)
            .map(|tr| build_trigger(p, i, &tr, p.trigger_zone(c, f, i)))
    }));
    out.extend(
        p.statics(c, f)
            .iter()
            .enumerate()
            .map(|(i, st)| build_static(p, i as u8, st, p.static_cond(c, f, i as u8))),
    );
    out
}

fn push_alt_casts(out: &mut Vec<AbilityTemplate>, p: &dyn Program, c: u16, f: u8) {
    let (rider, castings) = (p.alt_rider(c, f), p.casting(c, f));
    out.extend(
        castings
            .iter()
            .enumerate()
            .map(|(i, r)| build_alt_cast(p, i as u8, r, rider)),
    );
    let mut idx = castings.len() as u8;
    let mut add = |kind: u64, pips: Pips, param: i32| {
        let mut l = Leaves::new(TemplateKind::AltCast, 10);
        l.put(tag::ALT_SPECIAL, kind, param);
        l.pips(pips);
        out.push(l.finish(TemplateKind::AltCast, idx, 0));
        idx = idx.saturating_add(1);
    };
    if f == 0 {
        let morph = p.morph_cost(c);
        let fd =
            (morph.is_none() && p.has_face_down_cast(c)).then_some(([0, 0, 0, 0, 0, 0, 0, 3], 1));
        for (k, spec) in [
            (1, p.suspend(c).map(|(n, p)| (p, i32::from(n)))),
            (2, p.foretell_cost(c).map(|p| (p, 1))),
            (3, p.plot_cost(c).map(|p| (p, 1))),
            (4, morph.map(|p| (p, 1))),
            (5, fd),
        ] {
            if let Some((pips, param)) = spec {
                add(k, pips, param);
            }
        }
    }
    if let Some(pips) = p.madness_cost(c, f) {
        add(6, pips, 1);
    }
}

fn build_spell(
    p: &dyn Program,
    c: u16,
    f: u8,
    s: &Spell<'_>,
    mv: u8,
    ff: Option<&FaceFacts>,
) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::SpellCast, 24);
    l.put(tag::MANA_VALUE, 1, i32::from(mv));
    l.pips(s.cost);
    l.nz(&[
        (tag::HAS_X, i32::from(s.x != 0)),
        (tag::FLEX_PIPS, p.flex_pips(c, f).len() as i32),
    ]);
    l.timing(s.timing);
    // The tag says "always": a spell that is safe only while a condition holds hasn't it.
    let always = |k: &gx_prog::spell::Cond| k.kind == gx_prog::spell::cond::NONE;
    let uncounterable = p.cant_be_countered(c, f).is_some_and(always);
    l.nz(&[
        (tag::MODES, i32::from(s.modes)),
        (tag::GIFT, i32::from(s.gift)),
        (tag::DIVIDE, i32::from(s.divide != 0)),
        (tag::UNCOUNTERABLE, i32::from(uncounterable)),
        (tag::REBOUND, i32::from(p.rebound(c, f))),
    ]);
    if let Some(ff) = ff {
        l.bits(tag::FACE_KIND_BIT, u64::from(ff.kind), 0..8);
        l.bits(tag::FACE_EFFECT_BIT, u64::from(ff.effects), 8..24);
        l.nz(&[(tag::FACE_DAMAGE, i32::from(ff.face_damage.max(0)))]);
    }
    l.finish_effect(p, TemplateKind::SpellCast, 0, s)
}

#[rustfmt::skip]
const CAST_FLAGS: [u32; 13] = [
    cast_flag::FLASHBACK, cast_flag::PRINTED, cast_flag::REDUCE, cast_flag::ADDITIONAL,
    cast_flag::KICK, cast_flag::MULTI, cast_flag::PER_TYPE, cast_flag::PER_POWER,
    cast_flag::TAP_PAY, cast_flag::ALTERNATIVE, cast_flag::CHOICE, cast_flag::FLASH_FOR,
    cast_flag::DELVE,
];

fn build_alt_cast(p: &dyn Program, idx: u8, c: &Casting, rider: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::AltCast, 12);
    l.pips(c.pips);
    for (bit, &mask) in CAST_FLAGS.iter().enumerate() {
        if c.flags & mask != 0 {
            l.put(tag::ALT_CAST_FLAG, bit as u64, 1);
        }
    }
    l.nz_key(tag::ALT_CAST_RIDER, rider);
    if c.alt.kind != 0 {
        l.leg(p, tag::ABILITY_LEG_KIND, 0, &c.alt);
    }
    l.finish(TemplateKind::AltCast, idx, 0)
}

fn build_ability(
    p: &dyn Program,
    idx: u8,
    ab: &Ability<'_>,
    ff: Option<&FaceFacts>,
) -> AbilityTemplate {
    let kind = if ab.mana {
        TemplateKind::ManaAbility
    } else {
        TemplateKind::ActivatedAbility
    };
    let mut l = Leaves::new(kind, 20);
    l.pips(ab.cost);
    l.nz(&[
        (tag::ABILITY_TAP, ab.tap.into()),
        (tag::ABILITY_MANA, ab.mana.into()),
    ]);
    l.nz_key(tag::ABILITY_ZONE, ab.zone);
    l.nz(&[(tag::ABILITY_ANY_PLAYER, ab.any_player.into())]);
    l.timing(ab.effect.timing);
    for leg in ab.costs {
        l.leg(p, tag::ABILITY_LEG_KIND, 0, leg);
    }
    if let Some(f) = ff {
        push_ability_facts(&mut l, idx, ab.mana, f);
    }
    let flags = if is_strategic_mana_ability(ab) {
        AbilityTemplate::STRATEGIC_MANA
    } else {
        0
    };
    l.finish_effect_flags(p, kind, idx, flags, &ab.effect)
}

/// Returns `true` when `ab` is a mana ability that is strategically
/// non-redundant with `AUTOPAY`:
/// 1. A cost part that takes an object, a counter or energy ([`is_strategic_mana_leg`]);
/// 2. Variable / board-counted mana routines (`Count`, `ForEachObj`, `CountCounters`);
/// 3. Non-tap, zero-mana-cost mana abilities (excluding mana-cost filter loops).
fn is_strategic_mana_ability(ab: &Ability<'_>) -> bool {
    if !ab.mana {
        return false;
    }
    if ab.costs.iter().any(|c| is_strategic_mana_leg(c.kind)) {
        return true;
    }
    if ab
        .effect
        .ops
        .iter()
        .any(|op| is_variable_mana_opcode(op.opcode))
    {
        return true;
    }
    !ab.tap && ab.cost.iter().all(|&c| c == 0)
}

/// Whether a cost part of `kind` takes what `AUTOPAY` does not weigh: an object, a counter or energy.
fn is_strategic_mana_leg(kind: u8) -> bool {
    match part::of(kind).does {
        Does::Give
        | Does::Tap
        | Does::Untap
        | Does::Unattach
        | Does::Exert
        | Does::Put
        | Does::Take
        | Does::Loyalty
        | Does::Energy => true,
        // Mana and life are paid as any cost's are; the rest takes nothing.
        Does::Mana
        | Does::Life
        | Does::Show
        | Does::Mark
        | Does::Test
        | Does::Nothing
        | Does::Unknown => false,
    }
}

const fn is_variable_mana_opcode(opcode: u8) -> bool {
    opcode == Opcode::Count as u8
        || opcode == Opcode::ForEachObj as u8
        || opcode == Opcode::CountCounters as u8
}

fn push_ability_facts(l: &mut Leaves, idx: u8, mana: bool, f: &FaceFacts) {
    if mana {
        l.bits(tag::PRODUCES_BIT, u64::from(f.produces), 0..6);
        l.nz(&[(tag::PRODUCES_ANY, f.produces_any.into())]);
    }
    if let Some(af) = f.abilities.get(usize::from(idx)) {
        l.bits(tag::ABILITY_EFFECT_BIT, u64::from(af.effects), 0..9);
        l.nz(&[
            (tag::ABILITY_LOYALTY, i32::from(af.loyalty)),
            (tag::ABILITY_ATTACH, i32::from(af.attach)),
            (tag::ABILITY_GRANT, i32::from(af.grant)),
        ]);
    }
}

fn build_trigger(p: &dyn Program, idx: u8, tr: &Trigger<'_>, tzone: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::TriggeredAbility, 16);
    let (code, arg) = trigger_code(tr.on);
    l.put(tag::TRIGGER_ON, code, 1);
    match (tr.on, arg) {
        (On::Step(s), _) => l.put(tag::TRIGGER_STEP, u64::from(s), 1),
        (_, Some(a)) => l.put2(tag::TRIGGER_ARG, code, u64::from(a), 1),
        (_, None) => {}
    }
    l.put(tag::TRIGGER_SEAT, u64::from(tr.seat), 1);
    l.put(tag::TRIGGER_THIS, u64::from(tr.this), 1);
    l.nz_key(tag::TRIGGER_ZONE, tzone);
    l.finish_effect(p, TemplateKind::TriggeredAbility, idx, &tr.effect)
}

fn build_static(p: &dyn Program, idx: u8, st: &Static, cond: u8) -> AbilityTemplate {
    let mut l = Leaves::new(TemplateKind::StaticAbility, 12);
    l.nz_key(tag::STATIC_ZONES, st.zones);
    l.nz_key(tag::STATIC_COND, cond);
    for part_idx in 0..st.parts {
        if let Some(part) = p.part(st.routine, part_idx) {
            push_part(&mut l, &part);
        }
    }
    l.finish(TemplateKind::StaticAbility, idx, st.routine)
}

fn push_part(l: &mut Leaves, part: &Part) {
    let op_code = effect_code(part.op);
    l.put(tag::PART_LAYER, u64::from(part.layer), 1);
    l.put(tag::PART_OP, op_code, 1);
    for (axis, v) in [(0, part.p), (1, part.t)] {
        if v != 0 {
            l.put(tag::PART_PT, axis, i32::from(v));
        }
    }
    let f = &part.filter;
    let scope = match (f.self_only, f.attached, f.ctl, f.other) {
        (true, ..) => 1,
        (_, true, ..) => 2,
        (_, _, Rel::You, false) => 3,
        (_, _, Rel::You, true) => 4,
        (_, _, Rel::Opponent, _) => 5,
        (_, _, Rel::Any, false) => 6,
        (_, _, Rel::Any, true) => 7,
    };
    l.put2(tag::PART_SCOPE, scope, u64::from(f.types_any), 1);
    if matches!(part.op, CeOp::AddKeywords | CeOp::RemoveKeywords) {
        let mut mask = part.arg;
        while mask != 0 {
            l.put2(
                tag::PART_KW_BIT,
                op_code,
                u64::from(mask.trailing_zeros()),
                1,
            );
            mask &= mask - 1;
        }
    }
}

/// The number of event `on` ([`tag::TRIGGER_ON`]) and its argument, if it has one. No wildcard: a new
/// event gets the next number here before it compiles, and a number in use never changes.
#[rustfmt::skip]
fn trigger_code(on: On) -> (u64, Option<u8>) {
    let code = match on {
        On::Enter => 1, On::Die => 2, On::Leave => 3, On::ToExile(zone_bit::BATTLEFIELD) => 4,
        On::LeaveToHand => 5, On::ToGraveyard => 6, On::Step(_) => 7, On::Attacks => 8, On::Blocks => 9,
        On::Tapped => 10, On::Cast => 11, On::Draw => 12, On::GainLife => 13, On::LoseLife => 14,
        On::Damage => 15, On::Discard => 16, On::Transforms => 17, On::TurnedFaceUp => 18,
        On::ManifestDread => 19, On::RingTempts => 20, On::Unattached => 21, On::ClassLevel => 22,
        On::Unblocked => 23, On::BlockersDeclared => 24, On::Chapter => 25, On::Countered => 26,
        On::PlayerLoses => 27, On::PhasesOut => 28, On::DamagePrevented => 29, On::Sacrifice => 30,
        On::State => 31, On::BecomesTarget => 32, On::LeaveGraveyard => 33, On::CommitsCrime => 34,
        On::Room => 35, On::CopiesSpell => 36, On::Unlock => 37, On::FullyUnlock => 38,
        On::GetsEnergy => 39, On::DayNightChanges => 40, On::ControlChange => 41,
        On::BecomesMonstrous => 42, On::Connives => 43, On::CreatesToken => 44, On::ExertAttack => 45,
        On::Exerts => 46, On::Fights => 47, On::Crewed => 48, On::LeaveToCommand => 49,
        On::ToHand(a) => return (50, Some(a)), On::ToLibrary(a) => return (51, Some(a)),
        On::Expend(a) => return (52, Some(a)), On::Dilemma => 53, On::PhasesIn => 54, On::Scries => 55,
        On::Surveils => 56, On::Explores => 57, On::Amasses => 58, On::Exploits => 59,
        On::PlaysLand => 60, On::Untapped => 61, On::Counter(a) => return (62, Some(a)),
        On::LeaveAlive => 63, On::Plotted => 64, On::EntersAttacking => 65,
        On::OpeningHand(a) => return (66, Some(a)), On::Mills => 67, On::PlayerBecomesTarget => 68,
        On::Activated(a) => return (69, Some(a)), On::Proliferates => 70, On::CompletesDungeon => 71,
        On::Shuffles => 72, On::WinsFlip => 73, On::Attached => 74,
        On::ObjectActs(a) => return (75, Some(a)), On::Designated(a) => return (76, Some(a)),
        On::PlaysLandFrom(a) => return (77, Some(a)), On::Acts(a) => return (78, Some(a)),
        On::RollsDie => 79, On::Mutates => 80,
        // To exile from elsewhere than the battlefield alone.
        On::ToExile(zones) => return (81, Some(zones)),
    };
    (code, None)
}

/// The number of continuous effect `op` ([`tag::PART_OP`]), as [`trigger_code`] gives an event's.
#[rustfmt::skip]
const fn effect_code(op: CeOp) -> u64 {
    match op {
        CeOp::Control => 1,
        CeOp::AddTypes => 2,
        CeOp::SetTypes => 3,
        CeOp::RemoveTypes => 4,
        CeOp::AddSubtypes => 5,
        CeOp::RemoveSubtypes => 6,
        CeOp::SetSubtypes => 7,
        CeOp::AddColors => 8,
        CeOp::SetColors => 9,
        CeOp::AddKeywords => 10,
        CeOp::RemoveKeywords => 11,
        CeOp::RemoveAll => 12,
        CeOp::SetPt => 13,
        CeOp::ModPt => 14,
        CeOp::Switch => 15,
        CeOp::Rule => 16,
        CeOp::Copy => 17,
        CeOp::SetCreatureSubtypes => 18,
        CeOp::ClearLandSubtypes => 19,
        CeOp::SetPower => 20,
        CeOp::SetToughness => 21,
        CeOp::ModPtCount => 22,
        CeOp::SetPtCount => 23,
        CeOp::AddChosenType => 24,
        CeOp::Double => 25,
        CeOp::GrantTrigger => 26,
        CeOp::GrantActivated => 27,
        CeOp::GrantStatic => 28,
        CeOp::GrantActivatedOf => 29,
        CeOp::SetName => 30,
        CeOp::GrantKeywordsOf => 31,
    }
}
