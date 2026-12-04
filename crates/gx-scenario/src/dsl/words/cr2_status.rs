//! `gx-scenario::dsl::words::cr2_status`: the `status` lane's card-table words
//! (suspect, CR 701.60; the Ring tempts you, CR 701.54). `Def::cr2_status`
//! ([`Cr2StatusWords`]) holds what they fill; the engine reads it in
//! `run::engine::program::cr2_status`.

use super::{Def, Problem, Word};
use crate::dsl::Cur;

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
    /// `ascend`: permanent static ability granting the city's blessing at ten
    /// or more permanents (CR 702.131b).
    pub ascend: bool,
    /// `enters-choose-type`: as it enters, its controller chooses a creature
    /// type (CR 614.1c, 614.12, 205.3m, 607.2).
    pub enters_choose_type: bool,
    /// `enters-choose-colour`: as it enters, its controller chooses a colour
    /// (CR 614.1c, 614.12, 105.1, 607.2).
    pub enters_choose_colour: bool,
    /// `enters-choose-word`: as it enters, its controller chooses between two
    /// words with no rules meaning (CR 614.12b, 607.2f).
    pub enters_choose_word: bool,
    /// `anchored N`: the trigger the word opens (the def's next `triggered`)
    /// is anchored to word `N`, so it functions only while its source chose
    /// that word (CR 607.2m, 614.12b). `(trigger index, word)`.
    pub anchors: Vec<(usize, u8)>,
}

fn enters_choose_type(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_type = true;
    Ok(())
}

fn enters_choose_colour(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_colour = true;
    Ok(())
}

fn enters_choose_word(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.cr2_status.enters_choose_word = true;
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
        name: "enters-choose-word",
        parse: enters_choose_word,
        help: "enters-choose-word: as it enters, its controller chooses between two words with no rules meaning (CR 614.12b, 607.2f)",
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
        name: "ascend",
        parse: ascend,
        help: "ascend: permanent static ability granting the city's blessing at ten permanents (CR 702.131b)",
    },
];

/// Trigger event words (`triggered WORD ...`) the `status` lane adds; the
/// engine maps each in `run::engine::program::cr2_status::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["ring-tempts", "taps"];

/// The `status` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
