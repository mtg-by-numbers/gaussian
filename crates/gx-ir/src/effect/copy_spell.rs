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
}
