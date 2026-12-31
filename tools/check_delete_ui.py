"""Exercise a real tuif.exe through ConPTY using generated disposable files.

Windows, Python 3.11+. Requires a fresh output directory under this workspace's
target/. The slow case deletes only its generated directory, permanently; the
trash case moves one generated test file to the real Recycle Bin.
"""

import argparse
import ctypes as c
import hashlib
import json
from pathlib import Path
import time

from measure_performance import Terminal, close_handle, w, win_api
from tui_test_support import Screen, environment, finish

open_file = win_api("CreateFileW", [w.LPCWSTR, w.DWORD, w.DWORD, c.c_void_p,
                                  w.DWORD, w.DWORD, w.HANDLE], w.HANDLE)


def wait_since(terminal, text, action):
    offset = len(terminal.data)
    action()
    terminal.wait_text(text, offset, timeout=15)


def slow_case(exe, output, count):
    print(f"Preparing slow-delete fixture ({count} files)", flush=True)
    root = output / "files"
    bulk = root / "00-delete-me"
    bulk.mkdir(parents=True)
    (root / "10-browse").mkdir()
    (root / "keep.txt").write_text("keep", encoding="utf-8")
    for index in range(count):
        (bulk / f"file-{index:06}.txt").write_bytes(b"test")
    env = environment(output)
    frames, observed, screen, offset = [], set(), Screen(), 0
    with Terminal([exe, root], env, root) as terminal:
        print("Checking navigation, search and delete confirmation", flush=True)
        terminal.wait_text(b"Items: 3")
        wait_since(terminal, b"10-browse", lambda: terminal.send(b"j\r"))
        time.sleep(.15)
        terminal.send(b"-")
        time.sleep(.2)
        wait_since(terminal, b"Search Filter", lambda: terminal.send(b"/"))
        terminal.send(b"keep")
        time.sleep(.15)
        terminal.send(b"\x1b")
        time.sleep(.2)
        terminal.send(b"kkkk")
        wait_since(terminal, b"Permanently delete", lambda: terminal.send(b"d"))
        terminal.send(b"\x1b")
        time.sleep(.15)
        assert bulk.is_dir(), "Cancel must preserve generated files"
        wait_since(terminal, b"Permanently delete", lambda: terminal.send(b"d"))
        offset = len(terminal.data)
        # Feed the entire initial screen before consuming incremental updates.
        screen.feed(bytes(terminal.data[:offset]))
        start = time.perf_counter()
        print("Deleting generated folder; observing animated status", flush=True)
        terminal.send(b"y")
        checked_busy = False
        deadline = start + 90
        while time.perf_counter() < deadline:
            data = bytes(terminal.data)
            screen.feed(data[offset:])
            offset = len(data)
            line = screen.lines()[-1].strip()
            elapsed = (time.perf_counter() - start) * 1000
            if "Deleting..." in line:
                observed.add(line[:1])
                if not frames or frames[-1]["status"] != line:
                    frames.append({"ms": elapsed, "status": line, "screen": screen.lines()})
                if not checked_busy:
                    terminal.send(b"qd-\r")
                    checked_busy = True
            if "Delete complete: 1 succeeded / 0 failed" in line:
                break
            time.sleep(.02)
        else:
            raise TimeoutError(f"Delete did not complete: {screen.lines()!r}")
        assert not bulk.exists()
        assert (root / "keep.txt").read_text(encoding="utf-8") == "keep"
        assert checked_busy and len(observed) >= 2, "Expected animated busy status"
        assert frames[0]["ms"] >= 150, "Busy status appeared before its delay"
        assert b"Items: 2" in terminal.data
        wait_since(terminal, b"Search Filter", lambda: terminal.send(b"/"))
        terminal.send(b"\x1b")
        time.sleep(.15)
        finish(terminal)
    (output / "terminal.vt").write_bytes(bytes(terminal.data))
    (output / "busy-screen.txt").write_text("\n".join(frames[0]["screen"]), encoding="utf-8")
    return {"files": count, "first_busy_ms": frames[0]["ms"], "completed_ms": elapsed,
            "spinner_frames": sorted(observed), "frames": frames,
            "basic_navigation_search_cancel": True, "busy_inputs_blocked": True,
            "completion_and_input_resumed": True, "terminal_restored": True}


def small_case(exe, output, *, trash=False, failure=False):
    print(f"Checking small delete: trash={trash}, failure={failure}", flush=True)
    root = output / "files"
    root.mkdir(parents=True)
    target = root / "00-tuif-delete-check.txt"
    target.write_bytes(b"generated tuif test file")
    (root / "keep.txt").write_bytes(b"keep")
    # Hold a handle without FILE_SHARE_DELETE to force a real sharing violation.
    # Read-only attributes alone are not a reliable failure on all Rust versions.
    lock = None
    if failure:
        lock = open_file(str(target), 0x80000000, 0x1 | 0x2, None, 3, 0, None)
        if lock == w.HANDLE(-1).value:
            raise c.WinError(c.get_last_error())
    try:
        with Terminal([exe, root], environment(output, confirm=False, trash=trash), root) as terminal:
            terminal.wait_text(b"Items: 2")
            start = time.perf_counter()
            expected = b"0 succeeded / 1 failed" if failure else b"1 succeeded / 0 failed"
            terminal.send(b"d")
            # Ratatui emits changed cells only; a visible sentence can be split
            # across cursor-movement sequences and must be checked on-screen.
            screen, consumed, busy_was_shown = Screen(), 0, False
            deadline = time.perf_counter() + 30
            while time.perf_counter() < deadline:
                data = bytes(terminal.data)
                screen.feed(data[consumed:])
                consumed = len(data)
                status = screen.lines()[-1]
                busy_was_shown |= "Deleting..." in status or "Moving to Trash..." in status
                if expected.decode() in status:
                    break
                time.sleep(.01)
            else:
                raise TimeoutError(f"Missing delete result: {screen.lines()!r}")
            elapsed = (time.perf_counter() - start) * 1000
            assert target.exists() == failure
            assert (root / "keep.txt").exists()
            finish(terminal)
        (output / "terminal.vt").write_bytes(bytes(terminal.data))
        return {"trash": trash, "failure": failure, "elapsed_ms": elapsed,
                "busy_was_shown": busy_was_shown,
                "expected_result": expected.decode(), "terminal_restored": True}
    finally:
        if lock is not None:
            close_handle(lock)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--files", type=int, default=30000)
    args = parser.parse_args()
    workspace = Path(__file__).resolve().parent.parent
    output, exe = args.output.resolve(), args.exe.resolve()
    if not output.is_relative_to(workspace / "target") or args.files < 1000:
        parser.error("Use a fresh output directory under target/ and at least 1000 files")
    output.mkdir(parents=True, exist_ok=False)
    report = {"exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(), "viewport": [120, 28]}
    report["slow"] = slow_case(exe, output / "slow", args.files)
    for name, options in [("quick", {}), ("failure", {"failure": True}), ("trash", {"trash": True})]:
        report[name] = small_case(exe, output / name, **options)
    (output / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps({k: v if k != "slow" else {x: y for x, y in v.items() if x != "frames"}
                      for k, v in report.items()}, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
