//! The signature colour byte (02-signature `colours`, CR 105.2), and the most common colour of a set
//! (105.1).

/// The signature colour byte from colours `c`: the WUBRG bits 0 to 4 as
/// given, bit 5 (colourless) iff none, bit 6 (multicoloured) iff two or more
/// (02-signature `colours`, CR 105.2).
pub const fn colour_byte(c: u64) -> u64 {
    let wubrg = c & 0x1f;
    let mut b = wubrg;
    if wubrg == 0 {
        b |= 1 << 5;
    }
    if wubrg.count_ones() >= 2 {
        b |= 1 << 6;
    }
    b
}

/// How many objects of a set are of each colour, white to green (CR 105.2: one of two colours is of both).
#[derive(Clone, Copy, Default)]
pub struct Held([u16; 5]);

impl Held {
    /// Counts an object of the colours `byte` (bits 0 to 4; the others say nothing here).
    pub fn add(&mut self, byte: u8) {
        for (i, c) in self.0.iter_mut().enumerate() {
            *c = c.saturating_add(u16::from(byte >> i & 1));
        }
    }

    /// The colours, a bit each, that some object is of.
    pub fn any(&self) -> u8 {
        self.at_least(1)
    }

    /// The colours that the most objects are of, each that is tied (CR 105.1); none where no object has a
    /// colour, as colourless is none.
    pub fn most_common(&self) -> u8 {
        let all = self.at_least(self.0.iter().copied().max().unwrap_or(0).max(1));
        // Engine point (CR 105.1): of colours that are tied only the first counts.
        if gx_state::mutant::on("common-colour-tie-first") {
            all.isolate_lowest_one()
        } else {
            all
        }
    }

    /// The colours, a bit each, that `n` objects or more are of.
    pub fn at_least(&self, n: u16) -> u8 {
        let held = self.0.iter().enumerate().filter(|&(_, &c)| c >= n);
        held.fold(0, |m, (i, _)| m | 1 << i)
    }
}
