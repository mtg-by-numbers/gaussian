//! The numbers a case orders its waiting triggers by
//! (docs/compliance.md#driving; CR 603.3b). Needs the pinned release
//! (`.cards/oracle-grammar`): without it the test prints why and passes.

gx_alloc::install!();

use gx_oracle::vizier::Code;
use gx_scenario::vizier::answer;

/// A 4/4 whose controller may put a +1/+1 counter on it each upkeep.
const GROWER: &str = "d98edd47-c9de-46e9-a184-ba3bc0be42c4";

/// The suite numbers the abilities by the alias of their source, whichever
/// permanent the state lists first, and the last of the order resolves first.
#[test]
fn waiting_triggers_are_numbered_by_the_alias_of_their_source() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_trigger_order: no .cards/oracle-grammar; skipped");
        return;
    }
    let card = |alias: &str| {
        format!(
            "card oracle \"{GROWER}\" as ${alias} {{ owner = A; controller = A; \
             zone = battlefield; controlled_since = before_current_turn; }}\n"
        )
    };
    for listed in [["ann", "zed"], ["zed", "ann"]] {
        for (order, first, second) in [("1, 2", "zed", "ann"), ("2, 1", "ann", "zed")] {
            let src = format!(
                "compliance = 5; id = \"gx.order\"; case = \"order\"; rules = \"r\"; oracle = \"o\";\n\
                 defaults = isolated_action_v3; state {{\n\
                 turn {{ number = 2; active = B; phase = ending; step = end; upcoming = [A, B]; }}\n\
                 priority {{ holder = B; started_with = B; passed = []; }}\n{}{}\
                 card oracle \"{GROWER}\" as $drawn {{ owner = A; zone = library; }} }}\n\
                 actions {{ B pass priority; A pass priority;\n\
                 A choose for $ann choice 0 = ordered [{order}];\n\
                 A pass priority; B pass priority;\n\
                 A choose for ${first} choice 0 = 1;\n\
                 A pass priority; B pass priority;\n\
                 A choose for ${second} choice 0 = ordered []; }}",
                card(listed[0]),
                card(listed[1]),
            );
            let (code, out) = answer(src.as_bytes());
            let out = String::from_utf8(out).expect("UTF-8");
            assert_eq!(code, Code::Legal, "{listed:?} [{order}]\n{out}");
            for (alias, power) in [(first, 5), (second, 4)] {
                let fact = format!("${alias}.power = {power};\n");
                assert!(out.contains(&fact), "{listed:?} [{order}]: {fact} missing from\n{out}");
            }
        }
    }
}

/// The abilities of what the game created come after those of the cards the
/// state lists: the copy's resolves first, and the defender it attacks discards.
#[test]
fn a_created_source_is_numbered_after_the_cards_of_the_state() {
    if gx_front::ogram::default_dir().is_none() {
        eprintln!("vizier_trigger_order: no .cards/oracle-grammar; skipped");
        return;
    }
    let src = format!(
        "compliance = 5; id = \"gx.order\"; case = \"order\"; rules = \"r\"; oracle = \"o\"; \
         defaults = isolated_action_v3; state {{ {} }} actions {{ {} }}",
        "player C { life = 20; } turn { number = 2; active = A; phase = precombat_main; step = \
         none; upcoming = [B, C, A]; } priority { holder = A; started_with = A; passed = []; } \
         card oracle \"282b4dbf-ec00-48ba-8010-73bee489fa7a\" as $subject { owner = A; controller \
         = A; zone = battlefield; controlled_since = before_current_turn; } card oracle \
         \"1573f7f9-672c-421a-b1ac-3d0d8aea59ca\" as $b_discard { owner = B; zone = hand; } card \
         oracle \"1573f7f9-672c-421a-b1ac-3d0d8aea59ca\" as $b_kept { owner = B; zone = hand; } \
         card oracle \"1573f7f9-672c-421a-b1ac-3d0d8aea59ca\" as $c_discard { owner = C; zone = \
         hand; } card oracle \"1573f7f9-672c-421a-b1ac-3d0d8aea59ca\" as $c_kept { owner = C; \
         zone = hand; }",
        "A attack [$subject] at B; A choose for $subject choice 0 = C; B block []; A pass \
         priority; B pass priority; C pass priority; A choose for $subject choice 0 = ordered [1, \
         2]; A pass priority; B pass priority; C pass priority; C choose for $created_token_1 \
         choice 0 = $c_discard; A pass priority; B pass priority; C pass priority; B choose for \
         $subject choice 0 = $b_discard; A pass priority; B pass priority; C pass priority; A \
         pass priority; B pass priority; C pass priority;",
    );
    let (code, out) = answer(src.as_bytes());
    let out = String::from_utf8(out).expect("UTF-8");
    assert_eq!(code, Code::Legal, "{out}");
    for f in ["$b_discard.zone = B.graveyard", "$c_discard.zone = C.graveyard"] {
        assert!(out.contains(&format!("{f};\n")), "{f} missing from\n{out}");
    }
}
