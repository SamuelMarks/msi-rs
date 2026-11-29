#!/usr/bin/env python3
"""Cross-platform Pre-commit Hook Pipeline for msi-rs.

Performs:
1. Code formatting auto-fix and check (cargo fmt)
2. Compilation and build check (cargo build)
3. Strong pedantic linting (cargo clippy)
4. Unit and integration test suite execution (cargo test)
5. Strict Python static typing (mypy --strict) and 100% branch-covered pytest
6. True Rust function, line, and branch coverage gate (cargo +nightly llvm-cov --branch)
7. Doc & test coverage calculation and shield updates in README.md
"""

from __future__ import annotations

import argparse
import ast
import json
import os
import re
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from pathlib import Path


def get_repo_root() -> Path:
    """Returns the workspace root directory.

    Returns:
        Path: Absolute path to the repository root.
    """
    return Path(__file__).resolve().parent.parent


def resolve_cargo_target_dir(
    repo_root: Path,
    env: Mapping[str, str] | None = None,
) -> Path:
    """Resolves an isolated Cargo target directory for `repo_root`.

    Honors a non-empty `CARGO_TARGET_DIR` override when present. Otherwise
    selects `<repo_root.parent>/shared-cargo-target/<repo_root.name>-target`
    when a sibling `shared-cargo-target` directory exists, falling back to
    `<repo_root>/target` so builds never contend on a global shared lock.

    Args:
        repo_root: Repository root directory.
        env: Optional environment variable mapping to inspect.

    Returns:
        Path: Isolated Cargo target directory path.
    """
    source_env: Mapping[str, str] = os.environ if env is None else env
    explicit = source_env.get("CARGO_TARGET_DIR", "").strip()
    if explicit:
        return Path(explicit)

    resolved_root = repo_root.resolve()
    shared_root = resolved_root.parent / "shared-cargo-target"
    if shared_root.is_dir():
        return shared_root / f"{resolved_root.name}-target"

    return repo_root / "target"


def get_augmented_env(repo_root: Path | None = None) -> dict[str, str]:
    """Returns os.environ augmented with standard cargo paths and an isolated target directory.

    Args:
        repo_root: Optional repository root directory used to set an isolated
            `CARGO_TARGET_DIR` when unset.

    Returns:
        dict[str, str]: Environment variable mapping with Cargo/Homebrew paths prepended.
    """
    env = dict(os.environ)
    cargo_bin = Path.home() / ".cargo" / "bin"
    current_path = env.get("PATH", "")
    paths = current_path.split(os.pathsep)

    candidate_dirs = [
        cargo_bin,
        Path("/opt/homebrew/bin"),
        Path("/usr/local/bin"),
    ]
    for d in candidate_dirs:
        if d.exists() and str(d) not in paths:
            paths.insert(0, str(d))

    env["PATH"] = os.pathsep.join(paths)
    if repo_root is not None:
        env["CARGO_TARGET_DIR"] = str(resolve_cargo_target_dir(repo_root, env))
    return env


def run_command(
    cmd: list[str],
    cwd: Path,
    env: dict[str, str] | None = None,
    capture_output: bool = False,
) -> subprocess.CompletedProcess[str]:
    """Runs a shell command cross-platform and raises CalledProcessError on failure.

    Args:
        cmd: Command and argument list to execute.
        cwd: Working directory for subprocess execution.
        env: Optional environment variable overrides.
        capture_output: Whether to capture stdout and stderr.

    Returns:
        subprocess.CompletedProcess[str]: Completed subprocess result.

    Raises:
        subprocess.CalledProcessError: If the command exits with a non-zero status code.
    """
    if env is None:
        env = get_augmented_env(cwd)

    executable = cmd[0]
    resolved = shutil.which(executable, path=env.get("PATH"))
    if resolved:
        cmd = [resolved] + cmd[1:]

    return subprocess.run(
        cmd,
        cwd=cwd,
        env=env,
        check=True,
        capture_output=capture_output,
        text=True,
    )


def re_stage_git_files(repo_root: Path, file_paths: list[Path] | None = None) -> None:
    """Re-stages files in git index if git repository is present.

    Args:
        repo_root: Repository root directory.
        file_paths: Optional explicit list of file paths to stage.
    """
    git_bin = shutil.which("git", path=get_augmented_env().get("PATH"))
    if not git_bin:
        return

    try:
        is_git = subprocess.run(
            [git_bin, "rev-parse", "--is-inside-work-tree"],
            cwd=repo_root,
            capture_output=True,
            text=True,
        )
        if is_git.returncode != 0:
            return

        if file_paths:
            for fp in file_paths:
                subprocess.run([git_bin, "add", str(fp)], cwd=repo_root, check=False)
        else:
            staged = subprocess.run(
                [git_bin, "diff", "--cached", "--name-only", "--diff-filter=ACM"],
                cwd=repo_root,
                capture_output=True,
                text=True,
            )
            if staged.returncode == 0:
                for filename in staged.stdout.splitlines():
                    full_path = repo_root / filename
                    if full_path.is_file():
                        subprocess.run(
                            [git_bin, "add", filename], cwd=repo_root, check=False
                        )
    except (subprocess.SubprocessError, OSError) as err:
        print(f"Warning: failed to re-stage git files: {err}", file=sys.stderr)


def hook_fmt(repo_root: Path) -> int:
    """Runs auto-formatting fix followed by formatting verification.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [fmt] Auto-fixing code formatting with cargo fmt...")
    run_command(["cargo", "fmt", "--all"], cwd=repo_root)

    print("==> [fmt] Verifying code formatting (cargo fmt -- --check)...")
    run_command(["cargo", "fmt", "--all", "--", "--check"], cwd=repo_root)

    print("==> [fmt] Code formatting verified successfully.")
    return 0


def hook_build(repo_root: Path) -> int:
    """Builds all packages and targets in the workspace.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [build] Compiling workspace packages and targets (cargo build)...")
    run_command(["cargo", "build", "--workspace", "--all-targets"], cwd=repo_root)
    print("==> [build] Workspace compiled successfully.")
    return 0


def hook_clippy(repo_root: Path) -> int:
    """Runs clippy across all workspace targets with strict pedantic checks.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [clippy] Running clippy linter with pedantic checks...")
    run_command(
        [
            "cargo",
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
            "-D",
            "clippy::pedantic",
            "-D",
            "clippy::nursery",
            "-D",
            "clippy::unwrap_used",
            "-D",
            "clippy::expect_used",
            "-D",
            "clippy::panic",
            "-D",
            "clippy::panic_in_result_fn",
            "-D",
            "clippy::todo",
            "-D",
            "clippy::unimplemented",
            "-D",
            "clippy::unreachable",
            "-D",
            "clippy::indexing_slicing",
            "-D",
            "clippy::arithmetic_side_effects",
        ],
        cwd=repo_root,
    )
    print("==> [clippy] Clippy checks passed with zero warnings.")
    return 0


def hook_test(repo_root: Path) -> int:
    """Runs all workspace unit, binary, and integration tests (including msi-python).

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [test] Running test suite (cargo test)...")
    run_command(["cargo", "test", "--workspace", "--all-targets"], cwd=repo_root)
    print("==> [test] All tests passed.")
    return 0


def hook_mypy(repo_root: Path) -> int:
    """Runs mypy in strict mode across msi-python, scripts, and Python tests.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [mypy] Running strict Python static type checks...")
    run_command(
        [
            sys.executable,
            "-m",
            "mypy",
            "--strict",
            "crates/msi-python/python/msi",
            "scripts",
            "tests/python",
        ],
        cwd=repo_root,
    )
    print("==> [mypy] Strict type checks passed.")
    return 0


def get_badge_color(pct: float) -> str:
    """Maps percentage threshold to standard shields.io badge color.

    Args:
        pct: Coverage percentage (0.0 to 100.0).

    Returns:
        str: Shields.io color identifier.
    """
    if pct >= 95.0:
        return "brightgreen"
    if pct >= 90.0:
        return "green"
    if pct >= 80.0:
        return "yellowgreen"
    if pct >= 70.0:
        return "yellow"
    if pct >= 60.0:
        return "orange"
    return "red"


def format_pct(pct: float) -> str:
    """Formats percentage string cleanly (integer if whole or 100%, otherwise 1 decimal place).

    Args:
        pct: Coverage percentage value.

    Returns:
        str: Formatted percentage string with trailing '%' sign.
    """
    if round(pct, 1) >= 100.0 or pct.is_integer():
        return f"{int(round(pct))}%"
    return f"{pct:.1f}%"


_TAUTOLOGICAL_DOC_RE: re.Pattern[str] = re.compile(
    r"The \w+ (?:argument|value)\."
    r"|Computed \[u8"
    r"|Computed `?[A-Za-z0-9_&':<>]+`? (?:value|numeric result or status code)\."
    r"|The resolved or formatted string value\."
    r"|on success, or an error if the operation fails"
    r"|An instance of this struct, or an appropriate return type\."
)


def _split_top_level_commas(raw: str) -> list[str]:
    """Splits a parameter list string on commas at bracket nesting depth zero.

    Args:
        raw: Raw parameter list substring inside outer parentheses.

    Returns:
        list[str]: Trimmed top-level comma-separated parameter clauses.
    """
    parts: list[str] = []
    cur: list[str] = []
    depth = 0
    for ch in raw:
        if ch in "(<[":
            depth += 1
        elif ch in ")>]":
            depth = max(0, depth - 1)
        elif ch == "," and depth == 0:
            item = "".join(cur).strip()
            if item:
                parts.append(item)
            cur = []
            continue
        cur.append(ch)
    tail = "".join(cur).strip()
    if tail:
        parts.append(tail)
    return parts


def _parse_rust_fn_signature(sig: str) -> tuple[str, str, str] | None:
    """Extracts `(fn_name, raw_params, raw_return)` from a Rust `fn` signature header.

    Args:
        sig: Flattened Rust function signature up to `{` or `;`.

    Returns:
        tuple[str, str, str] | None: Function name, parameter list, and return type, or None.
    """
    fn_match = re.search(r"\bfn\s+(\w+)", sig)
    if fn_match is None:
        return None
    fname = fn_match.group(1)
    idx = fn_match.end()
    while idx < len(sig) and sig[idx].isspace():
        idx += 1
    if idx < len(sig) and sig[idx] == "<":
        depth = 1
        idx += 1
        while idx < len(sig) and depth > 0:
            if sig[idx] == "<":
                depth += 1
            elif sig[idx] == ">":
                depth -= 1
            idx += 1
    while idx < len(sig) and sig[idx] != "(":
        idx += 1
    if idx >= len(sig):
        return None
    depth = 1
    p_start = idx + 1
    idx += 1
    while idx < len(sig) and depth > 0:
        if sig[idx] == "(":
            depth += 1
        elif sig[idx] == ")":
            depth -= 1
        idx += 1
    raw_params = sig[p_start : idx - 1]
    rest = sig[idx:].split("{", 1)[0].split("where", 1)[0].strip()
    raw_ret = rest[2:].strip() if rest.startswith("->") else ""
    return (fname, raw_params, raw_ret)


def _check_rust_fn_doc(
    rel: Path, line_no: int, sig: str, attrs: list[str], doc_text: str
) -> list[str]:
    """Validates `# Safety`, `# Arguments`, `# Returns`, and `# Errors` on a Rust `fn`.

    Args:
        rel: Repository-relative `.rs` path.
        line_no: 1-based line number of the `fn` signature.
        sig: Flattened Rust `fn` signature line.
        attrs: Preceding `#[...]` attribute lines.
        doc_text: Joined `///` documentation block.

    Returns:
        list[str]: Diagnostic violation strings (empty when compliant).
    """
    parsed = _parse_rust_fn_signature(sig)
    if parsed is None:
        return []
    fname, raw_params, raw_ret = parsed
    errs: list[str] = []
    is_unsafe = bool(
        re.search(r"^(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?unsafe\s+", sig)
    )
    if is_unsafe and "# Safety" not in doc_text:
        errs.append(f"{rel}:{line_no}: `{fname}` missing # Safety")

    is_pymethod = any(
        tag in a
        for a in attrs
        for tag in ("pyo3", "staticmethod", "getter", "new", "setter")
    )
    if is_pymethod:
        return errs

    params: list[str] = []
    for part in _split_top_level_commas(raw_params):
        if ":" in part and not part.startswith(("self:", "mut self:")):
            pname = part.split(":", 1)[0].strip()
            if pname.startswith("mut "):
                pname = pname[4:].strip()
            if pname != "py" and re.match(r"^[A-Za-z]\w*$", pname):
                params.append(pname)

    if params:
        if "# Arguments" not in doc_text:
            errs.append(f"{rel}:{line_no}: `{fname}` missing # Arguments")
        else:
            for pname in params:
                if f"`{pname}`" not in doc_text and not re.search(
                    rf"\*\s+{re.escape(pname)}\b", doc_text
                ):
                    errs.append(
                        f"{rel}:{line_no}: `{fname}` missing parameter `{pname}`"
                    )

    if (
        raw_ret
        and raw_ret != "()"
        and not re.search(r"Result<\(\)\s*(?:,.*)?>", raw_ret)
        and raw_ret not in ("fmt::Result", "std::fmt::Result")
        and "# Returns" not in doc_text
    ):
        errs.append(f"{rel}:{line_no}: `{fname}` missing # Returns")

    if (
        ("Result<" in raw_ret or raw_ret.endswith("Result"))
        and raw_ret not in ("fmt::Result", "std::fmt::Result")
        and not raw_ret.startswith("PyResult")
        and "# Errors" not in doc_text
    ):
        errs.append(f"{rel}:{line_no}: `{fname}` missing # Errors")

    return errs


def audit_rust_docs(repo_root: Path) -> tuple[int, int, list[str]]:
    """Audits Rust `.rs` files for `//!` module docs, `fn` doc sections, and boilerplate.

    Args:
        repo_root: Repository root directory.

    Returns:
        tuple[int, int, list[str]]: `(total_checked, compliant_items, violations)`.
    """
    crates_dir = repo_root / "crates"
    if not crates_dir.exists():
        return (0, 0, [])

    total = 0
    compliant = 0
    violations: list[str] = []
    fn_re = re.compile(
        r"^(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?(?:extern\s+\"[^\"]*\"\s+)?fn\s+\w+"
    )

    for rs_path in sorted(crates_dir.rglob("*.rs")):
        rel = rs_path.relative_to(repo_root)
        lines = rs_path.read_text(encoding="utf-8").splitlines()
        total += 1
        if any(ln.lstrip().startswith("//!") for ln in lines):
            compliant += 1
        else:
            violations.append(f"{rel}:1: missing //! module documentation")

        for idx_ln, raw_ln in enumerate(lines, 1):
            if raw_ln.lstrip().startswith("///") and _TAUTOLOGICAL_DOC_RE.search(
                raw_ln
            ):
                total += 1
                violations.append(
                    f"{rel}:{idx_ln}: tautological placeholder doc: {raw_ln.strip()}"
                )

        idx = 0
        num_lines = len(lines)
        while idx < num_lines:
            cur = lines[idx].strip()
            if cur.startswith(("///", "#[")):
                docs: list[str] = []
                attrs: list[str] = []
                while idx < num_lines and (
                    lines[idx].strip().startswith(("///", "#["))
                    or lines[idx].strip() == ""
                ):
                    st = lines[idx].strip()
                    if st.startswith("///"):
                        docs.append(st[3:].strip())
                    elif st.startswith("#["):
                        attrs.append(st)
                    idx += 1
                if idx >= num_lines:
                    break
                sig = lines[idx].strip()
                if fn_re.match(sig):
                    sig_line_no = idx + 1
                    end_j = idx
                    while (
                        end_j + 1 < num_lines
                        and "{" not in sig
                        and not sig.endswith(";")
                    ):
                        end_j += 1
                        sig += " " + lines[end_j].strip()
                    is_test = any("#[test]" in a for a in attrs)
                    is_pub_or_unsafe = sig.startswith("pub ") or bool(
                        re.search(
                            r"^(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?unsafe\s+",
                            sig,
                        )
                    )
                    if (
                        not sig.endswith(";")
                        and docs
                        and not is_test
                        and is_pub_or_unsafe
                    ):
                        total += 1
                        fn_errs = _check_rust_fn_doc(
                            rel, sig_line_no, sig, attrs, "\n".join(docs)
                        )
                        if fn_errs:
                            violations.extend(fn_errs)
                        else:
                            compliant += 1
                    idx = end_j + 1
                    continue
            idx += 1

    return (total, compliant, violations)


def _check_python_callable_doc(
    rel: Path, node: ast.FunctionDef | ast.AsyncFunctionDef, doc: str
) -> list[str]:
    """Validates Google-style `Args:`, `Returns:`, and `Raises:` on a Python function AST node.

    Args:
        rel: Repository-relative `.py` or `.pyi` path.
        node: Parsed Python function or async function AST node.
        doc: Extracted docstring text.

    Returns:
        list[str]: Diagnostic violation strings (empty when compliant).
    """
    errs: list[str] = []
    params = [
        a.arg
        for a in node.args.posonlyargs + node.args.args + node.args.kwonlyargs
        if a.arg not in ("self", "cls")
    ]
    if node.args.vararg is not None:
        params.append(node.args.vararg.arg)
    if node.args.kwarg is not None:
        params.append(node.args.kwarg.arg)

    if params:
        if "Args:" not in doc:
            errs.append(f"{rel}:{node.lineno}: `{node.name}` missing Args:")
        else:
            for prm in params:
                if not re.search(rf"\b\*{{0,2}}{re.escape(prm)}\b", doc):
                    errs.append(
                        f"{rel}:{node.lineno}: `{node.name}` missing parameter `{prm}` in Args:"
                    )

    if node.returns is not None and node.name != "__init__":
        ret_ann = ast.unparse(node.returns)
        if (
            ret_ann not in ("None", "NoReturn", "typing.NoReturn")
            and "Returns:" not in doc
            and "Yields:" not in doc
        ):
            errs.append(f"{rel}:{node.lineno}: `{node.name}` missing Returns:")

    stack: list[ast.AST] = list(node.body)
    has_raise = False
    while stack:
        stmt = stack.pop()
        if isinstance(stmt, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
            continue
        if isinstance(stmt, ast.Raise) and stmt.exc is not None:
            has_raise = True
        stack.extend(ast.iter_child_nodes(stmt))

    if has_raise and "Raises:" not in doc:
        errs.append(f"{rel}:{node.lineno}: `{node.name}` missing Raises:")

    return errs


def audit_python_docs(repo_root: Path) -> tuple[int, int, list[str]]:
    """Audits Python `.py`/`.pyi` files for Google-style `Args:`, `Returns:`, and `Raises:`.

    Args:
        repo_root: Repository root directory.

    Returns:
        tuple[int, int, list[str]]: `(total_checked, compliant_items, violations)`.
    """
    total = 0
    compliant = 0
    violations: list[str] = []

    for sub in ("crates/msi-python/python", "scripts", "tests/python"):
        base = repo_root / sub
        if not base.exists():
            continue
        files = sorted(base.rglob("*.py")) + sorted(base.rglob("*.pyi"))
        for py_path in files:
            rel = py_path.relative_to(repo_root)
            tree = ast.parse(py_path.read_text(encoding="utf-8"), filename=str(py_path))
            total += 1
            if ast.get_docstring(tree):
                compliant += 1
            else:
                violations.append(f"{rel}:1: module missing docstring")

            for node in ast.walk(tree):
                if isinstance(
                    node, (ast.ClassDef, ast.FunctionDef, ast.AsyncFunctionDef)
                ):
                    total += 1
                    doc = ast.get_docstring(node) or ""
                    if not doc:
                        violations.append(
                            f"{rel}:{node.lineno}: `{node.name}` missing docstring"
                        )
                        continue
                    if isinstance(node, ast.ClassDef):
                        compliant += 1
                        continue
                    fn_errs = _check_python_callable_doc(rel, node, doc)
                    if fn_errs:
                        violations.extend(fn_errs)
                    else:
                        compliant += 1

    return (total, compliant, violations)


def audit_c_header_docs(repo_root: Path) -> tuple[int, int, list[str]]:
    """Audits C headers in `crates/msi-ffi/include/*.h` for Doxygen `@file`/`@brief`/`@param`/`@return`.

    Args:
        repo_root: Repository root directory.

    Returns:
        tuple[int, int, list[str]]: `(total_checked, compliant_items, violations)`.
    """
    inc_dir = repo_root / "crates" / "msi-ffi" / "include"
    if not inc_dir.exists():
        return (0, 0, [])

    total = 0
    compliant = 0
    violations: list[str] = []
    decl_re = re.compile(
        r"(/\*\*[\s\S]*?\*/\s*)?(?:^|\n)([A-Za-z_][\w\s\*]*?\b(msi_\w+|Msi\w+|Dll\w+|Migrate10\w+)\s*\(([^;{}]*)\)\s*;)"
    )

    for hdr in sorted(inc_dir.glob("*.h")):
        rel = hdr.relative_to(repo_root)
        txt = hdr.read_text(encoding="utf-8")
        total += 1
        if "@file" in txt:
            compliant += 1
        else:
            violations.append(f"{rel}:1: missing @file Doxygen header")

        for match in decl_re.finditer(txt):
            doc, full_decl, fn_name, params = match.groups()
            total += 1
            item_errs: list[str] = []
            if not doc or "@brief" not in doc:
                item_errs.append(f"{rel}: `{fn_name}` missing @brief")
            else:
                ret_prefix = full_decl.split(fn_name, 1)[0].strip()
                is_void = (
                    ret_prefix.endswith("void") and "*" not in ret_prefix.split()[-1]
                )
                if not is_void and "@return" not in doc:
                    item_errs.append(f"{rel}: `{fn_name}` missing @return")
                p_clean = params.strip()
                if p_clean and p_clean != "void":
                    for part in p_clean.split(","):
                        ids = re.findall(r"[A-Za-z_]\w*", part.strip())
                        if ids:
                            pname = ids[-1]
                            if not any(
                                f"{tag} {pname}" in doc
                                for tag in (
                                    "@param",
                                    "@param[in]",
                                    "@param[out]",
                                    "@param[in,out]",
                                )
                            ):
                                item_errs.append(
                                    f"{rel}: `{fn_name}` missing @param {pname}"
                                )
            if item_errs:
                violations.extend(item_errs)
            else:
                compliant += 1

        lines = txt.splitlines()
        for idx_ln, raw_ln in enumerate(lines):
            stripped = raw_ln.strip()
            if (
                stripped.startswith("typedef ") or stripped.startswith("#define ")
            ) and not stripped.startswith(
                ("#define MSI_H", "#define MSI_WIN32_H", "#define MSI_API")
            ):
                total += 1
                window = "\n".join(lines[max(0, idx_ln - 15) : idx_ln + 1])
                if "@brief" in window or "/**<" in window or "///<" in window:
                    compliant += 1
                else:
                    violations.append(
                        f"{rel}:{idx_ln + 1}: typedef/macro missing @brief: {stripped[:50]}"
                    )

    return (total, compliant, violations)


def audit_ast_doc_coverage(repo_root: Path) -> tuple[int, int, list[str]]:
    """Runs Rust, Python AST, and C-header Doxygen documentation auditors across `repo_root`.

    Args:
        repo_root: Repository root directory.

    Returns:
        tuple[int, int, list[str]]: Aggregate `(total_checked, compliant_items, violations)`.
    """
    r_tot, r_ok, r_err = audit_rust_docs(repo_root)
    p_tot, p_ok, p_err = audit_python_docs(repo_root)
    c_tot, c_ok, c_err = audit_c_header_docs(repo_root)
    return (r_tot + p_tot + c_tot, r_ok + p_ok + c_ok, r_err + p_err + c_err)


def hook_docs(repo_root: Path) -> int:
    """Enforces 100% AST documentation coverage across Rust, Python, and C headers.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero when zero documentation violations exist, otherwise 1.
    """
    print("==> [docs] Running AST documentation coverage auditor (Rust, Python, C)...")
    total, compliant, violations = audit_ast_doc_coverage(repo_root)
    if violations:
        for v in violations[:50]:
            print(f"Error: {v}", file=sys.stderr)
        print(
            f"Error: Documentation audit failed ({compliant}/{total} compliant, "
            f"{len(violations)} violation(s)).",
            file=sys.stderr,
        )
        return 1
    print(
        f"==> [docs] AST documentation audit passed: {compliant}/{total} items (100.00%)."
    )
    return 0


def calculate_doc_coverage(repo_root: Path, force_run: bool = True) -> float:
    """Calculates aggregate documentation coverage across rustdoc JSON and AST auditors.

    Args:
        repo_root: Repository root directory.
        force_run: Whether to regenerate rustdoc JSON reports unconditionally.

    Returns:
        float: Aggregate documentation coverage percentage.

    Raises:
        RuntimeError: If a generated rustdoc JSON report cannot be parsed.
    """
    target_dir = resolve_cargo_target_dir(repo_root)
    doc_dir = target_dir / "doc"

    if force_run and doc_dir.exists():
        for old_json in doc_dir.glob("*.json"):
            try:
                old_json.unlink()
            except OSError:
                pass

    doc_json_files = list(doc_dir.glob("*.json")) if doc_dir.exists() else []

    if force_run or not doc_json_files:
        print("==> [shields] Generating rustdoc documentation coverage...")
        env = get_augmented_env(repo_root)
        env["RUSTDOCFLAGS"] = "-Z unstable-options --coverage --output-format json"
        run_command(
            [
                "cargo",
                "+nightly",
                "doc",
                "--workspace",
                "--no-deps",
                "--target-dir",
                str(target_dir),
            ],
            cwd=repo_root,
            env=env,
        )
        doc_json_files = list(doc_dir.glob("*.json")) if doc_dir.exists() else []

    total_items = 0
    with_docs = 0
    for json_file in doc_json_files:
        try:
            with open(json_file, "r", encoding="utf-8") as f:
                data = json.load(f)
                for _path, stats in data.items():
                    if (
                        isinstance(stats, dict)
                        and "total" in stats
                        and "with_docs" in stats
                    ):
                        total_items += int(stats["total"])
                        with_docs += int(stats["with_docs"])
        except (OSError, ValueError, TypeError) as err:
            raise RuntimeError(
                f"Failed to parse rustdoc JSON {json_file}: {err}"
            ) from err

    ast_total, ast_ok, _ast_violations = audit_ast_doc_coverage(repo_root)
    total_items += ast_total
    with_docs += ast_ok

    if total_items == 0:
        return 100.0

    pct = (with_docs / total_items) * 100.0
    print(f"==> [shields] Doc coverage: {with_docs}/{total_items} items ({pct:.2f}%)")
    return pct


def get_coverage_metrics(
    repo_root: Path, force_run: bool = True
) -> tuple[float, float, float]:
    """Computes (function_pct, line_pct, branch_pct) via cargo +nightly llvm-cov --branch.

    Args:
        repo_root: Repository root directory.
        force_run: Whether to regenerate llvm-cov JSON coverage report unconditionally.

    Returns:
        tuple[float, float, float]: Tuple of `(func_pct, line_pct, branch_pct)`.

    Raises:
        RuntimeError: If branch coverage was not collected (`branches.count == 0`).
    """
    cov_path = repo_root / "target" / "llvm-cov" / "coverage.json"

    if force_run and cov_path.exists():
        try:
            cov_path.unlink()
        except OSError:
            pass

    if force_run or not cov_path.exists():
        print(
            "==> [coverage] Generating branch coverage report via cargo +nightly llvm-cov..."
        )
        cov_path.parent.mkdir(parents=True, exist_ok=True)
        run_command(
            [
                "cargo",
                "+nightly",
                "llvm-cov",
                "--workspace",
                "--all-targets",
                "--branch",
                "--ignore-filename-regex",
                r"[/\]rustlib[/\]src[/\]rust[/\]library[/\]",
                "--summary-only",
                "--json",
                "--output-path",
                str(cov_path),
                "--",
                "--test-threads=1",
            ],
            cwd=repo_root,
        )

    with open(cov_path, "r", encoding="utf-8") as f:
        data = json.load(f)

    totals = data["data"][0]["totals"]
    lines_info = totals["lines"]
    total_lines = int(lines_info["count"])
    covered_lines = int(lines_info["covered"])
    line_pct = float(lines_info["percent"])

    funcs_info = totals.get("functions", {})
    func_pct = float(funcs_info.get("percent", line_pct))

    branches_info = totals.get("branches", {})
    branch_count = int(branches_info.get("count", 0))
    if branch_count <= 0:
        raise RuntimeError(
            "Branch coverage metrics missing from llvm-cov report (branches.count == 0); "
            "ensure cargo +nightly llvm-cov --branch was used."
        )
    branch_pct = float(branches_info["percent"])

    print(
        f"==> [coverage] Test coverage: {covered_lines}/{total_lines} lines "
        f"(lines: {line_pct:.2f}%, functions: {func_pct:.2f}%, branches: {branch_pct:.2f}%)"
    )
    return (func_pct, line_pct, branch_pct)


def calculate_test_coverage(repo_root: Path, force_run: bool = True) -> float:
    """Calculates minimum aggregate test coverage across functions, lines, and branches.

    Args:
        repo_root: Repository root directory.
        force_run: Whether to regenerate llvm-cov JSON coverage report unconditionally.

    Returns:
        float: Minimum of function, line, and branch coverage percentages.
    """
    func_pct, line_pct, branch_pct = get_coverage_metrics(
        repo_root, force_run=force_run
    )
    return min(func_pct, line_pct, branch_pct)


def hook_coverage(repo_root: Path, force_run: bool = True) -> int:
    """Enforces 100.00% function, line, and branch coverage across the workspace.

    Args:
        repo_root: Repository root directory.
        force_run: Whether to regenerate coverage reports unconditionally.

    Returns:
        int: Zero when all three metrics reach 100.0%, otherwise 1.
    """
    func_pct, line_pct, branch_pct = get_coverage_metrics(
        repo_root, force_run=force_run
    )
    failures: list[str] = []
    if func_pct < 100.0:
        failures.append(f"functions={func_pct:.2f}%")
    if line_pct < 100.0:
        failures.append(f"lines={line_pct:.2f}%")
    if branch_pct < 100.0:
        failures.append(f"branches={branch_pct:.2f}%")
    if failures:
        print(
            f"Error: Coverage below 100.00%: {', '.join(failures)}",
            file=sys.stderr,
        )
        return 1
    return 0


def update_readme_shields(repo_root: Path, doc_pct: float, test_pct: float) -> bool:
    """Updates '% doc coverage' and '% test coverage' shields in README.md.

    Args:
        repo_root: Repository root directory.
        doc_pct: Documentation coverage percentage.
        test_pct: Test coverage percentage.

    Returns:
        bool: True if README.md was modified, False if already up-to-date or missing.
    """
    readme_path = repo_root / "README.md"
    if not readme_path.exists():
        print(f"Error: README.md not found at {readme_path}", file=sys.stderr)
        return False

    with open(readme_path, "r", encoding="utf-8") as f:
        content = f.read()

    doc_pct_str = format_pct(doc_pct)
    test_pct_str = format_pct(test_pct)
    doc_color = get_badge_color(doc_pct)
    test_color = get_badge_color(test_pct)

    doc_encoded = doc_pct_str.replace("%", "%25")
    test_encoded = test_pct_str.replace("%", "%25")

    doc_badge_url = (
        f"https://img.shields.io/badge/doc%20coverage-{doc_encoded}-{doc_color}"
    )
    test_badge_url = (
        f"https://img.shields.io/badge/test%20coverage-{test_encoded}-{test_color}"
    )

    doc_shield = f"[![% doc coverage]({doc_badge_url})](#)"
    test_shield = f"[![% test coverage]({test_badge_url})](#)"

    doc_pattern = re.compile(
        r"\[?!\[[^\]]*(?:%\s*)?doc\s+coverage[^\]]*\]\([^)]+\)(?:\]\([^)]*\))?",
        re.IGNORECASE,
    )
    test_pattern = re.compile(
        r"\[?!\[[^\]]*(?:%\s*)?test\s+coverage[^\]]*\]\([^)]+\)(?:\]\([^)]*\))?",
        re.IGNORECASE,
    )

    has_doc = bool(doc_pattern.search(content))
    has_test = bool(test_pattern.search(content))

    nl = chr(10)
    new_content = content
    if has_doc:
        new_content = doc_pattern.sub(doc_shield, new_content, count=1)
    if has_test:
        new_content = test_pattern.sub(test_shield, new_content, count=1)

    if not has_doc and not has_test:
        lines = new_content.splitlines(keepends=True)
        updated_lines = []
        inserted = False
        for line in lines:
            updated_lines.append(line)
            if not inserted and line.startswith("# "):
                updated_lines.append(f"{nl}{doc_shield}{nl}{test_shield}{nl}")
                inserted = True
        new_content = "".join(updated_lines)
    elif has_doc and not has_test:
        new_content = doc_pattern.sub(
            f"{doc_shield}{nl}{test_shield}", new_content, count=1
        )
    else:
        if has_test and not has_doc:
            new_content = test_pattern.sub(
                f"{doc_shield}{nl}{test_shield}", new_content, count=1
            )

    if new_content != content:
        with open(readme_path, "w", encoding="utf-8") as f:
            f.write(new_content)
        print(
            f"==> [shields] Updated README.md with shields:{nl}    {doc_shield}{nl}    {test_shield}"
        )
        return True

    print("==> [shields] README.md shields are already up-to-date.")
    return False


def hook_shields(repo_root: Path, force_run: bool = True) -> int:
    """Collects doc and test coverage and updates shields in README.md.

    Args:
        repo_root: Repository root directory.
        force_run: Whether to force regeneration of coverage reports.

    Returns:
        int: Zero on success.
    """
    doc_pct = calculate_doc_coverage(repo_root, force_run=force_run)
    test_pct = calculate_test_coverage(repo_root, force_run=force_run)
    update_readme_shields(repo_root, doc_pct, test_pct)
    return 0


def hook_pytest(repo_root: Path) -> int:
    """Runs pytest with 100% line and branch coverage enforcement across Python modules.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success.
    """
    print("==> [pytest] Running pytest with 100% line and branch coverage...")
    run_command(
        [
            sys.executable,
            "-m",
            "pytest",
            "--cov=msi",
            "--cov=scripts",
            "--cov=tests/python",
            "--cov-branch",
            "--cov-report=term-missing",
            "--cov-fail-under=100",
            "tests/python",
        ],
        cwd=repo_root,
    )
    print("==> [pytest] All pytest tests passed with 100% branch coverage.")
    return 0


def hook_patterns(repo_root: Path) -> int:
    """Enforces workspace-wide bans on dynamic errors, ad-hoc Result types, test lint overrides, and coverage pragmas.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero when no forbidden patterns exist, 1 if any violation is detected.
    """
    print(
        "==> [patterns] Scanning repository for forbidden error and suppression patterns..."
    )
    ok_type = r"(?:[^<>,\n]|<(?:[^<>\n]|<[^<>\n]*>)*>)+"
    rust_rules: list[tuple[re.Pattern[str], str]] = [
        (re.compile(r"Box<dyn\b[^;\n]*\bError>"), "Box<dyn Error>"),
        (re.compile(rf"Result<{ok_type},\s*String>"), "Result<_, String>"),
        (
            re.compile(rf"Result<{ok_type},\s*\(i32,\s*String\)>"),
            "Result<_, (i32, String)>",
        ),
        (
            re.compile(r"#!?\[cfg_attr\(\s*test\s*,\s*allow\("),
            "cfg_attr(test, allow(...))",
        ),
        (
            re.compile(
                r"#!?\[allow\([\s\S]*?\bclippy::(?:"
                r"unwrap_used|expect_used|panic|panic_in_result_fn|todo|"
                r"unimplemented|unreachable|indexing_slicing|arithmetic_side_effects|"
                r"let_underscore_must_use|let_underscore_untyped)\b"
            ),
            "allow(...) on Invariant 4 lint",
        ),
    ]
    pragma_re = re.compile(r"#\s*pragma:\s*no\s*cover")
    violations: list[str] = []

    for rs_path in sorted((repo_root / "crates").rglob("*.rs")):
        text = rs_path.read_text(encoding="utf-8")
        rel = rs_path.relative_to(repo_root)
        for rule_re, label in rust_rules:
            if rule_re.search(text):
                violations.append(f"{rel}: forbidden {label}")

    for sub in ("crates", "scripts", "tests"):
        for ext in ("*.py", "*.pyi"):
            for py_path in sorted((repo_root / sub).rglob(ext)):
                text = py_path.read_text(encoding="utf-8")
                if pragma_re.search(text):
                    rel = py_path.relative_to(repo_root)
                    violations.append(f"{rel}: forbidden coverage pragma")

    if violations:
        for item in violations:
            print(f"Error: {item}", file=sys.stderr)
        return 1

    print("==> [patterns] Zero forbidden patterns detected.")
    return 0


def hook_all(repo_root: Path) -> int:
    """Executes the complete pre-commit validation pipeline in sequence.

    Args:
        repo_root: Repository root directory.

    Returns:
        int: Zero on success, non-zero if pattern or coverage checks fail.
    """
    print("========================================================")
    print(" Running msi-rs Pre-commit Hook Pipeline (Python)")
    print("========================================================")
    hook_fmt(repo_root)
    pat_rc = hook_patterns(repo_root)
    if pat_rc != 0:
        return pat_rc
    doc_rc = hook_docs(repo_root)
    if doc_rc != 0:
        return doc_rc
    hook_build(repo_root)
    hook_clippy(repo_root)
    hook_test(repo_root)
    hook_mypy(repo_root)
    hook_pytest(repo_root)
    cov_rc = hook_coverage(repo_root, force_run=True)
    if cov_rc != 0:
        return cov_rc
    hook_shields(repo_root, force_run=False)
    print("========================================================")
    print(" All pre-commit checks passed successfully!")
    print("========================================================")
    return 0


def main() -> int:
    """Parses CLI arguments and executes the requested pre-commit pipeline stage.

    Returns:
        int: Process exit code (0 on success, non-zero on failure).
    """
    parser = argparse.ArgumentParser(
        description="msi-rs Cross-Platform Pre-commit Hook Pipeline"
    )
    parser.add_argument(
        "stage",
        nargs="?",
        choices=[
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
        ],
        default="all",
        help="Pipeline stage to execute (default: all)",
    )
    args = parser.parse_args()
    repo_root = get_repo_root()

    stage_handlers: dict[str, Callable[[Path], int]] = {
        "fmt": hook_fmt,
        "patterns": hook_patterns,
        "docs": hook_docs,
        "build": hook_build,
        "clippy": hook_clippy,
        "test": hook_test,
        "mypy": hook_mypy,
        "pytest": hook_pytest,
        "coverage": hook_coverage,
        "shields": hook_shields,
        "all": hook_all,
    }

    try:
        return stage_handlers[args.stage](repo_root)
    except subprocess.CalledProcessError as err:
        cmd_str = " ".join(err.cmd) if isinstance(err.cmd, list) else str(err.cmd)
        print(
            f"Command failed with exit code {err.returncode}: {cmd_str}",
            file=sys.stderr,
        )
        return err.returncode


if __name__ == "__main__":
    sys.exit(main())
