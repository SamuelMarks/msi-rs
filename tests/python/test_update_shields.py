"""Tests for scripts/update-shields.py verifying both --force and --no-force CLI flags."""

from __future__ import annotations

import importlib
import runpy
import sys
from pathlib import Path
from unittest.mock import patch

repo_root = Path(__file__).resolve().parent.parent.parent
scripts_dir = repo_root / "scripts"
sys.path.insert(0, str(scripts_dir))


def test_update_shields_main_force_and_no_force() -> None:
    """Verifies update_shields main forwards --force (True) and --no-force (False) accurately."""
    update_shields = importlib.import_module("update-shields")

    with (
        patch.object(update_shields, "get_repo_root", return_value=repo_root),
        patch.object(
            update_shields, "calculate_doc_coverage", return_value=100.0
        ) as mock_doc,
        patch.object(
            update_shields, "calculate_test_coverage", return_value=100.0
        ) as mock_test,
        patch.object(update_shields, "update_readme_shields") as mock_update,
        patch.object(
            sys, "argv", ["update-shields.py", "--repo-root", str(repo_root), "--force"]
        ),
    ):
        assert update_shields.main() == 0
        mock_doc.assert_called_once_with(repo_root, force_run=True)
        mock_test.assert_called_once_with(repo_root, force_run=True)
        mock_update.assert_called_once_with(repo_root, 100.0, 100.0)

    with (
        patch.object(update_shields, "get_repo_root", return_value=repo_root),
        patch.object(
            update_shields, "calculate_doc_coverage", return_value=99.5
        ) as mock_doc_cached,
        patch.object(
            update_shields, "calculate_test_coverage", return_value=98.0
        ) as mock_test_cached,
        patch.object(update_shields, "update_readme_shields") as mock_update_cached,
        patch.object(
            sys,
            "argv",
            ["update-shields.py", "--repo-root", str(repo_root), "--no-force"],
        ),
    ):
        assert update_shields.main() == 0
        mock_doc_cached.assert_called_once_with(repo_root, force_run=False)
        mock_test_cached.assert_called_once_with(repo_root, force_run=False)
        mock_update_cached.assert_called_once_with(repo_root, 99.5, 98.0)


def test_update_shields_run_as_main() -> None:
    """Verifies execution when update-shields.py is invoked as __main__ with and without scripts_dir in sys.path."""
    script_path = scripts_dir / "update-shields.py"

    orig_path = list(sys.path)
    try:
        sys.path = [p for p in sys.path if str(scripts_dir) != p]
        with (
            patch("pre_commit.get_repo_root", return_value=repo_root),
            patch("pre_commit.calculate_doc_coverage", return_value=100.0),
            patch("pre_commit.calculate_test_coverage", return_value=100.0),
            patch("pre_commit.update_readme_shields"),
            patch.object(sys, "argv", ["update-shields.py", "--no-force"]),
            patch.object(sys, "exit") as mock_exit,
        ):
            runpy.run_path(str(script_path), run_name="__main__")
            mock_exit.assert_called_once_with(0)
    finally:
        sys.path = orig_path

    with (
        patch("pre_commit.get_repo_root", return_value=repo_root),
        patch("pre_commit.calculate_doc_coverage", return_value=100.0),
        patch("pre_commit.calculate_test_coverage", return_value=100.0),
        patch("pre_commit.update_readme_shields"),
        patch.object(sys, "argv", ["update-shields.py"]),
        patch.object(sys, "exit") as mock_exit2,
    ):
        runpy.run_path(str(script_path), run_name="__main__")
        mock_exit2.assert_called_once_with(0)
