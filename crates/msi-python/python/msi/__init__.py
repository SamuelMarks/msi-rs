"""msi: Python interface to the msi-rs Windows Installer toolkit.

Grounded in Microsoft Windows Installer specifications ([MS-CFB], Cabinet, and WiX).
Allows developers to programmatically create, configure, pack, compile, inspect,
and manipulate Windows Installer (.msi) packages without Windows SDK dependencies.
"""

from __future__ import annotations

import importlib
import importlib.util
import os
import re
import sys
import uuid
from enum import IntEnum
from importlib.machinery import ExtensionFileLoader
from pathlib import Path
from types import ModuleType
from typing import (
    Callable,
    Dict,
    List,
    Mapping,
    MutableMapping,
    Optional,
    Sequence,
    Tuple,
    TypedDict,
    Union,
)

TableFieldValue = Union[None, int, str, bytes]
TableRow = Dict[str, TableFieldValue]

_EXTENSION_SUFFIXES: Tuple[str, ...] = (".so", ".dylib", ".pyd", ".dll")


def _is_valid_msi_extension(mod: object) -> bool:
    """Checks whether an imported `_msi` module is the `msi-rs` extension rather than CPython `msilib`.

    Args:
        mod: Candidate module object to inspect.

    Returns:
        bool: True if `mod` exposes `ProductVersion.parse` and `PackageBuilder`.
    """
    pv = getattr(mod, "ProductVersion", None)
    return (
        pv is not None
        and callable(getattr(pv, "parse", None))
        and hasattr(mod, "PackageBuilder")
    )


def _candidate_extension_dirs(
    pkg_dir: Path,
    env: Mapping[str, str],
    search_path: Sequence[str],
) -> List[Path]:
    """Builds ordered candidate directories that may contain the compiled `_msi` binary.

    Args:
        pkg_dir: Directory containing `msi/__init__.py`.
        env: Environment variable mapping (`CARGO_TARGET_DIR`).
        search_path: Python `sys.path` sequence.

    Returns:
        List[Path]: Ordered candidate directories to scan.
    """
    repo_root = pkg_dir.parent.parent.parent.parent
    candidates: List[Path] = [
        pkg_dir,
        repo_root / "target" / "debug",
        repo_root / "target" / "release",
        repo_root.parent / "shared-cargo-target" / "global-target" / "debug",
        repo_root.parent / "shared-cargo-target" / "global-target" / "release",
    ]
    cargo_target = env.get("CARGO_TARGET_DIR")
    if cargo_target:
        custom_target = Path(cargo_target)
        candidates.insert(1, custom_target / "debug")
        candidates.insert(2, custom_target / "release")

    for entry in search_path:
        if entry:
            sp_msi = Path(entry) / "msi"
            if sp_msi != pkg_dir and sp_msi.is_dir():
                candidates.append(sp_msi)
    return candidates


def _candidate_extension_files(directory: Path) -> List[Path]:
    """Lists candidate `_msi` shared library paths inside `directory`.

    Args:
        directory: Existing directory to inspect.

    Returns:
        List[Path]: Ordered candidate shared object paths.
    """
    files: List[Path] = []
    for ext in _EXTENSION_SUFFIXES:
        files.append(directory / f"lib_msi{ext}")
        files.append(directory / f"_msi{ext}")
    for glob_match in sorted(directory.glob("_msi*")):
        if glob_match.suffix in _EXTENSION_SUFFIXES and glob_match not in files:
            files.append(glob_match)
    return files


def _try_load_extension_file(
    binary_path: Path,
    modules: MutableMapping[str, ModuleType],
) -> Optional[ModuleType]:
    """Attempts to load a single native `_msi` shared library file via `ExtensionFileLoader`.

    Args:
        binary_path: Path to candidate `.so`/`.dylib`/`.pyd`/`.dll` binary.
        modules: Module registry (`sys.modules`) to register `_msi` into.

    Returns:
        Optional[ModuleType]: Loaded valid `_msi` module, or `None` if invalid or unloadable.
    """
    previous = modules.get("_msi")
    try:
        loader = ExtensionFileLoader("_msi", str(binary_path))
        spec = importlib.util.spec_from_loader("_msi", loader)
        if spec is None:
            return None
        mod = importlib.util.module_from_spec(spec)
        modules["_msi"] = mod
        loader.exec_module(mod)
        if _is_valid_msi_extension(mod):
            return mod
    except (ImportError, OSError):
        pass

    if previous is not None:
        modules["_msi"] = previous
    else:
        modules.pop("_msi", None)
    return None


def _load_native_extension(
    pkg_dir: Optional[Path] = None,
    env: Optional[Mapping[str, str]] = None,
    search_path: Optional[Sequence[str]] = None,
    modules: Optional[MutableMapping[str, ModuleType]] = None,
) -> ModuleType:
    """Resolves and loads the compiled `msi-rs` native `_msi` extension module.

    Args:
        pkg_dir: Optional override for package directory containing `__init__.py`.
        env: Optional override for process environment variables.
        search_path: Optional override for `sys.path`.
        modules: Optional override for `sys.modules`.

    Returns:
        ModuleType: Validated `_msi` extension module.

    Raises:
        ImportError: If no valid compiled `_msi` extension binary can be located.
    """
    resolved_pkg_dir = (
        pkg_dir if pkg_dir is not None else Path(__file__).resolve().parent
    )
    resolved_env = env if env is not None else os.environ
    resolved_path = search_path if search_path is not None else sys.path
    resolved_modules = modules if modules is not None else sys.modules

    try:
        pkg_mod = importlib.import_module("msi._msi")
        if _is_valid_msi_extension(pkg_mod):
            return pkg_mod
    except ImportError:
        pass

    existing = resolved_modules.get("_msi")
    if existing is not None:
        if _is_valid_msi_extension(existing):
            return existing
        resolved_modules.pop("_msi", None)

    for directory in _candidate_extension_dirs(
        resolved_pkg_dir, resolved_env, resolved_path
    ):
        if not directory.is_dir():
            continue
        for binary_path in _candidate_extension_files(directory):
            if binary_path.is_file():
                loaded = _try_load_extension_file(binary_path, resolved_modules)
                if loaded is not None:
                    return loaded

    raise ImportError(
        "Could not load native _msi extension module. "
        "Ensure msi-python is compiled with 'cargo build -p msi-python' or 'maturin develop'."
    )


_msi: ModuleType = _load_native_extension()

ProductVersion = _msi.ProductVersion
PackageBuilder = _msi.PackageBuilder
Package = _msi.Package

MsiError = _msi.MsiError
ValidationError = _msi.ValidationError
DatabaseError = _msi.DatabaseError
CabinetError = _msi.CabinetError
IoError = _msi.IoError
WixError = _msi.WixError


class CompressionType(IntEnum):
    """Cabinet compression algorithm types."""

    NONE = 0
    MSZIP = 1
    QUANTUM = 2
    LZX = 3


def sanitize_identifier(name: str) -> str:
    """Sanitizes an arbitrary string into a valid Windows Installer identifier.

    MSI identifiers must begin with an ASCII letter or underscore, followed by
    letters, digits, underscores, or periods, and must not exceed 72 characters.

    Args:
        name: Raw identifier candidate string.

    Returns:
        str: Valid, sanitized MSI identifier string.
    """
    if not name:
        return "_id"

    sanitized = re.sub(r"[^a-zA-Z0-9_.]", "_", name)
    if sanitized[0].isdigit() or sanitized[0] == ".":
        sanitized = "_" + sanitized
    if len(sanitized) > 72:
        sanitized = sanitized[:72]
    return sanitized


def build_msi(
    source_dir: Union[str, os.PathLike[str]],
    output_path: Union[str, os.PathLike[str]],
    *,
    product_name: str,
    version: Union[str, Tuple[int, ...], object],
    manufacturer: str,
    product_code: Optional[str] = None,
    upgrade_code: Optional[str] = None,
    install_dir_name: Optional[str] = None,
    arch: Optional[str] = None,
    compression: CompressionType = CompressionType.MSZIP,
    progress_callback: Optional[Callable[[str, int, int], None]] = None,
) -> None:
    """Builds an installable `.msi` package directly from a directory of files.

    Recursively scans `source_dir`, creates a directory structure rooted at
    `ProgramFilesFolder/<manufacturer>/<install_dir_name>`, stages all files,
    generates MD5 hashes, compresses them into an embedded cabinet archive,
    and writes the final Compound File Binary `.msi` package.

    Args:
        source_dir: Local filesystem directory containing payload files.
        output_path: Target filesystem path where the `.msi` package will be saved.
        product_name: User-facing product name string.
        version: Version string (`'1.0.0'`), 2/3-tuple, or `ProductVersion`.
        manufacturer: Vendor or author name string.
        product_code: Optional `ProductCode` GUID (defaults to a generated v4 GUID).
        upgrade_code: Optional `UpgradeCode` GUID (defaults to a deterministic v5 GUID).
        install_dir_name: Optional directory name under `ProgramFiles` (defaults to `product_name`).
        arch: Optional target processor architecture (`'x86'`, `'x64'`, `'arm'`, `'arm64'`, `'ia64'`, `'neutral'`).
        compression: Cabinet compression type (defaults to `CompressionType.MSZIP`).
        progress_callback: Optional callable receiving `(phase_name, current, total)`.

    Raises:
        IoError: If reading source files or writing output package fails.
        ValidationError: If package arguments fail validation.
    """
    src_path = Path(source_dir).resolve()
    if not src_path.is_dir():
        raise IoError(
            f"Source directory '{src_path}' does not exist or is not a directory."
        )

    out_path = Path(output_path).resolve()
    out_path.parent.mkdir(parents=True, exist_ok=True)

    resolved_product_code = product_code or ("{" + str(uuid.uuid4()).upper() + "}")
    resolved_upgrade_code = upgrade_code or (
        "{"
        + str(uuid.uuid5(uuid.NAMESPACE_DNS, f"{manufacturer}.{product_name}")).upper()
        + "}"
    )

    builder = PackageBuilder(
        product_name=product_name,
        manufacturer=manufacturer,
        version=version,
        product_code=resolved_product_code,
        upgrade_code=resolved_upgrade_code,
    )
    if arch is not None:
        builder.set_architecture(arch)
    builder.set_compression(int(compression))

    is_64 = arch is not None and arch.strip().lower() in (
        "x64",
        "amd64",
        "x86_64",
        "em64t",
        "win64",
        "arm64",
        "aarch64",
        "arm64ec",
        "ia64",
        "intel64",
        "itanium",
    )
    prog_files_id = "ProgramFiles64Folder" if is_64 else "ProgramFilesFolder"
    builder.add_directory("TARGETDIR", None, "SourceDir")
    builder.add_directory(prog_files_id, "TARGETDIR", "PFiles|Program Files")

    app_folder_name = install_dir_name or product_name
    builder.add_directory("INSTALLDIR", prog_files_id, f"AppDir|{app_folder_name}")

    builder.add_feature(
        feat_id="Complete",
        parent_id=None,
        title=f"{product_name} Feature",
        description="All application files and binaries",
        display=1,
        level=1,
        dir_id="INSTALLDIR",
        attributes=0,
    )

    files_to_pack: List[Tuple[Path, str, str]] = []
    dir_map: Dict[Path, str] = {src_path: "INSTALLDIR"}

    if progress_callback is not None:
        progress_callback("scanning", 0, 1)

    dir_counter = 1
    file_counter = 1

    for root, dirs, files in os.walk(src_path):
        current_dir = Path(root)
        current_dir_id = dir_map[current_dir]

        for d in sorted(dirs):
            sub_path = current_dir / d
            dir_id = f"DIR_{dir_counter}_{sanitize_identifier(d)}"
            dir_counter += 1
            dir_map[sub_path] = dir_id
            builder.add_directory(dir_id, current_dir_id, f"{d[:8]}|{d}")

        for f in sorted(files):
            file_abs = current_dir / f
            comp_id = f"C_{file_counter}_{sanitize_identifier(f)}"
            file_counter += 1
            files_to_pack.append((file_abs, current_dir_id, comp_id))

    total_files = len(files_to_pack)

    for idx, (f_path, target_dir_id, cid) in enumerate(files_to_pack):
        if progress_callback is not None:
            progress_callback("packing", idx + 1, total_files)

        builder.add_file_from_disk(
            source_path=str(f_path),
            target_dir_id=target_dir_id,
            feature_id="Complete",
            component_id=cid,
        )

    builder.add_media(
        disk_id=1,
        last_sequence=total_files,
        disk_prompt=None,
        cabinet="#cab1.cab",
        volume_label=None,
        source=None,
    )

    if progress_callback is not None:
        progress_callback("compressing", 0, 1)
        progress_callback("writing", 0, 1)

    builder.build_to_file(str(out_path))

    if progress_callback is not None:
        progress_callback("completed", total_files, total_files)


def compile_wix(
    source: Union[str, os.PathLike[str]],
    output_path: Union[str, os.PathLike[str]],
    *,
    variables: Optional[Dict[str, str]] = None,
    arch: Optional[str] = None,
) -> None:
    """Compiles WiX XML source (`.wxs`) into an installable `.msi` package.

    Args:
        source: Path to a `.wxs` file on disk, or raw WiX XML string.
        output_path: Destination path for the `.msi` package.
        variables: Optional preprocessor variable bindings.
        arch: Optional target processor architecture (`'x86'`, `'x64'`, `'arm'`, `'arm64'`, `'ia64'`, `'neutral'`).

    Raises:
        WixError: If WiX preprocessor, XML parser, compiler, or linker fails.
        IoError: If reading or writing files fails.
    """
    out_str = str(Path(output_path).resolve())
    source_str = str(source)
    if os.path.exists(source_str):
        if variables:
            content = Path(source_str).read_text(encoding="utf-8")
            for k, v in variables.items():
                content = content.replace(f"$(var.{k})", v)
            _msi.compile_wix_source(content, out_str, None, arch)
        else:
            _msi.compile_wix_file(source_str, out_str, None, arch)
    else:
        content = source_str
        if variables:
            for k, v in variables.items():
                content = content.replace(f"$(var.{k})", v)
        _msi.compile_wix_source(content, out_str, None, arch)


class MsiInspectionReport(TypedDict):
    """Structured inspection report returned by `inspect_msi`."""

    metadata: Dict[str, str]
    tables: Dict[str, List[TableRow]]
    table_names: List[str]


def inspect_msi(msi_path: Union[str, os.PathLike[str]]) -> MsiInspectionReport:
    """Inspects a Windows Installer (`.msi`) package and returns its relational contents.

    Args:
        msi_path: Filesystem path to the `.msi` package.

    Returns:
        MsiInspectionReport: Dictionary containing metadata properties and relational database tables.
    """
    pkg = Package.open(str(msi_path))
    tables: Dict[str, List[TableRow]] = {
        tbl: pkg.get_table(tbl) for tbl in pkg.table_names
    }
    return {
        "metadata": pkg.properties,
        "tables": tables,
        "table_names": pkg.table_names,
    }


__all__ = [
    "ProductVersion",
    "PackageBuilder",
    "Package",
    "CompressionType",
    "TableFieldValue",
    "TableRow",
    "MsiInspectionReport",
    "MsiError",
    "ValidationError",
    "DatabaseError",
    "CabinetError",
    "IoError",
    "WixError",
    "sanitize_identifier",
    "build_msi",
    "compile_wix",
    "inspect_msi",
]
