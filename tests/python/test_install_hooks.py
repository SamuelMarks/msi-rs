"""Tests for scripts/install_hooks.py achieving 100% line, function, and branch coverage without pragmas."""

from __future__ import annotations

import importlib
import os
import runpy
import sys
from pathlib import Path
from unittest.mock import MagicMock, patch

repo_root = Path(__file__).resolve().parent.parent.parent
scripts_dir = repo_root / "scripts"
sys.path.insert(0, str(scripts_dir))


def test_get_augmented_env(tmp_path: Path) -> None:
    """Verifies that get_augmented_env prepends existing candidate directories to PATH.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")

    fake_home = tmp_path / "home"
    cargo_bin = fake_home / ".cargo" / "bin"
    cargo_bin.mkdir(parents=True)

    with (
        patch("pathlib.Path.home", return_value=fake_home),
        patch.dict("os.environ", {"PATH": "/usr/bin"}),
    ):
        env = install_hooks.get_augmented_env()
        assert str(cargo_bin) in env["PATH"].split(os.pathsep)

    with (
        patch("pathlib.Path.home", return_value=fake_home),
        patch.dict(
            "os.environ", {"PATH": os.pathsep.join([str(cargo_bin), "/usr/bin"])}
        ),
    ):
        env_existing = install_hooks.get_augmented_env()
        assert env_existing["PATH"].split(os.pathsep).count(str(cargo_bin)) == 1


def test_find_pre_commit_cmd_which() -> None:
    """Verifies find_pre_commit_cmd finds pre-commit executable directly in PATH."""
    install_hooks = importlib.import_module("install_hooks")

    with patch("shutil.which", return_value="/usr/local/bin/pre-commit"):
        cmd = install_hooks.find_pre_commit_cmd({"PATH": "/usr/local/bin"})
        assert cmd == ["/usr/local/bin/pre-commit"]


def test_find_pre_commit_cmd_python_module() -> None:
    """Verifies find_pre_commit_cmd detects python -m pre_commit in current interpreter."""
    install_hooks = importlib.import_module("install_hooks")
    mock_run = MagicMock(returncode=0)

    with (
        patch("shutil.which", return_value=None),
        patch("subprocess.run", return_value=mock_run) as run_spy,
    ):
        cmd = install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"})
        assert cmd == [sys.executable, "-m", "pre_commit"]
        run_spy.assert_called_once_with(
            [sys.executable, "-m", "pre_commit", "--version"],
            capture_output=True,
            text=True,
            env={"PATH": "/usr/bin"},
        )


def test_find_pre_commit_cmd_python_module_nonzero() -> None:
    """Verifies find_pre_commit_cmd returns empty list when python -m pre_commit exits non-zero."""
    install_hooks = importlib.import_module("install_hooks")

    with (
        patch("shutil.which", return_value=None),
        patch("subprocess.run", return_value=MagicMock(returncode=1)),
    ):
        assert install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"}) == []


def test_find_pre_commit_cmd_python3_fallback() -> None:
    """Verifies find_pre_commit_cmd falls back to external python3 binary when sys.executable raises OSError."""
    install_hooks = importlib.import_module("install_hooks")
    lookup = {"python3": "/usr/bin/python3"}

    def mock_which(cmd: str, path: str | None = None) -> str | None:
        """Resolves binary paths from deterministic lookup table.

        Args:
            cmd: Binary name to locate.
            path: Optional PATH override.

        Returns:
            str | None: Resolved fake executable path or None.
        """
        _ = path
        return lookup.get(cmd)

    def mock_run(args: list[str], **kwargs: object) -> MagicMock:
        """Raises OSError for sys.executable and succeeds for /usr/bin/python3.

        Args:
            args: Command argument list.
            **kwargs: Subprocess keyword options.

        Returns:
            MagicMock: Completed process stub.

        Raises:
            OSError: When invoked for `sys.executable`.
        """
        _ = kwargs
        if args[0] == sys.executable:
            raise OSError("module not found")
        return MagicMock(returncode=0)

    with (
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", side_effect=mock_run),
    ):
        assert install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"}) == [
            "/usr/bin/python3",
            "-m",
            "pre_commit",
        ]


def test_find_pre_commit_cmd_python3_nonzero_then_python() -> None:
    """Verifies find_pre_commit_cmd checks python binary when python3 is absent and sys.executable fails."""
    install_hooks = importlib.import_module("install_hooks")
    lookup = {"python": "/usr/bin/python"}

    def mock_which(cmd: str, path: str | None = None) -> str | None:
        """Resolves binary paths from deterministic lookup table.

        Args:
            cmd: Binary name to locate.
            path: Optional PATH override.

        Returns:
            str | None: Resolved fake executable path or None.
        """
        _ = path
        return lookup.get(cmd)

    def mock_run(args: list[str], **kwargs: object) -> MagicMock:
        """Returns non-zero for sys.executable and zero for /usr/bin/python.

        Args:
            args: Command argument list.
            **kwargs: Subprocess keyword options.

        Returns:
            MagicMock: Completed process stub.
        """
        _ = kwargs
        return MagicMock(returncode=1 if args[0] == sys.executable else 0)

    with (
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", side_effect=mock_run),
    ):
        assert install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"}) == [
            "/usr/bin/python",
            "-m",
            "pre_commit",
        ]


def test_find_pre_commit_cmd_python_both_nonzero_and_oserror() -> None:
    """Verifies find_pre_commit_cmd handles both non-zero exit codes and OSErrors on external pythons."""
    install_hooks = importlib.import_module("install_hooks")
    lookup = {"python3": "/usr/bin/python3", "python": "/usr/bin/python"}

    def mock_which(cmd: str, path: str | None = None) -> str | None:
        """Resolves binary paths from deterministic lookup table.

        Args:
            cmd: Binary name to locate.
            path: Optional PATH override.

        Returns:
            str | None: Resolved fake executable path or None.
        """
        _ = path
        return lookup.get(cmd)

    with (
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", return_value=MagicMock(returncode=1)),
    ):
        assert install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"}) == []

    with (
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", side_effect=OSError("spawn failed")),
    ):
        assert install_hooks.find_pre_commit_cmd({"PATH": "/usr/bin"}) == []


def test_main_no_git() -> None:
    """Verifies main exits with error 1 if git binary is not found."""
    install_hooks = importlib.import_module("install_hooks")

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": ""}),
        patch("shutil.which", return_value=None),
    ):
        assert install_hooks.main() == 1


def test_main_success(tmp_path: Path) -> None:
    """Verifies main unsets core.hooksPath, deletes legacy hook, and runs pre-commit install -f.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")

    legacy_hook = tmp_path / ".git" / "hooks" / "pre-commit.legacy"
    legacy_hook.parent.mkdir(parents=True)
    legacy_hook.touch()
    lookup = {"git": "/usr/bin/git", "pre-commit": "/usr/bin/pre-commit"}

    def mock_which(cmd: str, path: str | None = None) -> str | None:
        """Resolves git and pre-commit paths.

        Args:
            cmd: Binary name to locate.
            path: Optional PATH override.

        Returns:
            str | None: Resolved fake executable path or None.
        """
        _ = path
        return lookup.get(cmd)

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", return_value=MagicMock(returncode=0)) as run_spy,
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
    ):
        assert install_hooks.main() == 0
        assert not legacy_hook.exists()
        assert run_spy.call_args_list[0].args[0] == [
            "/usr/bin/git",
            "config",
            "--unset-all",
            "core.hooksPath",
        ]
        assert run_spy.call_args_list[1].args[0] == [
            "/usr/bin/pre-commit",
            "install",
            "-f",
        ]


def test_main_git_config_exception(tmp_path: Path) -> None:
    """Verifies main handles git config unset failure notice gracefully.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")
    lookup = {"git": "/usr/bin/git", "pre-commit": "/usr/bin/pre-commit"}

    def mock_which(cmd: str, path: str | None = None) -> str | None:
        """Resolves git and pre-commit paths.

        Args:
            cmd: Binary name to locate.
            path: Optional PATH override.

        Returns:
            str | None: Resolved fake executable path or None.
        """
        _ = path
        return lookup.get(cmd)

    def mock_run(cmd: list[str], **kwargs: object) -> MagicMock:
        """Raises OSError on git config and succeeds on pre-commit install.

        Args:
            cmd: Command argument list.
            **kwargs: Subprocess keyword options.

        Returns:
            MagicMock: Completed process stub.

        Raises:
            OSError: When `config` appears in `cmd`.
        """
        _ = kwargs
        if "config" in cmd:
            raise OSError("git config error")
        return MagicMock(returncode=0)

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", side_effect=mock_which),
        patch("subprocess.run", side_effect=mock_run),
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
    ):
        assert install_hooks.main() == 0


def test_main_pip_install_fallback(tmp_path: Path) -> None:
    """Verifies main falls back to pip install when pre-commit is not found initially.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")
    first_call = [True]

    def mock_find_cmd(env: dict[str, str]) -> list[str]:
        """Returns empty on first call and resolved binary on second call.

        Args:
            env: Process environment mapping.

        Returns:
            list[str]: Command prefix list.
        """
        _ = env
        if first_call[0]:
            first_call[0] = False
            return []
        return ["/usr/bin/pre-commit"]

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", return_value="/usr/bin/git"),
        patch("install_hooks.find_pre_commit_cmd", side_effect=mock_find_cmd),
        patch("subprocess.run", return_value=MagicMock(returncode=0)),
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
    ):
        assert install_hooks.main() == 0


def test_main_install_failure(tmp_path: Path) -> None:
    """Verifies main reports failure when pip install or pre-commit install fails.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", return_value="/usr/bin/git"),
        patch("install_hooks.find_pre_commit_cmd", return_value=[]),
        patch("subprocess.run", return_value=MagicMock(returncode=1)),
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
    ):
        assert install_hooks.main() == 1

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", return_value="/usr/bin/git"),
        patch(
            "install_hooks.find_pre_commit_cmd", return_value=["/usr/bin/pre-commit"]
        ),
        patch("subprocess.run", return_value=MagicMock(returncode=2)),
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
    ):
        assert install_hooks.main() == 2


def test_main_legacy_hook_unlink_oserror(tmp_path: Path) -> None:
    """Verifies main handles legacy hook unlinking OSError gracefully.

    Args:
        tmp_path: Temporary directory fixture.
    """
    install_hooks = importlib.import_module("install_hooks")

    legacy_hook = tmp_path / ".git" / "hooks" / "pre-commit.legacy"
    legacy_hook.parent.mkdir(parents=True)
    legacy_hook.touch()

    with (
        patch("install_hooks.get_augmented_env", return_value={"PATH": "/usr/bin"}),
        patch("shutil.which", return_value="/usr/bin/git"),
        patch(
            "install_hooks.find_pre_commit_cmd", return_value=["/usr/bin/pre-commit"]
        ),
        patch("subprocess.run", return_value=MagicMock(returncode=0)),
        patch.object(
            Path, "resolve", return_value=tmp_path / "scripts" / "install_hooks.py"
        ),
        patch.object(Path, "unlink", side_effect=OSError("permission denied")),
    ):
        assert install_hooks.main() == 0


def test_install_hooks_run_as_main() -> None:
    """Verifies execution when install_hooks.py is invoked as __main__."""
    script_path = scripts_dir / "install_hooks.py"

    with (
        patch("shutil.which", return_value=None),
        patch.object(sys, "exit") as mock_exit,
    ):
        runpy.run_path(str(script_path), run_name="__main__")
        mock_exit.assert_called_once_with(1)
