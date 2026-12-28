"""Benchmark environment manifest (MASTER_PLAN T5) — every results JSON
carries enough environment context for the numbers to be reproducible
and for cross-run comparisons to be honest.

Fields intentionally degrade to None/"cpu" rather than erroring — a
manifest that crashes the bench on a driverless box is worse than a
missing field.
"""

from __future__ import annotations

import platform
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent


def _git_sha() -> str | None:
    try:
        out = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=REPO,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        return out.stdout.strip() if out.returncode == 0 else None
    except (OSError, subprocess.SubprocessError):
        return None


def _git_dirty() -> bool | None:
    try:
        out = subprocess.run(
            ["git", "status", "--porcelain"],
            cwd=REPO,
            capture_output=True,
            text=True,
            timeout=10,
            check=False,
        )
        return bool(out.stdout.strip()) if out.returncode == 0 else None
    except (OSError, subprocess.SubprocessError):
        return None


def env_manifest(torch=None, agentir=None) -> dict:
    """Environment manifest for a results JSON. `torch`/`agentir` are
    passed by the caller (already-imported modules) so this helper stays
    dependency-free."""
    env = {
        "utc": datetime.now(timezone.utc).isoformat(timespec="seconds"),
        "git_sha": _git_sha(),
        "git_dirty": _git_dirty(),
        "platform": platform.platform(),
        "machine": platform.machine(),
        "cpu": platform.processor() or platform.machine(),
        "python": sys.version.split()[0],
    }
    if agentir is not None:
        env["agentir"] = getattr(agentir, "__version__", "in-place")
    if torch is not None:
        env["torch"] = torch.__version__
        if torch.cuda.is_available():
            dev = torch.cuda.get_device_properties(0)
            env["gpu"] = dev.name
            env["cuda"] = torch.version.cuda
            try:
                env["driver"] = torch._C._cuda_getDriverVersion()
            except (RuntimeError, AttributeError):
                env["driver"] = None
        else:
            env["gpu"] = None
            env["cuda"] = None
            env["driver"] = None
            env["device"] = "cpu"
    return env
