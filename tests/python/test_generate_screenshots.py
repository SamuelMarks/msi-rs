"""Behavioral tests for `scripts/generate_screenshots.py` direct `msi-gui --screenshot` pipeline."""

from __future__ import annotations

import io
import os
import runpy
import sys
from pathlib import Path
from unittest.mock import MagicMock, patch

import pytest
from PIL import Image, ImageDraw

SCRIPTS_DIR = Path(__file__).resolve().parents[2] / "scripts"
sys.path.insert(0, str(SCRIPTS_DIR))

import generate_screenshots  # noqa: E402


def _make_png_bytes(width: int, height: int, color: tuple[int, int, int, int]) -> bytes:
    """Creates a valid in-memory RGBA PNG byte payload of `(width, height)`.

    Args:
        width: Image width in pixels.
        height: Image height in pixels.
        color: RGBA fill color tuple.

    Returns:
        Encoded PNG byte payload.
    """
    buf = io.BytesIO()
    img = Image.new("RGBA", (width, height), color)
    img.save(buf, format="PNG")
    return buf.getvalue()


def _make_sample_artifacts() -> generate_screenshots.CapturedWorkspaceArtifacts:
    """Builds a deterministic `CapturedWorkspaceArtifacts` fixture for unit testing.

    Returns:
        Populated `CapturedWorkspaceArtifacts` instance.
    """
    tui_lines = [
        "┌─────────────────────────── ExampleApp Setup ───────────────────────────┐",
        "│ Welcome to the ExampleApp Setup Wizard                                 │",
        "├────────────────────────────────────────────────────────────────────────┤",
        "│ [████████████░░░░░░░░] 60%                                             │",
        "│ ┌───┬───┬───┐                                                          │",
        "│ ├───┼───┤   │                                                          │",
        "│ └───┴───┴───┘                                                          │",
        "│                                           [ < Back ]  [> Next > ]      │",
        "└────────────────────────────────────────────────────────────────────────┘",
    ] + ["" for _ in range(15)]

    return generate_screenshots.CapturedWorkspaceArtifacts(
        welcome_png_bytes=_make_png_bytes(740, 540, (240, 242, 246, 255)),
        customize_png_bytes=_make_png_bytes(740, 540, (236, 239, 244, 255)),
        progress_png_bytes=_make_png_bytes(740, 540, (232, 236, 242, 255)),
        welcome_state=generate_screenshots.GuiRuntimeState(
            window_title="ExampleApp Setup - msi-gui",
            active_dialog="WelcomeDlg",
        ),
        customize_state=generate_screenshots.GuiRuntimeState(
            window_title="ExampleApp Setup - msi-gui",
            active_dialog="CustomizeDlg",
        ),
        progress_state=generate_screenshots.GuiRuntimeState(
            window_title="Open edX Stack Setup - msi-gui",
            active_dialog="ProgressDlg",
        ),
        tui_lines=tui_lines,
        cli_install_lines=[
            ("$ msi-cli install ./ExampleApp.msi", "cmd"),
            ("  MSI (s): committed successfully", "green"),
            ("", "dim"),
            ("ProductName: ExampleApp", "text"),
        ],
        cli_chainer_lines=[
            ("$ msi-cli pack -v -o OpenEdX-Setup.msi", "cmd"),
            ("[INFO] Media cabinets: 4", "blue"),
            ("  Executing MsiEmbeddedChainer", "yellow"),
        ],
    )


def test_decode_png_bytes_and_font_fallbacks() -> None:
    """Verifies `decode_png_bytes` validation and `load_mono_font` OS fallback paths."""
    valid_png = _make_png_bytes(32, 24, (11, 50, 112, 255))
    decoded = generate_screenshots.decode_png_bytes(valid_png)
    assert decoded.size == (32, 24)
    assert decoded.mode == "RGBA"
    assert decoded.getpixel((0, 0)) == (11, 50, 112, 255)

    with pytest.raises(ValueError, match="invalid PNG header"):
        generate_screenshots.decode_png_bytes(b"not-a-png")

    assert generate_screenshots.load_mono_font(12, bold=False) is not None
    assert generate_screenshots.load_mono_font(12, bold=True) is not None

    with patch("os.path.exists", return_value=False):
        default_font = generate_screenshots.load_mono_font(12)
        assert default_font is not None

    mock_font = MagicMock()
    with (
        patch("os.path.exists", return_value=True),
        patch(
            "PIL.ImageFont.truetype",
            side_effect=[OSError("bad ttc index"), mock_font],
        ) as mock_tt,
    ):
        res = generate_screenshots.load_mono_font(12, bold=True)
        assert res is mock_font
        assert mock_tt.call_count == 2

    with (
        patch("os.path.exists", return_value=True),
        patch("PIL.ImageFont.truetype", side_effect=OSError("corrupt font")),
        patch("PIL.ImageFont.load_default", return_value=mock_font),
    ):
        assert generate_screenshots.load_mono_font(12, bold=True) is mock_font


def test_parse_runtime_state_records_and_malformed_inputs() -> None:
    """Verifies `parse_runtime_state` across all record types and ignored lines."""
    dump = """
WINDOW_TITLE=Test Setup - msi-gui
ACTIVE_DIALOG=CustomizeDlg
DIALOG_TITLE=Custom Setup
THEME_STYLE=Mondo
PROP:ProductName=TestApp
PROP:MalformedPropWithoutEquals
CONTROL:Next|PushButton|236,243,56,17|visible=true|enabled=true|default=true|progress=0|text=&Next
CONTROL:NoText|Line|0,234,370,0|visible=true|enabled=true|default=false|progress=0
CONTROL:Short|Malformed
TREE_NODE:0|Root|Root Title|4096|Local|Root Desc
TREE_NODE:1|BadNode
VOLUME_COST:/|Fixed Disk|100000|2048|80000
VOLUME_COST:ShortVol
ACTION_LOG:Step 1 completed
UNKNOWN_LINE=Ignored
"""
    state = generate_screenshots.parse_runtime_state(dump)
    assert state.window_title == "Test Setup - msi-gui"
    assert state.active_dialog == "CustomizeDlg"
    assert state.dialog_title == "Custom Setup"
    assert state.theme_style == "Mondo"
    assert state.properties == {"ProductName": "TestApp"}
    assert len(state.controls) == 2
    assert state.controls[0].text == "&Next"
    assert state.controls[1].text == ""
    assert len(state.tree_nodes) == 1
    assert state.tree_nodes[0].title == "Root Title"
    assert state.volume_costs == [("/", 2048, 80000)]
    assert state.action_logs == ["Step 1 completed"]


def test_generators_and_terminal_renderers() -> None:
    """Verifies GUI PNG passthrough and TUI/CLI terminal frame rendering."""
    artifacts = _make_sample_artifacts()

    img1 = generate_screenshots.generate_gui_welcome(artifacts)
    assert img1.size == (740, 540)
    assert img1.getpixel((10, 10)) == (240, 242, 246, 255)

    img2 = generate_screenshots.generate_gui_feature_tree(artifacts)
    assert img2.size == (740, 540)
    assert img2.getpixel((10, 10)) == (236, 239, 244, 255)

    img3 = generate_screenshots.generate_gui_progress(artifacts)
    assert img3.size == (740, 540)
    assert img3.getpixel((10, 10)) == (232, 236, 242, 255)

    img4 = generate_screenshots.generate_tui_wizard(artifacts)
    assert img4.width == 680
    assert img4.height == 34 + 28 + 24 * 16

    draw = ImageDraw.Draw(img4)
    generate_screenshots.draw_box_drawing_cell(draw, "?", 0, 0, 8, 16, (255, 255, 255))

    long_spaced = "word " * 30
    long_unspaced = "X" * 120
    term_img = generate_screenshots.render_terminal_session(
        "Title",
        [(long_spaced, "cmd"), (long_unspaced, "green"), ("", "dim")],
    )
    assert term_img.width == 780

    assert generate_screenshots.generate_cli_install(artifacts).width == 780
    assert generate_screenshots.generate_cli_chainer(artifacts).width == 780

    with patch.object(
        generate_screenshots,
        "capture_workspace_artifacts",
        return_value=artifacts,
    ) as mock_cap:
        assert generate_screenshots.generate_gui_welcome().size == (740, 540)
        assert generate_screenshots.generate_gui_feature_tree().size == (740, 540)
        assert generate_screenshots.generate_gui_progress().size == (740, 540)
        assert generate_screenshots.generate_tui_wizard().width == 680
        assert generate_screenshots.generate_cli_install().width == 780
        assert generate_screenshots.generate_cli_chainer().width == 780
        assert mock_cap.call_count == 6


def test_ensure_binaries_and_capture_cli_flags(tmp_path: Path) -> None:
    """Verifies `ensure_workspace_binaries` and exact `msi-gui --headless --screenshot` CLI flags.

    Args:
        tmp_path: Temporary directory fixture.
    """
    with patch("subprocess.run") as mock_run:
        msi_bin, gui_bin = generate_screenshots.ensure_workspace_binaries(tmp_path)
        mock_run.assert_called_once_with(
            ["cargo", "build", "--quiet", "--bin", "msi-cli", "--bin", "msi-gui"],
            cwd=tmp_path,
            check=True,
        )
        assert "msi-cli" in msi_bin.name
        assert "msi-gui" in gui_bin.name

    debug_dir = tmp_path / "target" / "debug"
    debug_dir.mkdir(parents=True, exist_ok=True)
    exe_suffix = ".exe" if os.name == "nt" else ""
    (debug_dir / f"msi-cli{exe_suffix}").write_text("bin", encoding="utf-8")
    (debug_dir / f"msi-gui{exe_suffix}").write_text("bin", encoding="utf-8")
    with patch("subprocess.run") as mock_run2:
        msi_bin2, gui_bin2 = generate_screenshots.ensure_workspace_binaries(tmp_path)
        assert not mock_run2.called
        assert msi_bin2.exists() and gui_bin2.exists()

    recorded_gui_cmds: list[list[str]] = []
    sample_png = _make_png_bytes(493, 360, (236, 239, 244, 255))
    nl = chr(10)

    def fake_run(cmd: list[str], **kwargs: object) -> MagicMock:
        """Records `msi-gui` CLI invocations and writes realistic output files.

        Args:
            cmd: Subprocess argument vector.
            **kwargs: Subprocess keyword options.

        Returns:
            Mock `CompletedProcess` result.
        """
        cwd = Path(str(kwargs.get("cwd")))
        if "--log" in cmd:
            (cwd / "install.log").write_text(
                f"MSI (s): Starting{nl}MSI (s): Installation committed successfully{nl}",
                encoding="utf-8",
            )
        if "/lv" in cmd:
            (cwd / "chainer.log").write_text(
                f"MSI (s): Executing MsiEmbeddedChainer 'LibScriptChainer'{nl}Step 2{nl}",
                encoding="utf-8",
            )
        if "--screenshot" in cmd:
            recorded_gui_cmds.append(list(cmd))
            png_idx = cmd.index("--screenshot") + 1
            dump_idx = cmd.index("--dump-state") + 1
            dlg_idx = cmd.index("--dialog") + 1
            Path(cmd[png_idx]).write_bytes(sample_png)
            Path(cmd[dump_idx]).write_text(
                f"WINDOW_TITLE=App Setup{nl}ACTIVE_DIALOG={cmd[dlg_idx]}{nl}",
                encoding="utf-8",
            )
        res = MagicMock()
        res.stdout = (
            f"[INFO] Media cabinets: 4{nl}  * DiskId 1: #engine.cab{nl}Successfully installed{nl}"
        )
        return res

    with patch("subprocess.run", side_effect=fake_run):
        cap = generate_screenshots.capture_workspace_artifacts(tmp_path)
        assert len(recorded_gui_cmds) == 3
        for gcmd in recorded_gui_cmds:
            assert "--headless" in gcmd
            assert "--screenshot" in gcmd
            assert "--backend" in gcmd
            assert "software" in gcmd
        assert "--progress" in recorded_gui_cmds[2]
        assert "68" in recorded_gui_cmds[2]
        assert "--action-text" in recorded_gui_cmds[2]
        assert "--action-log" in recorded_gui_cmds[2]
        assert cap.welcome_state.active_dialog == "WelcomeDlg"
        assert cap.customize_state.active_dialog == "CustomizeDlg"
        assert cap.progress_state.active_dialog == "ProgressDlg"
        assert cap.welcome_png_bytes == sample_png
        assert any(style == "green" for _, style in cap.cli_install_lines)
        assert any(style == "yellow" for _, style in cap.cli_chainer_lines)

    # Branch with LICENSE-APACHE present and no log files written
    (tmp_path / "LICENSE-APACHE").write_text("Apache 2.0", encoding="utf-8")

    def fake_run_nologs(cmd: list[str], **kwargs: object) -> MagicMock:
        """Simulates subprocesses when optional log files are omitted.

        Args:
            cmd: Subprocess argument vector.
            **kwargs: Subprocess keyword options.

        Returns:
            Mock `CompletedProcess` result.
        """
        if "--screenshot" in cmd:
            Path(cmd[cmd.index("--screenshot") + 1]).write_bytes(sample_png)
            Path(cmd[cmd.index("--dump-state") + 1]).write_text(
                f"WINDOW_TITLE=App Setup{nl}",
                encoding="utf-8",
            )
        res = MagicMock()
        res.stdout = f"Output line{nl}"
        return res

    with patch("subprocess.run", side_effect=fake_run_nologs):
        cap2 = generate_screenshots.capture_workspace_artifacts(tmp_path)
        assert cap2.welcome_state.window_title == "App Setup"


def test_main_and_dunder_main_entrypoint(tmp_path: Path) -> None:
    """Verifies `main()` and `__main__` execution writing all six PNG files.

    Args:
        tmp_path: Temporary directory fixture.
    """
    artifacts = _make_sample_artifacts()
    sample_png = _make_png_bytes(64, 48, (20, 40, 80, 255))
    nl = chr(10)

    with (
        patch.object(
            generate_screenshots,
            "capture_workspace_artifacts",
            return_value=artifacts,
        ),
        patch.object(Path, "mkdir"),
        patch.object(Image.Image, "save") as mock_save,
    ):
        with patch.object(Path, "exists", return_value=True):
            generate_screenshots.main()
            assert mock_save.call_count == 6

        with patch.object(Path, "exists", return_value=False):
            generate_screenshots.main()
            assert mock_save.call_count == 12

    script_path = SCRIPTS_DIR / "generate_screenshots.py"

    def dunder_fake_run(cmd: list[str], **kwargs: object) -> MagicMock:
        """Writes PNG and state files for `__main__` script execution test.

        Args:
            cmd: Subprocess argument vector.
            **kwargs: Subprocess keyword options.

        Returns:
            Mock `CompletedProcess` result.
        """
        if "--screenshot" in cmd:
            Path(cmd[cmd.index("--screenshot") + 1]).write_bytes(sample_png)
            Path(cmd[cmd.index("--dump-state") + 1]).write_text(
                f"WINDOW_TITLE=MainRun{nl}",
                encoding="utf-8",
            )
        res = MagicMock()
        res.stdout = f"TUI Line{nl}"
        return res

    with (
        patch("subprocess.run", side_effect=dunder_fake_run),
        patch.object(Image.Image, "save") as dunder_save,
    ):
        runpy.run_path(str(script_path), run_name="__main__")
        assert dunder_save.call_count == 6


def test_live_msi_gui_software_buffer_screenshot(tmp_path: Path) -> None:
    """Runs the real `msi-gui --headless --screenshot` binary and verifies `SoftwareBuffer` PNG output.

    Args:
        tmp_path: Temporary directory fixture.
    """
    import subprocess

    repo_root = Path(__file__).resolve().parents[2]
    png_out = tmp_path / "live_welcome.png"
    state_out = tmp_path / "live_state.txt"
    proc = subprocess.run(
        [
            "cargo",
            "run",
            "--quiet",
            "-p",
            "msi-gui",
            "--",
            "--headless",
            "--backend",
            "software",
            "--screenshot",
            str(png_out),
            "--dump-state",
            str(state_out),
        ],
        cwd=repo_root,
        check=True,
        capture_output=True,
        text=True,
    )
    assert proc.returncode == 0
    decoded = generate_screenshots.decode_png_bytes(png_out.read_bytes())
    assert decoded.size == (740, 540)
    sampled_colors = {
        decoded.getpixel((x, y))
        for x in range(0, decoded.width, 8)
        for y in range(0, decoded.height, 8)
    }
    assert len(sampled_colors) >= 4
    state = generate_screenshots.parse_runtime_state(
        state_out.read_text(encoding="utf-8")
    )
    assert state.active_dialog == "WelcomeDlg"

