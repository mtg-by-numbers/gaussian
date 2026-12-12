//! `gx-ir::effect::keyword_act`: the payload of [`super::Effect::KeywordAct`]
//! (CR 701): keyword actions the engine performs as one action. Later actions
//! append a variant here.

use crate::filter::{ObjRef, PlayerRef};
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

    /// The player takes an extra turn after the current one (CR 500.7): the
    /// turn is added right after the current turn, ahead of any extra turn
    /// added earlier, so the newest is taken first. A seat that has left the
    /// game takes none (CR 800.4a).
    ExtraTurn(PlayerRef),
    /// The source permanent becomes monstrous (CR 701.37a): when it is not
    /// monstrous yet it gets `n` +1/+1 counters and the designation
    /// (CR 701.37b); a monstrous or gone source does nothing at all
    /// (CR 701.37a, 608.2b).
    Monstrosity(Value),
}
