"""Comprehensive behavioral test suite for scripts/pre_commit.py."""

from __future__ import annotations

import json
import os
import runpy
import subprocess
import sys
from pathlib import Path
from unittest.mock import MagicMock, patch

import pytest

repo_root = Path(__file__).resolve().parent.parent.parent
scripts_dir = repo_root / "scripts"
sys.path.insert(0, str(scripts_dir))

import pre_commit  # noqa: E402


def test_get_repo_root() -> None:
    """Verifies get_repo_root points to the expected repository workspace directory."""
    root = pre_commit.get_repo_root()
    assert root.is_dir()
    assert (root / "Cargo.toml").is_file()


def test_resolve_cargo_target_dir(tmp_path: Path) -> None:
    """Verifies resolve_cargo_target_dir honors explicit overrides, sibling shared targets, and local fallback.

    Args:
        tmp_path: Temporary directory fixture.
    """
    workspace_parent = tmp_path / "repos"
    ws_dir = workspace_parent / "msi-rs"
    ws_dir.mkdir(parents=True)

    explicit_dir = tmp_path / "explicit-target"
    assert (
        pre_commit.resolve_cargo_target_dir(
            ws_dir, env={"CARGO_TARGET_DIR": str(explicit_dir)}
        )
        == explicit_dir
    )

    assert (
        pre_commit.resolve_cargo_target_dir(ws_dir, env={"CARGO_TARGET_DIR": "   "})
        == ws_dir / "target"
    )

    with patch.dict("os.environ", {"CARGO_TARGET_DIR": ""}):
        assert pre_commit.resolve_cargo_target_dir(ws_dir) == ws_dir / "target"

    shared_root = workspace_parent / "shared-cargo-target"
    shared_root.mkdir()
    assert (
        pre_commit.resolve_cargo_target_dir(ws_dir, env={})
        == shared_root.resolve() / "msi-rs-target"
    )

    prev_cwd = Path.cwd()
    try:
        os.chdir(ws_dir)
        assert (
            pre_commit.resolve_cargo_target_dir(Path("."), env={})
            == shared_root.resolve() / "msi-rs-target"
        )
    finally:
        os.chdir(prev_cwd)

    with patch.dict("os.environ", {"CARGO_TARGET_DIR": str(explicit_dir)}):
        assert pre_commit.resolve_cargo_target_dir(ws_dir) == explicit_dir


def test_get_augmented_env(tmp_path: Path) -> None:
    """Verifies get_augmented_env prefixes existing candidate directories to PATH and sets CARGO_TARGET_DIR.

    Args:
        tmp_path: Temporary directory fixture.
    """
    fake_home = tmp_path / "home"
    cargo_bin = fake_home / ".cargo" / "bin"
    cargo_bin.mkdir(parents=True)

    with (
        patch("pathlib.Path.home", return_value=fake_home),
        patch.dict(
            "os.environ",
            {"PATH": os.pathsep.join(["/bin", "/usr/bin"]), "CARGO_TARGET_DIR": ""},
        ),
    ):
        env = pre_commit.get_augmented_env()
        assert str(cargo_bin) in env["PATH"].split(os.pathsep)
        assert env["CARGO_TARGET_DIR"] == ""

        scoped_env = pre_commit.get_augmented_env(tmp_path)
        assert scoped_env["CARGO_TARGET_DIR"] == str(tmp_path / "target")

    with (
        patch("pathlib.Path.home", return_value=fake_home),
        patch.dict(
            "os.environ", {"PATH": os.pathsep.join([str(cargo_bin), "/usr/bin"])}
        ),
    ):
        env_existing = pre_commit.get_augmented_env()
        assert env_existing["PATH"].split(os.pathsep).count(str(cargo_bin)) == 1


def test_run_command_success_and_explicit_env(tmp_path: Path) -> None:
    """Verifies run_command resolves executable via PATH, sets isolated CARGO_TARGET_DIR, and forwards custom envs.

    Args:
        tmp_path: Temporary directory fixture.
    """
    with (
        patch("shutil.which", return_value="/usr/bin/cargo"),
        patch("subprocess.run") as mock_run,
        patch.dict("os.environ", {"CARGO_TARGET_DIR": ""}),
    ):
        pre_commit.run_command(["cargo", "--version"], cwd=tmp_path)
        args, kwargs = mock_run.call_args
        assert args[0] == ["/usr/bin/cargo", "--version"]
        assert kwargs["cwd"] == tmp_path
        assert kwargs["env"]["CARGO_TARGET_DIR"] == str(tmp_path / "target")
        assert kwargs["check"] is True
        assert kwargs["capture_output"] is False

    custom_env = {"PATH": "/custom/bin", "FOO": "BAR"}
    with (
        patch("shutil.which", return_value=None),
        patch("subprocess.run") as mock_run2,
    ):
        pre_commit.run_command(
            ["mycmd", "arg"], cwd=tmp_path, env=custom_env, capture_output=True
        )
        args2, kwargs2 = mock_run2.call_args
        assert args2[0] == ["mycmd", "arg"]
        assert kwargs2["env"] == custom_env
        assert kwargs2["capture_output"] is True


def test_re_stage_git_files_all_paths(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Verifies re_stage_git_files across missing git, non-worktree, explicit files, cached diff, and OSError.

    Args:
        tmp_path: Temporary directory fixture.
        capsys: Pytest stdout/stderr capture fixture.
    """
    with patch("shutil.which", return_value=None):
        pre_commit.re_stage_git_files(tmp_path)

    with (
        patch("shutil.which", return_value="/usr/bin/git"),
        patch("subprocess.run", return_value=MagicMock(returncode=1)),
    ):
        pre_commit.re_stage_git_files(tmp_path)

    target_rs = tmp_path / "file.rs"
    with (
        patch("shutil.which", return_value="/usr/bin/git"),
        patch(
            "subprocess.run",
            side_effect=[MagicMock(returncode=0), MagicMock(returncode=0)],
        ) as mock_run_exp,
    ):
        pre_commit.re_stage_git_files(tmp_path, file_paths=[target_rs])
        assert mock_run_exp.call_args_list[1].args[0] == [
            "/usr/bin/git",
            "add",
            str(target_rs),
        ]

    nl = chr(10)
    (tmp_path / "test1.rs").touch()
    with (
        patch("shutil.which", return_value="/usr/bin/git"),
        patch(
            "subprocess.run",
            side_effect=[
                MagicMock(returncode=0),
                MagicMock(returncode=0, stdout=f"test1.rs{nl}missing.rs{nl}"),
                MagicMock(returncode=0),
            ],
        ) as mock_run_diff,
    ):
        pre_commit.re_stage_git_files(tmp_path)
        assert mock_run_diff.call_args_list[2].args[0] == [
            "/usr/bin/git",
            "add",
            "test1.rs",
        ]

    with (
        patch("shutil.which", return_value="/usr/bin/git"),
        patch(
            "subprocess.run",
            side_effect=[MagicMock(returncode=0), MagicMock(returncode=1)],
        ),
    ):
        pre_commit.re_stage_git_files(tmp_path)

    with (
        patch("shutil.which", return_value="/usr/bin/git"),
        patch("subprocess.run", side_effect=OSError("git spawn failure")),
    ):
        pre_commit.re_stage_git_files(tmp_path)
        captured = capsys.readouterr()
        assert "failed to re-stage git files" in captured.err


def test_hooks_command_arguments(tmp_path: Path) -> None:
    """Verifies exact CLI argument vectors invoked by fmt, build, clippy, test, mypy, and pytest hooks.

    Args:
        tmp_path: Temporary directory fixture.
    """
    with patch("pre_commit.run_command") as mock_fmt:
        assert pre_commit.hook_fmt(tmp_path) == 0
        assert mock_fmt.call_args_list[0].args[0] == ["cargo", "fmt", "--all"]
        assert mock_fmt.call_args_list[1].args[0] == [
            "cargo",
            "fmt",
            "--all",
            "--",
            "--check",
        ]

    with patch("pre_commit.run_command") as mock_build:
        assert pre_commit.hook_build(tmp_path) == 0
        mock_build.assert_called_once_with(
            ["cargo", "build", "--workspace", "--all-targets"], cwd=tmp_path
        )

    with patch("pre_commit.run_command") as mock_clippy:
        assert pre_commit.hook_clippy(tmp_path) == 0
        clippy_args = mock_clippy.call_args.args[0]
        assert clippy_args[:4] == ["cargo", "clippy", "--workspace", "--all-targets"]
        assert "-D" in clippy_args and "warnings" in clippy_args
        assert "clippy::pedantic" in clippy_args
        assert "clippy::indexing_slicing" in clippy_args
        assert "clippy::arithmetic_side_effects" in clippy_args

    with patch("pre_commit.run_command") as mock_test:
        assert pre_commit.hook_test(tmp_path) == 0
        mock_test.assert_called_once_with(
            ["cargo", "test", "--workspace", "--all-targets"], cwd=tmp_path
        )

    with patch("pre_commit.run_command") as mock_mypy:
        assert pre_commit.hook_mypy(tmp_path) == 0
        mock_mypy.assert_called_once_with(
            [
                sys.executable,
                "-m",
                "mypy",
                "--strict",
                "crates/msi-python/python/msi",
                "scripts",
                "tests/python",
            ],
            cwd=tmp_path,
        )

    with patch("pre_commit.run_command") as mock_pytest:
        assert pre_commit.hook_pytest(tmp_path) == 0
        pytest_args = mock_pytest.call_args.args[0]
        assert "--cov-branch" in pytest_args
        assert "--cov-fail-under=100" in pytest_args
        assert "--cov=msi" in pytest_args


def test_badge_color_and_format_pct() -> None:
    """Verifies shields.io color thresholds and percentage formatting."""
    assert pre_commit.get_badge_color(98.0) == "brightgreen"
    assert pre_commit.get_badge_color(95.0) == "brightgreen"
    assert pre_commit.get_badge_color(92.0) == "green"
    assert pre_commit.get_badge_color(90.0) == "green"
    assert pre_commit.get_badge_color(85.0) == "yellowgreen"
    assert pre_commit.get_badge_color(80.0) == "yellowgreen"
    assert pre_commit.get_badge_color(75.0) == "yellow"
    assert pre_commit.get_badge_color(70.0) == "yellow"
    assert pre_commit.get_badge_color(65.0) == "orange"
    assert pre_commit.get_badge_color(60.0) == "orange"
    assert pre_commit.get_badge_color(50.0) == "red"

    assert pre_commit.format_pct(100.0) == "100%"
    assert pre_commit.format_pct(99.98) == "100%"
    assert pre_commit.format_pct(95.0) == "95%"
    assert pre_commit.format_pct(88.5) == "88.5%"


def test_calculate_doc_coverage(tmp_path: Path) -> None:
    """Verifies calculate_doc_coverage across forced runs, empty items, and corrupted JSON.

    Args:
        tmp_path: Temporary directory fixture.
    """
    doc_dir = tmp_path / "target" / "doc"
    doc_dir.mkdir(parents=True)
    (doc_dir / "old.json").write_text("{}", encoding="utf-8")

    def mock_run_cmd(
        cmd: list[str], cwd: Path, env: dict[str, str] | None = None
    ) -> None:
        """Writes synthetic rustdoc coverage JSON report.

        Args:
            cmd: Command argument list.
            cwd: Working directory.
            env: Optional environment dictionary.
        """
        assert "+nightly" in cmd and "doc" in cmd
        assert "--target-dir" in cmd and str(tmp_path / "target") in cmd
        assert cwd == tmp_path
        assert env is not None and "--coverage" in env["RUSTDOCFLAGS"]
        assert env["CARGO_TARGET_DIR"] == str(tmp_path / "target")
        report = {
            "crate_a": {"total": 50, "with_docs": 45},
            "crate_b": {"total": 50, "with_docs": 45},
            "ignored": "not a dict",
        }
        (doc_dir / "report.json").write_text(json.dumps(report), encoding="utf-8")

    with patch.dict("os.environ", {"CARGO_TARGET_DIR": ""}):
        with (
            patch("pre_commit.run_command", side_effect=mock_run_cmd),
            patch("pathlib.Path.unlink", side_effect=OSError("unlink error")),
        ):
            assert pre_commit.calculate_doc_coverage(tmp_path, force_run=True) == 90.0

        # Normal unlink success branch on subsequent forced run, plus zero-item report
        for jf in doc_dir.glob("*.json"):
            jf.unlink()
        (doc_dir / "empty.json").write_text("{}", encoding="utf-8")
        assert pre_commit.calculate_doc_coverage(tmp_path, force_run=False) == 100.0

        with patch("pre_commit.run_command"):
            assert pre_commit.calculate_doc_coverage(tmp_path, force_run=True) == 100.0

        # Non-existent doc_dir with force_run=False triggers generation
        missing_root = tmp_path / "no_doc_dir"
        missing_root.mkdir()
        with patch("pre_commit.run_command") as mock_gen:
            assert (
                pre_commit.calculate_doc_coverage(missing_root, force_run=False)
                == 100.0
            )
            mock_gen.assert_called_once()

        (doc_dir / "bad.json").write_text("invalid json", encoding="utf-8")
        with pytest.raises(RuntimeError, match="Failed to parse rustdoc JSON"):
            pre_commit.calculate_doc_coverage(tmp_path, force_run=False)


def test_coverage_metrics_and_branch_enforcement(tmp_path: Path) -> None:
    """Verifies --branch invocation, branches.count==0 rejection, and hook_coverage 100% gate.

    Args:
        tmp_path: Temporary directory fixture.
    """
    cov_path = tmp_path / "target" / "llvm-cov" / "coverage.json"
    cov_path.parent.mkdir(parents=True)
    cov_path.write_text("{}", encoding="utf-8")

    def mock_run_cov(cmd: list[str], cwd: Path) -> None:
        """Verifies --branch flag and writes llvm-cov JSON summary.

        Args:
            cmd: Command argument list.
            cwd: Working directory.
        """
        assert "+nightly" in cmd and "--branch" in cmd
        assert "--exclude" not in cmd
        assert cwd == tmp_path
        payload = {
            "data": [
                {
                    "totals": {
                        "lines": {"count": 200, "covered": 190, "percent": 95.0},
                        "functions": {"count": 50, "covered": 49, "percent": 98.0},
                        "branches": {"count": 100, "covered": 92, "percent": 92.0},
                    }
                }
            ]
        }
        cov_path.write_text(json.dumps(payload), encoding="utf-8")

    with (
        patch("pre_commit.run_command", side_effect=mock_run_cov),
        patch("pathlib.Path.unlink", side_effect=OSError("cannot delete")),
    ):
        assert pre_commit.calculate_test_coverage(tmp_path, force_run=True) == 92.0

    # hook_coverage fails (returns 1) when functions/lines/branches < 100%
    assert pre_commit.hook_coverage(tmp_path, force_run=False) == 1

    # Normal unlink + 100% across all three metrics passes hook_coverage
    full_payload = {
        "data": [
            {
                "totals": {
                    "lines": {"count": 100, "covered": 100, "percent": 100.0},
                    "functions": {"count": 25, "covered": 25, "percent": 100.0},
                    "branches": {"count": 40, "covered": 40, "percent": 100.0},
                }
            }
        ]
    }
    with patch(
        "pre_commit.run_command",
        side_effect=lambda cmd, cwd: cov_path.write_text(
            json.dumps(full_payload), encoding="utf-8"
        ),
    ):
        assert pre_commit.hook_coverage(tmp_path, force_run=True) == 0

    # Missing branch metrics (count == 0) MUST raise RuntimeError instead of falling back to line_pct!
    no_branch_payload = {
        "data": [
            {
                "totals": {
                    "lines": {"count": 100, "covered": 100, "percent": 100.0},
                    "branches": {"count": 0, "covered": 0, "percent": 0.0},
                }
            }
        ]
    }
    cov_path.write_text(json.dumps(no_branch_payload), encoding="utf-8")
    with pytest.raises(RuntimeError, match="Branch coverage metrics missing"):
        pre_commit.calculate_test_coverage(tmp_path, force_run=False)

    # Missing cov_path with force_run=False triggers generation
    cov_path.unlink()
    with patch(
        "pre_commit.run_command",
        side_effect=lambda cmd, cwd: cov_path.write_text(
            json.dumps(full_payload), encoding="utf-8"
        ),
    ):
        assert pre_commit.calculate_test_coverage(tmp_path, force_run=False) == 100.0


def test_update_readme_shields_branches(tmp_path: Path) -> None:
    """Verifies update_readme_shields across missing file, title-less file, doc-only, test-only, and idempotent updates.

    Args:
        tmp_path: Temporary directory fixture.
    """
    assert not pre_commit.update_readme_shields(tmp_path, 100.0, 100.0)

    nl = chr(10)
    readme = tmp_path / "README.md"
    readme.write_text(f"# Project Title{nl}{nl}Some description.{nl}", encoding="utf-8")
    assert pre_commit.update_readme_shields(tmp_path, 95.0, 90.0)
    updated = readme.read_text(encoding="utf-8")
    assert "doc%20coverage-95%25-brightgreen" in updated
    assert "test%20coverage-90%25-green" in updated
    assert not pre_commit.update_readme_shields(tmp_path, 95.0, 90.0)

    readme.write_text(
        f"# Title{nl}{nl}[![% doc coverage](https://img.shields.io/old)](#){nl}",
        encoding="utf-8",
    )
    assert pre_commit.update_readme_shields(tmp_path, 100.0, 100.0)
    assert "test%20coverage-100%25-brightgreen" in readme.read_text(encoding="utf-8")

    readme.write_text(
        f"# Title{nl}{nl}[![% test coverage](https://img.shields.io/old)](#){nl}",
        encoding="utf-8",
    )
    assert pre_commit.update_readme_shields(tmp_path, 100.0, 100.0)
    assert "doc%20coverage-100%25-brightgreen" in readme.read_text(encoding="utf-8")


def test_hook_shields_and_hook_all(tmp_path: Path) -> None:
    """Verifies hook_shields and hook_all (both passing and failing coverage gate).

    Args:
        tmp_path: Temporary directory fixture.
    """
    with (
        patch("pre_commit.calculate_doc_coverage", return_value=98.0) as mock_doc,
        patch("pre_commit.calculate_test_coverage", return_value=97.0) as mock_test,
        patch("pre_commit.update_readme_shields") as mock_update,
    ):
        assert pre_commit.hook_shields(tmp_path, force_run=True) == 0
        mock_doc.assert_called_once_with(tmp_path, force_run=True)
        mock_test.assert_called_once_with(tmp_path, force_run=True)
        mock_update.assert_called_once_with(tmp_path, 98.0, 97.0)

    with (
        patch("pre_commit.hook_fmt") as mock_fmt,
        patch("pre_commit.hook_build") as mock_build,
        patch("pre_commit.hook_clippy") as mock_clippy,
        patch("pre_commit.hook_test") as mock_test_h,
        patch("pre_commit.hook_mypy") as mock_mypy,
        patch("pre_commit.hook_pytest") as mock_pytest,
        patch("pre_commit.hook_patterns", return_value=0) as mock_patterns,
        patch("pre_commit.hook_coverage", return_value=0) as mock_cov,
        patch("pre_commit.hook_shields") as mock_shields,
    ):
        assert pre_commit.hook_all(tmp_path) == 0
        mock_fmt.assert_called_once_with(tmp_path)
        mock_patterns.assert_called_once_with(tmp_path)
        mock_build.assert_called_once_with(tmp_path)
        mock_clippy.assert_called_once_with(tmp_path)
        mock_test_h.assert_called_once_with(tmp_path)
        mock_mypy.assert_called_once_with(tmp_path)
        mock_pytest.assert_called_once_with(tmp_path)
        mock_cov.assert_called_once_with(tmp_path, force_run=True)
        mock_shields.assert_called_once_with(tmp_path, force_run=False)

    with (
        patch("pre_commit.hook_fmt"),
        patch("pre_commit.hook_patterns", return_value=1),
        patch("pre_commit.hook_build") as mock_build_skipped,
    ):
        assert pre_commit.hook_all(tmp_path) == 1
        mock_build_skipped.assert_not_called()

    with (
        patch("pre_commit.hook_fmt"),
        patch("pre_commit.hook_patterns", return_value=0),
        patch("pre_commit.hook_build"),
        patch("pre_commit.hook_clippy"),
        patch("pre_commit.hook_test"),
        patch("pre_commit.hook_mypy"),
        patch("pre_commit.hook_pytest"),
        patch("pre_commit.hook_coverage", return_value=1),
        patch("pre_commit.hook_shields") as mock_shields_skipped,
    ):
        assert pre_commit.hook_all(tmp_path) == 1
        mock_shields_skipped.assert_not_called()


def test_hook_patterns_real_repo_and_violations(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Verifies hook_patterns passes on the real workspace and rejects all 5 forbidden patterns.

    Args:
        tmp_path: Temporary directory fixture.
        capsys: Pytest stdout/stderr capture fixture.
    """
    assert pre_commit.hook_patterns(repo_root) == 0
    assert pre_commit.hook_patterns(tmp_path) == 0

    bad_rs = tmp_path / "crates" / "demo" / "src" / "lib.rs"
    bad_rs.parent.mkdir(parents=True)
    bad_rs.write_text(
        "\n".join(
            [
                "#![cfg_attr(test, allow(clippy::panic))]",
                "fn a() -> Result<(), Box<dyn std::error::Error>> { Ok(()) }",
                "fn b() -> Result<i32, String> { Ok(1) }",
                "fn c() -> Result<i32, (i32, String)> { Ok(1) }",
            ]
        ),
        encoding="utf-8",
    )

    bad_py = tmp_path / "scripts" / "bad.py"
    bad_py.parent.mkdir(parents=True)
    pragma_tag = "pragma"
    bad_py.write_text(f"x = 1  # {pragma_tag}: no cover\n", encoding="utf-8")

    assert pre_commit.hook_patterns(tmp_path) == 1
    err_out = capsys.readouterr().err
    assert "Box<dyn Error>" in err_out
    assert "Result<_, String>" in err_out
    assert "Result<_, (i32, String)>" in err_out
    assert "cfg_attr(test, allow(...))" in err_out
    assert "forbidden coverage pragma" in err_out


def test_ast_doc_coverage_auditors_and_hook_docs(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    """Verifies Rust, Python AST, and C-header Doxygen auditors across compliant and failing inputs.

    Args:
        tmp_path: Temporary directory fixture.
        capsys: Pytest stdout/stderr capture fixture.
    """
    # Empty root has 0 items and passes hook_docs
    assert pre_commit.audit_ast_doc_coverage(tmp_path) == (0, 0, [])
    assert pre_commit.hook_docs(tmp_path) == 0

    # Parser edge cases on malformed and complex fn signatures
    assert pre_commit._split_top_level_commas("a: i32,, b: Vec<u8>,") == [
        "a: i32",
        "b: Vec<u8>",
    ]
    assert pre_commit._parse_rust_fn_signature("struct NotAFn") is None
    assert pre_commit._parse_rust_fn_signature("fn missing_parens") is None
    assert pre_commit._parse_rust_fn_signature(
        "fn spaced <T: Into<Vec<u8>>> (x: T)"
    ) == (
        "spaced",
        "x: T",
        "",
    )
    assert pre_commit._check_rust_fn_doc(Path("a.rs"), 1, "struct X", [], "") == []

    # Compliant Rust, Python, and C-header tree
    good_root = tmp_path / "good"
    rs_file = good_root / "crates" / "demo" / "src" / "lib.rs"
    rs_file.parent.mkdir(parents=True)
    rs_file.write_text(
        "\n".join(
            [
                "//! Demo crate documentation.",
                "",
                "/// Documented struct.",
                "pub struct Demo;",
                "",
                "/// Variadic C callback.",
                "",
                "/// # Safety",
                "///",
                "/// Valid C ABI call.",
                'pub unsafe extern "C" fn variadic(_ignored: i32, ...) {}',
                "",
                "/// Computes output for `input` using `cb`.",
                "///",
                "/// # Arguments",
                "///",
                "/// * `input` - Mutable slice count.",
                "/// * `cb` - Callback `(usize, usize)` mapper.",
                "///",
                "/// # Returns",
                "///",
                "/// Incremented `usize` result.",
                "///",
                "/// # Errors",
                "///",
                "/// Returns `MsiError` when validation fails.",
                "///",
                "/// # Safety",
                "///",
                "/// Caller guarantees invariant.",
                "#[must_use]",
                "pub unsafe fn compute<T: Copy>(",
                "    &self,",
                "    mut input: usize,",
                "    cb: fn(usize, usize) -> usize,",
                ") -> Result<usize, MsiError> {",
                "    Ok(cb(input, 1))",
                "}",
                "",
                "/// Python constructor.",
                "#[new]",
                "pub fn py_new(py: Python<'_>, val: i32) -> PyResult<Self> { todo!() }",
                "",
                "/// Trait prototype.",
                "pub fn proto(x: i32) -> i32;",
                "",
                "/// Unit test.",
                "#[test]",
                "fn test_it() {}",
                "/// Trailing orphan doc comment at EOF.",
            ]
        ),
        encoding="utf-8",
    )

    py_file = good_root / "scripts" / "tool.py"
    py_file.parent.mkdir(parents=True)
    py_file.write_text(
        "\n".join(
            [
                '"""Tool script docstring."""',
                "",
                "def untyped_noop():",
                '    """No annotations needed."""',
                "    return None",
                "",
                "class Helper:",
                '    """Helper class docstring."""',
                "",
                "    def __init__(self, name: str) -> None:",
                '        """Initializes Helper.',
                "",
                "        Args:",
                "            name: Instance label.",
                '        """',
                "        self.name = name",
                "",
                "    def run(self, *items: str, **opts: int) -> int:",
                '        """Executes helper.',
                "",
                "        Args:",
                "            *items: Positional items.",
                "            **opts: Keyword options.",
                "",
                "        Returns:",
                "            Item count.",
                "",
                "        Raises:",
                "            ValueError: If items is empty.",
                '        """',
                "        def inner() -> None:",
                '            """Nested helper.',
                "",
                "            Raises:",
                "                RuntimeError: Always raised.",
                '            """',
                "            raise RuntimeError('nested')",
                "        if not items:",
                "            raise ValueError('empty')",
                "        return len(items) + len(opts)",
            ]
        ),
        encoding="utf-8",
    )

    c_hdr = good_root / "crates" / "msi-ffi" / "include" / "msi.h"
    c_hdr.parent.mkdir(parents=True)
    c_hdr.write_text(
        "\n".join(
            [
                "/** @file msi.h",
                " *  @brief Public C header.",
                " */",
                "#ifndef MSI_H",
                "#define MSI_H",
                "#define MSI_API",
                "/** @brief Success code. */",
                "#define MSI_OK 0",
                "typedef int MsiCode; /**< Status code typedef. */",
                "/**",
                " * @brief Closes handle.",
                " * @param handle Active handle.",
                " */",
                "void msi_close(int handle);",
                "/**",
                " * @brief Queries version.",
                " * @return Schema version.",
                " */",
                "int msi_version(void);",
                "#endif",
            ]
        ),
        encoding="utf-8",
    )
    assert pre_commit.hook_docs(good_root) == 0

    # Violation tree exercising every failure branch across Rust, Python, and C
    bad_root = tmp_path / "bad"
    bad_rs = bad_root / "crates" / "bad" / "src" / "lib.rs"
    bad_rs.parent.mkdir(parents=True)
    taut_arg = "The " + "x argument."
    bad_rs.write_text(
        "\n".join(
            [
                f"/// Bad fn. {taut_arg}",
                "pub unsafe fn broken(a: i32, b: i32) -> Result<i32, MsiError> { Ok(a + b) }",
                "/// Partial args.",
                "/// # Arguments",
                "/// * `a` - First integer.",
                "pub fn missing_second_arg(a: i32, b: i32) {}",
            ]
        ),
        encoding="utf-8",
    )

    bad_py = bad_root / "scripts" / "bad.py"
    bad_py.parent.mkdir(parents=True)
    bad_py.write_text(
        "\n".join(
            [
                "class NoDocClass:",
                "    pass",
                "",
                "def no_args_ret_raise(x: int) -> int:",
                '    """Summary only."""',
                "    raise ValueError('bad')",
                "",
                "def missing_param(x: int, undoc_param: int) -> None:",
                '    """Has Args header.',
                "",
                "    Args:",
                "        x: Documented.",
                '    """',
            ]
        ),
        encoding="utf-8",
    )

    bad_hdr = bad_root / "crates" / "msi-ffi" / "include" / "bad.h"
    bad_hdr.parent.mkdir(parents=True)
    bad_hdr.write_text(
        "\n".join(
            [
                "#define UNDOCUMENTED_MACRO 1",
                "int msi_no_doc(int alpha);",
                "/** @brief Missing param and return. */",
                "int msi_incomplete(int beta, ...);",
            ]
        ),
        encoding="utf-8",
    )

    assert pre_commit.hook_docs(bad_root) == 1
    err_text = capsys.readouterr().err
    assert "missing //! module documentation" in err_text
    assert "tautological placeholder doc" in err_text
    assert "missing # Safety" in err_text
    assert "missing # Arguments" in err_text
    assert "missing # Returns" in err_text
    assert "missing # Errors" in err_text
    assert "missing parameter `b`" in err_text
    assert "module missing docstring" in err_text
    assert "`NoDocClass` missing docstring" in err_text
    assert "missing Args:" in err_text
    assert "missing Returns:" in err_text
    assert "missing Raises:" in err_text
    assert "missing parameter `undoc_param` in Args:" in err_text
    assert "missing @file" in err_text
    assert "missing @brief" in err_text
    assert "missing @return" in err_text
    assert "missing @param beta" in err_text

    # Verify hook_all aborts early when hook_docs returns non-zero
    with (
        patch("pre_commit.hook_fmt", return_value=0),
        patch("pre_commit.hook_patterns", return_value=0),
        patch("pre_commit.hook_docs", return_value=1),
    ):
        assert pre_commit.hook_all(tmp_path) == 1


def test_main_stages_and_entrypoint() -> None:
    """Verifies main dispatches every CLI stage and handles CalledProcessError exit codes."""
    for stage in [
        "fmt",
        "patterns",
        "docs",
        "build",
        "clippy",
        "test",
        "mypy",
        "pytest",
        "coverage",
        "shields",
        "all",
    ]:
        with (
            patch.object(sys, "argv", ["pre_commit.py", stage]),
            patch(f"pre_commit.hook_{stage}", return_value=0) as mock_stage,
        ):
            assert pre_commit.main() == 0
            mock_stage.assert_called_once()

    err_list = subprocess.CalledProcessError(1, ["cargo", "test"])
    with (
        patch.object(sys, "argv", ["pre_commit.py", "test"]),
        patch("pre_commit.hook_test", side_effect=err_list),
    ):
        assert pre_commit.main() == 1

    err_str = subprocess.CalledProcessError(2, "cargo test")
    with (
        patch.object(sys, "argv", ["pre_commit.py", "test"]),
        patch("pre_commit.hook_test", side_effect=err_str),
    ):
        assert pre_commit.main() == 2

    script_path = scripts_dir / "pre_commit.py"
    with (
        patch("shutil.which", return_value="/usr/bin/cargo"),
        patch("subprocess.run", return_value=MagicMock(returncode=0)),
        patch.object(sys, "argv", ["pre_commit.py", "fmt"]),
        patch.object(sys, "exit") as mock_exit,
    ):
        runpy.run_path(str(script_path), run_name="__main__")
        mock_exit.assert_called_once_with(0)
