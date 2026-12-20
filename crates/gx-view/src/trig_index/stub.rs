//! Hand-built triggered abilities keyed by reserved card id, beside
//! `repl_index::stub` (08 "Data").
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
//! Add new triggered stubs as one entry in `stubs!` below, picking the next
//! unused id from your CR section's `0xFs80..=0xFsFF` block. Existing stubs in
//! `0xFE00..=0xFE07` keep their ids.

use super::{TrigDef, condition, filter, flags};
use gx_state::event::EventKind as K;
use gx_state::zone::ZoneClass;

/// Effect codes (gx-core `trigger::effect`).
pub mod effect {
    /// Each opponent loses 1 life.
    pub const DRAIN_1: u16 = 1;
    /// You gain 1 life.
    pub const GAIN_1: u16 = 2;
    /// Draw a card.
    pub const DRAW_1: u16 = 3;
}

/// The first legacy trigger stub id (`0xF000..=0xFFFE` holds all stub blocks).
pub const FIRST: u16 = 0xFE00;

/// The last legacy trigger stub id.
pub const LAST: u16 = 0xFE0F;

/// One row of the triggered stub table (for introspection and tests).
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// Reserved stub card id.
    pub id: u16,
    /// Scenario name (`"Stub ..."`).
    pub name: &'static str,
    /// Triggered ability definitions carried by this stub card.
    pub defs: &'static [TrigDef],
}

const fn on(kind: K, subject: u16, effect: u16) -> TrigDef {
    TrigDef {
        kind: Some(kind),
        zq: 0,
        qualifier: 0,
        subject,
        condition: condition::NONE,
        flags: 0,
        effect,
    }
}

const DIES: u16 = 1 << ZoneClass::Die as u16;
const UPKEEP: u8 = 1 + 1;

/// Generates the stub constants, [`ALL`], [`by_name`] and [`defs`] from one
/// table so adding a stub is a single entry and names/ids/defs stay in step.
macro_rules! stubs {
    (
        $(
            $(#[$doc:meta])*
            $ident:ident = $id:expr, $name:literal => [$($def:expr),* $(,)?];
        )*
    ) => {
        $(
            $(#[$doc])*
            pub const $ident: u16 = $id;
        )*

        /// Every triggered stub entry, in declaration order.
        pub const ALL: &[Entry] = &[
            $(
                Entry {
                    id: $ident,
                    name: $name,
                    defs: &[$($def),*],
                },
            )*
        ];

        /// The stub card a scenario names, if any.
        pub fn by_name(name: &str) -> Option<u16> {
            Some(match name {
                $($name => $ident,)*
                _ => return None,
            })
        }

        /// The triggered abilities of card `card` (none for a real card yet).
        /// Real cards (`< 0xF000`) return empty in one compare without touching
        /// the stub match table, regardless of which CR stub blocks are populated.
        #[inline]
        pub fn defs(card: u16) -> &'static [TrigDef] {
            if card < 0xF000 {
                return &[];
            }
            defs_stub(card)
        }

        #[cold]
        #[inline(never)]
        fn defs_stub(card: u16) -> &'static [TrigDef] {
            $(const _: () = assert!($id >= 0xF000);)*
            match card {
                $($ident => const { &[$($def),*] },)*
                _ => &[],
            }
        }
    };
}

stubs! {
    /// "Whenever a creature dies, each opponent loses 1 life."
    DEATH_WATCH = 0xFE00, "Stub Death Watch" => [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK,
        ..on(K::ZoneMove, filter::CREATURE, effect::DRAIN_1)
    }];
    /// "Whenever another creature you control dies, each opponent loses 1 life."
    OWN_DEATH_WATCH = 0xFE01, "Stub Own Death Watch" => [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK,
        ..on(
            K::ZoneMove,
            filter::CREATURE | filter::OTHER | filter::YOURS,
            effect::DRAIN_1,
        )
    }];
    /// "At the beginning of your upkeep, you gain 1 life."
    UPKEEP_GAIN = 0xFE02, "Stub Upkeep Gain" => [TrigDef {
        qualifier: UPKEEP,
        ..on(K::StepBegin, filter::YOUR_SEAT, effect::GAIN_1)
    }];
    /// "At the beginning of your upkeep, if you have 10 or more life, draw a card."
    UPKEEP_IF_TEN = 0xFE03, "Stub Upkeep If Ten" => [TrigDef {
        qualifier: UPKEEP,
        condition: condition::LIFE_10,
        ..on(K::StepBegin, filter::YOUR_SEAT, effect::DRAW_1)
    }];
    /// "Whenever a creature enters, you gain 1 life."
    ENTER_WATCH = 0xFE04, "Stub Enter Watch" => [TrigDef {
        zq: 1 << ZoneClass::Enter as u16,
        ..on(K::ZoneMove, filter::CREATURE, effect::GAIN_1)
    }];
    /// "When you control no creatures, draw a card" (a state trigger).
    NO_CREATURES = 0xFE05, "Stub No Creatures" => [TrigDef {
        kind: None,
        condition: condition::NO_CREATURES,
        flags: flags::STATE,
        ..on(K::ZoneMove, 0, effect::DRAW_1)
    }];
    /// "Whenever one or more creatures die, you gain 1 life."
    BATCH_DEATH_WATCH = 0xFE06, "Stub Batch Death Watch" => [TrigDef {
        zq: DIES,
        flags: flags::LOOK_BACK | flags::BATCH,
        ..on(K::ZoneMove, filter::CREATURE, effect::GAIN_1)
    }];
    /// A vanilla creature (no triggered ability), for boards.
    VANILLA = 0xFE07, "Stub Vanilla" => [];
    /// "When the stack is empty, draw a card": a state trigger whose
    /// condition reads the stack alone (no `ZONE`), for the state stamp.
    STACK_EMPTY = 0xF680, "Stub Stack Empty" => [TrigDef {
        kind: None,
        condition: condition::STACK_EMPTY,
        flags: flags::STATE,
        ..on(K::ZoneMove, 0, effect::DRAW_1)
    }];
    /// "Whenever you remove counters, you gain 1 life" (CR 122.6, 602.2b; test card
    /// set only): an object's removal row names the remover in its seat.
    REMOVE_WATCH = 0xF180, "Stub Remove Watch" => [
        on(K::RemoveCounters, filter::YOUR_SEAT, effect::GAIN_1),
    ];
    /// "Whenever one or more creatures enter, you gain 1 life." (CR 603.2c, 701.58e).
    BATCH_ENTER_WATCH = 0xF780, "Stub Batch Enter Watch" => [TrigDef {
        zq: 1 << ZoneClass::Enter as u16,
        flags: flags::BATCH,
        ..on(K::ZoneMove, filter::CREATURE, effect::GAIN_1)
    }];
    /// Gain 1 life whenever you roll a die (CR 706.6; test card set only).
    DIE_ROLL_WATCH = 0xF781, "Stub Die Roll Watch" => [TrigDef {
        qualifier: gx_state::event::Purpose::Die as u8 + 1,
        ..on(K::Chance, filter::YOUR_SEAT, effect::GAIN_1)
    }];
}

/// Ability `ability` of card `card`.
pub fn def(card: u16, ability: u16) -> Option<TrigDef> {
    defs(card).get(ability as usize).copied()
}
