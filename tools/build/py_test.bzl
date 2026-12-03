"""Minimal Starlark test rule for stdlib-only Python tests (`python3 -I`)."""

def _gx_py_test_impl(ctx):
    script = ctx.file.src
    out = ctx.actions.declare_file(ctx.label.name + ".sh")
    ctx.actions.write(
        output = out,
        content = "#!/usr/bin/env bash\nset -euo pipefail\nexec python3 -I '{}'\n".format(script.short_path),
        is_executable = True,
    )
    runfiles = ctx.runfiles(files = [script] + ctx.files.data)
    return [DefaultInfo(executable = out, runfiles = runfiles)]

gx_py_test = rule(
    implementation = _gx_py_test_impl,
    attrs = {
        "src": attr.label(allow_single_file = [".py"], mandatory = True),
        "data": attr.label_list(allow_files = True),
    },
    test = True,
)
