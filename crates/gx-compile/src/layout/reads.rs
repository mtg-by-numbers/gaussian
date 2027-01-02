//! `gx-compile::layout::reads`: whether a filter a face holds reads a fact the
//! engine records only for a program that asks for it: the per-turn damage
//! pairs (`Program::has_damage_pairs`, CR 120.3) and the graveyard arrival code
//! (`Program::reads_arrivals`, CR 400.7, 404.1).

use gx_prog::filter::Filter;
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::player_rule::{PlayerRule, ban, kind};
use gx_prog::{part, spell};

use super::Row;
use crate::filter::Refusal;

impl Row {
    /// Whether any filter of this face asks who put counters on an object this turn
    /// (`Program::reads_counters_put`, CR 122.6): its statics' scopes and conditions too.
    pub fn reads_counters_put(&self) -> bool {
        self.any_filter_at_all(Filter::reads_counters_put)
    }

    /// Whether any filter of this face asks which players were dealt combat damage this turn, and by
    /// what (`Program::reads_combat_seats`, CR 510.2, 120.3a).
    pub fn reads_combat_seats(&self) -> bool {
        self.any_filter_at_all(Filter::reads_combat_seats)
    }

    /// Whether any filter of this face asks what its source fights (`Program::reads_fought`, CR
    /// 509.1g, 608.2h).
    pub fn reads_fought(&self) -> bool {
        self.any_filter_at_all(Filter::reads_fought)
    }

    /// Whether any filter or routine of this face asks what crewed or saddled a permanent this turn
    /// (`Program::reads_crewed`, CR 702.122c, 702.171c).
    pub fn reads_crewed(&self) -> bool {
        self.any_filter_at_all(Filter::reads_crewed)
            || core::iter::once(&self.ops)
                .chain(self.abilities.iter().map(|a| &a.ops))
                .chain(self.triggers.iter().map(|t| &t.ops))
                .any(|ops| spell::names_crew(ops))
    }

    /// Whether any filter of this face asks for a base size (`Program::reads_base_size`, CR 208.4b).
    pub fn reads_base_size(&self) -> bool {
        self.any_filter_at_all(Filter::reads_base_size)
    }

    /// Whether any filter of this face asks whether a creature is paired (`Program::reads_pairs`,
    /// CR 702.95b).
    pub fn reads_pairs(&self) -> bool {
        self.any_filter_at_all(Filter::reads_pair)
    }

    /// Whether a routine of this face has its source keep a choice (`Program::keeps_choices`, CR 607.2d).
    pub fn keeps_choices(&self) -> bool {
        core::iter::once(&self.ops)
            .chain(self.abilities.iter().map(|a| &a.ops))
            .chain(self.triggers.iter().map(|t| &t.ops))
            .any(|ops| gx_prog::chosen::keeps(ops))
    }

    /// Whether any filter of this face asks what attacked in a player's last turn
    /// (`gx_prog::side::LAST_ATTACKS`, CR 508.1).
    pub fn reads_last_attacks(&self) -> bool {
        self.any_filter_at_all(|f| f.last_attack().is_some())
    }

    /// Whether any filter of this face asks whether a permanent has dealt damage
    /// (`gx_prog::side::HAS_DEALT`, CR 120.2a).
    pub fn reads_has_dealt(&self) -> bool {
        self.any_filter_at_all(|f| f.has_dealt() != 0)
    }

    /// Whether any filter of this face asks what happened to an object this turn
    /// (`gx_prog::side::DONE_THIS_TURN`, CR 509.1g).
    pub fn reads_done_this_turn(&self) -> bool {
        self.any_filter_at_all(|f| f.done_this_turn() != 0)
    }

    /// Whether any filter of this face asks which players its source has attacked this turn
    /// (`gx_prog::side::ATTACKED_PLAYERS`, CR 508.6).
    pub fn reads_attacked_players(&self) -> bool {
        self.any_filter_at_all(Filter::reads_attacked_players)
    }

    /// Whether any filter of this face asks which creature blocked which, or what one did this combat
    /// (`gx_prog::side::COMBAT_HISTORY`, CR 508.1, 509.1g).
    pub fn reads_combat_history(&self) -> bool {
        self.any_filter_at_all(|f| f.combat_history().is_some())
    }

    /// Refuses a filter for the cards exiled with the source (CR 607.2a) where the face holds no
    /// `LINK` or `HIDEAWAY` of its own, or where one of its costs exiles cards beside it (CR 607.2q): the engine writes
    /// no link for that, and the filter would find too few. A `crafted` face has the cards exiled to craft it
    /// (CR 702.167c), and none of its own beside them: one link holds one kind.
    pub(super) fn links_what_it_reads(self, crafted: bool) -> Result<Self, Refusal> {
        let ban = |r: &PlayerRule| r.what() == kind::CANT_CAST && r.n & ban::EXILED != 0;
        let mut own = core::iter::once(&self.ops)
            .chain(self.abilities.iter().map(|a| &a.ops))
            .chain(self.triggers.iter().map(|t| &t.ops));
        // CR 702.75a: hideaway writes the link of each card it exiles.
        let links = |o: &Op| o.is(Opcode::Link) || o.is(Opcode::Hideaway);
        let own = own.any(|ops| ops.iter().any(links));
        if own && crafted {
            return Err("engine:exiled with the source and used to craft it".into());
        }
        if !self.any_filter_at_all(|f| f.exiled_with().is_some())
            && !self.player_rules.iter().any(ban)
        {
            return Ok(self);
        }
        // What a replacement of the face exiles has a step of its body that links it.
        let mut steps = self.repl_bodies.iter().flat_map(|b| &b.steps);
        let replaced = steps.any(|s| s.act == gx_prog::repl::body::act::LINK);
        if !own && !crafted && !replaced {
            return Err("engine:exiled with the source by no instruction of its face".into());
        }
        let exiles = |l: &spell::Leg| {
            let p = part::of(l.kind);
            p.to == part::To::Exile && !p.gives_source()
        };
        let mut legs = self.abilities.iter().flat_map(|a| &a.legs);
        let mut casts = self.casting.records.iter();
        if legs.any(exiles) || casts.any(|c| c.delve() || exiles(&c.alt)) {
            return Err("engine:exiled with the source by a cost of its face".into());
        }
        Ok(self)
    }

    /// [`Self::any_filter`], or one of its statics' scopes and conditions, its player rules, its
    /// combat checks or the parts of its costs.
    fn any_filter_at_all(&self, put: impl Fn(&Filter) -> bool + Copy) -> bool {
        self.any_filter(put)
            || (self.statics.iter()).any(|s| s.filters().any(put))
            || self.player_rules.iter().any(|r| put(&r.filter))
            || (self.combat.iter()).any(|c| put(&c.who) || put(&c.by))
            || (self.abilities.iter()).any(|a| a.legs.iter().any(|l| put(&l.filter)))
    }

    /// Whether any filter of this face asks whether an object was cast
    /// (`Program::reads_was_cast`, CR 601.2a).
    pub fn reads_was_cast(&self) -> bool {
        // CR 614.1c: an entry grant asks where the spell of what enters was cast from.
        let grants = self
            .enter
            .grants
            .iter()
            .filter_map(gx_prog::enter::Grant::row);
        let mut rows = grants.filter_map(|k| self.repl_filters.get(usize::from(k)));
        // CR 614.1a: what enters after being cast from exile.
        let exile = |d: &crate::replace::ReplDef| d.qualifier == gx_prog::repl::qual::FROM_EXILE;
        self.repl.iter().chain(&self.created).any(exile)
            || self.any_filter_at_all(Filter::reads_was_cast)
            || rows.any(Filter::reads_cast_from)
            || self.asks_cond(|c| c.filter.reads_cast_from())
    }

    /// Whether two targets of this face must share a creature type (`Program::shares_target_types`,
    /// CR 205.3m, 608.2h).
    pub fn shares_target_types(&self) -> bool {
        let ts = |v: &[spell::Target]| {
            v.iter()
                .any(|t| t.filter.shares_creature_type() || t.filter.reads_target_controller())
        };
        ts(&self.targets)
            || self.abilities.iter().any(|a| ts(&a.targets))
            || self.triggers.iter().any(|t| ts(&t.targets))
    }

    /// Whether any filter of this face, or of a permission it gives, reads the graveyard arrival code
    /// (`Program::reads_arrivals`, CR 400.7, 404.1, 500.4), or the face has mayhem or gives it, whose
    /// discard is recorded beside it (CR 702.187b).
    pub fn reads_arrivals(&self) -> bool {
        self.any_filter(Filter::reads_arrived)
            || self.player_rules.iter().any(|r| r.filter.reads_arrived())
            || (self.casting.records.iter())
                .chain(self.statics.iter().filter_map(|s| s.casting.as_ref()))
                .any(gx_prog::casting::Casting::mayhem)
    }

    /// Whether a trigger of this face, its own or one it gives, compares the per-turn count under
    /// `link` on its event's object (`cond::OBJ_TURN_NTH`; CR 603.2).
    pub fn asks_turn_link(&self, link: u16) -> bool {
        self.asks_cond(|c| c.link_id() == Some(link))
    }

    /// Whether a trigger of this face asks for the first time this turn of one of `bits`
    /// ([`spell::first_time`]; CR 603.2).
    pub fn asks_first(&self, bits: u16) -> bool {
        self.asks_cond(|c| c.link_id() == Some(spell::DONE_THIS_TURN) && c.value as u16 & bits != 0)
    }

    /// Whether this face is an Aura that enchants a player (CR 702.5d). A copy of it is served its face,
    /// and no effect gives the ability to another one.
    pub fn enchants_player(&self) -> bool {
        self.mech.enchant & crate::mech::attach::ENCHANT_PLAYER != 0
    }

    /// Whether a routine of this face asks whether an object is equipped, enchanted or modified (CR 700.9),
    /// or a replacement of it for an object's counters, which it may do of one that left
    /// ([`gx_prog::side::WORN_KEPT`]).
    pub fn tests_worn(&self) -> bool {
        let routines = core::iter::once(&self.words)
            .chain(self.abilities.iter().map(|a| &a.words))
            .chain(self.triggers.iter().map(|t| &t.words));
        routines
            .into_iter()
            .any(|w| in_words(w, Filter::reads_worn))
            || (self.repl_filters.iter().chain(&self.created_filters))
                .chain(self.abilities.iter().flat_map(|a| &a.created_filters))
                .chain(self.triggers.iter().flat_map(|t| &t.created_filters))
                .any(Filter::reads_counters)
    }

    /// Whether a cost modifier of this face gives a spell a way to pay ([`gx_prog::side::PAY_GRANT`]).
    pub fn gives_a_way_to_pay(&self) -> bool {
        self.cost_mods.mods.iter().any(|m| m.grant != 0)
    }

    /// Whether a trigger of this face hears an act written only for it ([`gx_prog::side::ACTS_ON`]).
    pub fn hears_acts_on(&self) -> bool {
        use gx_prog::{enter::acts, spell::acts_on};
        (self.triggers.iter()).any(|t| match t.on {
            spell::On::ObjectActs(k) => !matches!(k, acts_on::EVOLVED | acts_on::VISITED),
            spell::On::Acts(k) => {
                use acts::{CLAIMED, COLLECTED_EVIDENCE, FORAGED, OPENED, SEARCHED};
                matches!(
                    k,
                    SEARCHED | COLLECTED_EVIDENCE | FORAGED | OPENED | CLAIMED
                )
            }
            _ => false,
        })
    }

    fn asks_cond(&self, asks: impl Fn(&spell::Cond) -> bool + Copy) -> bool {
        (self.triggers.iter()).any(|t| asks(&t.cond) || t.members.iter().any(asks))
    }

    /// The conditions that say how many modes this face's spell and triggers choose (CR 700.2), and the one
    /// while which the spell can't be countered.
    pub(super) fn mode_conds(&self) -> impl Iterator<Item = &spell::Cond> {
        let triggers = self.triggers.iter().filter_map(|t| t.mode_when.as_ref());
        let shield = self
            .cant_be_countered
            .iter()
            .filter(|c| c.kind != spell::cond::NONE);
        (self.mode_when.iter().chain(triggers).map(|w| &w.cond)).chain(shield)
    }

    /// Whether `reads` holds for a filter of this face: a replacement's, an entry's, a
    /// target's, a trigger's subject or condition, or one encoded in a
    /// routine's constant words.
    pub(super) fn any_filter(&self, reads: impl Fn(&Filter) -> bool + Copy) -> bool {
        let ts = |v: &[spell::Target]| v.iter().any(|t| reads(&t.filter));
        let cond = |c: &spell::Cond| reads(&c.filter);
        let may = |v: &[gx_prog::side::Permit]| {
            v.iter()
                .any(|p| p.spells.iter().any(reads) || cond(&p.cond))
        };
        self.repl_filters.iter().any(reads)
            || may(&self.permits)
            || self.created_filters.iter().any(reads)
            || self.repl_conds.iter().any(|(c, _)| cond(c))
            || self.mode_conds().any(cond)
            || self.enter.tests().any(cond)
            || ts(&self.targets)
            || in_words(&self.words, reads)
            || (self.abilities.iter()).any(|a| {
                may(&a.permits)
                    || ts(&a.targets)
                    || a.created_filters.iter().any(reads)
                    || in_words(&a.words, reads)
            })
            || self.triggers.iter().any(|t| {
                reads(&t.filter)
                    || ts(&t.targets)
                    || may(&t.permits)
                    || cond(&t.cond)
                    || t.members.iter().any(cond)
                    || t.created_filters.iter().any(reads)
                    || t.other.as_ref().is_some_and(reads)
                    || in_words(&t.words, reads)
            })
    }
}

/// Whether a routine's constant `words` hold an encoded filter for which
/// `reads` holds: a filter operand names its first word, not its length, so
/// every offset is tried. A word run that merely decodes as one only turns the
/// record on.
pub(super) fn in_words(words: &[u32], reads: impl Fn(&Filter) -> bool) -> bool {
    (0..words.len()).any(|k| Filter::decode(&words[k..]).is_some_and(|f| reads(&f)))
}

/// Writes that the spell of `row` can't be countered (CR 101.2), or the condition `k` while which it can't (CR 611.3a), one a face:
/// what was paid or noted for the spell, its X, or a count of objects. No other is asked as something would
/// counter it.
pub(super) fn uncounterable(
    row: &mut super::Row,
    k: Option<&gx_ir::flow::Cond>,
    st: &crate::filter::Subtypes,
) -> Result<(), crate::filter::Refusal> {
    use gx_prog::spell::cond::{CAST_X, COUNT, KICKED};
    let Some(k) = k else {
        row.cant_be_countered = Some(spell::Cond::NONE);
        return Ok(());
    };
    let why = || "engine:cant be countered condition".to_owned();
    let c = crate::routine::flow::row::cond_of_ir(k, st)?;
    if row.cant_be_countered.is_some() || ![CAST_X, COUNT, KICKED].contains(&c.kind) {
        return Err(why());
    }
    row.cant_be_countered = Some(c);
    Ok(())
}
