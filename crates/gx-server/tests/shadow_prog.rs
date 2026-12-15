//! Unit tests for `gx-server::shadow::prog` (`ShadowProgram`, `ShadowCatalog`, `ShadowStats`).

gx_alloc::install!();

use std::sync::Arc;

use gx_front::json::parse;
use gx_prog::subtype_kinds::ty;
use gx_server::sbagent::msg::parse_game_start;
use gx_server::shadow::{ShadowCatalog, ShadowStats};
use gx_view::ce::part::{Face, NoProgram, Program};

#[test]
fn catalog_stubs_uncompiled_cards_and_stats_json() {
    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"p1","seat":"p0","agent_seed":17,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Meadow","count":20},{"name":"Golem","count":20}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 5);
    assert_eq!(sess.stubbed_cards, 4);
    let mut prog = (*sess.prog).clone();
    let sid = sess.name_to_card["Sprite"];
    prog.set_stub(
        sid,
        Face {
            types: ty::CREATURE,
            power: 3,
            toughness: 2,
            ..Face::default()
        },
    );
    let f = prog.face(sid, 0);
    assert_eq!((f.power, f.toughness), (3, 2));
    let mut stats = ShadowStats {
        decisions: 3,
        staged_ok: 2,
        mapped_ok: 3,
        stubbed_cards: sess.stubbed_cards,
        ..Default::default()
    };
    stats.fallback_reasons.insert("unmapped:x".into(), 1);
    assert!(parse(stats.to_json().as_bytes()).is_ok());
}
