//! `gx-scenario::dsl::words::cr2_status`: the `status` lane's card-table words
//! (suspect, CR 701.60; the Ring tempts you, CR 701.54). `Def::cr2_status`
//! ([`Cr2StatusWords`]) holds what they fill; the engine reads it in
//! `run::engine::program::cr2_status`.

use super::ability::{FilterWords, Owner, filter_words};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// What the `status` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2StatusWords {
    /// `suspect`: the spell suspects its target permanent (CR 701.60a).
    pub suspect: bool,
    /// `unsuspect`: the spell causes its target permanent to no longer be
    /// suspected (CR 701.60a).
    pub unsuspect: bool,
    /// `ring-tempts`: the spell makes the Ring tempt its controller (CR 701.54a).
    pub ring_tempts: bool,
    /// `if-ring-bearer`: gates the def's triggered abilities on the source
    /// being its controller's Ring-bearer (CR 701.54e).
    pub if_ring_bearer: bool,
    /// `while-monarch`: indices into `d.statics.list` of statics gated on some
    /// seat holding the monarch designation (CR 726.5).
    pub monarch_statics: Vec<usize>,
    /// `while-citys-blessing`: indices into `d.statics.list` of statics gated on
    /// the static's controller holding the city's blessing (CR 702.131d).
    pub blessing_statics: Vec<usize>,
    /// `while-untapped`: indices into `d.statics.list` of statics gated on
    /// their source being untapped (CR 611.3a, 110.5).
    pub untapped_statics: Vec<usize>,
    /// `while-attacking`: indices into `d.statics.list` of statics gated on
    /// their source attacking (CR 611.3a, 506.4).
    pub attacking_statics: Vec<usize>,
    /// `while-your-turn`: indices into `d.statics.list` of statics gated on
    /// their controller being the active player (CR 611.3a, 102.1, 500.1).
    pub your_turn_statics: Vec<usize>,
    /// `while-controls-at-least N TYPE`: `(static index, type mask, n)` of
    /// statics gated on their controller controlling at least `n` permanents
    /// of a card type (CR 611.3a).
    pub controls_statics: Vec<(usize, u16, u8)>,
    /// `while-controls-commander`: indices into `d.statics.list` of statics
    /// gated on their controller controlling a commander it owns (CR 611.3a,
    /// 903.3).
    pub commander_statics: Vec<usize>,
    /// `while-life-at-least N`: `(static index, n)` of statics gated on their
    /// controller having at least `n` life (CR 611.3a, 119.1).
    pub life_statics: Vec<(usize, u8)>,
    /// `while-life-over-start N`: `(static index, n)` of statics gated on their
    /// controller having at least `n` more life than their starting life total
    /// (CR 611.3a, 119.1, 103.4).
    pub start_life_statics: Vec<(usize, u8)>,
    /// `while-host-controller-monarch` / `while-host-controller-not-monarch`:
    /// `(static index, is_monarch)` of statics gated on the controller of
    /// their host being (or not being) the monarch (CR 726.2, 611.3a).
    pub host_monarch_statics: Vec<(usize, bool)>,
    /// `while-linked-creature-card N`: `(static index, link)` of statics gated
    /// on some card exiled with their source under link `N` being a creature
    /// card (CR 607.2a, 611.3a).
    pub linked_statics: Vec<(usize, u8)>,
    /// `while-host-colour C`: `(static index, colour bit)` of statics
    /// gated on the object their source is attached to being one of the
    /// colours (CR 611.3a, 303.4, 105.1).
    pub host_colour_statics: Vec<(usize, u8)>,
    /// `while-source-counters N`: `(static index, n)` of statics gated on
    /// their own source having `n` or more counters of any kind (CR 611.3a,
    /// 122.1).
    pub source_counter_statics: Vec<(usize, u8)>,
    /// `while-source-dealt-damage`: indices into `d.statics.list` of statics
    /// gated on their own source having been dealt damage this turn (CR
    /// 611.3a, 120.3).
    pub source_hurt_statics: Vec<usize>,
    /// `while-source-level LO [HI]`: `(static index, lo, hi)` of statics gated
    /// on their own source having `lo..=hi` level counters (`hi` 0: no upper
    /// end), a leveler's band (CR 711.2a, 711.2b).
    pub level_band_statics: Vec<(usize, u8, u8)>,
    /// `ascend`: permanent static ability granting the city's blessing at ten
    /// or more permanents (CR 702.131b).
    pub ascend: bool,
    /// `enters-choose-type`: as it enters, its controller chooses a creature
    /// type (CR 614.1c, 614.12, 205.3m, 607.2).
    pub enters_choose_type: bool,
    /// `enters-choose-colour`: as it enters, its controller chooses a colour
    /// (CR 614.1c, 614.12, 105.1, 607.2).
    pub enters_choose_colour: bool,
    /// `transforms-choose-colour`: as it transforms, its controller chooses a
    /// colour (CR 701.27i, 614.12a, 105.1, 607.2).
    pub transforms_choose_colour: bool,
    /// `enters-choose-word`: as it enters, its controller chooses between two
    /// words with no rules meaning (CR 614.12b, 607.2f).
    pub enters_choose_word: bool,
    /// `enters-choose-player`, `enters-choose-opponent`: as it enters, its controller chooses
    /// a player, or an opponent (CR 614.1c, 614.12, 102.3): `Some(opponent)`.
    pub enters_choose_player: Option<bool>,
    /// `anchored N`: the trigger the word opens (the def's next `triggered`)
    /// is anchored to word `N`, so it functions only while its source chose
    /// that word (CR 607.2m, 614.12b). `(trigger index, word)`.
    pub anchors: Vec<(usize, u8)>,
    /// `if-opponent-more-life`: gates the def's triggered abilities on some
    /// opponent having more life than the controller, tested when the event
    /// occurs (CR 603.4).
    pub opp_more_life: bool,
    /// `if-opponent-more "FILTER"`: the same on some opponent having more
    /// objects passing the filter than the controller.
    pub opp_more: Option<FilterWords>,
    /// `if-highest-mana-value "FILTER"`: the same on the controller
    /// controlling the object with the greatest mana value among those
    /// passing the filter, or one tied for it (CR 202.3).
    pub highest: Option<FilterWords>,
    /// `activate-only-if-life-over-start N`: `(activated ability index, n)`
    /// of abilities that may be activated only while their controller's life
    /// total is at least `n` over their starting total (CR 602.5, 119.1).
    pub life_legs: Vec<(usize, u8)>,
    /// `dungeon-rooms "ARROWS;..."`: the def is a dungeon; room `i` (top down)
    /// has the arrows of group `i`, a mask (bit `j` is room `j + 1`; CR 309.2a).
    pub dungeon: Option<Vec<u16>>,
    /// `venture`: the spell has its controller venture (CR 701.49a).
    pub venture: bool,
    /// `dungeon-named`: the dungeon is begun only by a venture that names it
    /// (CR 701.49d).
    pub dungeon_named: bool,
    /// `venture-named`: the spell's venture names a dungeon (CR 701.49d).
    pub venture_named: bool,
}

fn enters_choose_type(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_type = true;
    Ok(())
}

fn enters_choose_colour(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_colour = true;
    Ok(())
}

fn transforms_choose_colour(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.transforms_choose_colour = true;
    Ok(())
}

fn enters_choose_word(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_word = true;
    Ok(())
}

/// `enters-choose-player` and `enters-choose-opponent` (CR 614.12, 102.3).
fn enters_choose_player(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_player = Some(false);
    Ok(())
}

fn enters_choose_opponent(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_player = Some(true);
    Ok(())
}

/// `anchored N`: the def's next `triggered` ability is preceded by word `N`
/// (CR 607.2m), one of the two the def's entry choice offers (CR 607.2f).
fn anchored(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let n = c.uint("a word index")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(c.line, format!("anchored {n}: at most 255"));
    };
    if n >= gx_core::chosen::WORD_COUNT {
        return crate::dsl::err(c.line, format!("anchored {n}: a two-word choice is 0 or 1"));
    }
    d.cr2_status.anchors.push((d.triggered.len(), n));
    Ok(())
}

fn suspect(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.suspect = true;
    Ok(())
}

fn unsuspect(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.unsuspect = true;
    Ok(())
}

/// `dungeon-rooms "ARROWS;..."`: one group per room, top down, of the room
/// numbers (from 1) its arrows lead to; a bottom room has an empty group.
fn dungeon_rooms(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let text = c.string("a room list such as \"2 3;4;4;\"")?;
    let mut rooms = Vec::new();
    for group in text.split(';') {
        let mut mask = 0u16;
        for n in group.split_whitespace() {
            match n.parse::<u32>() {
                Ok(r @ 1..=16) => mask |= 1 << (r - 1),
                _ => return err(c.line, format!("dungeon-rooms: {n:?} is no room 1 to 16")),
            }
        }
        rooms.push(mask);
    }
    d.types |= gx_view::sba_cand::ty::DUNGEON;
    d.cr2_status.dungeon = Some(rooms);
    Ok(())
}

fn dungeon_named(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.dungeon_named = true;
    Ok(())
}

fn venture_named(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.venture_named = true;
    Ok(())
}

fn venture(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.venture = true;
    Ok(())
}

fn ring_tempts(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.ring_tempts = true;
    Ok(())
}

fn if_ring_bearer(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.if_ring_bearer = true;
    Ok(())
}

fn while_monarch(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-monarch must follow a static word");
    };
    d.cr2_status.monarch_statics.push(idx);
    Ok(())
}

fn while_citys_blessing(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-citys-blessing must follow a static word");
    };
    d.cr2_status.blessing_statics.push(idx);
    Ok(())
}

fn while_untapped(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-untapped must follow a static word");
    };
    d.cr2_status.untapped_statics.push(idx);
    Ok(())
}

fn while_attacking(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-attacking must follow a static word");
    };
    d.cr2_status.attacking_statics.push(idx);
    Ok(())
}

fn while_your_turn(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-your-turn must follow a static word");
    };
    d.cr2_status.your_turn_statics.push(idx);
    Ok(())
}

fn while_controls_at_least(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-controls-at-least must follow a static word");
    };
    let n = c.uint("a count")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(c.line, format!("while-controls-at-least {n}: at most 255"));
    };
    let w = c.word("a card type")?;
    let Some(i) = crate::dsl::TYPES.iter().position(|t| *t == w) else {
        return crate::dsl::err(
            c.line,
            format!("while-controls-at-least: not a card type {w:?}"),
        );
    };
    d.cr2_status.controls_statics.push((idx, 1 << i, n));
    Ok(())
}

fn while_controls_commander(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-controls-commander must follow a static word");
    };
    d.cr2_status.commander_statics.push(idx);
    Ok(())
}

fn while_life_at_least(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-life-at-least must follow a static word");
    };
    let n = c.uint("a life total")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(c.line, format!("while-life-at-least {n}: at most 255"));
    };
    d.cr2_status.life_statics.push((idx, n));
    Ok(())
}

fn while_life_over_start(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-life-over-start must follow a static word");
    };
    let n = c.uint("a life total")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(c.line, format!("while-life-over-start {n}: at most 255"));
    };
    d.cr2_status.start_life_statics.push((idx, n));
    Ok(())
}

fn while_linked_creature_card(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(
            c.line,
            "while-linked-creature-card must follow a static word",
        );
    };
    let n = c.uint("a link number")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(
            c.line,
            format!("while-linked-creature-card {n}: at most 255"),
        );
    };
    d.cr2_status.linked_statics.push((idx, n));
    Ok(())
}

fn while_host_colour(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-host-colour must follow a static word");
    };
    let line = c.line;
    let bits = super::face::colour_words(c, "while-host-colour")?;
    if bits.count_ones() != 1 {
        return crate::dsl::err(line, "while-host-colour: exactly one of W U B R G");
    }
    d.cr2_status.host_colour_statics.push((idx, bits));
    Ok(())
}

fn while_source_counters(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-source-counters must follow a static word");
    };
    let n = c.uint("a counter count")?;
    let Ok(n) = u8::try_from(n) else {
        return crate::dsl::err(c.line, format!("while-source-counters {n}: at most 127"));
    };
    d.cr2_status.source_counter_statics.push((idx, n));
    Ok(())
}

fn while_source_dealt_damage(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(
            c.line,
            "while-source-dealt-damage must follow a static word",
        );
    };
    d.cr2_status.source_hurt_statics.push(idx);
    Ok(())
}

fn while_source_level(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-source-level must follow a static word");
    };
    let lo = c.uint("a least level")?;
    let hi = match c.peek_word().map(str::parse::<u32>) {
        Some(Ok(_)) => c.uint("a greatest level")?,
        _ => 0,
    };
    match (u8::try_from(lo), u8::try_from(hi)) {
        (Ok(lo), Ok(hi)) if lo >= 1 && (hi == 0 || hi >= lo) && hi < 127 => {
            d.cr2_status.level_band_statics.push((idx, lo, hi));
            Ok(())
        }
        _ => crate::dsl::err(c.line, "while-source-level LO [HI]: 1 <= LO <= HI < 127"),
    }
}

fn while_host_monarch(c: &mut Cur<'_>, d: &mut Def, is: bool) -> Result<(), Problem> {
    let Some(idx) = d.statics.list.len().checked_sub(1) else {
        return crate::dsl::err(c.line, "while-host-controller-* must follow a static word");
    };
    d.cr2_status.host_monarch_statics.push((idx, is));
    Ok(())
}

fn while_host_controller_monarch(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    while_host_monarch(c, d, true)
}

fn while_host_controller_not_monarch(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    while_host_monarch(c, d, false)
}

fn if_opponent_more_life(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.opp_more_life = true;
    Ok(())
}

fn if_opponent_more(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let f = filter_words(c.line, &c.string("a filter")?)?;
    d.cr2_status.opp_more = Some(f);
    Ok(())
}

fn if_highest_mana_value(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let f = filter_words(c.line, &c.string("a filter")?)?;
    d.cr2_status.highest = Some(f);
    Ok(())
}

/// `activate-only-if-life-over-start N` after an activated ability.
fn activate_only_if_life_over_start(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = u8::try_from(c.uint("a life margin")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "activate-only-if-life-over-start: a margin of 1 to 255".into(),
        })?;
    let Owner::Activated(i) = d.last else {
        return err(
            line,
            "activate-only-if-life-over-start follows an activated ability",
        );
    };
    d.cr2_status.life_legs.push((i, n));
    Ok(())
}

fn ascend(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.ascend = true;
    Ok(())
}

/// The `status` lane's card-table words.
pub const WORDS: &[Word] = &[
    Word {
        name: "enters-choose-type",
        parse: enters_choose_type,
        help: "enters-choose-type: as it enters, its controller chooses a creature type (CR 614.1c, 614.12, 205.3m)",
    },
    Word {
        name: "enters-choose-colour",
        parse: enters_choose_colour,
        help: "enters-choose-colour: as it enters, its controller chooses a colour (CR 614.1c, 614.12, 105.1)",
    },
    Word {
        name: "transforms-choose-colour",
        parse: transforms_choose_colour,
        help: "transforms-choose-colour: as it transforms, its controller chooses a colour (CR 701.27i, 614.12a, 105.1)",
    },
    Word {
        name: "enters-choose-word",
        parse: enters_choose_word,
        help: "enters-choose-word: as it enters, its controller chooses between two words with no rules meaning (CR 614.12b, 607.2f)",
    },
    Word {
        name: "enters-choose-player",
        parse: enters_choose_player,
        help: "enters-choose-player: as it enters, its controller chooses a player (CR 614.1c, 614.12, 607.2)",
    },
    Word {
        name: "enters-choose-opponent",
        parse: enters_choose_opponent,
        help: "enters-choose-opponent: as it enters, its controller chooses an opponent (CR 614.1c, 614.12, 102.3)",
    },
    Word {
        name: "anchored",
        parse: anchored,
        help: "anchored N: the def's next triggered ability is preceded by word N, so it functions only while its source chose that word (CR 607.2m, 614.12b)",
    },
    Word {
        name: "suspect",
        parse: suspect,
        help: "suspect: the spell suspects its target creature until it leaves (CR 701.60a)",
    },
    Word {
        name: "unsuspect",
        parse: unsuspect,
        help: "unsuspect: the spell causes its target permanent to no longer be suspected (CR 701.60a)",
    },
    Word {
        name: "dungeon-rooms",
        parse: dungeon_rooms,
        help: "dungeon-rooms \"ARROWS;...\": the def is a dungeon, one group of room numbers per room, top down (CR 309.2a)",
    },
    Word {
        name: "dungeon-named",
        parse: dungeon_named,
        help: "dungeon-named: the dungeon is begun only by a venture that names it (CR 701.49d)",
    },
    Word {
        name: "venture-named",
        parse: venture_named,
        help: "venture-named: the spell's controller ventures into a dungeon named by its quality (CR 701.49d)",
    },
    Word {
        name: "venture",
        parse: venture,
        help: "venture: the spell's controller ventures into the dungeon (CR 701.49a)",
    },
    Word {
        name: "ring-tempts",
        parse: ring_tempts,
        help: "ring-tempts: the Ring tempts the spell's controller (CR 701.54a)",
    },
    Word {
        name: "if-ring-bearer",
        parse: if_ring_bearer,
        help: "if-ring-bearer: gates the def's triggered abilities on the source being your Ring-bearer (CR 701.54e)",
    },
    Word {
        name: "while-monarch",
        parse: while_monarch,
        help: "while-monarch: gates the preceding static ability on some player being the monarch (CR 726.5)",
    },
    Word {
        name: "while-citys-blessing",
        parse: while_citys_blessing,
        help: "while-citys-blessing: gates the preceding static ability on its controller having the city's blessing (CR 702.131d)",
    },
    Word {
        name: "while-untapped",
        parse: while_untapped,
        help: "while-untapped: gates the preceding static ability on its source being untapped (CR 611.3a)",
    },
    Word {
        name: "while-attacking",
        parse: while_attacking,
        help: "while-attacking: gates the preceding static ability on its source attacking (CR 611.3a, 506.4)",
    },
    Word {
        name: "while-your-turn",
        parse: while_your_turn,
        help: "while-your-turn: gates the preceding static ability on its controller being the active player (CR 611.3a, 102.1, 500.1)",
    },
    Word {
        name: "while-controls-at-least",
        parse: while_controls_at_least,
        help: "while-controls-at-least N TYPE: gates the preceding static ability on its controller controlling N or more permanents of card type TYPE (CR 611.3a)",
    },
    Word {
        name: "while-controls-commander",
        parse: while_controls_commander,
        help: "while-controls-commander: gates the preceding static ability on its controller controlling a commander it owns (CR 611.3a, 903.3)",
    },
    Word {
        name: "while-life-at-least",
        parse: while_life_at_least,
        help: "while-life-at-least N: gates the preceding static ability on its controller having N or more life (CR 611.3a, 119.1)",
    },
    Word {
        name: "while-life-over-start",
        parse: while_life_over_start,
        help: "while-life-over-start N: gates the preceding static ability on its controller having N more life than their starting life total (CR 611.3a, 119.1, 103.4)",
    },
    Word {
        name: "while-linked-creature-card",
        parse: while_linked_creature_card,
        help: "while-linked-creature-card N: gates the preceding static ability on some card exiled with its source under link N being a creature card (CR 607.2a, 611.3a)",
    },
    Word {
        name: "while-host-controller-monarch",
        parse: while_host_controller_monarch,
        help: "while-host-controller-monarch: gates the preceding static ability on the controller of its host being the monarch (CR 726.2, 611.3a)",
    },
    Word {
        name: "while-host-controller-not-monarch",
        parse: while_host_controller_not_monarch,
        help: "while-host-controller-not-monarch: gates the preceding static ability on the controller of its host not being the monarch (CR 726.2, 611.3a)",
    },
    Word {
        name: "while-source-counters",
        parse: while_source_counters,
        help: "while-source-counters N: gates the preceding static ability on its own source having N or more counters of any kind (CR 611.3a, 122.1)",
    },
    Word {
        name: "while-source-dealt-damage",
        parse: while_source_dealt_damage,
        help: "while-source-dealt-damage: gates the preceding static ability on its own source having been dealt damage this turn (CR 611.3a, 120.3)",
    },
    Word {
        name: "while-source-level",
        parse: while_source_level,
        help: "while-source-level LO [HI]: gates the preceding static ability on its own source having LO to HI level counters, or LO or more without HI (CR 711.2a, 711.2b)",
    },
    Word {
        name: "while-host-colour",
        parse: while_host_colour,
        help: "while-host-colour C: gates the preceding static ability on the object its source is attached to being colour C (CR 611.3a, 303.4, 105.1)",
    },
    Word {
        name: "if-opponent-more-life",
        parse: if_opponent_more_life,
        help: "if-opponent-more-life: gates the def's triggered abilities on some opponent having more life than you, when the event occurs (CR 603.4)",
    },
    Word {
        name: "if-opponent-more",
        parse: if_opponent_more,
        help: "if-opponent-more \"FILTER\": gates the def's triggered abilities on some opponent having more objects passing the filter than you (CR 603.4)",
    },
    Word {
        name: "if-highest-mana-value",
        parse: if_highest_mana_value,
        help: "if-highest-mana-value \"FILTER\": gates the def's triggered abilities on you controlling an object with the greatest mana value among those passing the filter, ties included (CR 603.4, 202.3)",
    },
    Word {
        name: "activate-only-if-life-over-start",
        parse: activate_only_if_life_over_start,
        help: "activate-only-if-life-over-start N: the last activated ability may be activated only while your life total is at least N over your starting life total (CR 602.5, 119.1)",
    },
    Word {
        name: "ascend",
        parse: ascend,
        help: "ascend: permanent static ability granting the city's blessing at ten permanents (CR 702.131b)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `status` lane adds; the
/// engine maps each in `run::engine::program::cr2_status::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[
    "ring-tempts",
    "commits-crime",
    "faces-dilemma",
    "expend-4",
    "expend-8",
    "scries",
    "surveils",
    "explores",
    "amasses",
    "taps",
    "room",
];

/// The `status` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let w = &d.cr2_status;
    let words = usize::from(w.opp_more_life)
        + usize::from(w.opp_more.is_some())
        + usize::from(w.highest.is_some());
    if words > 1 {
        return err(
            line,
            "one of if-opponent-more-life, if-opponent-more, if-highest-mana-value",
        );
    }
    if words == 1 && d.triggered.is_empty() {
        return err(
            line,
            "an `if-` condition on opponents needs a triggered ability (CR 603.4)",
        );
    }
    Ok(())
}
