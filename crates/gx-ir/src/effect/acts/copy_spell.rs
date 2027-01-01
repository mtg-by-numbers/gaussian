//! `gx-ir::effect::copy_spell`: the payload of [`super::Effect::CopySpell`]
//! (CR 707.10, 707.10c, 112.2).

use crate::filter::{ObjRef, PlayerRef};
use crate::value::Value;

/// A copy of a spell or ability on the stack, made `times` over.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopySpell {
    /// The stack object copied: a target of the ability, or its own source.
    pub spell: ObjRef,
    /// Who controls each copy, and so chooses its new targets (CR 707.10,
    /// 112.2): the player the ability names, which need not be its controller.
    pub controller: PlayerRef,
    /// How many copies (CR 707.10).
    pub times: Value,
    /// Its controller may choose new targets (CR 707.10c); `false` keeps the
    /// original's without asking.
    pub retarget: bool,
    /// What the copy has instead of the spell's own values ("except the copy isn't legendary"):
    /// copiable values of the copy, so of the token a permanent spell becomes too (CR 707.9, 707.10f).
    pub except: crate::tokens::CopyExcept,
}

/// A copy of a spell that takes the objects it is given, without asking
/// (CR 707.10d, 707.10e, 115.9c): a copy for each other object the spell could
/// target, or one that targets a named object.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CopySpellTo {
    /// The spell copied (a spell on the stack; one that has left it makes no copy).
    pub spell: ObjRef,
    /// Who controls each copy: the ability's controller (CR 707.10).
    pub controller: PlayerRef,
    /// The objects the copies target.
    pub to: CopyTo,
}

/// What a [`CopySpellTo`] copy targets.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CopyTo {
    /// One copy, targeting this object (CR 707.10e).
    One(ObjRef),
    /// A copy for each member of the set that is a legal target of the spell,
    /// each targeting a different one (CR 707.10d).
    Each(crate::filter::ObjSet),
}
