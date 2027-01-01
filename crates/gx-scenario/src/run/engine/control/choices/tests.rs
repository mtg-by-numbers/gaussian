use crate::dsl::{self, Action, Arg, Seat, Verb, Zone};
use crate::run::{CoreEngine, Engine, Refusal};

fn act(seat: u8, verb: Verb, args: Vec<Arg>) -> Action {
    Action {
        seat: Seat(seat),
        verb,
        args,
    }
}

fn pass_both(g: &mut CoreEngine) {
    g.apply(&act(0, Verb::Pass, vec![])).expect("p1 pass");
    g.apply(&act(1, Verb::Pass, vec![])).expect("p2 pass");
}

fn ord_ints(g: &mut CoreEngine, ords: &[i64]) -> Result<u32, Refusal> {
    let mut args = vec![Arg::Word("ordered-ordinals".into())];
    args.extend(ords.iter().map(|&n| Arg::Int(n)));
    g.apply(&act(0, Verb::Choose, args))
}

fn ord_handles(g: &mut CoreEngine, hs: &[&str]) -> Result<u32, Refusal> {
    let mut args = vec![Arg::Word("ordered-list".into())];
    args.extend(hs.iter().map(|h| Arg::Handle((*h).into())));
    g.apply(&act(0, Verb::Choose, args))
}

fn lib_handles(g: &mut CoreEngine) -> Vec<String> {
    let r = g.read().expect("game").expect("read");
    r.zones
        .iter()
        .find(|z| z.0 == Zone::Library && z.1 == Some(0))
        .map(|z| {
            z.2.iter()
                .map(|o| o.handles.first().cloned().unwrap_or_default())
                .collect()
        })
        .unwrap_or_default()
}

fn life(g: &mut CoreEngine, seat: usize) -> i32 {
    g.read().expect("game").expect("read").seats[seat].life
}

fn trigger_order_game(bells: &[(&str, &str, u32)]) -> CoreEngine {
    let mut src =
        "scenario trigger-order-unit\ncites 603.3b\nsource cr-rule 603.3b\nseats 2\n".to_string();
    for (name, _, gain) in bells {
        src.push_str(&format!(
            "def \"{name}\" enchantment cost {{0}} triggered end \"GAIN_LIFE ctx.controller, #{gain}; RET\"\n"
        ));
    }
    src.push_str("[setup]\nlife p1 20\nlife p2 20\n");
    for (name, h, _) in bells {
        src.push_str(&format!("card p1 battlefield \"{name}\" as @{h}\n"));
    }
    src.push_str(
        "card p1 library \"Chalk Flat\" x 5\ncard p2 library \"Chalk Flat\" x 5\n\
         turn p1 main2\npriority p1\n",
    );
    let sc = dsl::parse(&src).expect("scenario");
    let mut g = CoreEngine::new();
    g.setup(&sc).expect("setup");
    pass_both(&mut g);
    g
}

#[test]
fn ordered_ordinals_places_triggers_bottom_to_top() {
    let two = [("Bell One", "a", 3), ("Bell Two", "b", 7)];
    // [1, 2]: trigger 1 (+3) on bottom, trigger 2 (+7) on top (resolves first).
    let mut g1 = trigger_order_game(&two);
    ord_ints(&mut g1, &[1, 2]).expect("order [1, 2]");
    pass_both(&mut g1);
    assert_eq!(life(&mut g1, 0), 27, "second trigger resolves first");
    pass_both(&mut g1);
    assert_eq!(life(&mut g1, 0), 30);

    // [2, 1]: trigger 2 (+7) on bottom, trigger 1 (+3) on top (resolves first).
    let mut g2 = trigger_order_game(&two);
    ord_ints(&mut g2, &[2, 1]).expect("order [2, 1]");
    pass_both(&mut g2);
    assert_eq!(life(&mut g2, 0), 23, "first trigger resolves first");
    pass_both(&mut g2);
    assert_eq!(life(&mut g2, 0), 30);
}

#[test]
fn ordered_ordinals_places_three_triggers_and_rejects_bad_orders() {
    let three = [
        ("Bell A", "a", 1),
        ("Bell B", "b", 10),
        ("Bell C", "c", 100),
    ];
    let mut g = trigger_order_game(&three);
    // [3, 1, 2]: bottom = @c (+100), middle = @a (+1), top = @b (+10).
    ord_ints(&mut g, &[3, 1, 2]).expect("order [3, 1, 2]");
    pass_both(&mut g);
    assert_eq!(life(&mut g, 0), 30, "top trigger (+10) first");
    pass_both(&mut g);
    assert_eq!(life(&mut g, 0), 31, "middle trigger (+1) second");
    pass_both(&mut g);
    assert_eq!(life(&mut g, 0), 131, "bottom trigger (+100) last");

    // Incomplete, duplicate, out-of-range, empty, handle-list, and unordered ordinals refuse.
    let two = [("Bell One", "a", 3), ("Bell Two", "b", 7)];
    for bad in [
        vec![Arg::Word("ordered-ordinals".into()), Arg::Int(1)],
        vec![
            Arg::Word("ordered-ordinals".into()),
            Arg::Int(1),
            Arg::Int(1),
        ],
        vec![
            Arg::Word("ordered-ordinals".into()),
            Arg::Int(1),
            Arg::Int(3),
        ],
        vec![Arg::Word("ordered-list".into())],
        vec![
            Arg::Word("ordered-list".into()),
            Arg::Handle("a".into()),
            Arg::Handle("b".into()),
        ],
        vec![Arg::Word("ordinals".into()), Arg::Int(1), Arg::Int(2)],
    ] {
        let mut g = trigger_order_game(&two);
        assert!(
            g.apply(&act(0, Verb::Choose, bad.clone())).is_err(),
            "{bad:?}"
        );
    }
}

fn scry_game(op: &str, lib: &[&str]) -> CoreEngine {
    let mut src = format!(
        "scenario scry-unit\ncites 701.22a 701.25a\nsource cr-rule 701.22a\nseats 2\n\
         def \"Gaze\" sorcery cost {{U}} does \"{op}; SET_OP s0, s0, #0; RET\"\n\
         def \"Stone\" creature 1/1\n[setup]\ncard p1 hand \"Gaze\" as @spell\n"
    );
    for h in lib {
        src.push_str(&format!("card p1 library \"Stone\" as @{h}\n"));
    }
    src.push_str("card p2 library \"Stone\" x 5\nmana p1 {U}\nturn p1 main1\npriority p1\n");
    let sc = dsl::parse(&src).expect("scenario");
    let mut g = CoreEngine::new();
    g.setup(&sc).expect("setup");
    g.apply(&act(0, Verb::Cast, vec![Arg::Handle("spell".into())]))
        .expect("cast");
    pass_both(&mut g);
    g
}

#[test]
fn ordered_list_drives_scry_top_bottom_and_split() {
    // Scry 2: keep both and reorder on top (`ordered []`, then `ordered [@c2, @c1]`).
    let mut g = scry_game(
        "SCRY ctx.controller, #2, ctx.controller",
        &["c1", "c2", "bot"],
    );
    ord_handles(&mut g, &[]).expect("bottom none");
    ord_handles(&mut g, &["c2", "c1"]).expect("top order");
    assert_eq!(lib_handles(&mut g), ["c2", "c1", "bot"]);

    // Scry 3: bottom all three in chosen bottom-to-top order [@c3, @c1, @c2].
    let mut g = scry_game(
        "SCRY ctx.controller, #3, ctx.controller",
        &["c1", "c2", "c3", "bot"],
    );
    ord_handles(&mut g, &["c3", "c1", "c2"]).expect("bottom all 3");
    assert_eq!(lib_handles(&mut g), ["bot", "c2", "c1", "c3"]);

    // Scry 4: bottom 2 ([@c4, @c3] bottom-to-top) and reorder 2 on top ([@c2, @c1]).
    let mut g = scry_game(
        "SCRY ctx.controller, #4, ctx.controller",
        &["c1", "c2", "c3", "c4", "bot"],
    );
    ord_handles(&mut g, &["c4", "c3"]).expect("bottom 2");
    ord_handles(&mut g, &["c2", "c1"]).expect("top order 2");
    assert_eq!(lib_handles(&mut g), ["c2", "c1", "bot", "c3", "c4"]);

    // Duplicate permutation at top ordering is refused.
    let mut g = scry_game(
        "SCRY ctx.controller, #2, ctx.controller",
        &["c1", "c2", "bot"],
    );
    ord_handles(&mut g, &[]).expect("bottom none");
    assert!(ord_handles(&mut g, &["c1", "c1"]).is_err());
}

#[test]
fn ordered_list_drives_surveil_split_and_all() {
    // Surveil 3: graveyard @c2, then reorder top [@c3, @c1].
    let mut g = scry_game("SURVEIL ctx.controller, #3", &["c1", "c2", "c3", "bot"]);
    ord_handles(&mut g, &["c2"]).expect("surveil yard 1");
    ord_handles(&mut g, &["c3", "c1"]).expect("surveil top order");
    assert_eq!(lib_handles(&mut g), ["c3", "c1", "bot"]);

    // Surveil 2: graveyard both [@c1, @c2] in one action.
    let mut g = scry_game("SURVEIL ctx.controller, #2", &["c1", "c2", "bot"]);
    ord_handles(&mut g, &["c1", "c2"]).expect("surveil yard all");
    assert_eq!(lib_handles(&mut g), ["bot"]);
}

#[test]
fn ordered_list_drives_hand_to_library_top_ordering() {
    let routine = concat!(
        "LOAD r1, #514; MUL r1, r1, #256; ADD r1, r1, ctx.controller; CHOOSE_HAND r0, #0, r1; MOVE_SET s0, #0, #0; ",
        "SET_OP s1, s0, #1; LOAD r1, #33025; SEARCH r1, #0, ctx.controller; ",
        "SET_OP s1, s0, #3; MOVE_SET s0, #0, #0; MOVE_SET s1, #0, #0; RET"
    );
    let src = format!(
        "scenario hand-to-top-unit\ncites 401.4 608.2c\nsource cr-rule 401.4\nseats 2\n\
         def \"Shelf Two\" sorcery cost {{U}} filter \"creature in-any-zone\" does \"{routine}\"\n\
         def \"Stone\" creature 1/1\n[setup]\ncard p1 hand \"Shelf Two\" as @spell\n\
         card p1 hand \"Stone\" as @h1\ncard p1 hand \"Stone\" as @h2\ncard p1 hand \"Stone\" as @h3\n\
         card p1 library \"Stone\" as @bot\ncard p2 library \"Stone\" x 5\n\
         mana p1 {{U}}\nturn p1 main1\npriority p1\n"
    );
    let sc = dsl::parse(&src).expect("scenario");
    for (pick, want) in [
        (["h2", "h1"], ["h2", "h1", "bot"]),
        (["h1", "h2"], ["h1", "h2", "bot"]),
    ] {
        let mut g = CoreEngine::new();
        g.setup(&sc).expect("setup");
        g.apply(&act(0, Verb::Cast, vec![Arg::Handle("spell".into())]))
            .expect("cast");
        pass_both(&mut g);
        ord_handles(&mut g, &pick).expect("ordered hand-to-top");
        assert_eq!(lib_handles(&mut g), want);
        let r = g.read().expect("game").expect("read");
        assert_eq!(r.decision, Some((0, "priority")), "spell resolved");
    }
}

#[test]
fn set_pick_with_rule_accepts_fewer_than_min_when_remaining_do_not_fit() {
    use gx_prog::op::choose_hand::{AMONG, pack, rule};
    let word = pack(2, 2, AMONG);
    let (top, mid) = (word >> 16, (word >> 8) & 0xff);
    let diff = rule::DIFFERENT_NAME;
    let routine = format!(
        "FOR_EACH_OBJ r2, #0, #3; SET_ADD s0, r2, #0; NEXT #0; \
         LOAD r1, #{top}; MUL r1, r1, #256; ADD r1, r1, #{mid}; \
         MUL r1, r1, #256; ADD r1, r1, ctx.controller; \
         CHOOSE_HAND r0, #{diff}, r1; MOVE_SET s0, #3, #0; RET"
    );
    let src = format!(
        "scenario set-one-of-each-unit\ncites 608.2d\nsource cr-rule 608.2d\nseats 2\n\
         def \"Pick Diff\" sorcery cost {{U}} filter \"creature\" does \"{routine}\"\n\
         def \"Stone\" creature 1/1\n[setup]\ncard p1 hand \"Pick Diff\" as @spell\n\
         card p1 battlefield \"Stone\" as @a\ncard p1 battlefield \"Stone\" as @b\n\
         card p1 library \"Stone\" x 5\ncard p2 library \"Stone\" x 5\n\
         mana p1 {{U}}\nturn p1 main1\npriority p1\n"
    );
    let sc = dsl::parse(&src).expect("scenario");
    let mut g = CoreEngine::new();
    g.setup(&sc).expect("setup");
    g.apply(&act(0, Verb::Cast, vec![Arg::Handle("spell".into())]))
        .expect("cast");
    pass_both(&mut g);
    g.apply(&act(
        0,
        Verb::Choose,
        vec![Arg::Word("list".into()), Arg::Handle("a".into())],
    ))
    .expect("one pick suffices when the other shares its name");
    let r = g.read().expect("game").expect("read");
    assert_eq!(r.decision, Some((0, "priority")), "spell resolved");
}
