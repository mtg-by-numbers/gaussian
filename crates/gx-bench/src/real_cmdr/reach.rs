//! The Commander game's record: the `Full` journal ([`gx_log::log::FullRing`],
//! its chain hash) and, by card id, the `PushSpell`, `PushAbility` and
//! `TriggerPut` rows it saw (03 "Data"; CR 601.2a, 602.2a, 603.3). Every
//! buffer is sized when the record is built, so appending allocates
//! nothing (14).

use gx_log::log::FullRing;
use gx_state::event::emit::trig_put as put;
use gx_state::event::{Event, EventKind as K, push_ability};
use gx_state::journal::{FullLog, FullLogError, FullMark};

use crate::real::TRIGGERS;

/// Activated-ability sources awaiting their card id (resolved by the
/// caller against the store after each answer).
const PENDING: usize = 64;

/// Counts per card id (index = id).
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct ReachCounts {
    /// Spells cast (`PushSpell`, the routine is the card id).
    pub cast: Vec<u32>,
    /// Activated abilities put on the stack (`PushAbility`, activated bit).
    pub activated: Vec<u32>,
    /// Compiled triggered abilities put on the stack (`PushAbility`,
    /// program bit; the routine names the card).
    pub triggered: Vec<u32>,
}

/// The game's `Full` journal plus the reach counts.
pub struct Reach {
    /// The ring and its chain hash.
    pub ring: FullRing,
    /// Counts by card id.
    pub counts: ReachCounts,
    /// `TriggerPut` rows that put a trigger on the stack.
    pub puts: u64,
    /// `TriggerPut` rows that dropped one.
    pub drops: u64,
    /// Activated sources whose card id was lost (more than 64 in one answer).
    pub lost: u32,
    pending: [u16; PENDING],
    npending: usize,
}

impl Reach {
    /// A record for card ids 1 to `cards`; allocates here, once.
    pub fn new(cards: usize) -> Self {
        Self {
            ring: FullRing::new(),
            counts: ReachCounts {
                cast: vec![0; cards + 1],
                activated: vec![0; cards + 1],
                triggered: vec![0; cards + 1],
            },
            puts: 0,
            drops: 0,
            lost: 0,
            pending: [0; PENDING],
            npending: 0,
        }
    }

    /// The chain hash over every row so far.
    pub fn hash(&self) -> u64 {
        self.ring.hash()
    }

    /// Credits the pending activated sources: `card_of` reads a slot's card.
    pub fn settle(&mut self, mut card_of: impl FnMut(u16) -> u16) {
        for &slot in self.pending.iter().take(self.npending) {
            bump(&mut self.counts.activated, card_of(slot));
        }
        self.npending = 0;
    }
}

fn bump(v: &mut [u32], card: u16) {
    if let Some(c) = v.get_mut(usize::from(card)) {
        *c = c.saturating_add(1);
    }
}

impl FullLog for Reach {
    fn append(&mut self, ev: &Event) {
        self.ring.append(ev);
        let k = ev.kind & 0x7f;
        if k == K::PushSpell as u8 {
            bump(&mut self.counts.cast, ev.b as u16);
        } else if k == K::PushAbility as u8 {
            if ev.flags() & push_ability::PROGRAM_FLAG != 0 {
                let card = ev.c().checked_sub(u32::from(TRIGGERS)).map_or(0, |r| r / 8);
                bump(&mut self.counts.triggered, card as u16);
            } else if ev.flags() & push_ability::ACTIVATED_FLAG != 0 {
                match self.pending.get_mut(self.npending) {
                    Some(p) => {
                        *p = ev.b as u16;
                        self.npending += 1;
                    }
                    None => self.lost += 1,
                }
            }
        } else if k == K::TriggerPut as u8 {
            if ev.cause == put::DROP {
                self.drops += 1;
            } else {
                self.puts += 1;
            }
        }
    }
    fn mark(&self) -> FullMark {
        self.ring.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.restore(mark)
    }
}
