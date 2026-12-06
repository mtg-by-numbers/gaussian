"""jobs.py: the job budget for Python callers, read from tools/lib/jobs.sh.

`job_budget()` runs `gx_jobs` there, so the order (GX_JOBS, CARGO_BUILD_JOBS, then the default)
and the default live in jobs.sh alone. Import with the tools/lib directory on sys.path.
"""
import os
import subprocess

JOBS_SH = os.path.join(os.path.dirname(os.path.abspath(__file__)), "jobs.sh")


def job_budget(env=None):
    """The budget as a string, for `env` (default: this process's environment)."""
    p = subprocess.run(
        ["bash", "-c", '. "$1" && gx_jobs', "_", JOBS_SH],
        capture_output=True, text=True, check=True, env=env,
    )
    return p.stdout.strip()
