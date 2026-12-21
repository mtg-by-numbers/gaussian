//! The observe hook of `act` phases 2 and 4 (08). The caller owns the observer,
//! so counts are per game, never process-wide (D17); the trigger agent
//! supplies one that probes `trig_index` and stages `TriggerPend`.

use gx_state::event::Event;
use gx_state::store::d01_store_identity_zones::Slot;

/// What phases 2 and 4 tell the trigger side.
pub trait Observe {
    /// Whether this observer inspects events (`false` for [`NoObserve`]).
    /// Monomorphized callers on [`NoObserve`] constant-fold this to `false`,
    /// compiling away the per-row `resolved` / `lki_of` and `after_write`
    /// loops; dynamic callers (`&mut dyn Observe`) pay one check per batch
    /// instead of per-row work.
    #[inline(always)]
    fn enabled(&self) -> bool {
        true
    }
    /// Phase 2: `ev` is about to be emitted; `lki` is the pre-batch copy
    /// of the object it moves, if any (CR 603.10a, 608.2h).
    fn look_back(&mut self, ev: &Event, lki: Option<&Slot>);
    /// Phase 4: `ev` was emitted.
    fn after_write(&mut self, ev: &Event);
}

/// The observer that does nothing: zero cost.
pub struct NoObserve;

impl Observe for NoObserve {
    #[inline(always)]
    fn enabled(&self) -> bool {
        false
    }
    fn look_back(&mut self, _: &Event, _: Option<&Slot>) {}
    fn after_write(&mut self, _: &Event) {}
}

/// Records kept by [`Recorder`]: the newest [`KEPT`] observations.
pub const KEPT: usize = 64;

/// One observation: phase (2 or 4), event kind byte and batch id.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rec {
    /// 2 or 4.
    pub phase: u8,
    /// The row's kind byte.
    pub kind: u8,
    /// The row's batch id.
    pub batch: u16,
}

/// A fixed-size observer that counts rows and keeps the last [`KEPT`]
/// observations, for tests and tools; one per game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Recorder {
    /// Phase-2 rows.
    pub look_back: u32,
    /// Phase-2 LKI copies taken.
    pub lki: u32,
    /// Phase-4 rows.
    pub after_write: u32,
    seq: u32,
    recs: [Rec; KEPT],
}

impl Recorder {
    /// No observations yet.
    pub const EMPTY: Self = Self {
        look_back: 0,
        lki: 0,
        after_write: 0,
        seq: 0,
        recs: [Rec {
            phase: 0,
            kind: 0,
            batch: 0,
        }; KEPT],
    };

    fn record(&mut self, phase: u8, ev: &Event) {
        if let Some(r) = self.recs.get_mut(self.seq as usize % KEPT) {
            *r = Rec {
                phase,
                kind: ev.kind,
                batch: ev.batch,
            };
        }
        self.seq = self.seq.wrapping_add(1);
    }

    /// Observations recorded so far.
    pub fn recorded(&self) -> u32 {
        self.seq
    }

    /// Observation `seq` (0 = the first), if still kept.
    pub fn get(&self, seq: u32) -> Option<Rec> {
        if seq >= self.seq || self.seq - seq > KEPT as u32 {
            return None;
        }
        self.recs.get(seq as usize % KEPT).copied()
    }
}

impl Observe for Recorder {
    fn look_back(&mut self, ev: &Event, lki: Option<&Slot>) {
        self.look_back += 1;
        if lki.is_some() {
            self.lki += 1;
        }
        self.record(2, ev);
    }
    fn after_write(&mut self, ev: &Event) {
        self.after_write += 1;
        self.record(4, ev);
    }
}
