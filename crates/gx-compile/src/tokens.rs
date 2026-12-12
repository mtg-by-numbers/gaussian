//! `gx-compile::tokens`: the token faces a card's routines create (CR
//! 111.3, 111.4).
//!
//! Each token-making effect names a [`TokenFace`]; [`rows`] compiles each
//! face as a card through the card path ([`crate::layout::compile`]: a
//! token's abilities compile exactly as a card's, or the card refuses), and
//! lists them per routine in effect order, the order of the `CREATE_TOKEN`
//! placeholders `crate::routine` writes (the immediate `#J`, J the index here). The program numbers each distinct
//! face once (deduplicated per program by [`TokenFace`] and its tapped bit) and puts its card
//! id in place of the placeholder. A face's colours are the recipe's (CR
//! 105.2, 202.2: a token has no mana cost, CR 111.3), its mana value 0 and
//! its name its subtypes plus "Token" (CR 111.4, [`TokenFace::name`]).
//!
//! A transforming token's other face ([`TokenFace::back`], CR 111.10i) is
//! compiled too ([`Face::back`]).
//!
//! Refusals: `engine:token back face` (a back with a back), `engine:token makes tokens` (a token whose ability makes
//! tokens: one level of faces) and `engine:token ability` (a token ability
//! the card path refuses).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::keyword::Keyword;
use gx_ir::tokens::TokenFace;
use gx_ir::value::Value;

use crate::filter::{Refusal, Subtypes};
use crate::layout::{self, Row};

/// One token face a routine creates: the recipe, its name (CR 111.4) and
/// its compiled row.
#[derive(Clone, Debug)]
pub struct Face {
    /// The recipe, with [`Self::tapped`] the program's deduplication key.
    pub key: TokenFace,
    /// The token enters tapped (CR 111.1, 614.1d): its row's entry carries
    /// the tapped bit, so a tapped and an untapped token of one recipe are
    /// two faces.
    pub tapped: bool,
    /// Its name (CR 111.4).
    pub name: String,
    /// Its row, as a card's.
    pub row: Box<Row>,
    /// The other face of a transforming token (CR 111.10i, 712.1), compiled
    /// as a face of its own: the same object turned over keeps its identity.
    pub back: Option<Box<Face>>,
}

/// The token faces of one card's routines, each in effect order.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    /// The spell's.
    pub spell: Vec<Face>,
    /// Each activated ability's, in order.
    pub abilities: Vec<Vec<Face>>,
    /// Each triggered ability's, in order.
    pub triggers: Vec<Vec<Face>>,
    /// The token of each `Repl::DiesExileInstead` replacement, in order: the
    /// rider index of its `ReplDef` (CR 614.1a, 111.1).
    pub repl: Vec<Face>,
}

impl Rows {
    /// Whether no routine of the card makes a token.
    pub fn is_empty(&self) -> bool {
        self.spell.is_empty()
            && self.abilities.iter().all(Vec::is_empty)
            && self.triggers.iter().all(Vec::is_empty)
            && self.repl.is_empty()
    }
}

/// The colour bits of a face (02-signature: W U B R G bits 0 to 4,
/// multicoloured bit 6).
fn colours(f: &TokenFace) -> u8 {
    let c = f.colours.iter().fold(0u8, |m, &c| m | 1 << (c as u8));
    if c.count_ones() > 1 { c | 1 << 6 } else { c }
}

fn makes_tokens(b: &Body) -> bool {
    crate::walk::all(&b.effects).iter().any(|e| {
        matches!(
            e,
            Effect::CreateTokens(_)
                | Effect::CreateTokensTapped(_)
                | Effect::CreateTokenAndAttach(_)
                | Effect::CreateTokensAttached(..)
                | Effect::CreateTokensAttacking(..)
        )
    })
}

/// One face as a card row.
pub fn face(f: &TokenFace, st: &Subtypes) -> Result<Face, Refusal> {
    made(f, false, st)
}

/// One face as a card row, entering tapped when `tapped` (CR 614.1d).
fn made(f: &TokenFace, tapped: bool, st: &Subtypes) -> Result<Face, Refusal> {
    let nested = f.abilities.iter().any(|a| match a {
        Ability::Spell(b)
        | Ability::Activated { body: b, .. }
        | Ability::Triggered { body: b, .. } => makes_tokens(b),
        _ => false,
    });
    if nested {
        return Err("engine:token makes tokens".into());
    }
    // One back face: a back's own back refuses.
    let back = match &f.back {
        None => None,
        Some(b) if b.back.is_some() => return Err("engine:token back face".into()),
        Some(b) => Some(Box::new(made(b, false, st)?)),
    };
    let card = Card {
        types: f.types.clone(),
        supertypes: f.supertypes.clone(),
        subtypes: f.subtypes.clone(),
        cost: None,
        pt: f.pt,
        abilities: f.abilities.clone(),
    };
    let mut row = layout::compile(&card, st).map_err(|_| "engine:token ability".to_owned())?;
    // A printed devoid keeps the row colourless (CR 702.114a, 604.3).
    if !f.abilities.contains(&Ability::Keyword(Keyword::Devoid)) {
        row.colours = colours(f);
    }
    row.enter.tapped |= tapped;
    Ok(Face {
        key: f.clone(),
        tapped,
        name: f.name(),
        row: Box::new(row),
        back,
    })
}

/// The faces one body's token-making effects create, in effect order,
/// nested ones included ([`crate::walk::all`]; a count of 0 makes none and
/// has no placeholder).
pub(crate) fn body(b: &Body, st: &Subtypes) -> Result<Vec<Face>, Refusal> {
    let mut out = Vec::new();
    for e in crate::walk::all(&b.effects) {
        let (k, tapped) = match e {
            Effect::CreateTokens(k) | Effect::CreateTokenAndAttach(k) => (k, false),
            Effect::CreateTokensTapped(k) => (k, true),
            Effect::CreateTokensAttached(k, _, tapped)
            | Effect::CreateTokensAttacking(k, tapped, _) => (k, *tapped),
            _ => continue,
        };
        if k.count != Value::Fixed(0) {
            out.push(made(&k.face, tapped, st)?);
        }
    }
    Ok(out)
}

/// The token faces of a card's routines, in the order
/// [`crate::layout::compile`] numbers them.
pub fn rows(c: &Card, st: &Subtypes) -> Result<Rows, Refusal> {
    let mut r = Rows::default();
    for a in &c.abilities {
        match a {
            Ability::Spell(b) => r.spell = body(b, st)?,
            Ability::Activated { body: b, .. } => r.abilities.push(body(b, st)?),
            Ability::Triggered { body: b, .. } => r.triggers.push(body(b, st)?),
            Ability::Keyword(_)
            | Ability::Static(_)
            | Ability::Enter(_)
            | Ability::CostMod(_)
            | Ability::Scoped(_)
            | Ability::Casting(_)
            | Ability::Prototype { .. }
            | Ability::CantBeCountered
            // SEAM-LAY-1 (seam 12-04): refused by `crate::layout::pending`.
            | Ability::ColourIndicator(_)
            | Ability::CounterBand(_)
            | Ability::EntersPrepared
            | Ability::CanBeCommander
            | Ability::TriggersAgain(_)
            // CR 607.2m: an anchored ability contributes the body of the
            // trigger it wraps, in the row `layout::compile` numbers it by; an
            // anchored ability of another kind carries no table and is
            // refused by `crate::anchor` where the face is compiled.
            | Ability::Replacement(
                Repl::PreventCombatDamageToSelf
                | Repl::GainLifePlus(_)
                | Repl::GainLifeTimes(_)
                | Repl::DamageMultiply { .. }
                | Repl::DamagePlus { .. }
                | Repl::PreventDamage { .. }
                | Repl::PreventDamageAmount { .. }
                | Repl::EntersTapped(_)
                | Repl::ToGraveyardInstead { .. }
                | Repl::DiesInstead { .. }
                | Repl::SelfToLibraryShuffled { .. }
                | Repl::RegenerateSelf
                | Repl::UmbraArmor,
            ) => {}
            Ability::Anchored { ability, .. } => {
                if let Ability::Triggered { body: b, .. } = &**ability {
                    r.triggers.push(body(b, st)?);
                }
            }
            Ability::Replacement(Repl::DiesExileInstead { token, .. }) => {
                if let Value::Fixed(1) = token.count {
                    r.repl.push(face(&token.face, st)?);
                } else {
                    return Err("engine:replacement token count".into());
                }
            }
        }
    }
    Ok(r)
}
