//! Undo, fork, save and load while tickets are got and stickers put, and as stickered objects move between zones
//! (CR 123.3, 123.5, 400.7m). The games are the scenario files'. After every action the bit of a slot says "has a
//! sticker" exactly when a row of the pool names its object.

use super::*;

const GAMES: [&str; 13] = [
    "123/a-real-stickered-bear-keeps-its-stickers-in-the-graveyard-and-back",
    "123/a-real-melded-permanent-has-the-stickers-of-its-cards",
    "123/a-real-wall-offers-no-sticker-that-is-on-a-permanent",
    "123/a-real-wall-puts-words-into-the-name-of-a-bear",
    "123/a-real-sticker-gives-persist-and-stays-on-the-creature",
    "123/a-real-vampire-puts-a-sticker-on-a-card-in-the-graveyard",
    "123/a-real-charm-gives-tickets-and-then-a-sticker",
    "608/a-real-blaze-that-is-gone-counts-the-stickers-it-had",
    "123/a-real-spell-comes-back-for-its-own-kind-of-sticker",
    "123/a-real-alien-has-the-total-size-of-the-stickers",
    "123/a-real-aura-counts-its-long-names",
    "123/a-real-wizard-looks-at-as-many-cards-as-vowels",
    "123/a-real-wolf-has-targets-for-the-vowels-of-its-word",
];

/// Each row names an object that is there, and the slots with the bit are those the rows name.
fn bit_is_the_pool(e: &mut CoreEngine, after: &str) {
    use gx_state::event::emit::sticker::rows;
    use gx_state::store::{ObjRef, resolve};
    let r = four(e).g.regions();
    let mut named = Vec::new();
    for (i, row) in rows(r.stickers, r.stickers_free) {
        let at = resolve(r.slots, ObjRef::from_u32(row.obj));
        named.push(at.unwrap_or_else(|| panic!("row {i} names nothing after {after}")));
    }
    named.sort_unstable();
    named.dedup();
    let bits: Vec<u16> = (0..r.slots.len())
        .filter(|&i| r.slots[i].status & gx_state::zone::status::STICKERED != 0)
        .map(|i| i as u16)
        .collect();
    assert_eq!(bits, named, "the bit and the pool after {after}");
}

#[test]
fn stickers_are_undone_saved_and_loaded() {
    for name in GAMES {
        each_action_undone_and_forked(name);
    }
}

#[test]
fn the_bit_of_a_slot_is_the_pool() {
    let root = crate::ledger::root().expect("the repository's files");
    for name in GAMES {
        let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
        let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
        let Some((mut e, ..)) = game(&sc) else {
            return;
        };
        for s in &sc.steps {
            if let dsl::Step::Act(a) = &s.item {
                e.apply(a).expect("the action");
                bit_is_the_pool(&mut e, &format!("{a:?} of {name}"));
            }
        }
    }
}

/// Every seat's copy of a game that starts shows the three sheets chosen, and of the fourth nothing is left in any
/// copy, its owner's too (CR 123.2a: the other sheets have no part in the game).
#[test]
fn every_seat_sees_the_chosen_sheets_and_no_other() {
    use gx_state::zone;
    let root = crate::ledger::root().expect("the repository's files");
    let name = "123/a-real-game-starts-with-three-sheets-of-its-player";
    let text = std::fs::read_to_string(root.join(format!("scenarios/{name}.scn")));
    let sc = dsl::parse(&text.expect("the scenario file")).expect("the scenario parses");
    let Some((mut e, acts, _)) = game(&sc) else {
        return;
    };
    for a in acts {
        e.apply(a).expect("the action");
    }
    let sheets = |e: &mut CoreEngine| {
        let r = four(e).g.regions();
        let mut cards: Vec<u16> = r
            .slots
            .iter()
            .filter(|s| s.zone == zone::command(4))
            .map(|s| s.card)
            .collect();
        cards.sort_unstable();
        let gone = r.slots.iter().filter(|s| s.zone == zone::NONE);
        assert!(
            gone.clone().all(|s| s.card == 0),
            "a card that is in no zone"
        );
        cards
    };
    let whole = save(&mut e);
    let all = sheets(&mut e);
    assert_eq!(all.len(), 3);
    for seat in 0..4 {
        load(&mut e, &super::seat_copy::copy_of(&whole, seat));
        assert_eq!(sheets(&mut e), all, "seat {seat}");
    }
}

/// The sheets the engine plays (CR 123.2), by oracle id.
const SHEETS: [&str; 40] = [
    "065cdf8d-6874-4ab6-a08e-79bd88b245bd",
    "13d9822f-0398-4915-818b-b9fbaf63b93c",
    "1436370f-baf0-4659-804e-90aad871b05b",
    "16663933-c8e2-4411-8eed-673c52fa3ecb",
    "26f6170a-34dc-41c8-b3b1-20377f131e6e",
    "2c925531-63f8-4a6b-bfe0-bb8cd5d0d63d",
    "366e0a62-ff95-48d1-bc63-7995a393bc34",
    "3def54bf-2640-47de-84e8-7a9406df007e",
    "3e5ac76b-08bd-4232-9290-49742b0ff603",
    "41c0e1f1-8ebe-4cd2-96fe-e4bb625fe6ee",
    "43f5ce56-6ad1-4a42-b1d7-26f1c7933693",
    "4413cb03-d6e9-4e6c-b5fe-9240ca0ebd13",
    "481c3bfe-2293-447d-aa03-3ea6ed9321aa",
    "4c02ee30-8681-45ed-adb5-edf06409eee4",
    "535fd365-19f4-4861-8f86-d814650355e9",
    "578c23d2-225f-4488-be7f-4abe38297bde",
    "5829ac8e-bd1c-4065-b30a-5307ab11ae79",
    "60a69ddc-3289-4786-944d-27a82c5f0dc8",
    "67624a72-aa18-4b0c-a2cb-77e56499944a",
    "676de97a-299b-42ac-aa93-bb12dc9c4460",
    "6ad4d181-21ce-47f3-9c00-2aa8c307e7fe",
    "785e6563-51c4-4063-9ad9-0392954e135e",
    "786bdf20-b1f1-40f7-acd0-8dcb46da2bb0",
    "7a1ff7f3-0b3e-47fe-9e89-522c04f53869",
    "7abe9119-cc5d-4004-8a46-4a3153ead570",
    "7cad08c1-4bd9-4d9f-85d2-fb3ab718fbb8",
    "7e06b7b4-22c1-4e5b-81ee-54ab5ac756eb",
    "a7a00246-54e7-4213-b95b-907ab9015e53",
    "ba2bb276-b7ef-46ec-9618-2cf4d60c70a6",
    "be19d5ef-15ed-422d-8799-63eabfdbaae3",
    "c0a448ee-e5f9-4e57-85b0-f6d401018170",
    "c3e5d355-fbfb-4489-aeea-8b0ea5de6fcd",
    "d198b39d-2c5f-4150-8c54-a00d33d74a28",
    "dde09abb-e3d3-4c76-b7e8-812949dd67f3",
    "ea1fb0c3-d52c-4435-af2c-4b74f31189f7",
    "eb1c4f0a-b993-4aa1-8b13-1695b5f63653",
    "eb980d94-2860-4fe5-85e0-2757985721f1",
    "f7016cec-bb17-4f56-bf8e-3d8c83e6e41b",
    "fd29fdbd-b4c5-4d23-9388-df0a798fbbba",
    "fe37c718-b3fb-4e95-a547-dd741b70421c",
];

/// Every sheet that is on can give each of its ten stickers: put on one creature, its three words are in the
/// name, and the game is played on after every put.
#[test]
fn each_sticker_of_each_sheet_can_be_put() {
    let lines = |n: usize, f: &dyn Fn(usize) -> String| (0..n).map(f).collect::<String>();
    for id in SHEETS {
        // One sheet has a sticker of two words (CR 123.6).
        let words = if id.starts_with("481c3bfe") { 6 } else { 5 };
        let walls = lines(10, &|i| {
            format!("card p1 battlefield \"Stand-in Wall\" as @w{i}\n")
        });
        let library = lines(4, &|i| {
            format!("card p{} library \"Filler Card\" x 8\n", i + 1)
        });
        let puts = lines(10, &|n| {
            let place = if n < 3 { "p1 choose 0\n" } else { "" };
            // The tenth is the only one left, so nobody is asked which.
            let which = if n < 9 {
                format!("p1 choose {n}\n")
            } else {
                String::new()
            };
            format!(
                "p1 activate @w{n} ability 1\np1 pass\np2 pass\np3 pass\np4 pass\np1 choose yes\n\
                 p1 choose @b\n{which}{place}"
            )
        });
        let text = format!(
            "scenario s\ncites 123.3\nsource cr-rule 123.3\nseats 4\nformat commander\ntag oracle\n\
             def \"Stand-in Sheet\" oracle {id}\n\
             def \"Stand-in Wall\" oracle 41b05346-8531-4086-96a5-e973aff150cb\n\
             def \"Stand-in Bear\" oracle 14c8f55d-d177-4c25-a931-ebeb9e6062a0\n\n\
             [setup]\ncard p1 command \"Stand-in Sheet\" as @s\ncard p1 battlefield \"Stand-in Bear\" as @b\n\
             {walls}mana p1 {{U}}{{U}}{{U}}{{U}}{{U}}{{U}}{{U}}{{U}}{{U}}{{U}}{{40}}\ntickets p1 40\n\
             {library}turn p1 main1\npriority p1\n\n[actions]\n{puts}\n\
             [expect]\nstickers @b 10\nname-words @b {words}\n"
        );
        let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{id}: {e:?}"));
        let Some((mut e, acts, wants)) = game(&sc) else {
            return;
        };
        for a in acts {
            if let Err(x) = e.apply(a) {
                panic!("{id}: {a:?} {x:?}");
            }
        }
        for x in wants {
            let seen = e.observe(x);
            assert!(matches!(seen, Observed::Holds), "{id}: {x:?} {seen:?}");
        }
    }
}
