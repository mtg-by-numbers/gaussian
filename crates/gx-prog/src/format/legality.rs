//! The legality word: 16 bits per card, two bits per format field
//! ([15](../../../../docs/hld/15-everything-in.md), "Card coverage by format").

/// A card's status in one format field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Status {
    /// Not legal in the format.
    NotLegal = 0,
    /// Legal.
    Legal = 1,
    /// Restricted: at most one copy across deck and sideboard.
    Restricted = 2,
    /// Banned.
    Banned = 3,
}

impl Status {
    /// The status for a 2-bit value.
    pub const fn from_bits(v: u16) -> Status {
        match v & 3 {
            0 => Status::NotLegal,
            1 => Status::Legal,
            2 => Status::Restricted,
            _ => Status::Banned,
        }
    }
}

/// One 2-bit field of the legality word: bits `2 x field` and `2 x field + 1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LegalityField(pub u8);

impl LegalityField {
    /// Bits 0 to 1; Brawl's card check reads it too.
    pub const COMMANDER: LegalityField = LegalityField(0);
    /// Bits 2 to 3.
    pub const LEGACY: LegalityField = LegalityField(1);
    /// Bits 4 to 5: the only field that uses restricted.
    pub const VINTAGE: LegalityField = LegalityField(2);
    /// Bits 6 to 7.
    pub const PAUPER: LegalityField = LegalityField(3);
    /// Bits 8 to 9.
    pub const MODERN: LegalityField = LegalityField(4);
    /// Bits 10 to 11.
    pub const PIONEER: LegalityField = LegalityField(5);
    /// Bits 12 to 13.
    pub const STANDARD: LegalityField = LegalityField(6);
    /// Bits 14 to 15: spare, for the next constructed format.
    pub const SPARE: LegalityField = LegalityField(7);

    /// The field's lowest bit in the word.
    pub const fn shift(self) -> u32 {
        2 * self.0 as u32
    }
}

/// Every assigned field with the format name 15's table gives it, in bit order.
pub const FIELDS: [(LegalityField, &str); 7] = [
    (LegalityField::COMMANDER, "Commander"),
    (LegalityField::LEGACY, "Legacy"),
    (LegalityField::VINTAGE, "Vintage"),
    (LegalityField::PAUPER, "Pauper"),
    (LegalityField::MODERN, "Modern"),
    (LegalityField::PIONEER, "Pioneer"),
    (LegalityField::STANDARD, "Standard"),
];

/// A card's legality word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Legality(pub u16);

impl Legality {
    /// Not legal in any format.
    pub const NONE: Legality = Legality(0);
    /// Legal in every assigned field.
    pub const ALL_LEGAL: Legality = Legality(0b0001_0101_0101_0101);

    /// The status in `field`.
    pub const fn get(self, field: LegalityField) -> Status {
        Status::from_bits(self.0 >> field.shift())
    }

    /// The word with `field` set to `status`.
    pub const fn with(self, field: LegalityField, status: Status) -> Legality {
        let s = field.shift();
        Legality((self.0 & !(3 << s)) | ((status as u16) << s))
    }
}
