"""gx_gen: run tools/gen's generators from the specs for one crate.

Generated code is never committed. A crate's BUILD.bazel calls gx_gen and passes
its `compile_data` and `rustc_env` to rust_library; the crate's sources include
the output with `include!(env!("GX_GEN_LAYOUTS"))` (and `GX_GEN_EVENTS`). Cargo
builds the same files from the crate's build.rs (tools/gen/cargo_gen.rs) and sets
the same variables, so one source line serves both builds. rules_rust makes an
execpath in rustc_env absolute, as include! needs.
"""

def gx_gen(name, crate, events = False):
    """Declares the generator genrules for `crate`.

    Args:
        name: prefix for the genrule targets and their output directory.
        crate: the Cargo crate name the generators take (`gx-state`).
        events: also generate the event kinds, write-sets and facets.

    Returns:
        A struct with `compile_data` and `rustc_env` for rust_library.
    """
    native.genrule(
        name = name + "_layouts",
        srcs = ["//:layout_specs"],
        tools = ["//tools/gen:layouts.py"],
        outs = [name + "/" + crate + "/layouts.rs"],
        cmd = "python3 $(execpath //tools/gen:layouts.py) --out $(RULEDIR)/{d} --specs docs/hld/layouts --crate {c}".format(d = name, c = crate),
    )
    data = [":" + name + "_layouts"]
    env = {"GX_GEN_LAYOUTS": "$(execpath :" + name + "_layouts)"}
    if events:
        native.genrule(
            name = name + "_events",
            srcs = ["//:event_specs"],
            tools = ["//tools/gen:events.py"],
            outs = [name + "/gx-state/events.rs"],
            cmd = "python3 $(execpath //tools/gen:events.py) --out $(RULEDIR)/{d} --spec docs/hld/spec".format(d = name),
        )
        data.append(":" + name + "_events")
        env["GX_GEN_EVENTS"] = "$(execpath :" + name + "_events)"
    return struct(compile_data = data, rustc_env = env)
