#!/usr/bin/env python3
"""Real screenshot generator for msi-rs.

Compiles genuine `.wxs` manifests into `.msi` packages using `msi-cli`, executes
`msi-gui --headless --screenshot` to capture direct Rust `SoftwareBuffer` PNG
frames (zero hand-drawn GUI mockups), and captures `msi-cli` TUI and CLI stdout
streams to produce all six documentation screenshots:
1. Native Desktop GUI Welcome Dialog (`gui_welcome_dialog.png`)
2. Native Desktop GUI Feature Selection Tree Dialog (`gui_feature_tree_dialog.png`)
3. Native Desktop GUI Progress & Telemetry Dialog (`gui_progress_dialog.png`)
4. Terminal User Interface (TUI) Wizard (`tui_wizard.png`)
5. CLI Installation & Package Inspection Output (`cli_install_output.png`)
6. CLI Multi-Cabinet Pack & Embedded Chainer Output (`cli_chainer_output.png`)
"""

from __future__ import annotations

import io
import os
import subprocess
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Sequence

from PIL import Image, ImageDraw, ImageFont

# Terminal Palette for stdout / 80x24 VT100 captures
TERM_BG = (18, 20, 28)
TERM_TITLE_BG = (34, 38, 48)
TERM_BORDER = (58, 64, 82)
TERM_TEXT = (224, 230, 242)
TERM_DIM = (130, 140, 162)
TERM_BLUE = (96, 165, 250)
TERM_GREEN = (74, 222, 128)
TERM_CYAN = (56, 189, 248)
TERM_YELLOW = (250, 204, 21)
TERM_PURPLE = (192, 132, 252)

BOX_DRAWING_CHARS = frozenset("┌┐└┘─│├┤┬┴┼█░")

EXAMPLE_APP_WXS = """<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="{9A1F4C3B-2D6E-4F8A-9C7B-1E3D5F7A9B0C}"
           Name="ExampleApp"
           Language="1033"
           Version="1.2.0"
           Manufacturer="Contoso Systems Inc."
           UpgradeCode="{8B2E5D4C-3F7A-4E9B-8D6C-2F4E6A8B0C1D}">
    <Package InstallerVersion="500" Compressed="yes" Platform="x64" />
    <Media Id="1" Cabinet="#cab1.cab" EmbedCab="yes" />
    <WixVariable Id="WixUILicenseRtf" Value="LICENSE.txt" />
    <UIRef Id="WixUI_Mondo" />

    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder">
        <Directory Id="INSTALLDIR" Name="ExampleApp">
          <Component Id="CompServer" Guid="{11111111-2222-3333-4444-555555555501}">
            <File Id="FileServer" Source="server.bin" KeyPath="yes" />
          </Component>
          <Component Id="CompLibs" Guid="{11111111-2222-3333-4444-555555555502}">
            <File Id="FileLibs" Source="libcore.dylib" KeyPath="yes" />
          </Component>
          <Component Id="CompCli" Guid="{11111111-2222-3333-4444-555555555503}">
            <File Id="FileCli" Source="msi-cli.bin" KeyPath="yes" />
          </Component>
          <Component Id="CompDocs" Guid="{11111111-2222-3333-4444-555555555504}">
            <File Id="FileDocs" Source="docs.md" KeyPath="yes" />
          </Component>
          <Component Id="CompDbg" Guid="{11111111-2222-3333-4444-555555555505}">
            <File Id="FileDbg" Source="symbols.dbg" KeyPath="yes" />
          </Component>
        </Directory>
      </Directory>
    </Directory>

    <Feature Id="CoreRuntime"
             Title="ExampleApp Core Runtime"
             Description="Core execution binaries and runtime daemon services."
             Level="1"
             ConfigurableDirectory="INSTALLDIR">
      <Feature Id="ServerDaemon"
               Title="Server Daemon &amp; Service"
               Description="Background service daemon and IPC listener."
               Level="1">
        <ComponentRef Id="CompServer" />
      </Feature>
      <Feature Id="SharedLibs"
               Title="Shared Libraries (.dylib / .so)"
               Description="Cross-platform native shared libraries."
               Level="1">
        <ComponentRef Id="CompLibs" />
      </Feature>
      <Feature Id="CliTools"
               Title="Command Line Utilities"
               Description="Command-line execution and management utilities."
               Level="1">
        <ComponentRef Id="CompCli" />
      </Feature>
    </Feature>
    <Feature Id="DocsSdk"
             Title="Documentation &amp; SDK Samples"
             Description="API documentation and C/Python SDK examples."
             Level="1000">
      <ComponentRef Id="CompDocs" />
    </Feature>
    <Feature Id="DebugSymbols"
             Title="Debugging Symbols &amp; Tools"
             Description="DWARF / PDB symbols for crash diagnostics."
             Level="1000">
      <ComponentRef Id="CompDbg" />
    </Feature>
  </Product>
</Wix>
"""

OPENEDX_PRODUCT_WXS = """<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Product Id="{7C4E9A1B-5D2F-4B8E-9A3C-1E5F7B9D0A2E}"
           Name="Open edX Stack"
           Language="1033"
           Version="2026.1.0"
           Manufacturer="LibScript Organization"
           UpgradeCode="{6B3D8F0A-4C1E-4A7D-8F2B-0D4E6A8C9B1F}">
    <Package InstallerVersion="500" Compressed="yes" Platform="x64" />
    <Media Id="1" Cabinet="#engine.cab" EmbedCab="yes" />
    <Media Id="2" Cabinet="#runtimes.cab" EmbedCab="yes" />
    <Media Id="3" Cabinet="#databases.cab" EmbedCab="yes" />
    <Media Id="4" Cabinet="#codebase.cab" EmbedCab="yes" />
    <UIRef Id="WixUI_Mondo" />
    <EmbeddedChainer Id="LibScriptChainer" FileKey="FileEngine" CommandLine="/quiet" Condition="NOT Installed" />

    <Directory Id="TARGETDIR" Name="SourceDir">
      <Directory Id="ProgramFiles64Folder">
        <Directory Id="INSTALLDIR" Name="OpenEdX" />
      </Directory>
    </Directory>

    <Feature Id="OpenEdXFeature" Title="Open edX Full Stack" Level="1">
      <ComponentGroupRef Id="PayloadGroup" />
    </Feature>
  </Product>
</Wix>
"""

OPENEDX_PAYLOAD_WXS = """<?xml version="1.0" encoding="UTF-8"?>
<Wix xmlns="http://schemas.microsoft.com/wix/2006/wi">
  <Fragment>
    <ComponentGroup Id="PayloadGroup" Directory="INSTALLDIR">
      <Component Id="CompEngine" Guid="{22222222-3333-4444-5555-666666666601}" DiskId="1">
        <File Id="FileEngine" Source="engine.bin" KeyPath="yes" />
      </Component>
      <Component Id="CompRuntimes" Guid="{22222222-3333-4444-5555-666666666602}" DiskId="2">
        <File Id="FileRuntimes" Source="runtimes.bin" KeyPath="yes" />
      </Component>
      <Component Id="CompDatabases" Guid="{22222222-3333-4444-5555-666666666603}" DiskId="3">
        <File Id="FileDatabases" Source="databases.bin" KeyPath="yes" />
      </Component>
      <Component Id="CompCodebase" Guid="{22222222-3333-4444-5555-666666666604}" DiskId="4">
        <File Id="FileCodebase" Source="codebase.bin" KeyPath="yes" />
      </Component>
    </ComponentGroup>
  </Fragment>
</Wix>
"""


@dataclass
class GuiTreeNode:
    """Represents a feature tree node exported from `msi-gui --dump-state`.

    Attributes:
        depth: Nesting level (`0` for root, `1` for child).
        feature_id: Feature identifier in the MSI `Feature` table.
        title: Display title of the feature.
        size_bytes: Calculated size of the feature in bytes.
        install_state: Installation state (`Local` or `Absent`).
        description: Feature description string.
    """

    depth: int
    feature_id: str
    title: str
    size_bytes: int
    install_state: str
    description: str


@dataclass
class GuiControlRecord:
    """Represents a control record exported from `msi-gui --dump-state`.

    Attributes:
        control_id: Control identifier in the MSI `Control` table.
        control_type: Control type name (`PushButton`, `Text`, `SelectionTree`, etc.).
        x: Horizontal coordinate in dialog units (DLUs).
        y: Vertical coordinate in dialog units (DLUs).
        width: Width in dialog units (DLUs).
        height: Height in dialog units (DLUs).
        visible: Whether the control is visible.
        enabled: Whether the control is enabled.
        is_default: Whether the control is the default dialog button.
        progress: Progress percentage (`0..=100`).
        text: Evaluated control text.
    """

    control_id: str
    control_type: str
    x: int
    y: int
    width: int
    height: int
    visible: bool
    enabled: bool
    is_default: bool
    progress: int
    text: str


@dataclass
class GuiRuntimeState:
    """Parsed snapshot of `GuiDesktopRuntime` exported by `msi-gui --dump-state`.

    Attributes:
        window_title: Formatted window title bar string.
        active_dialog: Active dialog identifier.
        dialog_title: Evaluated dialog title.
        theme_style: Active wizard theme preset name.
        properties: Evaluated MSI properties map.
        controls: Ordered list of dialog controls.
        tree_nodes: Feature selection tree nodes.
        volume_costs: Volume disk space tuples `(volume, required_bytes, free_bytes)`.
        action_logs: Real-time action telemetry log lines.
    """

    window_title: str = "msi-gui"
    active_dialog: str = "WelcomeDlg"
    dialog_title: str = "Setup"
    theme_style: str = "Mondo"
    properties: dict[str, str] = field(default_factory=dict)
    controls: list[GuiControlRecord] = field(default_factory=list)
    tree_nodes: list[GuiTreeNode] = field(default_factory=list)
    volume_costs: list[tuple[str, int, int]] = field(default_factory=list)
    action_logs: list[str] = field(default_factory=list)


@dataclass
class CapturedWorkspaceArtifacts:
    """Holds direct `msi-gui --screenshot` PNGs, state snapshots, and CLI/TUI outputs.

    Attributes:
        welcome_png_bytes: Raw PNG bytes rendered by `msi-gui --screenshot` for `WelcomeDlg`.
        customize_png_bytes: Raw PNG bytes rendered by `msi-gui --screenshot` for `CustomizeDlg`.
        progress_png_bytes: Raw PNG bytes rendered by `msi-gui --screenshot` for `ProgressDlg`.
        welcome_state: `GuiDesktopRuntime` state snapshot for `WelcomeDlg`.
        customize_state: `GuiDesktopRuntime` state snapshot for `CustomizeDlg`.
        progress_state: `GuiDesktopRuntime` state snapshot for `ProgressDlg`.
        tui_lines: 80x24 character rows captured from `msi-cli install --tui`.
        cli_install_lines: Terminal session lines from `msi-cli install` and `msi-cli info`.
        cli_chainer_lines: Terminal session lines from `msi-cli pack -v` and `msi-cli msiexec /i`.
    """

    welcome_png_bytes: bytes
    customize_png_bytes: bytes
    progress_png_bytes: bytes
    welcome_state: GuiRuntimeState
    customize_state: GuiRuntimeState
    progress_state: GuiRuntimeState
    tui_lines: list[str]
    cli_install_lines: list[tuple[str, str]]
    cli_chainer_lines: list[tuple[str, str]]


def decode_png_bytes(png_bytes: bytes) -> Image.Image:
    """Decodes raw PNG bytes written by `msi-gui --screenshot` into an RGBA PIL Image.

    Args:
        png_bytes: Raw PNG byte buffer produced by Rust `SoftwareBuffer::save_png`.

    Returns:
        Decoded `RGBA` PIL `Image.Image` instance.

    Raises:
        ValueError: If `png_bytes` does not start with the standard 8-byte PNG signature.
    """
    png_sig = bytes([0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])
    if not png_bytes.startswith(png_sig):
        raise ValueError("invalid PNG header in msi-gui --screenshot output")
    with Image.open(io.BytesIO(png_bytes)) as opened:
        converted: Image.Image = opened.convert("RGBA")
        return converted


def load_mono_font(
    size: int,
    *,
    bold: bool = False,
) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    """Loads a system monospace TrueType font for terminal stdout rendering.

    Args:
        size: Font pixel size.
        bold: Whether to prefer bold weight.

    Returns:
        Loaded PIL font object.
    """
    candidates = (
        [
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/SFNSMono.ttf",
            "/Library/Fonts/Courier New Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf",
            "C:/Windows/Fonts/consolab.ttf",
        ]
        if bold
        else [
            "/System/Library/Fonts/Menlo.ttc",
            "/System/Library/Fonts/SFNSMono.ttf",
            "/Library/Fonts/Courier New.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
            "C:/Windows/Fonts/consola.ttf",
        ]
    )

    for path in candidates:
        if os.path.exists(path):
            try:
                index = 1 if (bold and path.endswith(".ttc")) else 0
                return ImageFont.truetype(path, size, index=index)
            except OSError:
                try:
                    return ImageFont.truetype(path, size, index=0)
                except OSError:
                    continue

    return ImageFont.load_default()


def parse_runtime_state(text: str) -> GuiRuntimeState:
    """Parses the structured text output of `msi-gui --dump-state`.

    Args:
        text: Multi-line state dump written by `msi-gui`.

    Returns:
        Populated `GuiRuntimeState` instance.
    """
    state = GuiRuntimeState()
    for raw_line in text.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if line.startswith("WINDOW_TITLE="):
            state.window_title = line.split("=", 1)[1]
        elif line.startswith("ACTIVE_DIALOG="):
            state.active_dialog = line.split("=", 1)[1]
        elif line.startswith("DIALOG_TITLE="):
            state.dialog_title = line.split("=", 1)[1]
        elif line.startswith("THEME_STYLE="):
            state.theme_style = line.split("=", 1)[1]
        elif line.startswith("PROP:"):
            kv = line[len("PROP:") :]
            if "=" in kv:
                k, v = kv.split("=", 1)
                state.properties[k] = v
        elif line.startswith("CONTROL:"):
            parts = line[len("CONTROL:") :].split("|")
            if len(parts) >= 7:
                coords = [int(v) for v in parts[2].split(",")]
                c_text = parts[7].split("=", 1)[1] if len(parts) >= 8 else ""
                state.controls.append(
                    GuiControlRecord(
                        control_id=parts[0],
                        control_type=parts[1],
                        x=coords[0],
                        y=coords[1],
                        width=coords[2],
                        height=coords[3],
                        visible=parts[3].endswith("true"),
                        enabled=parts[4].endswith("true"),
                        is_default=parts[5].endswith("true"),
                        progress=int(parts[6].split("=", 1)[1]),
                        text=c_text,
                    )
                )
        elif line.startswith("TREE_NODE:"):
            parts = line[len("TREE_NODE:") :].split("|", 5)
            if len(parts) == 6:
                state.tree_nodes.append(
                    GuiTreeNode(
                        depth=int(parts[0]),
                        feature_id=parts[1],
                        title=parts[2],
                        size_bytes=int(parts[3]),
                        install_state=parts[4],
                        description=parts[5],
                    )
                )
        elif line.startswith("VOLUME_COST:"):
            parts = line[len("VOLUME_COST:") :].split("|")
            if len(parts) >= 5:
                state.volume_costs.append((parts[0], int(parts[3]), int(parts[4])))
        elif line.startswith("ACTION_LOG:"):
            state.action_logs.append(line[len("ACTION_LOG:") :])

    return state


def ensure_workspace_binaries(repo_root: Path) -> tuple[Path, Path]:
    """Locates or compiles the `msi-cli` and `msi-gui` binaries in the workspace.

    Args:
        repo_root: Path to the `msi-rs` repository root.

    Returns:
        Tuple of `(msi_cli_bin_path, msi_gui_bin_path)`.
    """
    exe_suffix = ".exe" if os.name == "nt" else ""
    for profile in ("debug", "release"):
        msi_bin = repo_root / "target" / profile / f"msi-cli{exe_suffix}"
        gui_bin = repo_root / "target" / profile / f"msi-gui{exe_suffix}"
        if msi_bin.exists() and gui_bin.exists():
            return (msi_bin, gui_bin)

    subprocess.run(
        ["cargo", "build", "--quiet", "--bin", "msi-cli", "--bin", "msi-gui"],
        cwd=repo_root,
        check=True,
    )
    return (
        repo_root / "target" / "debug" / f"msi-cli{exe_suffix}",
        repo_root / "target" / "debug" / f"msi-gui{exe_suffix}",
    )


def _invoke_msi_gui_screenshot(
    gui_bin: Path,
    package_path: Path,
    dialog: str,
    png_out: Path,
    state_out: Path,
    *,
    cwd: Path,
    progress: int | None = None,
    action_text: str | None = None,
    action_logs: Sequence[str] = (),
) -> tuple[bytes, GuiRuntimeState]:
    """Invokes `msi-gui --headless --screenshot` to render a dialog via Rust `SoftwareBuffer`.

    Args:
        gui_bin: Path to compiled `msi-gui` executable.
        package_path: Path to target `.msi` package.
        dialog: MSI dialog identifier to activate.
        png_out: Destination PNG screenshot path.
        state_out: Destination state dump path.
        cwd: Working directory for subprocess execution.
        progress: Optional progress bar percentage (`0..=100`).
        action_text: Optional `ActionText` status description.
        action_logs: Optional sequence of telemetry lines for `ProgressDlg`.

    Returns:
        Tuple `(png_bytes, parsed_runtime_state)`.
    """
    cmd = [
        str(gui_bin),
        str(package_path),
        "--headless",
        "--theme",
        "mondo",
        "--backend",
        "software",
        "--dialog",
        dialog,
        "--dump-state",
        str(state_out),
        "--screenshot",
        str(png_out),
    ]
    if progress is not None:
        cmd.extend(["--progress", str(progress)])
    if action_text is not None:
        cmd.extend(["--action-text", action_text])
    for log_line in action_logs:
        cmd.extend(["--action-log", log_line])

    subprocess.run(cmd, cwd=cwd, check=True)
    return (
        png_out.read_bytes(),
        parse_runtime_state(state_out.read_text(encoding="utf-8")),
    )


def capture_workspace_artifacts(repo_root: Path) -> CapturedWorkspaceArtifacts:
    """Builds `.msi` packages and runs `msi-gui --screenshot` and `msi-cli` to capture real outputs.

    Args:
        repo_root: Path to the `msi-rs` repository root.

    Returns:
        Populated `CapturedWorkspaceArtifacts` containing Rust-rendered GUI PNGs and CLI/TUI outputs.
    """
    msi_bin, gui_bin = ensure_workspace_binaries(repo_root)
    license_src = repo_root / "LICENSE-APACHE"
    license_text = (
        license_src.read_text(encoding="utf-8")
        if license_src.exists()
        else "Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0)"
    )

    with tempfile.TemporaryDirectory(prefix="msi_rs_real_screenshots_") as tmp_str:
        tmp_dir = Path(tmp_str)
        target_root = tmp_dir / "target_root"
        target_root.mkdir(parents=True, exist_ok=True)
        nl = chr(10)
        target_prop = (
            f'    <Property Id="TARGETDIR" Value="{target_root}" />{nl}  </Product>'
        )

        (tmp_dir / "LICENSE.txt").write_text(license_text, encoding="utf-8")
        (tmp_dir / "server.bin").write_bytes(b"\x7fELF" + b"\x00" * 24_576)
        (tmp_dir / "libcore.dylib").write_bytes(b"\xcf\xfa\xed\xfe" + b"\x00" * 16_384)
        (tmp_dir / "msi-cli.bin").write_bytes(b"\x7fELF" + b"\x00" * 12_288)
        (tmp_dir / "docs.md").write_text(
            "# ExampleApp SDK Documentation", encoding="utf-8"
        )
        (tmp_dir / "symbols.dbg").write_bytes(b"DWARF" + b"\x00" * 8_192)
        (tmp_dir / "ExampleApp.wxs").write_text(
            EXAMPLE_APP_WXS.replace("  </Product>", target_prop),
            encoding="utf-8",
        )

        (tmp_dir / "engine.bin").write_bytes(b"ENGINE" + b"\x00" * 8_192)
        (tmp_dir / "runtimes.bin").write_bytes(b"RUNTIMES" + b"\x00" * 16_384)
        (tmp_dir / "databases.bin").write_bytes(b"DATABASES" + b"\x00" * 16_384)
        (tmp_dir / "codebase.bin").write_bytes(b"CODEBASE" + b"\x00" * 24_576)
        (tmp_dir / "Product.wxs").write_text(
            OPENEDX_PRODUCT_WXS.replace("  </Product>", target_prop),
            encoding="utf-8",
        )
        (tmp_dir / "Payload.wxs").write_text(OPENEDX_PAYLOAD_WXS, encoding="utf-8")

        example_msi = tmp_dir / "ExampleApp.msi"
        openedx_msi = tmp_dir / "OpenEdX-Setup.msi"

        subprocess.run(
            [
                str(msi_bin),
                "pack",
                "-o",
                "ExampleApp.msi",
                "-ext",
                "WixUIExtension",
                "ExampleApp.wxs",
            ],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )

        pack_proc = subprocess.run(
            [
                str(msi_bin),
                "pack",
                "-v",
                "-o",
                "OpenEdX-Setup.msi",
                "-ext",
                "WixUIExtension",
                "Product.wxs",
                "Payload.wxs",
            ],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )

        install_log_path = tmp_dir / "install.log"
        install_proc = subprocess.run(
            [
                str(msi_bin),
                "install",
                "./ExampleApp.msi",
                "--ui",
                "basic",
                "--log",
                "./install.log",
            ],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )
        info_proc = subprocess.run(
            [str(msi_bin), "info", "./ExampleApp.msi"],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )
        install_log_lines = (
            install_log_path.read_text(encoding="utf-8").splitlines()
            if install_log_path.exists()
            else []
        )

        chainer_log_path = tmp_dir / "chainer.log"
        chainer_proc = subprocess.run(
            [
                str(msi_bin),
                "msiexec",
                "/i",
                "OpenEdX-Setup.msi",
                "/qn",
                "PROP_MYSQL_PORT=3306",
                "PROP_REDIS_PORT=6379",
                "/lv",
                "./chainer.log",
            ],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )
        chainer_log_lines = (
            chainer_log_path.read_text(encoding="utf-8").splitlines()
            if chainer_log_path.exists()
            else []
        )

        tui_proc = subprocess.run(
            [str(msi_bin), "install", "./ExampleApp.msi", "--tui"],
            cwd=tmp_dir,
            check=True,
            capture_output=True,
            text=True,
        )
        tui_frame_lines = [
            line
            for line in tui_proc.stdout.splitlines()
            if not line.startswith("Successfully installed")
        ]

        welcome_png_bytes, welcome_state = _invoke_msi_gui_screenshot(
            gui_bin,
            example_msi,
            "WelcomeDlg",
            tmp_dir / "welcome.png",
            tmp_dir / "welcome_state.txt",
            cwd=tmp_dir,
        )
        customize_png_bytes, customize_state = _invoke_msi_gui_screenshot(
            gui_bin,
            example_msi,
            "CustomizeDlg",
            tmp_dir / "customize.png",
            tmp_dir / "customize_state.txt",
            cwd=tmp_dir,
        )
        progress_png_bytes, progress_state = _invoke_msi_gui_screenshot(
            gui_bin,
            openedx_msi,
            "ProgressDlg",
            tmp_dir / "progress.png",
            tmp_dir / "progress_state.txt",
            cwd=tmp_dir,
            progress=68,
            action_text="Status: Executing transaction for Open edX Stack...",
            action_logs=chainer_log_lines[:5],
        )

        cli_install_lines: list[tuple[str, str]] = [
            (
                "$ msi-cli install ./ExampleApp.msi --ui basic --log ./install.log",
                "cmd",
            ),
        ]
        for log_line in install_log_lines:
            style = "green" if "committed successfully" in log_line else "dim"
            cli_install_lines.append((f"  {log_line}", style))
        for out_line in install_proc.stdout.strip().splitlines():
            cli_install_lines.append((out_line, "green"))
        cli_install_lines.append(("", "dim"))
        cli_install_lines.append(("$ msi-cli info ./ExampleApp.msi", "cmd"))
        for info_line in info_proc.stdout.strip().splitlines():
            cli_install_lines.append((info_line, "text"))

        cli_chainer_lines: list[tuple[str, str]] = [
            (
                "$ msi-cli pack -v -o OpenEdX-Setup.msi -ext WixUIExtension Product.wxs Payload.wxs",
                "cmd",
            ),
        ]
        for pack_line in pack_proc.stdout.strip().splitlines():
            style = "blue" if pack_line.startswith("[INFO]") else "dim"
            cli_chainer_lines.append((pack_line, style))
        cli_chainer_lines.append(("", "dim"))
        cli_chainer_lines.append(
            (
                "$ msi-cli msiexec /i OpenEdX-Setup.msi /qn PROP_MYSQL_PORT=3306 PROP_REDIS_PORT=6379 /lv ./chainer.log",
                "cmd",
            )
        )
        for ch_line in chainer_log_lines:
            style = "yellow" if "MsiEmbeddedChainer" in ch_line else "dim"
            cli_chainer_lines.append((f"  {ch_line}", style))
        for out_line in chainer_proc.stdout.strip().splitlines():
            cli_chainer_lines.append((out_line, "green"))

        return CapturedWorkspaceArtifacts(
            welcome_png_bytes=welcome_png_bytes,
            customize_png_bytes=customize_png_bytes,
            progress_png_bytes=progress_png_bytes,
            welcome_state=welcome_state,
            customize_state=customize_state,
            progress_state=progress_state,
            tui_lines=tui_frame_lines,
            cli_install_lines=cli_install_lines,
            cli_chainer_lines=cli_chainer_lines,
        )


def draw_terminal_chrome(
    draw: ImageDraw.ImageDraw,
    width: int,
    height: int,
    title: str,
) -> int:
    """Draws dark terminal window title bar and outer frame border for TUI/CLI captures.

    Args:
        draw: PIL `ImageDraw` context.
        width: Image width in pixels.
        height: Image height in pixels.
        title: Terminal window title bar caption.

    Returns:
        Height of the terminal title bar in pixels.
    """
    title_h = 34
    draw.rectangle([(0, 0), (width - 1, title_h)], fill=TERM_TITLE_BG)
    draw.line([(0, title_h), (width, title_h)], fill=TERM_BORDER, width=1)

    lights = [
        ((18, 17), (255, 95, 86), (224, 68, 62)),
        ((38, 17), (255, 189, 46), (222, 159, 26)),
        ((58, 17), (39, 201, 63), (26, 171, 43)),
    ]
    for (cx, cy), fill_c, rim_c in lights:
        r = 6
        draw.ellipse(
            [(cx - r, cy - r), (cx + r, cy + r)],
            fill=fill_c,
            outline=rim_c,
            width=1,
        )

    font = load_mono_font(12, bold=True)
    bbox = draw.textbbox((0, 0), title, font=font)
    tw = bbox[2] - bbox[0]
    th = bbox[3] - bbox[1]
    draw.text(
        ((width - tw) // 2, (title_h - th) // 2 - 1),
        title,
        fill=TERM_TEXT,
        font=font,
    )
    draw.rectangle([(0, 0), (width - 1, height - 1)], outline=TERM_BORDER, width=1)
    return title_h


def draw_box_drawing_cell(
    draw: ImageDraw.ImageDraw,
    ch: str,
    x: int,
    y: int,
    cell_w: int,
    cell_h: int,
    color: tuple[int, int, int],
) -> None:
    """Draws a crisp Unicode box-drawing glyph inside an 80x24 terminal cell.

    Args:
        draw: PIL `ImageDraw` context.
        ch: Box-drawing or progress-block character.
        x: Cell left pixel coordinate.
        y: Cell top pixel coordinate.
        cell_w: Cell width in pixels.
        cell_h: Cell height in pixels.
        color: RGB stroke/fill color.
    """
    cx = x + cell_w // 2
    cy = y + cell_h // 2
    right = x + cell_w
    bottom = y + cell_h

    segments: dict[str, list[tuple[tuple[int, int], tuple[int, int]]]] = {
        "─": [((x, cy), (right, cy))],
        "│": [((cx, y), (cx, bottom))],
        "┌": [((cx, cy), (right, cy)), ((cx, cy), (cx, bottom))],
        "┐": [((x, cy), (cx, cy)), ((cx, cy), (cx, bottom))],
        "└": [((cx, y), (cx, cy)), ((cx, cy), (right, cy))],
        "┘": [((cx, y), (cx, cy)), ((x, cy), (cx, cy))],
        "├": [((cx, y), (cx, bottom)), ((cx, cy), (right, cy))],
        "┤": [((cx, y), (cx, bottom)), ((x, cy), (cx, cy))],
        "┬": [((x, cy), (right, cy)), ((cx, cy), (cx, bottom))],
        "┴": [((x, cy), (right, cy)), ((cx, y), (cx, cy))],
        "┼": [((x, cy), (right, cy)), ((cx, y), (cx, bottom))],
    }
    if ch in segments:
        for start, end in segments[ch]:
            draw.line([start, end], fill=color, width=2)
    elif ch == "█":
        draw.rectangle([x, y + 2, right - 1, bottom - 2], fill=color)
    elif ch == "░":
        draw.rectangle([x, y + 2, right - 1, bottom - 2], outline=color, width=1)


def render_tui_from_lines(tui_lines: Sequence[str]) -> Image.Image:
    """Renders `tui_wizard.png` from the 80x24 character grid output by `msi-cli install --tui`.

    Args:
        tui_lines: 80x24 character rows captured from `msi-cli install ./ExampleApp.msi --tui`.

    Returns:
        Rendered PIL `Image.Image`.
    """
    cell_w, cell_h = 8, 16
    pad_x, pad_y = 20, 14
    cols = 80
    rows = max(24, len(tui_lines))
    width = pad_x * 2 + cols * cell_w
    title_h = 34
    height = title_h + pad_y * 2 + rows * cell_h

    img = Image.new("RGB", (width, height), TERM_BG)
    draw = ImageDraw.Draw(img)
    draw_terminal_chrome(
        draw,
        width,
        height,
        "zsh — msi-cli install ./ExampleApp.msi --tui (80x24)",
    )

    font_mono = load_mono_font(13)
    font_bold = load_mono_font(13, bold=True)

    for row_idx, line in enumerate(tui_lines[:rows]):
        y = title_h + pad_y + row_idx * cell_h
        is_focused_btn = "[>" in line
        is_title_border = "┌" in line or "┘" in line
        for col_idx, ch in enumerate(line[:cols]):
            if ch == " ":
                continue
            x = pad_x + col_idx * cell_w
            if ch in BOX_DRAWING_CHARS:
                box_col = (
                    TERM_BLUE if is_title_border or ch in "┌┐└┘─│├┤" else TERM_GREEN
                )
                draw_box_drawing_cell(draw, ch, x, y, cell_w, cell_h, box_col)
            else:
                fg = (
                    TERM_GREEN
                    if is_focused_btn
                    else (TERM_BLUE if is_title_border else TERM_TEXT)
                )
                draw.text(
                    (x, y),
                    ch,
                    fill=fg,
                    font=font_bold
                    if (is_focused_btn or is_title_border)
                    else font_mono,
                )

    return img


def render_terminal_session(
    title: str,
    lines: Sequence[tuple[str, str]],
) -> Image.Image:
    """Renders a captured CLI terminal execution session into a PNG image.

    Args:
        title: Terminal window title bar caption.
        lines: Sequence of `(line_text, color_style)` pairs captured from `msi-cli`.

    Returns:
        Rendered PIL `Image.Image`.
    """
    width = 780
    line_h = 20
    title_h = 34
    pad_y = 16
    max_chars = 100

    wrapped_entries: list[tuple[str, str]] = []
    for text, style in lines:
        if len(text) <= max_chars:
            wrapped_entries.append((text, style))
        else:
            split_idx = text.rfind(" ", 0, max_chars)
            if split_idx <= 0:
                split_idx = max_chars
            wrapped_entries.append((text[:split_idx], style))
            wrapped_entries.append((f"  {text[split_idx:].lstrip()}", style))

    height = max(320, title_h + pad_y * 2 + len(wrapped_entries) * line_h)

    img = Image.new("RGB", (width, height), TERM_BG)
    draw = ImageDraw.Draw(img)
    draw_terminal_chrome(draw, width, height, title)

    font_reg = load_mono_font(12)
    font_bold = load_mono_font(12, bold=True)

    palette = {
        "cmd": TERM_TEXT,
        "text": TERM_TEXT,
        "dim": TERM_DIM,
        "blue": TERM_BLUE,
        "green": TERM_GREEN,
        "cyan": TERM_CYAN,
        "yellow": TERM_YELLOW,
        "purple": TERM_PURPLE,
    }

    y = title_h + pad_y
    for text, style in wrapped_entries:
        if not text:
            y += line_h // 2
            continue
        is_cmd = style == "cmd"
        color = palette.get(style, TERM_TEXT)
        draw.text(
            (20, y),
            text,
            fill=color,
            font=font_bold if (is_cmd or style == "green") else font_reg,
        )
        y += line_h

    return img


def generate_gui_welcome(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Returns `gui_welcome_dialog.png` directly from `msi-gui --screenshot` `SoftwareBuffer` output.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Decoded PIL `Image.Image` rendered by Rust `SoftwareBuffer`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return decode_png_bytes(cap.welcome_png_bytes)


def generate_gui_feature_tree(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Returns `gui_feature_tree_dialog.png` directly from `msi-gui --screenshot` `SoftwareBuffer` output.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Decoded PIL `Image.Image` rendered by Rust `SoftwareBuffer`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return decode_png_bytes(cap.customize_png_bytes)


def generate_gui_progress(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Returns `gui_progress_dialog.png` directly from `msi-gui --screenshot` `SoftwareBuffer` output.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Decoded PIL `Image.Image` rendered by Rust `SoftwareBuffer`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return decode_png_bytes(cap.progress_png_bytes)


def generate_tui_wizard(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Generates `tui_wizard.png` from real `msi-cli install --tui` execution.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Rendered PIL `Image.Image`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return render_tui_from_lines(cap.tui_lines)


def generate_cli_install(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Generates `cli_install_output.png` from real `msi-cli install` and `msi-cli info` execution.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Rendered PIL `Image.Image`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return render_terminal_session(
        "zsh — msi-cli install ./ExampleApp.msi --ui basic --log ./install.log",
        cap.cli_install_lines,
    )


def generate_cli_chainer(
    artifacts: CapturedWorkspaceArtifacts | None = None,
) -> Image.Image:
    """Generates `cli_chainer_output.png` from real `msi-cli pack -v` and `msi-cli msiexec` execution.

    Args:
        artifacts: Optional pre-captured workspace artifacts.

    Returns:
        Rendered PIL `Image.Image`.
    """
    repo_root = Path(__file__).resolve().parent.parent
    cap = artifacts if artifacts is not None else capture_workspace_artifacts(repo_root)
    return render_terminal_session(
        "zsh — msi-cli pack -v & msi-cli msiexec /i OpenEdX-Setup.msi",
        cap.cli_chainer_lines,
    )


def main() -> None:
    """Builds real `.msi` packages, runs `msi-gui --screenshot` and `msi-cli`, and saves all screenshots."""
    repo_root = Path(__file__).resolve().parent.parent
    artifacts = capture_workspace_artifacts(repo_root)

    candidates = [
        repo_root.parent / "cc0-assets" / "msi-rs" / "screenshots",
    ]

    output_dirs = [c for c in candidates if c.parent.exists()]
    if not output_dirs:
        fallback = repo_root / "target" / "screenshots"
        fallback.mkdir(parents=True, exist_ok=True)
        output_dirs = [fallback]

    images = {
        "gui_welcome_dialog.png": generate_gui_welcome(artifacts),
        "gui_feature_tree_dialog.png": generate_gui_feature_tree(artifacts),
        "gui_progress_dialog.png": generate_gui_progress(artifacts),
        "tui_wizard.png": generate_tui_wizard(artifacts),
        "cli_install_output.png": generate_cli_install(artifacts),
        "cli_chainer_output.png": generate_cli_chainer(artifacts),
    }

    for target_dir in output_dirs:
        target_dir.mkdir(parents=True, exist_ok=True)
        for name, img in images.items():
            out_path = target_dir / name
            img.save(out_path, format="PNG", optimize=True)
            print(f"Generated {out_path} ({img.width}x{img.height})")


if __name__ == "__main__":
    main()
