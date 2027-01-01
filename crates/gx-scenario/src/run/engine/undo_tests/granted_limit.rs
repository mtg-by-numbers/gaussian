//! Undo, fork, save and load over a blocker limit a granted static ability gives (CR 509.1b,
//! 613.1f, 613.7): the limit lives in the object's granted chain, and a loss of abilities before
//! or after it keeps or drops it with the grant.

use super::*;

#[test]
fn a_granted_blocker_limit_lost_and_kept_is_undone_saved_and_loaded() {
    each_action_undone_and_forked("509/a-real-granted-limit-falls-with-its-ability");
    each_action_undone_and_forked("509/a-real-granted-limit-keeps-through-control-and-ends");
}
