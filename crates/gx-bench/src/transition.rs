//! `gx-bench::transition`: the benches, one module per layout (four and
//! eight seats), each a plain function whose measured body a driver
//! differences (14 "Flow: one batch measurement").
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// The four-seat layout (S = 640).
pub mod n4 {
    use gx_state::fork::n4 as fk;
    use gx_state::scratch::n4::Scratch;
    use gx_state::store::n4 as lay;
    include!("world.rs");
    include!("benches.rs");
    include!("real_game.rs");
    include!("real_game_answer.rs");
    include!("real_game_fixed.rs");
    include!("search_sim.rs");
    include!("search_sim_cmdr.rs");
    include!("search_tree.rs");
    include!("scale.rs");
    include!("statics_dirty.rs");
    include!("leave.rs");
}

/// The eight-seat layout (S = 1,280).
pub mod n8 {
    use gx_state::fork::n8 as fk;
    use gx_state::scratch::n8::Scratch;
    use gx_state::store::n8 as lay;
    include!("world.rs");
    include!("benches.rs");
    include!("real_game.rs");
    include!("real_game_answer.rs");
    include!("real_game_fixed.rs");
    include!("search_sim.rs");
    include!("scale.rs");
    include!("statics_dirty.rs");
}

/// The two-seat layout (S = 320). Only the rows that need no real-card
/// deck: those games are four-seat decks.
pub mod n2 {
    use gx_state::fork::n2 as fk;
    use gx_state::scratch::n2::Scratch;
    use gx_state::store::n2 as lay;
    include!("world.rs");
    include!("benches.rs");
    include!("scale.rs");
    include!("statics_dirty.rs");
}
