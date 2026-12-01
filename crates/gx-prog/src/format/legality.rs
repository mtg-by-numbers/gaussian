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
///
/// An enum, so a field is always one of the eight: a shift is always below 16
/// and [`Legality::get`] and [`Legality::with`] cannot overflow or touch
/// another field. A raw index goes through [`LegalityField::from_index`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum LegalityField {
    /// Bits 0 to 1; Brawl's card check reads it too.
    Commander = 0,
    /// Bits 2 to 3.
    Legacy = 1,
    /// Bits 4 to 5: the only field that uses restricted.
    Vintage = 2,
    /// Bits 6 to 7.
    Pauper = 3,
    /// Bits 8 to 9.
    Modern = 4,
    /// Bits 10 to 11.
    Pioneer = 5,
    /// Bits 12 to 13.
    Standard = 6,
    /// Bits 14 to 15: spare, for the next constructed format. The Limited row
    /// names it and no deck check reads it (CR 100.2b: the product is the list).
    Spare = 7,
}

impl LegalityField {
    /// The field with index `i`, or `None` for an index past the word.
    pub const fn from_index(i: u8) -> Option<LegalityField> {
        Some(match i {
            0 => LegalityField::Commander,
            1 => LegalityField::Legacy,
            2 => LegalityField::Vintage,
            3 => LegalityField::Pauper,
            4 => LegalityField::Modern,
            5 => LegalityField::Pioneer,
            6 => LegalityField::Standard,
            7 => LegalityField::Spare,
            _ => return None,
        })
    }

    /// The field's index, 0 to 7.
    pub const fn index(self) -> u8 {
        self as u8
    }

    /// The field's lowest bit in the word, 0 to 14.
    pub const fn shift(self) -> u32 {
        2 * self as u32
    }
}

/// Every assigned field with the format name 15's table gives it, in bit order.
pub const FIELDS: [(LegalityField, &str); 7] = [
    (LegalityField::Commander, "Commander"),
    (LegalityField::Legacy, "Legacy"),
    (LegalityField::Vintage, "Vintage"),
    (LegalityField::Pauper, "Pauper"),
    (LegalityField::Modern, "Modern"),
    (LegalityField::Pioneer, "Pioneer"),
    (LegalityField::Standard, "Standard"),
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
