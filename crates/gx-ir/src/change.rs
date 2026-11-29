use crate::keyword::Keyword;
/// A fixed amount or the value of X when the effect was made (CR 611.2d, 107.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Fixed(i16),
    X,
}
/// One change a continuous effect makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Layer 7c: power and toughness change by these amounts.
    Pump { power: Amount, toughness: Amount },
    /// Layer 6: gains the keyword.
    GrantKeyword(Keyword),
    /// Layer 2: the effect's controller controls the object.
    Control,
}
