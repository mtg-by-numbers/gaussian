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

#[test]
fn build_facts_assigns_zero_to_stubs_and_attaches_explicit_cardlib() {
    use gx_encode::facts::{CARDLIB_DIM, CardLib};
    use gx_server::shadow::{ShadowProgram, build_facts_with_cardlib};

    // Program with 2 compiled cards (keys 1001, 2002) + 2 stubs (ids 3, 4).
    let prog = ShadowProgram::new(Arc::new(NoProgram), 3, vec![Face::default(); 2]);
    let mut gxcl = Vec::with_capacity(24 + 4 + CARDLIB_DIM);
    gxcl.extend_from_slice(b"GXCL");
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&(CARDLIB_DIM as u32).to_le_bytes());
    gxcl.extend_from_slice(&1u32.to_le_bytes());
    gxcl.extend_from_slice(&0x55aa_1122u64.to_le_bytes());
    gxcl.extend_from_slice(&1001i32.to_le_bytes());
    let mut v1 = [0u8; CARDLIB_DIM];
    v1[0] = 42;
    gxcl.extend_from_slice(&v1);
    let lib = Arc::new(CardLib::parse(&gxcl).unwrap());

    let facts = build_facts_with_cardlib(&prog, &[1001, 2002], Some(&lib));
    assert_eq!(facts.key(1), 1001);
    assert_eq!(facts.key(2), 2002);
    // Stubs and unknown cards MUST receive key 0 (never key 1).
    assert_eq!(facts.key(3), 0);
    assert_eq!(facts.key(4), 0);
    assert_eq!(facts.card_id_by_key(1), None);
    assert_eq!(facts.card_id_by_key(1001), Some(1));
    assert_eq!(facts.cardlib_hash(), 0x55aa_1122);
    assert_eq!(facts.card_vec(1), Some(&v1));
    assert_eq!(facts.card_vec(3), Some(&[0u8; CARDLIB_DIM]));
}
