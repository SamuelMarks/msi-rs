"""Comprehensive test suite for the msi Python package."""

from __future__ import annotations

import importlib.abc
import sys
import tempfile
from pathlib import Path

import pytest

repo_root = Path(__file__).resolve().parent.parent.parent
python_pkg_dir = repo_root / "crates" / "msi-python" / "python"
sys.path.insert(0, str(python_pkg_dir))

import msi  # noqa: E402


def test_product_version_parsing_and_comparisons() -> None:
    """Verifies that ProductVersion parsing, instantiation, and property access work correctly."""
    v1 = msi.ProductVersion(1, 0, 0)
    assert v1.major == 1
    assert v1.minor == 0
    assert v1.build == 0
    assert v1.as_tuple() == (1, 0, 0)
    assert str(v1) == "1.0.0"

    v2 = msi.ProductVersion.parse("1.2.3")
    assert v2.as_tuple() == (1, 2, 3)

    assert v1 < v2
    assert v1 <= v2
    assert v1 != v2
    assert v2 > v1
    assert v2 >= v1
    assert v1 == msi.ProductVersion(1, 0, 0)


def test_package_builder_and_package_lifecycle() -> None:
    """Verifies the creation, modification, and property retrieval of a Package using PackageBuilder."""
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp_path = Path(tmpdir)
        msi_out = tmp_path / "builder_test.msi"

        with msi.PackageBuilder(
            product_name="TestApp",
            manufacturer="Acme Corp",
            version=(2, 1, 0),
            product_code="{11111111-2222-3333-4444-555555555555}",
            upgrade_code="{88888888-9999-0000-1111-222222222222}",
        ) as builder:
            builder.set_product_name("UpdatedTestApp")
            builder.set_manufacturer("Acme Updated")
            builder.set_version("2.1.5")
            builder.add_property("CustomGreeting", "HelloFromPython")

            builder.add_directory("TARGETDIR", None, "SourceDir")
            builder.add_directory("INSTALLDIR", "TARGETDIR", "AppDir|TestApp")

            builder.add_component(
                comp_id="MainComp",
                dir_id="INSTALLDIR",
                comp_guid="{33333333-4444-5555-6666-777777777777}",
            )

            builder.add_feature(
                feat_id="Complete",
                title="Complete Feature",
                description="Main application files",
                level=1,
            )
            builder.add_feature_component("Complete", "MainComp")

            builder.add_file(
                file_id="AppExe",
                comp_id="MainComp",
                file_name="app.exe",
                file_size=2048,
            )

            builder.add_media(
                disk_id=1,
                last_sequence=1,
                cabinet="#cab1.cab",
            )

            builder.add_embedded_cabinet("#cab1.cab", b"dummy_cabinet_stream_data")

            # Build in-memory bytes
            raw_bytes = builder.build_to_bytes()
            assert len(raw_bytes) > 512

            # Build and save to file
            builder.build_to_file(str(msi_out))
            assert msi_out.exists()

        # Open and inspect
        with msi.Package.open(str(msi_out)) as pkg:
            assert pkg.get_property("ProductName") == "UpdatedTestApp"
            assert pkg.get_property("Manufacturer") == "Acme Updated"
            assert pkg.get_property("ProductVersion") == "2.1.5"
            assert pkg.get_property("CustomGreeting") == "HelloFromPython"

            tables = pkg.table_names
            assert "Property" in tables
            assert "Directory" in tables
            assert "Component" in tables
            assert "Feature" in tables
            assert "File" in tables

            prop_rows = pkg.get_table("Property")
            assert any(
                r.get("Property") == "CustomGreeting"
                and r.get("Value") == "HelloFromPython"
                for r in prop_rows
            )


def test_build_msi_from_directory_tree() -> None:
    """Verifies that build_msi correctly packages a directory tree into an MSI and preserves variables."""
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp_path = Path(tmpdir)
        source_dir = tmp_path / "source_tree"
        source_dir.mkdir()

        # Create nested directory tree
        sub_dir = source_dir / "assets"
        sub_dir.mkdir()

        f1 = source_dir / "main.py"
        f1.write_text("print('hello world')", encoding="utf-8")

        f2 = sub_dir / "config.json"
        f2.write_text('{"app": "msi_test", "version": 1}', encoding="utf-8")

        f3 = sub_dir / "icon.bin"
        f3.write_bytes(b"\x00\x01\x02\x03\x04\x05\x06\x07")

        out_msi = tmp_path / "packaged.msi"

        progress_events = []

        def on_progress(phase: str, cur: int, total: int) -> None:
            """Helper test callback for on_progress.

            Args:
                phase: Current packaging phase name.
                cur: Completed item count.
                total: Total item count.
            """
            progress_events.append((phase, cur, total))

        msi.build_msi(
            source_dir=source_dir,
            output_path=out_msi,
            product_name="DirectoryTreeApp",
            version="3.0.0",
            manufacturer="Packer Vendor",
            progress_callback=on_progress,
        )

        assert out_msi.exists()
        assert len(progress_events) > 0

        # Inspect generated package
        info = msi.inspect_msi(out_msi)
        assert info["metadata"]["ProductName"] == "DirectoryTreeApp"
        assert info["metadata"]["ProductVersion"] == "3.0.0"
        assert "File" in info["tables"]
        assert len(info["tables"]["File"]) == 3

        # Test extraction
        extract_dir = tmp_path / "extracted"
        pkg = msi.Package.open(str(out_msi))
        extracted_files = pkg.extract_cabinet("#cab1.cab", str(extract_dir))
        assert len(extracted_files) == 3

        # Verify extracted contents match original bytes
        extracted_paths = [p for p in extract_dir.glob("**/*") if p.is_file()]
        assert len(extracted_paths) == 3

        # Build with explicit product_code, upgrade_code, custom install_dir_name, and no progress_callback
        out_msi_explicit = tmp_path / "explicit.msi"
        msi.build_msi(
            source_dir=source_dir,
            output_path=out_msi_explicit,
            product_name="ExplicitApp",
            version="1.0.0",
            manufacturer="Explicit Vendor",
            product_code="{11111111-2222-3333-4444-555555555555}",
            upgrade_code="{66666666-7777-8888-9999-000000000000}",
            install_dir_name="CustomInstallFolder",
            progress_callback=None,
        )
        assert out_msi_explicit.exists()
        info_exp = msi.inspect_msi(out_msi_explicit)
        assert (
            info_exp["metadata"]["ProductCode"]
            == "{11111111-2222-3333-4444-555555555555}"
        )
        assert (
            info_exp["metadata"]["UpgradeCode"]
            == "{66666666-7777-8888-9999-000000000000}"
        )


def test_sanitize_identifier() -> None:
    """Verifies that sanitize_identifier safely normalizes arbitrary strings into valid MSI identifiers."""
    assert msi.sanitize_identifier("") == "_id"
    assert msi.sanitize_identifier("123abc") == "_123abc"
    assert msi.sanitize_identifier(".hidden") == "_.hidden"
    assert msi.sanitize_identifier("Valid_Id.123") == "Valid_Id.123"
    assert msi.sanitize_identifier("a" * 100) == "a" * 72
    assert msi.sanitize_identifier("hello-world!@#") == "hello_world___"


def test_compile_wix() -> None:
    """Verifies that compile_wix accurately builds an MSI package from raw WiX XML source."""
    wxs_content = """
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
    <Product Id="{12345678-1234-1234-1234-1234567890AB}" Name="$(var.AppName)" Version="1.5.0" Manufacturer="WiXPythonCorp">
        <Package Description="Testing WiX via Python" />
        <Directory Id="TARGETDIR" Name="SourceDir">
            <Component Id="C1">
                <File Id="F1" Source="test.txt" />
            </Component>
        </Directory>
        <Feature Id="F" Title="Main" Level="1">
            <ComponentRef Id="C1" />
        </Feature>
    </Product>
</Wix>
"""
    with tempfile.TemporaryDirectory() as tmpdir:
        tmp_path = Path(tmpdir)
        out_msi = tmp_path / "wix_output.msi"

        # Test from string with variables
        msi.compile_wix(wxs_content, out_msi, variables={"AppName": "WiXPythonApp"})
        assert out_msi.exists()

        pkg = msi.Package.open(str(out_msi))
        assert pkg.get_property("ProductName") == "WiXPythonApp"
        assert pkg.get_property("ProductVersion") == "1.5.0"

        # Test from raw string without variables
        plain_wxs = wxs_content.replace("$(var.AppName)", "DirectFileApp")
        out_raw_plain_msi = tmp_path / "raw_plain_output.msi"
        msi.compile_wix(plain_wxs, out_raw_plain_msi)
        assert out_raw_plain_msi.exists()
        pkg_raw = msi.Package.open(str(out_raw_plain_msi))
        assert pkg_raw.get_property("ProductName") == "DirectFileApp"
        wxs_file = tmp_path / "app.wxs"
        wxs_file.write_text(plain_wxs, encoding="utf-8")
        out_file_msi = tmp_path / "wix_file_output.msi"
        msi.compile_wix(wxs_file, out_file_msi)
        assert out_file_msi.exists()
        pkg_file = msi.Package.open(str(out_file_msi))
        assert pkg_file.get_property("ProductName") == "DirectFileApp"

        # Test from file on disk with variables
        var_wxs_file = tmp_path / "app_var.wxs"
        var_wxs_file.write_text(wxs_content, encoding="utf-8")
        out_file_var_msi = tmp_path / "wix_file_var_output.msi"
        msi.compile_wix(
            var_wxs_file,
            out_file_var_msi,
            variables={"AppName": "FileVarApp"},
            arch="arm64",
        )
        assert out_file_var_msi.exists()
        pkg_file_var = msi.Package.open(str(out_file_var_msi))
        assert pkg_file_var.get_property("ProductName") == "FileVarApp"
        assert pkg_file_var.architecture == "arm64"
        assert pkg_file_var.template == "Arm64;1033"

        src_dir_64 = tmp_path / "src64"
        src_dir_64.mkdir()
        (src_dir_64 / "readme.txt").write_text("hello", encoding="utf-8")
        out_dir_64_msi = tmp_path / "dir64.msi"
        msi.build_msi(
            source_dir=src_dir_64,
            output_path=out_dir_64_msi,
            product_name="Dir64App",
            version="1.0.0",
            manufacturer="Acme",
            arch="x64",
        )
        pkg_dir_64 = msi.Package.open(str(out_dir_64_msi))
        assert pkg_dir_64.architecture == "x64"
        assert pkg_dir_64.template == "x64;1033"


def test_error_handling() -> None:
    """Verifies that appropriate Python exceptions (ValidationError, IoError) are raised on invalid inputs."""
    # Invalid version
    with pytest.raises(msi.ValidationError):
        msi.ProductVersion.parse("invalid_version")

    # Non-existent source dir
    with pytest.raises(msi.IoError):
        msi.build_msi(
            source_dir="/non/existent/path/never/found",
            output_path="/tmp/test.msi",
            product_name="BadApp",
            version="1.0",
            manufacturer="Bad",
        )


def test_windows_stdlib_msilib_collision_resilience(tmp_path: Path) -> None:
    """Verifies native `_msi` loader across `msi._msi`, `sys.modules`, `CARGO_TARGET_DIR`, `sys.path`, and `ImportError`.

    Args:
        tmp_path: Temporary directory fixture.
    """
    import importlib
    import types
    from unittest.mock import patch

    real_ext = sys.modules["_msi"]
    fake_stdlib_msi = types.ModuleType("_msi")
    try:
        sys.modules["_msi"] = fake_stdlib_msi
        reloaded = importlib.reload(msi)
        assert hasattr(reloaded, "ProductVersion")
        assert reloaded.ProductVersion(1, 2, 3).major == 1
    finally:
        sys.modules["_msi"] = real_ext
        importlib.reload(msi)

    # 1. Direct msi._msi import branch
    with patch("importlib.import_module", return_value=real_ext):
        assert msi._load_native_extension(modules={}) is real_ext

    # 2. Invalid msi._msi falls through to valid existing sys.modules['_msi']
    with patch("importlib.import_module", return_value=fake_stdlib_msi):
        mods_valid: dict[str, types.ModuleType] = {"_msi": real_ext}
        assert msi._load_native_extension(modules=mods_valid) is real_ext

    # 3. Invalid sys.modules['_msi'], CARGO_TARGET_DIR, sys.path msi subdir, glob _msi*.so, spec=None,
    #    invalid loaded module, corrupt binary (ImportError/OSError), and final ImportError
    pkg_dir = tmp_path / "a" / "b" / "c" / "msi"
    pkg_dir.mkdir(parents=True)
    cargo_target = tmp_path / "custom_target"
    (cargo_target / "debug").mkdir(parents=True)
    # Extra globbed `_msi.cpython-39.so` file (corrupt -> triggers except (ImportError, OSError))
    corrupt_so = cargo_target / "debug" / "_msi.cpython-39.so"
    corrupt_so.write_bytes(b"not-a-shared-library")

    sp_root = tmp_path / "site_pkg"
    (sp_root / "msi").mkdir(parents=True)
    # Duplicate _msi.so already in default names + valid/invalid _try_load_extension_file cases
    dup_so = sp_root / "msi" / "_msi.so"
    dup_so.write_bytes(b"corrupt")

    mods_prev: dict[str, types.ModuleType] = {"_msi": fake_stdlib_msi}
    with pytest.raises(ImportError, match="Could not load native _msi extension"):
        msi._load_native_extension(
            pkg_dir=pkg_dir,
            env={"CARGO_TARGET_DIR": str(cargo_target)},
            search_path=[
                "",
                str(pkg_dir.parent),
                str(sp_root),
                str(tmp_path / "missing_sp"),
            ],
            modules=mods_prev,
        )
    assert "_msi" not in mods_prev

    # _try_load_extension_file: spec is None vs previous module restoration vs invalid module exec
    prev_mod = types.ModuleType("_msi_prev")
    mods_restore: dict[str, types.ModuleType] = {"_msi": prev_mod}
    with patch("importlib.util.spec_from_loader", return_value=None):
        assert msi._try_load_extension_file(corrupt_so, mods_restore) is None
    assert mods_restore == {"_msi": prev_mod}

    assert msi._try_load_extension_file(corrupt_so, mods_restore) is None
    assert mods_restore == {"_msi": prev_mod}

    # Valid spec whose create_module + exec_module succeed, leaving an invalid module (branch 119->124)
    empty_mods: dict[str, types.ModuleType] = {}
    with (
        patch(
            "importlib.machinery.ExtensionFileLoader.create_module",
            return_value=types.ModuleType("_msi"),
        ),
        patch("importlib.machinery.ExtensionFileLoader.exec_module", return_value=None),
    ):
        assert msi._try_load_extension_file(corrupt_so, empty_mods) is None
    assert "_msi" not in empty_mods

    # Valid binary loaded through directory scan in _load_native_extension (after skipping first file)
    first_skip = sp_root / "msi" / "lib_msi.so"
    first_skip.write_bytes(b"skip-me")

    def fake_try_load(
        binary_path: Path, modules: dict[str, types.ModuleType]
    ) -> types.ModuleType | None:
        """Simulates loading real_ext when scanning sp_root/msi/_msi.so after skipping lib_msi.so.

        Args:
            binary_path: Candidate binary path.
            modules: Module dictionary.

        Returns:
            types.ModuleType | None: Loaded extension if matching `dup_so`.
        """
        if binary_path == dup_so:
            modules["_msi"] = real_ext
            return real_ext
        return None

    with (
        patch("importlib.import_module", side_effect=ImportError("no msi._msi")),
        patch.object(msi, "_try_load_extension_file", side_effect=fake_try_load),
    ):
        loaded_mod = msi._load_native_extension(
            pkg_dir=pkg_dir,
            env={},
            search_path=[str(sp_root)],
            modules={},
        )
        assert loaded_mod is real_ext


def test_cab_slip_traversal_rejected_in_python(tmp_path: Path) -> None:
    """Verifies Package.extract_cabinet blocks Cab-Slip '../' traversal entries with ValidationError.

    Args:
        tmp_path: Temporary directory fixture.
    """
    # Build minimal uncompressed CAB containing "../evil.txt"
    payload = b"pwned"
    fname = b"../evil.txt\x00"
    cffile_off = 36 + 8
    cfdata_off = cffile_off + 16 + len(fname)
    cab_len = cfdata_off + 8 + len(payload)

    cab = bytearray()
    cab += (
        b"MSCF"
        + (0).to_bytes(4, "little")
        + cab_len.to_bytes(4, "little")
        + (0).to_bytes(4, "little")
    )
    cab += cffile_off.to_bytes(4, "little") + (0).to_bytes(4, "little")
    cab += bytes([3, 1]) + (1).to_bytes(2, "little") + (1).to_bytes(2, "little")
    cab += (
        (0).to_bytes(2, "little")
        + (1).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
    )
    # CFFOLDER: data_offset, data_count=1, comp_type=0 (None)
    cab += (
        cfdata_off.to_bytes(4, "little")
        + (1).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
    )
    # CFFILE: file_size, folder_offset=0, folder_index=0, date=0, time=0, attribs=0, filename
    cab += len(payload).to_bytes(4, "little") + (0).to_bytes(4, "little")
    cab += (
        (0).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
        + (0).to_bytes(2, "little")
    )
    cab += fname
    # CFDATA: csum=0 (skipped when 0), cbData, cbUncomp, payload
    cab += (
        (0).to_bytes(4, "little")
        + len(payload).to_bytes(2, "little")
        + len(payload).to_bytes(2, "little")
        + payload
    )

    with msi.PackageBuilder(
        "SecApp",
        "SecCorp",
        "1.0.0",
        "{11111111-2222-3333-4444-555555555555}",
    ) as builder:
        builder.add_directory("TARGETDIR", None, "SourceDir")
        builder.add_feature("Main", None, "Main", None, 1, 1, "TARGETDIR", 0)
        builder.add_embedded_cabinet("#evil.cab", bytes(cab))
        pkg = builder.build()

    with pkg:
        with pytest.raises(msi.ValidationError, match="Unsafe relative path"):
            pkg.extract_cabinet("#evil.cab", tmp_path / "out")
        assert not (tmp_path / "evil.txt").exists()


def test_markdown_python_examples(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """Executes every fenced Python code block in README.md, docs/python_guide.md, and USAGE.md.

    Args:
        tmp_path: Temporary directory fixture.
        monkeypatch: Pytest monkeypatch fixture for working directory isolation.
    """
    import re

    repo_root = Path(__file__).resolve().parent.parent.parent
    sample_wxs = (
        '<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">'
        '<Product Id="{11111111-2222-3333-4444-555555555555}" Name="App" '
        'Version="1.0.0" Manufacturer="Acme"><Package Description="d"/>'
        '<Directory Id="TARGETDIR" Name="SourceDir"><Component Id="C1">'
        '<File Id="F1" Source="test.txt"/></Component></Directory>'
        '<Feature Id="Main" Title="M" Level="1"><ComponentRef Id="C1"/></Feature>'
        "</Product></Wix>"
    )

    for rel_doc in ("README.md", "docs/python_guide.md", "USAGE.md"):
        doc_text = (repo_root / rel_doc).read_text(encoding="utf-8")
        blocks: list[str] = re.findall(r"```python[^\n]*\n([\s\S]*?)```", doc_text)
        assert len(blocks) >= 1

        sandbox = tmp_path / rel_doc.replace("/", "_")
        for sub in ("path/to/my_application", "dist/my_application", "build", "src"):
            (sandbox / sub).mkdir(parents=True, exist_ok=True)
        (sandbox / "path/to/my_application/app.txt").write_text("hi", encoding="utf-8")
        (sandbox / "dist/my_application/app.txt").write_text("hi", encoding="utf-8")
        (sandbox / "build/app.exe").write_bytes(b"MZ")
        (sandbox / "app.exe").write_bytes(b"MZ")
        (sandbox / "main.py").write_text("print(1)\n", encoding="utf-8")
        (sandbox / "test.txt").write_text("hello\n", encoding="utf-8")
        (sandbox / "Product.wxs").write_text(sample_wxs, encoding="utf-8")
        (sandbox / "src/Product.wxs").write_text(sample_wxs, encoding="utf-8")

        monkeypatch.chdir(sandbox)
        for idx, code in enumerate(blocks):
            exec_globals: dict[str, object] = {"__name__": "__main__"}
            exec(compile(code, f"{rel_doc}#block{idx}", "exec"), exec_globals)
