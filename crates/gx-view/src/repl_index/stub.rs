//! Hand-built replacement definitions keyed by reserved card id: the stand-in
//! for a source's replacement abilities until `chars` and the program carry
//! them (07 "Data").
//!
//! # Stub card id blocks (`0xF000..=0xFFFE`; `0xFFFF` is `NIL`)
//!
//! Replacement stubs (`repl_index::stub`) and triggered stubs
//! (`trig_index::stub`) share one `u16` card-id namespace. Each CR section
//! owns a 256-id block split in half so parallel lanes and the two stub tables
//! never collide:
//!
//! - Low half (`0xFs00..=0xFs7F`): replacement stubs (`repl_index::stub`)
//! - High half (`0xFs80..=0xFsFF`): triggered stubs (`trig_index::stub`)
//!
//! | Block | Owner | Replacement ids | Triggered ids |
//! |---|---|---|---|
//! | `0xF000..=0xF0FF` | core / non-CR test stubs | `0xF000..=0xF07F` | `0xF080..=0xF0FF` |
//! | `0xF100..=0xF1FF` | CR section 1xx | `0xF100..=0xF17F` | `0xF180..=0xF1FF` |
//! | `0xF200..=0xF2FF` | CR section 2xx | `0xF200..=0xF27F` | `0xF280..=0xF2FF` |
//! | `0xF300..=0xF3FF` | CR section 3xx | `0xF300..=0xF37F` | `0xF380..=0xF3FF` |
//! | `0xF400..=0xF4FF` | CR section 4xx | `0xF400..=0xF47F` | `0xF480..=0xF4FF` |
//! | `0xF500..=0xF5FF` | CR section 5xx | `0xF500..=0xF57F` | `0xF580..=0xF5FF` |
//! | `0xF600..=0xF6FF` | CR section 6xx | `0xF600..=0xF67F` | `0xF680..=0xF6FF` |
//! | `0xF700..=0xF7FF` | CR section 7xx | `0xF700..=0xF77F` | `0xF780..=0xF7FF` |
//! | `0xF800..=0xF8FF` | CR section 8xx | `0xF800..=0xF87F` | `0xF880..=0xF8FF` |
//! | `0xF900..=0xF9FF` | CR section 9xx | `0xF900..=0xF97F` | `0xF980..=0xF9FF` |
//! | `0xFA00..=0xFDFF` | reserved for future lanes | `..0x7F` | `0x80..` |
//! | `0xFE00..=0xFEFF` | legacy triggered stubs (frozen) | — | `0xFE00..=0xFE07` |
//! | `0xFF00..=0xFFFE` | legacy replacement stubs (frozen) | `0xFF00..=0xFF16` | — |
//!
//! Add new replacement stubs as one entry in `stubs!` below, picking the next
//! unused id from your CR section's `0xFs00..=0xFs7F` block. Existing stubs in
//! `0xFF00..=0xFF16` keep their ids.

use super::{ReplDef, class, filter, flags, qual, routine};
use gx_state::event::EventKind as K;
use gx_state::zone::ZoneClass;

/// The first reserved stub card id (`0xF000..=0xFFFE`; `0xFFFF` is `NIL`).
pub const FIRST: u16 = 0xF000;

/// The last reserved stub card id (`0xFFFF` is `NIL`).
pub const LAST: u16 = 0xFFFE;

/// One row of the replacement stub table (for introspection and tests).
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// Reserved stub card id.
    pub id: u16,
    /// Scenario name (`"Stub ..."`).
    pub name: &'static str,
    /// Replacement definitions carried by this stub card.
    pub defs: &'static [ReplDef],
}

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

const DIE_TO_EXILE_DEF: ReplDef = ReplDef {
    zq: 1 << ZoneClass::Die as u16,
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 5),
        filter::ANY,
    )
};

/// A mandatory redirect of an entering permanent to its owner's graveyard
/// (exec zone code 3), in the other class: the base of the entering-class stubs.
const ENTER_REDIRECT_DEF: ReplDef = ReplDef {
    zq: 1 << ZoneClass::Enter as u16,
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 3),
        filter::ANY,
    )
};

const MAY_ENTER_DEF: ReplDef = ReplDef {
    zq: 1 << ZoneClass::Enter as u16,
    flags: flags::OPTIONAL,
    // Exec zone code 2: the battlefield.
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 2),
        filter::ANY,
    )
};

const MAY_EXILE_LEAVING_DEF: ReplDef = ReplDef {
    zq: 1 << ZoneClass::LeaveHand as u16 | 1 << ZoneClass::LeaveOther as u16,
    flags: flags::OPTIONAL,
    // Exec zone code 5: exile.
    ..def(
        K::ZoneMove,
        routine::code(routine::REDIRECT, 5),
        filter::SELF,
    )
};

/// Generates the stub constants, [`ALL`], [`by_name`] and [`defs`] from one
/// table so adding a stub is a single entry and names/ids/defs stay in step.
macro_rules! stubs {
    (
        $(
            $(#[$doc:meta])*
            $ident:ident = $id:expr, $name:literal => [$($def:expr),+ $(,)?];
        )*
    ) => {
        $(
            $(#[$doc])*
            pub const $ident: u16 = $id;
        )*

        /// Every replacement stub entry, in declaration order.
        pub const ALL: &[Entry] = &[
            $(
                Entry {
                    id: $ident,
                    name: $name,
                    defs: &[$($def),+],
                },
            )*
        ];

        /// The stub card a scenario names (`"Stub Draw Two"` and so on), if any.
        pub fn by_name(name: &str) -> Option<u16> {
            Some(match name {
                $($name => $ident,)*
                // Triggered-ability stubs (08) share the scenario name table.
                _ => return crate::trig_index::stub::by_name(name),
            })
        }

        /// The replacement definitions of card `card` (none for a real card yet).
        /// Real cards (`< FIRST`) return empty in one compare without touching
        /// the stub match table, regardless of which CR stub blocks are populated.
        #[inline]
        pub fn defs(card: u16) -> &'static [ReplDef] {
            if card < FIRST {
                return &[];
            }
            defs_stub(card)
        }

        #[cold]
        #[inline(never)]
        fn defs_stub(card: u16) -> &'static [ReplDef] {
            $(const _: () = assert!($id >= FIRST);)*
            match card {
                $($ident => const { &[$($def),+] },)*
                _ => &[],
            }
        }
    };
}

stubs! {
    /// "If you would draw a card, draw two instead."
    DRAW_TWO = 0xFF00, "Stub Draw Two" => [
        def(K::Draw, routine::code(routine::REPEAT, 2), filter::YOU),
    ];
    /// "If you would draw a card, gain 1 life instead."
    DRAW_TO_LIFE = 0xFF01, "Stub Draw To Life" => [
        def(K::Draw, routine::code(routine::GAIN_INSTEAD, 1), filter::YOU),
    ];
    /// "If a creature would die, exile it instead."
    DIE_TO_EXILE = 0xFF02, "Stub Die To Exile" => [DIE_TO_EXILE_DEF];
    /// "Prevent all damage that would be dealt to this creature."
    PREVENT_SELF = 0xFF03, "Stub Prevent Self" => [ReplDef {
        flags: flags::PREVENTION,
        ..def(
            super::DAMAGE_KIND,
            routine::code(routine::PREVENT, routine::ALL),
            filter::SELF,
        )
    }];
    /// "If counters would be put on a permanent you control, twice that many."
    DOUBLE_COUNTERS = 0xFF04, "Stub Double Counters" => [
        def(K::AddCounters, routine::code(routine::MULTIPLY, 2), filter::YOU),
    ];
    /// "Your opponents can't gain life."
    OPPONENTS_CANT_GAIN = 0xFF05, "Stub Opponents Cant Gain" => [ReplDef {
        class: class::CANT,
        ..def(
            K::GainLife,
            routine::code(routine::DROP, 0),
            filter::OPPONENT,
        )
    }];
    /// "If you would gain life, gain that much plus 1."
    GAIN_PLUS_ONE = 0xFF06, "Stub Gain Plus One" => [
        def(K::GainLife, routine::code(routine::ADD, 1), filter::YOU),
    ];
    /// "Skip your untap step" (a `StepBegin` skip, CR 614.10).
    SKIP_STEP = 0xFF07, "Stub Skip Step" => [
        def(K::StepBegin, routine::code(routine::DROP, 0), filter::YOU),
    ];
    /// "If you would draw a card, you may draw two instead" (optional).
    MAY_DRAW_TWO = 0xFF08, "Stub May Draw Two" => [ReplDef {
        flags: flags::OPTIONAL,
        ..def(K::Draw, routine::code(routine::REPEAT, 2), filter::YOU)
    }];
    /// "Prevent all damage sources your opponents control would deal to
    /// creatures you control" (a source filter, CR 615.1).
    PREVENT_FROM_OPPONENTS = 0xFF09, "Stub Prevent From Opponents" => [ReplDef {
        flags: flags::PREVENTION,
        source: filter::OPPONENT,
        ..def(
            super::DAMAGE_KIND,
            routine::code(routine::PREVENT, routine::ALL),
            filter::YOUR_OBJECT,
        )
    }];
    /// "If a creature would be destroyed, exile it instead" (a qualifier
    /// row: cause `Destroy`).
    DESTROY_TO_EXILE = 0xFF0A, "Stub Destroy To Exile" => [ReplDef {
        qualifier: qual::DESTROYED,
        ..DIE_TO_EXILE_DEF
    }];
    /// "If a source would deal damage to this permanent, it deals double
    /// that damage instead" and "prevent 1 of any damage that would be dealt
    /// to this permanent": two damage entries on one recipient, so its
    /// controller orders them (CR 616.1e, 615).
    DOUBLE_PREVENT_ONE = 0xFF0B, "Stub Double Prevent One" => [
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
    /// "If this permanent would be destroyed, exile it instead" (affected
    /// SELF, qualifier cause `Destroy`; CR 614.1a).
    DESTROY_SELF_TO_EXILE = 0xFF0C, "Stub Destroy Self To Exile" => [ReplDef {
        affected: filter::SELF,
        qualifier: qual::DESTROYED,
        ..DIE_TO_EXILE_DEF
    }];
    /// "Skip each of your steps; gain 1 life instead" (an instead routine on
    /// `StepBegin`, CR 614.10b: the step does not happen).
    SKIP_STEP_GAIN = 0xFF0D, "Stub Skip Step Gain" => [
        def(K::StepBegin, routine::code(routine::GAIN_INSTEAD, 1), filter::YOU),
    ];
    /// "If damage would be removed from a permanent you control, you may
    /// leave it marked instead" (an optional drop on `ClearDamage`: the
    /// cleanup batch that holds it waits on a choice, CR 616.1, 514.2).
    MAY_KEEP_DAMAGE = 0xFF0E, "Stub May Keep Damage" => [ReplDef {
        flags: flags::OPTIONAL,
        ..def(K::ClearDamage, routine::code(routine::DROP, 0), filter::YOUR_OBJECT)
    }];
    /// "If a permanent would enter the battlefield, you may have it enter the
    /// battlefield instead" (optional; a batch holding an entering object
    /// waits on it, CR 614.1a, 616.1). It redirects the move to the
    /// battlefield's top: applied or declined, the object enters (a token
    /// creation keeps its move as staged).
    MAY_ENTER = 0xFF0F, "Stub May Enter" => [MAY_ENTER_DEF];
    /// "Players can't lose the game" (a `SeatLeaves` drop on loss only, CR
    /// 104.3a, 104.3b, 704.3; test card set only).
    NOBODY_LOSES = 0xFF10, "Stub Nobody Loses" => [ReplDef {
        class: class::CANT,
        qualifier: qual::LOST,
        ..def(K::SeatLeaves, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "If this permanent would be destroyed, it isn't" (a `ZoneMove` drop
    /// with qualifier cause `Destroy`, affected SELF; test card set only).
    NOT_DESTROYED = 0xFF11, "Stub Not Destroyed" => [ReplDef {
        class: class::CANT,
        affected: filter::SELF,
        qualifier: qual::DESTROYED,
        routine: routine::code(routine::DROP, 0),
        ..DIE_TO_EXILE_DEF
    }];
    /// "If a permanent would enter the battlefield, you may exile it
    /// instead" (optional, CR 614.1a, 616.1): an entering card or spell goes
    /// to exile (an Aura's `Attach` is then dropped, CR 303.4f); a token
    /// creation is dropped, so no token is made (it would cease to exist in
    /// exile, CR 704.5d). Test card set and scenarios.
    MAY_EXILE_ENTERING = 0xFF12, "Stub May Exile Entering" => [
        ReplDef {
            qualifier: qual::NOT_CREATED,
            routine: routine::code(routine::REDIRECT, 5),
            ..MAY_ENTER_DEF
        },
        ReplDef {
            qualifier: qual::CREATED,
            routine: routine::code(routine::DROP, 0),
            ..MAY_ENTER_DEF
        },
    ];
    /// "If a creature would die, return it to its owner's hand instead"
    /// (test card set only).
    DIE_TO_HAND = 0xFF13, "Stub Die To Hand" => [ReplDef {
        routine: routine::code(routine::REDIRECT, 1),
        ..DIE_TO_EXILE_DEF
    }];
    /// "Your opponents can't lose life" (a `LoseLife` drop, CR 119.8; test
    /// card set only).
    OPPONENTS_CANT_LOSE = 0xFF14, "Stub Opponents Cant Lose" => [ReplDef {
        class: class::CANT,
        ..def(
            K::LoseLife,
            routine::code(routine::DROP, 0),
            filter::OPPONENT,
        )
    }];
    /// "Permanents can't transform" (a `SetFace` drop, class "can't", CR 701.27,
    /// 701.28g; test card set only: it drops every face change).
    CANT_TRANSFORM = 0xFF15, "Stub Cant Transform" => [ReplDef {
        class: class::CANT,
        ..def(K::SetFace, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Permanents can't enter the battlefield" (a `ZoneMove` `CANT` drop on
    /// `ZoneClass::Enter`, CR 111.5, 614.17c; test card set and scenarios).
    CANT_ENTER = 0xFF16, "Stub Cant Enter" => [ReplDef {
        zq: 1 << ZoneClass::Enter as u16,
        class: class::CANT,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "If a stack object would be copied, you may skip copying it instead"
    /// (optional `CopyStack` drop, CR 707.10, 707.10c, 616.1): declining lets
    /// the copy land on the stack, applying drops it so the slot stays free.
    MAY_SKIP_COPY = 0xF700, "Stub May Skip Copy" => [ReplDef {
        flags: flags::OPTIONAL,
        ..def(K::CopyStack, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// A coin flip of yours uses heads as its stated result (CR 705.3; test card set only).
    COIN_ALWAYS_HEADS = 0xF701, "Stub Coin Always Heads" => [ReplDef {
        qualifier: super::chance::QUAL_COIN,
        ..def(K::Chance, routine::code(routine::ADD, 0), filter::YOU)
    }];
    /// Optional die modifier: pay {1} to add 2 to your die roll (CR 706.2a; test card set only).
    DIE_PAY_ONE_PLUS_TWO = 0xF702, "Stub Die Pay One Plus Two" => [ReplDef {
        qualifier: super::chance::QUAL_DIE,
        flags: flags::OPTIONAL,
        ..def(K::Chance, super::chance::die_mod(2, false, 1), filter::YOU)
    }];
    /// Reroll your die roll before numerical modifiers apply (CR 706.2b; test card set only).
    DIE_REROLL = 0xF703, "Stub Die Reroll" => [ReplDef {
        qualifier: super::chance::QUAL_DIE,
        class: super::chance::CLASS_REROLL,
        ..def(K::Chance, routine::code(routine::ADD, super::chance::REROLL_ARG), filter::YOU)
    }];
    /// Add 2 to your die roll (CR 706.2b; test card set only).
    DIE_PLUS_TWO = 0xF704, "Stub Die Plus Two" => [ReplDef {
        qualifier: super::chance::QUAL_DIE,
        ..def(K::Chance, super::chance::die_mod(2, false, 0), filter::YOU)
    }];
    /// Subtract 1 from your die roll (CR 706.2; test card set only).
    DIE_MINUS_ONE = 0xF707, "Stub Die Minus One" => [ReplDef {
        qualifier: super::chance::QUAL_DIE,
        ..def(K::Chance, super::chance::die_mod(1, true, 0), filter::YOU)
    }];
    /// Ignore your die roll so nothing triggers or applies to it (CR 706.6; test card set only).
    DIE_IGNORE = 0xF705, "Stub Die Ignore" => [ReplDef {
        qualifier: super::chance::QUAL_DIE,
        ..def(K::Chance, routine::code(routine::DROP, 0), filter::YOU)
    }];
    /// Dredge 2: from your graveyard, if you have at least 2 cards in your
    /// library, you may mill 2 cards and return this card to your hand instead
    /// of drawing (CR 702.52a; test card set only).
    DREDGE_TWO = 0xF706, "Stub Dredge Two" => [ReplDef {
        flags: flags::OPTIONAL,
        ..def(
            K::Draw,
            routine::code(routine::ZONE_REPL, routine::DREDGE | 2),
            filter::GRAVEYARD_OWNER,
        )
    }];
    /// "If this permanent would leave the battlefield for a hand or the
    /// command zone, you may exile it instead" (optional, affected SELF;
    /// CR 614.1a, 616.1; a commander's card replacement beside its 903.9b
    /// rules entry; test card set only).
    MAY_EXILE_SELF_LEAVING = 0xF600, "Stub May Exile Self Leaving" =>
        [MAY_EXILE_LEAVING_DEF];
    /// "If a permanent would leave the battlefield for a hand or the command
    /// zone, its controller may exile it instead" (optional, affected ANY;
    /// CR 614.1a, 616.1; test card set only).
    MAY_EXILE_LEAVING = 0xF601, "Stub May Exile Leaving" => [ReplDef {
        affected: filter::ANY,
        ..MAY_EXILE_LEAVING_DEF
    }];
    /// "If a source would deal damage to an opponent, it deals that much plus 1
    /// instead" (CR, test card set only).
    DAMAGE_PLUS_ONE = 0xF602, "Stub Damage Plus One" => [
        def(
            super::DAMAGE_KIND,
            routine::code(routine::ADD, 1),
            filter::OPPONENT,
        ),
    ];
    /// "Permanents can't become tapped" (a `Tap` drop, class "can't", CR 614.17b,
    /// 614.17c; test card set only).
    CANT_TAP = 0xF603, "Stub Cant Tap" => [ReplDef {
        class: class::CANT,
        ..def(K::Tap, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Permanents can't become untapped" (an `Untap` drop, class "can't", CR 614.17b,
    /// 614.17c; test card set only).
    CANT_UNTAP = 0xF604, "Stub Cant Untap" => [ReplDef {
        class: class::CANT,
        ..def(K::Untap, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Permanents can't be sacrificed" (a `ZoneMove` drop on `ZoneClass::Die`,
    /// class "can't", CR 614.17b, 614.17c; test card set only: it drops every
    /// battlefield-to-graveyard move).
    CANT_SACRIFICE = 0xF605, "Stub Cant Sacrifice" => [ReplDef {
        zq: 1 << ZoneClass::Die as u16,
        class: class::CANT,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Cards can't be discarded" (a `ZoneMove` `CANT` drop with the discard
    /// qualifier, CR 614.17b, 701.9a; test card set only).
    CANT_DISCARD = 0xF606, "Stub Cant Discard" => [ReplDef {
        zq: 1 << ZoneClass::ToGraveyard as u16,
        class: class::CANT,
        qualifier: qual::DISCARDED,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Cards can't be exiled" (a `ZoneMove` drop on every move to exile, class
    /// "can't", CR 614.17b, 614.17c; test card set only).
    CANT_EXILE = 0xF607, "Stub Cant Exile" => [ReplDef {
        class: class::CANT,
        zq: 1 << ZoneClass::LeaveExile as u16 | 1 << ZoneClass::ToExile as u16,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// [`DRAW_TWO`] printed on another card: the two are still ordered (CR 616.1).
    DRAW_TWO_TOO = 0xF608, "Stub Draw Two Too" => [
        def(K::Draw, routine::code(routine::REPEAT, 2), filter::YOU),
    ];
    /// [`GAIN_PLUS_ONE`] printed on another card: the two are still ordered (CR 616.1).
    GAIN_PLUS_ONE_TOO = 0xF609, "Stub Gain Plus One Too" => [
        def(K::GainLife, routine::code(routine::ADD, 1), filter::YOU),
    ];
    /// [`DIE_TO_EXILE`] printed on another card: the two are still ordered (CR 616.1).
    DIE_TO_EXILE_TOO = 0xF60A, "Stub Die To Exile Too" => [DIE_TO_EXILE_DEF];
    /// "If a permanent would enter the battlefield, put it into its owner's
    /// graveyard instead", in the control class (CR 616.1b; test card set
    /// only: the stand-in for an effect that changes who controls an entering
    /// permanent, which has no compiled card yet).
    ENTER_CONTROL_TO_GRAVEYARD = 0xF610, "Stub Enter Control To Graveyard" => [ReplDef {
        class: class::CONTROL,
        ..ENTER_REDIRECT_DEF
    }];
    /// "If a permanent would enter the battlefield, exile it instead", in the
    /// copy class (CR 616.1c; test card set only).
    ENTER_COPY_TO_EXILE = 0xF611, "Stub Enter Copy To Exile" => [ReplDef {
        class: class::COPY,
        routine: routine::code(routine::REDIRECT, 5),
        ..ENTER_REDIRECT_DEF
    }];
    /// "If a permanent would enter the battlefield, return it to its owner's
    /// hand instead", in the back-face class (CR 616.1d; test card set only).
    ENTER_BACK_FACE_TO_HAND = 0xF612, "Stub Enter Back Face To Hand" => [ReplDef {
        class: class::BACK_FACE,
        routine: routine::code(routine::REDIRECT, 1),
        ..ENTER_REDIRECT_DEF
    }];
    /// "If a permanent would enter the battlefield, put it into its owner's
    /// library instead", in the other class (CR 616.1e; test card set only).
    ENTER_OTHER_TO_LIBRARY = 0xF613, "Stub Enter Other To Library" => [ReplDef {
        routine: routine::code(routine::REDIRECT, 0),
        ..ENTER_REDIRECT_DEF
    }];
    /// "This permanent can't be sacrificed": [`CANT_SACRIFICE`] on its own source alone (CR 614.17b; test card set
    /// only).
    CANT_SACRIFICE_THIS = 0xF614, "Stub Cant Be Sacrificed" => [ReplDef {
        zq: 1 << ZoneClass::Die as u16,
        class: class::CANT,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::SELF)
    }];
    /// "If a permanent would be put into a graveyard, it stays instead": a replacement by nothing
    /// (CR 118.11, 614.6), not a "can't" (test card set only).
    DROP_DIE = 0xF615, "Stub Drop Die" => [ReplDef {
        zq: 1 << ZoneClass::Die as u16,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "If a card would be discarded, it stays instead": the same for a discard (CR 118.11, 614.6;
    /// test card set only).
    DROP_DISCARD = 0xF616, "Stub Drop Discard" => [ReplDef {
        zq: 1 << ZoneClass::ToGraveyard as u16,
        qualifier: qual::DISCARDED,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Instant and sorcery cards can't be discarded": [`CANT_DISCARD`] for some cards alone (CR 614.17b; test card set
    /// only).
    CANT_DISCARD_SPELLS = 0xF617, "Stub Spells Cant Be Discarded" => [ReplDef {
        zq: 1 << ZoneClass::ToGraveyard as u16,
        class: class::CANT,
        qualifier: qual::DISCARDED,
        ..def(K::ZoneMove, routine::code(routine::DROP, 0), filter::SPELL_CARD)
    }];
    /// "Counters can't be put on permanents or players" (an `AddCounters` drop, class "can't", CR 614.17b, 614.17c;
    /// test card set only).
    CANT_ADD_COUNTERS = 0xF618, "Stub Cant Add Counters" => [ReplDef {
        class: class::CANT,
        ..def(K::AddCounters, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Counters can't be removed from permanents or players" (the same of `RemoveCounters`; test card set only).
    CANT_REMOVE_COUNTERS = 0xF619, "Stub Cant Remove Counters" => [ReplDef {
        class: class::CANT,
        ..def(K::RemoveCounters, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "Skip each opponent's steps" (a `StepBegin` drop affecting opponents,
    /// CR 800.4h, 800.4j, 614.10).
    SKIP_OPPONENT_STEP = 0xF800, "Stub Skip Opponent Step" => [
        def(K::StepBegin, routine::code(routine::DROP, 0), filter::OPPONENT),
    ];
    /// "Skip each opponent's steps; that player gains 1 life instead" (an
    /// instead routine on `StepBegin` affecting opponents, CR 800.4h, 614.10b).
    SKIP_OPPONENT_STEP_GAIN = 0xF801, "Stub Skip Opponent Step Gain" => [
        def(K::StepBegin, routine::code(routine::GAIN_INSTEAD, 1), filter::OPPONENT),
    ];
    /// "If a permanent would be exiled from the battlefield, you may return it
    /// to its owner's hand instead" (optional `ZoneMove` redirect on
    /// `ZoneClass::LeaveExile`, CR 614.1a, 616.1, 800.4a; test card set only).
    MAY_EXILE_TO_HAND = 0xF802, "Stub May Exile To Hand" => [ReplDef {
        zq: 1 << ZoneClass::LeaveExile as u16,
        flags: flags::OPTIONAL,
        // Exec zone code 1: owner's hand.
        ..def(
            K::ZoneMove,
            routine::code(routine::REDIRECT, 1),
            filter::ANY,
        )
    }];
    /// "If a permanent would be exiled from the battlefield, put it into its
    /// owner's graveyard instead" (`ZoneMove` redirect on
    /// `ZoneClass::LeaveExile`, CR 614.1a, 616.1, 800.4a; test card set only).
    EXILE_TO_GRAVEYARD = 0xF803, "Stub Exile To Graveyard" => [ReplDef {
        zq: 1 << ZoneClass::LeaveExile as u16,
        // Exec zone code 3: owner's graveyard.
        ..def(
            K::ZoneMove,
            routine::code(routine::REDIRECT, 3),
            filter::ANY,
        )
    }];
    /// "You can't lose the game" (a `SeatLeaves` drop on loss only, affecting
    /// YOU, CR 104.3a, 104.3b, 704.3; test card set only).
    SELF_CANT_LOSE = 0xF100, "Stub Self Cant Lose" => [ReplDef {
        class: class::CANT,
        qualifier: qual::LOST,
        ..def(K::SeatLeaves, routine::code(routine::DROP, 0), filter::YOU)
    }];
    /// "Players can't leave the game" (a `SeatLeaves` drop whatever its
    /// cause, a concession's included: no real card; the shape of a
    /// replacement that drops the row, so a departure that follows a dropped
    /// `SeatLeaves` is seen to cease nothing, CR 800.4a; test card set only).
    DROPS_ALL_LEAVES = 0xF101, "Stub Drops All Leaves" => [ReplDef {
        class: class::CANT,
        ..def(K::SeatLeaves, routine::code(routine::DROP, 0), filter::ANY)
    }];
    /// "If you would put one or more counters on a permanent, put twice that
    /// many": keyed on the player who puts them, not on the permanent's
    /// controller (CR 122.6, 122.6a, 614.1a; test card set only).
    DOUBLE_COUNTERS_YOU_PUT = 0xF102, "Stub Double Counters You Put" => [ReplDef {
        source: filter::YOU,
        ..def(K::AddCounters, routine::code(routine::MULTIPLY, 2), filter::ANY)
    }];
}
