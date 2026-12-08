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

def gx_sources(name, scan, base, srcs, also = [], exclude = []):
    """Declares the genrule that lists a crate's source files (tools/gen/sources.py).

    The crate's sources `include!(env!("GX_GEN_SOURCES"))`; Cargo builds the same file
    from the crate's build.rs (cargo_sources.rs). The listed files are read with
    include_str!, so they stay in the library's `srcs` or `compile_data`.

    Args:
        name: the genrule's name; its output is `<name>/sources.rs`.
        scan: directories of .rs files, relative to the package.
        base: names are relative to this directory, relative to the package.
        srcs: every file the scan may list, for the sandbox.
        also: further files to list, relative to the package.
        exclude: files or directories to leave out, relative to the package.

    Returns:
        A struct with `compile_data` and `rustc_env` for rust_library.
    """
    pkg = native.package_name()
    args = ["--scan " + s for s in scan] + ["--also " + s for s in also] + ["--exclude " + s for s in exclude]
    native.genrule(
        name = name,
        srcs = srcs,
        tools = ["//tools/gen:sources.py"],
        outs = [name + "/sources.rs"],
        cmd = "python3 $(execpath //tools/gen:sources.py) --pkg {pkg} --base {base} {args} --out $@".format(
            pkg = pkg,
            base = base,
            args = " ".join(args),
        ),
    )
    return struct(
        compile_data = [":" + name],
        rustc_env = {"GX_GEN_SOURCES": "$(execpath :" + name + ")"},
    )

def gx_lanes(name, dir, order, files):
    """Declares the genrule that lists gx-front's lanes (tools/gen/lanes.py).

    The crate's sources `include!(env!("GX_GEN_LANES"))`; Cargo does the same from build.rs.
    Bazel builds from copies of `files` (a glob) beside the output (`--copy`). Args: `name`,
    `dir` and `order` (package-relative). Returns `compile_data`, `rustc_env`.
    """
    native.genrule(
        name = name,
        srcs = files + [order],
        tools = ["//tools/gen:lanes.py"],
        outs = [name + "/lanes.rs"] + [name + "/" + f.split("/")[-1] for f in files],
        cmd = "python3 $(execpath //tools/gen:lanes.py) --pkg {} --dir {} --order {} --out $(RULEDIR)/{}/lanes.rs --copy".format(native.package_name(), dir, order, name),
    )
    return struct(
        compile_data = [":" + name, ":" + name + "/lanes.rs"],
        rustc_env = {"GX_GEN_LANES": "$(execpath :" + name + "/lanes.rs)"},
    )

def gx_mutant_groups(name, dir, order, files):
    """Declares the genrule that lists gx-scenario's mutant groups (tools/gen/mutant_groups.py).

    The crate's sources `include!(env!("GX_GEN_MUTANT_GROUPS"))`; Cargo does the same from
    build.rs. Bazel builds from copies of `files` (a glob, subdirectories included) beside
    the output (`--copy`). Args: `name`, `dir` and `order` (package-relative). Returns
    `compile_data`, `rustc_env`.
    """
    rel = [f[len(dir) + 1:] for f in files]
    native.genrule(
        name = name,
        srcs = files + [order],
        tools = ["//tools/gen:mutant_groups.py"],
        outs = [name + "/groups.rs"] + [name + "/" + r for r in rel],
        cmd = "python3 $(execpath //tools/gen:mutant_groups.py) --pkg {} --dir {} --order {} --out $(RULEDIR)/{}/groups.rs --copy".format(native.package_name(), dir, order, name),
    )
    return struct(
        compile_data = [":" + name + "/groups.rs"] + [":" + name + "/" + r for r in rel],
        rustc_env = {"GX_GEN_MUTANT_GROUPS": "$(execpath :" + name + "/groups.rs)"},
    )
