//! `gx-ir::effect::keyword_act`: the payload of [`super::Effect::KeywordAct`]
//! (CR 701): keyword actions the engine performs as one action. Later actions
//! append a variant here.

use crate::filter::ObjRef;
use crate::value::Value;

/// One keyword action (CR 701).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeywordAct {
    /// The permanent connives `n` times at once (CR 701.50a): its controller
    /// draws `n` cards, then discards `n` cards, and the permanent gets a
    /// +1/+1 counter for each nonland card discarded this way (CR 701.50e).
    /// A permanent gone from the battlefield connives by its last known
    /// information: its last controller still draws and discards, and no
    /// counter is put (CR 701.50c).
    Connive(ObjRef, Value),
}
