//! The zone a filter's signature clauses name (CR 109.2, 400.1).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Filter, sig};

impl Filter {
    /// Whether a clause tests the object's own zone ([`sig::ZONE`]): a static's scope that
    /// does names the zones it reaches, and the layer walk leaves them to it (CR 611.3a).
    pub fn reads_zone(&self) -> bool {
        const MASK: u128 = 0xff << sig::ZONE;
        self.clauses
            .iter()
            .take(usize::from(self.n))
            .any(|c| c.mask & MASK != 0)
    }

    /// Whether only an object in the zone with one-hot bit `bit` can pass:
    /// every clause wants that bit of the signature's zone field. A filter
    /// with no clause says nothing about zones. A caller that scans may then
    /// walk that zone alone; a `false` says only that it must walk them all.
    pub fn only_zone(&self, bit: u8) -> bool {
        let z = u128::from(bit) << sig::ZONE;
        self.n != 0
            && self
                .clauses
                .iter()
                .take(usize::from(self.n))
                .all(|c| c.mask & c.want & z != 0)
    }

    /// Whether only a spell can pass: every clause asks for one (CR 112.1).
    pub fn only_spells(&self) -> bool {
        let spell = 1_u128 << (sig::STATUS + super::status::SPELL);
        let used = self.clauses.iter().take(usize::from(self.n));
        self.n != 0 && used.into_iter().all(|c| c.mask & c.want & spell != 0)
    }

    /// Whether an object in the zone with one-hot bit `bit` can pass: some clause wants that bit or
    /// asks for no zone. A filter with no clause lets every zone through.
    pub fn admits_zone(&self, bit: u8) -> bool {
        let z = u128::from(bit) << sig::ZONE;
        let field = 0xff_u128 << sig::ZONE;
        self.n == 0
            || self
                .clauses
                .iter()
                .take(usize::from(self.n))
                .any(|c| c.want & c.mask & field & !z == 0 && (c.mask & z == 0 || c.want & z != 0))
    }
}
