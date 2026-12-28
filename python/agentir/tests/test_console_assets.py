"""Drift guard: the console static assets shipped inside the wheel
(``python/agentir/{ui,site,examples}``) must stay byte-identical to the
repo copies in ``ui/``, ``site/assets/`` and ``examples/``. Run
``scripts/sync_console_assets.sh`` after editing them."""
from __future__ import annotations

import filecmp
from pathlib import Path

import pytest

REPO = Path(__file__).resolve().parents[3]
PKG = Path(__file__).resolve().parents[1]

PAIRS = [
    (REPO / "ui", PKG / "ui", {"__pycache__"}),
    (REPO / "examples", PKG / "examples", {"__pycache__"}),
    (REPO / "site" / "assets", PKG / "site" / "assets", set()),
]


def _tree(root: Path, skip: set[str]) -> dict[str, Path]:
    return {
        str(p.relative_to(root)): p
        for p in root.rglob("*")
        if p.is_file() and not (set(p.parts) & skip)
    }


@pytest.mark.parametrize("repo_dir,pkg_dir,skip", PAIRS)
def test_packaged_assets_in_sync(repo_dir: Path, pkg_dir: Path, skip: set[str]):
    if not repo_dir.is_dir():
        pytest.skip("running from an installed wheel — no repo tree to compare")
    repo_files = _tree(repo_dir, skip)
    pkg_files = _tree(pkg_dir, skip)
    if repo_dir.name == "assets":
        # only the UI-facing subset is packaged
        repo_files = {k: v for k, v in repo_files.items()
                      if k in {"tokens.css", "logo-mark.svg"}}
    assert set(repo_files) == set(pkg_files), (
        f"file sets differ: only-in-repo={sorted(set(repo_files) - set(pkg_files))}, "
        f"only-in-package={sorted(set(pkg_files) - set(repo_files))} "
        f"(run scripts/sync_console_assets.sh)"
    )
    diff = [k for k in repo_files
            if not filecmp.cmp(repo_files[k], pkg_files[k], shallow=False)]
    assert not diff, f"stale packaged assets: {diff} (run scripts/sync_console_assets.sh)"


def test_res_dir_prefers_repo_in_checkout():
    from agentir import console
    assert console.UI_DIR == REPO / "ui"


def test_packaged_changelog_in_sync():
    repo = REPO / "CHANGELOG.md"
    pkg = PKG / "CHANGELOG.md"
    if not repo.is_file():
        pytest.skip("no CHANGELOG.md in this checkout")
    assert pkg.is_file(), (
        "packaged CHANGELOG.md missing (run scripts/sync_console_assets.sh)")
    assert filecmp.cmp(repo, pkg, shallow=False), (
        "packaged CHANGELOG.md stale (run scripts/sync_console_assets.sh)")


def test_artifacts_quota_guard(tmp_path):
    from agentir import console
    (tmp_path / "a.air").write_bytes(b"x" * 100)
    cap = console.ARTIFACTS_MAX_BYTES
    try:
        console.ARTIFACTS_MAX_BYTES = 150
        console._check_artifacts_quota(tmp_path, 40)   # 100 + 40 <= 150
        with pytest.raises(ValueError, match="quota"):
            console._check_artifacts_quota(tmp_path, 60)  # 100 + 60 > 150
    finally:
        console.ARTIFACTS_MAX_BYTES = cap
