"""Verify real copy/move busy output, conflict choices and cancellation in ConPTY.

Windows/Python 3.11+, stdlib only. Uses a fresh workspace target/ directory and
tuif's y/x/p keys, including its real Windows file clipboard integration. The missing-source test
removes one generated input; no pre-existing files are copied, moved or deleted.
"""

import argparse
import hashlib
import json
from pathlib import Path
import time

from measure_performance import Terminal, win_api, w
from tui_test_support import TerminalUi, environment, finish


open_clipboard = win_api("OpenClipboard", [w.HWND], library="user32")
close_clipboard = win_api("CloseClipboard", [], library="user32")

class PasteRequest:
    """Block external changes while submitting generated fixtures; do not clear data."""
    def __init__(self, ui):
        self.ui, self.opened = ui, False
    def __enter__(self):
        deadline = time.perf_counter() + 2
        while not open_clipboard(None):
            if time.perf_counter() >= deadline:
                raise TimeoutError("Cannot lock clipboard for generated fixtures")
            time.sleep(.01)
        self.opened = True
        self.ui.send(b"p")
        return self
    def release(self):
        if self.opened:
            close_clipboard()
            self.opened = False
    def __exit__(self, *_):
        self.release()


def go(ui, name):
    ui.search(name)
    ui.send(b"\r")
    time.sleep(.15)
    assert name in ui.refresh()[1]


def select_and_clip(ui, mode):
    ui.send(b"\x01" + (b"x" if mode == "move" else b"y"))
    ui.wait("Cut " if mode == "move" else "Yanked ")


def paste(ui, label, *, cancel=False, require_animation=True):
    started, frames, observed, first = time.perf_counter(), [], set(), None
    checked_busy = False
    with PasteRequest(ui) as request:
        deadline = started + 120
        while time.perf_counter() < deadline:
            lines = ui.refresh()
            status = lines[-1].strip()
            elapsed = (time.perf_counter() - started) * 1000
            if label in status:
                request.release()
                observed.add(status[0])
                if first is None:
                    first = lines
                    assert not any("Total:" in line or "Preparing transfer..." in line for line in lines)
                    assert not any(label in line for line in lines[:-1]), "Transfer must use only the status line"
                if not frames or frames[-1]["status"] != status:
                    frames.append({"ms": elapsed, "status": status})
                if not checked_busy:
                    ui.send(b"q-/z")
                    if cancel:
                        ui.send(b"\x1b")
                    checked_busy = True
            expected = "Transfer cancelled (" if cancel else "Transfer complete:"
            if expected in status:
                break
            if "Transfer error:" in status or "disconnected" in status:
                raise RuntimeError(status)
            time.sleep(.02)
        else:
            raise TimeoutError(str(ui.screen.lines()))
    if require_animation:
        assert checked_busy and len(observed) >= (1 if cancel else 2), "Expected rotating busy status"
        assert frames[0]["ms"] >= 150
    return {"first_busy_ms": frames[0]["ms"] if frames else None, "elapsed_ms": elapsed,
            "frames": frames, "completed_status": status, "busy_inputs_blocked": checked_busy,
            "cancel_requested": cancel, "first_screen": first}


def save(output, terminal):
    data = bytes(terminal.data)
    (output / "terminal.vt").write_bytes(data)
    return hashlib.sha256(data).hexdigest()


def fixture(path, count):
    path.mkdir(parents=True)
    payload = bytes(range(256)) * 4
    expected = {}
    for index in range(count):
        name = f"file-{index:05}.bin"
        (path / name).write_bytes(payload)
        expected[name] = hashlib.sha256(payload).hexdigest()
    (path / "nested").mkdir()
    for name, data in [("日本語.txt", "日本語の内容".encode()), ("nested/child.txt", b"nested")]:
        (path / name).write_bytes(data)
        expected[name] = hashlib.sha256(data).hexdigest()
    return expected


def verify(path, expected):
    for name, digest in expected.items():
        assert hashlib.sha256((path / name).read_bytes()).hexdigest() == digest


def copy_move(exe, output, count):
    print(f"Preparing copy/move fixture ({count} files plus Japanese/nested files)", flush=True)
    root = output / "files"
    source, copied, moved = (root / name for name in ["copy-src", "copy-dst", "move-dst"])
    expected = fixture(source, count)
    copied.mkdir()
    moved.mkdir()
    with Terminal([exe, source], environment(output), source) as terminal:
        ui = TerminalUi(terminal)
        ui.wait("Items:")
        select_and_clip(ui, "copy")
        ui.send(b"-")
        time.sleep(.15)
        go(ui, "copy-dst")
        print("Checking copy status and operation blocking", flush=True)
        copy = paste(ui, "Copying...")
        assert "0 failed" in copy["completed_status"]
        verify(source, expected)
        verify(copied, expected)
        select_and_clip(ui, "move")
        ui.send(b"-")
        time.sleep(.15)
        go(ui, "move-dst")
        print("Checking move status and operation blocking", flush=True)
        move = paste(ui, "Moving...")
        assert "0 failed" in move["completed_status"]
        verify(source, expected)
        verify(moved, expected)
        assert not any(copied.iterdir()), "Successful move must remove its generated sources"
        assert "[Cut:" not in ui.refresh()[-1]
        ui.send(b"/")
        ui.wait("Search Filter")
        ui.send(b"\x1b")
        time.sleep(.15)
        finish(terminal)
    for name, result in [("copy", copy), ("move", move)]:
        (output / f"{name}-screen.txt").write_text("\n".join(result.pop("first_screen")), encoding="utf-8")
    return {"files_verified": len(expected), "copy": copy, "move": move,
            "bytes_verified": True, "original_source_preserved": True, "move_source_removed": True,
            "input_resumed": True, "terminal_restored": True, "raw_vt_sha256": save(output, terminal)}


def conflicts(exe, output):
    print("Checking immediate conflict prompt, skip-all, overwrite-all and cancel", flush=True)
    root = output / "files"
    source, dest = root / "src", root / "dst"
    source.mkdir(parents=True)
    dest.mkdir()
    for name in ["a.txt", "b.txt"]:
        (source / name).write_text(f"new {name}")
        (dest / name).write_text(f"old {name}")
    with Terminal([exe, source], environment(output), source) as terminal:
        try:
            ui = TerminalUi(terminal)
            ui.wait("Items:")
            select_and_clip(ui, "copy")
            ui.send(b"-")
            time.sleep(.15)
            go(ui, "dst")
            for answer, overwritten, result_text in [(b"k", False, "Transfer complete: 0 succeeded / 0 failed"), (b"a", True, "Transfer complete: 2 succeeded / 0 failed"), (b"\x1b", True, "Transfer cancelled (0 completed)")]:
                print(f"Conflict choice: {answer!r}", flush=True)
                with PasteRequest(ui):
                    ui.wait("Confirm File Replace")
                # ConPTY can deliver a frame in several chunks: the modal title
                # may arrive before the final status row and its remaining buttons.
                lines = ui.wait("Waiting for confirmation...")
                assert any("OverwriteAll(a)" in line for line in lines)
                assert any("SkipAll(k)" in line for line in lines)
                assert "Waiting for confirmation..." in lines[-1]
                assert not any("Total:" in line for line in lines)
                (output / "conflict-screen.txt").write_text("\n".join(lines), encoding="utf-8")
                ui.send(answer)
                ui.wait(result_text)
                deadline = time.perf_counter() + 5
                while any("Confirm File Replace" in line for line in ui.refresh()):
                    if time.perf_counter() >= deadline:
                        raise TimeoutError(f"Conflict dialog was not cleared: {ui.screen.lines()!r}")
                    time.sleep(.01)
                for name in ["a.txt", "b.txt"]:
                    assert (dest / name).read_text() == f"{'new' if overwritten else 'old'} {name}"
                    assert (source / name).read_text() == f"new {name}"
            finish(terminal)
        finally:
            save(output, terminal)
    return {"prompt_immediate": True, "skip_all": True, "overwrite_all": True,
            "prompt_cancel": True, "source_preserved": True, "terminal_restored": True,
            "raw_vt_sha256": save(output, terminal)}


def cancellation(exe, output, count):
    print("Checking Esc cancellation outside the conflict prompt", flush=True)
    root = output / "files"
    source, dest = root / "src", root / "dst"
    expected = fixture(source, count)
    dest.mkdir()
    with Terminal([exe, source], environment(output), source) as terminal:
        ui = TerminalUi(terminal)
        ui.wait("Items:")
        select_and_clip(ui, "copy")
        ui.send(b"-")
        time.sleep(.15)
        go(ui, "dst")
        result = paste(ui, "Copying...", cancel=True)
        verify(source, expected)
        files = [p for p in dest.rglob("*") if p.is_file()]
        assert len(files) < len(expected)
        for path in files:
            assert hashlib.sha256(path.read_bytes()).hexdigest() == expected[path.relative_to(dest).as_posix()]
        result.pop("first_screen")
        ui.send(b"/")
        ui.wait("Search Filter")
        ui.send(b"\x1b")
        time.sleep(.15)
        finish(terminal)
    return {**result, "source_preserved": True, "completed_files_verified": len(files),
            "input_resumed": True, "terminal_restored": True, "raw_vt_sha256": save(output, terminal)}


def missing_source(exe, output):
    print("Checking missing-source error and input recovery", flush=True)
    root = output / "files"
    source, dest = root / "src", root / "dst"
    source.mkdir(parents=True)
    dest.mkdir()
    item = source / "generated.txt"
    item.write_bytes(b"generated")
    with Terminal([exe, source], environment(output), source) as terminal:
        ui = TerminalUi(terminal)
        ui.wait("Items: 1")
        select_and_clip(ui, "copy")
        item.unlink()  # Deliberate external change to this newly generated input.
        ui.send(b"-")
        time.sleep(.15)
        go(ui, "dst")
        result = paste(ui, "Copying...", require_animation=False)
        assert "0 succeeded / 1 failed" in result["completed_status"]
        assert not any(dest.iterdir())
        result.pop("first_screen")
        finish(terminal)
    return {**result, "input_resumed": True, "terminal_restored": True, "raw_vt_sha256": save(output, terminal)}


def quick_move(exe, output):
    print("Checking short move and cut-clipboard cleanup", flush=True)
    root = output / "files"
    source, dest = root / "src", root / "dst"
    source.mkdir(parents=True)
    dest.mkdir()
    (source / "small.txt").write_bytes(b"small")
    with Terminal([exe, source], environment(output), source) as terminal:
        ui = TerminalUi(terminal)
        ui.wait("Items: 1")
        select_and_clip(ui, "move")
        ui.send(b"-")
        time.sleep(.15)
        go(ui, "dst")
        result = paste(ui, "Moving...", require_animation=False)
        assert (dest / "small.txt").read_bytes() == b"small"
        assert not (source / "small.txt").exists()
        assert "[Cut:" not in ui.refresh()[-1]
        result.pop("first_screen")
        finish(terminal)
    return {**result, "internal_clipboard_cleared": True, "terminal_restored": True, "raw_vt_sha256": save(output, terminal)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--files", type=int, default=3000)
    parser.add_argument("--cases", nargs="+", choices=["copy_move", "conflicts", "cancellation", "missing_source", "quick_move"])
    args = parser.parse_args()
    workspace = Path(__file__).resolve().parent.parent
    output, exe = args.output.resolve(), args.exe.resolve()
    if not output.is_relative_to(workspace / "target") or args.files < 1000:
        parser.error("Choose a fresh directory under target/ and at least 1000 files")
    output.mkdir(parents=True, exist_ok=False)
    report = {"exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
              "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "viewport": [120, 28]}
    cases = [("copy_move", lambda: copy_move(exe, output / "copy-move", args.files)),
             ("conflicts", lambda: conflicts(exe, output / "conflicts")),
             ("cancellation", lambda: cancellation(exe, output / "cancellation", args.files)),
             ("missing_source", lambda: missing_source(exe, output / "missing-source")),
             ("quick_move", lambda: quick_move(exe, output / "quick-move"))]
    for name, action in cases:
        if args.cases and name not in args.cases:
            continue
        report[name] = action()
        (output / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
