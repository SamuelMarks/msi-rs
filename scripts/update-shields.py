#!/usr/bin/env python3
"""Cross-platform script to update doc and test coverage shields in README.md."""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

scripts_dir = Path(__file__).resolve().parent
if str(scripts_dir) not in sys.path:
    sys.path.insert(0, str(scripts_dir))

from pre_commit import (  # noqa: E402
    calculate_doc_coverage,
    calculate_test_coverage,
    get_repo_root,
    update_readme_shields,
)


def main() -> int:
    """Parses CLI options, calculates doc/test coverage, and updates README shields.

    Returns:
        int: Zero on successful execution.
    """
    parser = argparse.ArgumentParser(
        description="Update doc and test coverage shields in README.md"
    )
    parser.add_argument(
        "--force",
        action=argparse.BooleanOptionalAction,
        default=True,
        help="Force re-running coverage commands instead of reusing cached reports (default: True)",
    )
    parser.add_argument(
        "--repo-root",
        type=Path,
        default=get_repo_root(),
        help="Path to repository root",
    )
    args = parser.parse_args()

    doc_pct = calculate_doc_coverage(args.repo_root, force_run=bool(args.force))
    test_pct = calculate_test_coverage(args.repo_root, force_run=bool(args.force))
    update_readme_shields(args.repo_root, doc_pct, test_pct)
    return 0


if __name__ == "__main__":
    sys.exit(main())
