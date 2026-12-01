//! Hand-built definitions keyed by card id: the stand-in for a source's
//! abilities until `chars` and the program carry them (the layer agent).
//! Card ids from [`stub::FIRST`] up are reserved for these.

use super::{ReplDef, class, filter, flags, qual, routine};
use gx_state::event::EventKind as K;
use gx_state::zone::ZoneClass;

/// The first reserved stub card id.
pub const FIRST: u16 = 0xFF00;
/// "If you would draw a card, draw two instead."
pub const DRAW_TWO: u16 = 0xFF00;
/// "If you would draw a card, gain 1 life instead."
pub const DRAW_TO_LIFE: u16 = 0xFF01;
/// "If a creature would die, exile it instead."
pub const DIE_TO_EXILE: u16 = 0xFF02;
/// "Prevent all damage that would be dealt to this creature."
pub const PREVENT_SELF: u16 = 0xFF03;
/// "If counters would be put on a permanent you control, twice that many."
pub const DOUBLE_COUNTERS: u16 = 0xFF04;
/// "Your opponents can't gain life."
pub const OPPONENTS_CANT_GAIN: u16 = 0xFF05;
/// "If you would gain life, gain that much plus 1."
pub const GAIN_PLUS_ONE: u16 = 0xFF06;
/// "Skip your untap step" (a `StepBegin` skip, CR 614.10).
pub const SKIP_STEP: u16 = 0xFF07;
/// "If you would draw a card, you may draw two instead" (optional).
pub const MAY_DRAW_TWO: u16 = 0xFF08;
/// "Prevent all damage sources your opponents control would deal to
/// creatures you control" (a source filter, CR 615.1).
pub const PREVENT_FROM_OPPONENTS: u16 = 0xFF09;
/// "If a creature would be destroyed, exile it instead" (a qualifier
/// row: cause `Destroy`).
pub const DESTROY_TO_EXILE: u16 = 0xFF0A;
/// "If a source would deal damage to this permanent, it deals double
/// that damage instead" and "prevent 1 of any damage that would be dealt
/// to this permanent": two damage entries on one recipient, so its
/// controller orders them (CR 616.1e, 615).
pub const DOUBLE_PREVENT_ONE: u16 = 0xFF0B;
/// "If this permanent would be destroyed, exile it instead" (affected
/// SELF, qualifier cause `Destroy`; CR 614.1a).
pub const DESTROY_SELF_TO_EXILE: u16 = 0xFF0C;
/// "Skip each of your steps; gain 1 life instead" (an instead routine on
/// `StepBegin`, CR 614.10b: the step does not happen).
pub const SKIP_STEP_GAIN: u16 = 0xFF0D;
/// "If damage would be removed from a permanent you control, you may
/// leave it marked instead" (an optional drop on `ClearDamage`: the
/// cleanup batch that holds it waits on a choice, CR 616.1, 514.2).
pub const MAY_KEEP_DAMAGE: u16 = 0xFF0E;
/// "If a permanent would enter the battlefield, you may have it enter the
/// battlefield instead" (optional; a batch holding an entering object
/// waits on it, CR 614.1a, 616.1). It redirects the move to the
/// battlefield's top: applied or declined, the object enters (a token
/// creation keeps its move as staged).
pub const MAY_ENTER: u16 = 0xFF0F;
/// "If a permanent would enter the battlefield, you may exile it
/// instead" (optional, CR 614.1a, 616.1): an entering card or spell goes
/// to exile (an Aura's `Attach` is then dropped, CR 303.4f); a token
/// creation is dropped, so no token is made (it would cease to exist in
/// exile, CR 704.5d). Test card set and scenarios.
pub const MAY_EXILE_ENTERING: u16 = 0xFF12;
/// "Players can't lose the game" (a `SeatLeaves` drop, CR 104.3, 704.3;
/// test card set only).
pub const NOBODY_LOSES: u16 = 0xFF10;
/// "If this permanent would be destroyed, it isn't" (a `ZoneMove` drop
/// with qualifier cause `Destroy`, affected SELF; test card set only).
pub const NOT_DESTROYED: u16 = 0xFF11;
/// "Your opponents can't lose life" (a `LoseLife` drop, CR 119.8; test
/// card set only).
pub const OPPONENTS_CANT_LOSE: u16 = 0xFF14;

/// "Permanents can't transform" (a `SetFace` drop, class "can't", CR 701.27,
/// 701.28g; test card set only: it drops every face change).
pub const CANT_TRANSFORM: u16 = 0xFF15;

/// "Permanents can't enter the battlefield" (a `ZoneMove` `CANT` drop on
/// `ZoneClass::Enter`, CR 111.5, 614.17c; test card set and scenarios).
pub const CANT_ENTER: u16 = 0xFF16;

/// "If a creature would die, return it to its owner's hand instead"
/// (test card set only).
pub const DIE_TO_HAND: u16 = 0xFF13;

const fn def(kind: K, routine: u16, affected: u16) -> ReplDef {
    ReplDef {
        kind,
        zq: 0,
        qualifier: 0,
        class: class::OTHER,
        flags: 0,
        routine,
        affected,
        source: filter::ANY,
    }
}

const DRAW_TWO_DEFS: [ReplDef; 1] = [def(K::Draw, routine::code(routine::REPEAT, 2), filter::YOU)];
const DRAW_TO_LIFE_DEFS: [ReplDef; 1] = [def(
    K::Draw,
    routine::code(routine::GAIN_INSTEAD, 1),
    filter::YOU,
)];
const DIE_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
    zq: 1 << ZoneClass::Die as u16,
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 5),
        filter::ANY,
    )
}];
const DIE_TO_HAND_DEFS: [ReplDef; 1] = [ReplDef {
    routine: routine::code(routine::REDIRECT, 1),
    ..DIE_TO_EXILE_DEFS[0]
}];
const PREVENT_SELF_DEFS: [ReplDef; 1] = [ReplDef {
    flags: flags::PREVENTION,
    ..def(
        super::DAMAGE_KIND,
        routine::code(routine::PREVENT, routine::ALL),
        filter::SELF,
    )
}];
const DOUBLE_COUNTERS_DEFS: [ReplDef; 1] = [def(
    K::AddCounters,
    routine::code(routine::MULTIPLY, 2),
    filter::YOU,
)];
const OPPONENTS_CANT_GAIN_DEFS: [ReplDef; 1] = [ReplDef {
    class: class::CANT,
    ..def(
        K::GainLife,
        routine::code(routine::DROP, 0),
        filter::OPPONENT,
    )
}];
const OPPONENTS_CANT_LOSE_DEFS: [ReplDef; 1] = [ReplDef {
    class: class::CANT,
    ..def(
        K::LoseLife,
        routine::code(routine::DROP, 0),
        filter::OPPONENT,
    )
}];
const GAIN_PLUS_ONE_DEFS: [ReplDef; 1] = [def(
    K::GainLife,
    routine::code(routine::ADD, 1),
    filter::YOU,
)];
const SKIP_STEP_DEFS: [ReplDef; 1] = [def(
    K::StepBegin,
    routine::code(routine::DROP, 0),
    filter::YOU,
)];
const SKIP_STEP_GAIN_DEFS: [ReplDef; 1] = [def(
    K::StepBegin,
    routine::code(routine::GAIN_INSTEAD, 1),
    filter::YOU,
)];

const MAY_KEEP_DAMAGE_DEFS: [ReplDef; 1] = [ReplDef {
    flags: flags::OPTIONAL,
    ..def(K::ClearDamage, routine::code(routine::DROP, 0), filter::YOU)
}];

const MAY_ENTER_DEFS: [ReplDef; 1] = [ReplDef {
    zq: 1 << ZoneClass::Enter as u16,
    flags: flags::OPTIONAL,
    // Exec zone code 2: the battlefield.
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 2),
        filter::ANY,
    )
}];

const MAY_EXILE_ENTERING_DEFS: [ReplDef; 2] = [
    ReplDef {
        qualifier: qual::NOT_CREATED,
        routine: routine::code(routine::REDIRECT, 5),
        ..MAY_ENTER_DEFS[0]
    },
    ReplDef {
        qualifier: qual::CREATED,
        routine: routine::code(routine::DROP, 0),
        ..MAY_ENTER_DEFS[0]
    },
];

const CANT_ENTER_DEFS: [ReplDef; 1] = [ReplDef {
    zq: 1 << ZoneClass::Enter as u16,
    class: class::CANT,
    ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
}];

const CANT_TRANSFORM_DEFS: [ReplDef; 1] = [ReplDef {
    class: class::CANT,
    ..def(K::SetFace, routine::code(routine::DROP, 0), filter::ANY)
}];

const NOBODY_LOSES_DEFS: [ReplDef; 1] = [ReplDef {
    class: class::CANT,
    ..def(K::SeatLeaves, routine::code(routine::DROP, 0), filter::ANY)
}];

const MAY_DRAW_TWO_DEFS: [ReplDef; 1] = [ReplDef {
    flags: flags::OPTIONAL,
    ..DRAW_TWO_DEFS[0]
}];
const PREVENT_FROM_OPPONENTS_DEFS: [ReplDef; 1] = [ReplDef {
    flags: flags::PREVENTION,
    source: filter::OPPONENT,
    ..def(
        super::DAMAGE_KIND,
        routine::code(routine::PREVENT, routine::ALL),
        filter::YOU,
    )
}];
const DESTROY_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
    qualifier: qual::DESTROYED,
    ..DIE_TO_EXILE_DEFS[0]
}];

const DESTROY_SELF_TO_EXILE_DEFS: [ReplDef; 1] = [ReplDef {
    affected: filter::SELF,
    ..DESTROY_TO_EXILE_DEFS[0]
}];
const NOT_DESTROYED_DEFS: [ReplDef; 1] = [ReplDef {
    class: class::CANT,
    routine: routine::code(routine::DROP, 0),
    ..DESTROY_SELF_TO_EXILE_DEFS[0]
}];

const DOUBLE_PREVENT_ONE_DEFS: [ReplDef; 2] = [
    def(
        super::DAMAGE_KIND,
        routine::code(routine::MULTIPLY, 2),
        filter::SELF,
    ),
    ReplDef {
        flags: flags::PREVENTION,
        ..def(
            super::DAMAGE_KIND,
            routine::code(routine::PREVENT, 1),
            filter::SELF,
        )
    },
];

/// The stub card a scenario names (`"Stub Draw Two"` and so on), if any.
pub fn by_name(name: &str) -> Option<u16> {
    Some(match name {
        "Stub Draw Two" => DRAW_TWO,
        "Stub Draw To Life" => DRAW_TO_LIFE,
        "Stub Die To Exile" => DIE_TO_EXILE,
        "Stub Prevent Self" => PREVENT_SELF,
        "Stub Double Counters" => DOUBLE_COUNTERS,
        "Stub Opponents Cant Gain" => OPPONENTS_CANT_GAIN,
        "Stub Opponents Cant Lose" => OPPONENTS_CANT_LOSE,
        "Stub Gain Plus One" => GAIN_PLUS_ONE,
        "Stub Skip Step" => SKIP_STEP,
        "Stub May Draw Two" => MAY_DRAW_TWO,
        "Stub Prevent From Opponents" => PREVENT_FROM_OPPONENTS,
        "Stub Destroy To Exile" => DESTROY_TO_EXILE,
        "Stub Double Prevent One" => DOUBLE_PREVENT_ONE,
        "Stub Destroy Self To Exile" => DESTROY_SELF_TO_EXILE,
        "Stub Skip Step Gain" => SKIP_STEP_GAIN,
        "Stub May Keep Damage" => MAY_KEEP_DAMAGE,
        "Stub May Enter" => MAY_ENTER,
        "Stub May Exile Entering" => MAY_EXILE_ENTERING,
        "Stub Die To Hand" => DIE_TO_HAND,
        "Stub Cant Transform" => CANT_TRANSFORM,
        "Stub Cant Enter" => CANT_ENTER,
        // Triggered-ability stubs (08) share the scenario name table.
        _ => return crate::trig_index::stub::by_name(name),
    })
}

/// The replacement definitions of card `card` (none for a real card yet).
pub fn defs(card: u16) -> &'static [ReplDef] {
    match card {
        DRAW_TWO => &DRAW_TWO_DEFS,
        DRAW_TO_LIFE => &DRAW_TO_LIFE_DEFS,
        DIE_TO_EXILE => &DIE_TO_EXILE_DEFS,
        PREVENT_SELF => &PREVENT_SELF_DEFS,
        DOUBLE_COUNTERS => &DOUBLE_COUNTERS_DEFS,
        OPPONENTS_CANT_GAIN => &OPPONENTS_CANT_GAIN_DEFS,
        OPPONENTS_CANT_LOSE => &OPPONENTS_CANT_LOSE_DEFS,
        GAIN_PLUS_ONE => &GAIN_PLUS_ONE_DEFS,
        SKIP_STEP => &SKIP_STEP_DEFS,
        MAY_DRAW_TWO => &MAY_DRAW_TWO_DEFS,
        PREVENT_FROM_OPPONENTS => &PREVENT_FROM_OPPONENTS_DEFS,
        DESTROY_TO_EXILE => &DESTROY_TO_EXILE_DEFS,
        DOUBLE_PREVENT_ONE => &DOUBLE_PREVENT_ONE_DEFS,
        DESTROY_SELF_TO_EXILE => &DESTROY_SELF_TO_EXILE_DEFS,
        SKIP_STEP_GAIN => &SKIP_STEP_GAIN_DEFS,
        MAY_KEEP_DAMAGE => &MAY_KEEP_DAMAGE_DEFS,
        MAY_ENTER => &MAY_ENTER_DEFS,
        NOBODY_LOSES => &NOBODY_LOSES_DEFS,
        NOT_DESTROYED => &NOT_DESTROYED_DEFS,
        MAY_EXILE_ENTERING => &MAY_EXILE_ENTERING_DEFS,
        DIE_TO_HAND => &DIE_TO_HAND_DEFS,
        CANT_TRANSFORM => &CANT_TRANSFORM_DEFS,
        CANT_ENTER => &CANT_ENTER_DEFS,
        _ => &[],
    }
}
