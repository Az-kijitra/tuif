"""Run tuif.exe under ConPTY and verify real ZIP operations and busy output.

Windows, Python 3.11+, no extra packages. Generates disposable files only in a
fresh workspace target/ directory; never deletes or overwrites existing data.
"""

import argparse
import hashlib
import json
from pathlib import Path
import time
import zipfile

from measure_performance import Terminal
from tui_test_support import TerminalUi, environment, finish


class Ui(TerminalUi):
    def run_operation(self, label, completed, require_spinner=True):
        frames, observed, first_screen, blocked = [], set(), None, False
        started = time.perf_counter()
        self.send(b"\r")
        deadline = started + 120
        while time.perf_counter() < deadline:
            lines = self.refresh()
            elapsed = (time.perf_counter() - started) * 1000
            status = lines[-1].strip()
            if label in status:
                observed.add(status[0])
                if first_screen is None:
                    first_screen = lines
                if not frames or frames[-1]["status"] != status:
                    frames.append({"ms": elapsed, "status": status})
                if not blocked:
                    self.send(b"q-/z")
                    blocked = True
            if completed in status:
                break
            if "ZIP compression error:" in status or "ZIP extraction error:" in status:
                raise RuntimeError(status)
            time.sleep(.02)
        else:
            raise TimeoutError(f"Operation did not finish: {self.screen.lines()!r}")
        if require_spinner:
            assert len(observed) >= 2 and blocked, "Expected animated busy output"
            assert frames[0]["ms"] >= 150, "Busy output appeared before the delay"
        return {"elapsed_ms": elapsed, "first_busy_ms": frames[0]["ms"] if frames else None,
                "frames": frames, "busy_inputs_blocked": blocked,
                "completed_status": status, "first_screen": first_screen}


def capture(output, terminal):
    data = bytes(terminal.data)
    (output / "terminal.vt").write_bytes(data)
    return hashlib.sha256(data).hexdigest()


def round_trip(exe, output, count):
    print(f"Generating ZIP fixture ({count} files)", flush=True)
    root = output / "files"
    source = root / "00-source"
    source.mkdir(parents=True)
    (root / "keep.txt").write_bytes(b"keep")
    payload = bytes(range(256)) * 16
    expected = {}
    for index in range(count):
        name = f"file-{index:06}.bin"
        (source / name).write_bytes(payload)
        expected[name] = hashlib.sha256(payload).hexdigest()
    (source / "nested").mkdir()
    for name, data in [("日本語.txt", "日本語の内容".encode()), ("nested/child.txt", b"nested")]:
        (source / name).write_bytes(data)
        expected[name] = hashlib.sha256(data).hexdigest()
    with Terminal([exe, root], environment(output), root) as terminal:
        ui = Ui(terminal)
        ui.wait("Items: 2")
        ui.send(b"z")
        ui.wait("Output ZIP File Name")
        ui.send(b"\x1b")
        time.sleep(.15)
        assert not (root / "00-source.zip").exists()
        ui.send(b"z")
        ui.wait("Output ZIP File Name")
        print("Checking compression spinner and input blocking", flush=True)
        compression = ui.run_operation("Compressing ZIP...", "Created ZIP (")
        archive = root / "00-source.zip"
        assert archive.is_file() and source.is_dir()
        with zipfile.ZipFile(archive) as zipped:
            assert zipped.testzip() is None
            for name, digest in expected.items():
                assert hashlib.sha256(zipped.read(f"00-source/{name}")).hexdigest() == digest
        ui.search("00-source.zip")
        ui.send(b"Z")
        ui.wait("Extract Destination Folder")
        ui.send(b"\x1b")
        time.sleep(.15)
        assert not (root / "restored").exists()
        ui.send(b"Z")
        ui.wait("Extract Destination Folder")
        ui.replace_input("00-source", "restored")
        print("Checking extraction spinner and input blocking", flush=True)
        extraction = ui.run_operation("Extracting ZIP...", "Extracted ZIP (")
        for name, digest in expected.items():
            assert hashlib.sha256((root / "restored/00-source" / name).read_bytes()).hexdigest() == digest
            assert hashlib.sha256((source / name).read_bytes()).hexdigest() == digest
        assert (root / "keep.txt").read_bytes() == b"keep"
        ui.clear_search()
        ui.wait("Items: 4")
        ui.search("restored")
        ui.send(b"\r")
        ui.wait("restored")
        time.sleep(.15)
        assert "restored" in ui.refresh()[1]
        ui.send(b"-")
        time.sleep(.15)
        assert str(root) in ui.refresh()[1]
        finish(terminal)
    for name, result in [("compression", compression), ("extraction", extraction)]:
        (output / f"{name}-screen.txt").write_text("\n".join(result.pop("first_screen")), encoding="utf-8")
    return {"files": len(expected), "compression": compression, "extraction": extraction,
            "round_trip_bytes_verified": True, "source_bytes_preserved": True,
            "prompts_cancelled": True, "navigation_search_exit": True,
            "terminal_restored": True, "raw_vt_sha256": capture(output, terminal)}


def errors(exe, output):
    print("Checking validation failures and input recovery", flush=True)
    root = output / "files"
    source = root / "source"
    source.mkdir(parents=True)
    (source / "keep.txt").write_bytes(b"keep")
    (root / "bad.zip").write_bytes(b"not a zip")
    with Terminal([exe, root], environment(output), root) as terminal:
        ui = Ui(terminal)
        ui.wait("Items: 2")
        ui.search("source")
        ui.send(b"z")
        ui.wait("Output ZIP File Name")
        ui.replace_input("source.zip", "source/inside.zip")
        ui.send(b"\r")
        compression_error = ui.wait("ZIP compression error:")[-1].strip()
        assert not (source / "inside.zip").exists()
        assert (source / "keep.txt").read_bytes() == b"keep"
        ui.clear_search()
        ui.search("bad.zip")
        ui.send(b"Z")
        ui.wait("Extract Destination Folder")
        ui.send(b"\r")
        extraction_error = ui.wait("ZIP extraction error:")[-1].strip()
        assert (root / "bad.zip").read_bytes() == b"not a zip"
        assert not (root / "bad").exists()
        ui.clear_search()
        ui.wait("Items: 2")
        finish(terminal)
    return {"compression_error": compression_error, "extraction_error": extraction_error,
            "input_resumed": True, "source_bytes_preserved": True,
            "terminal_restored": True, "raw_vt_sha256": capture(output, terminal)}


def quick(exe, output):
    print("Checking short ZIP operation", flush=True)
    root = output / "files"
    root.mkdir(parents=True)
    (root / "small.txt").write_bytes(b"small")
    with Terminal([exe, root], environment(output), root) as terminal:
        ui = Ui(terminal)
        ui.wait("Items: 1")
        ui.send(b"z")
        ui.wait("Output ZIP File Name")
        result = ui.run_operation("Compressing ZIP...", "Created ZIP (", require_spinner=False)
        with zipfile.ZipFile(root / "small.zip") as archive:
            assert archive.read("small.txt") == b"small"
        finish(terminal)
    result.pop("first_screen")
    result["terminal_restored"] = True
    result["raw_vt_sha256"] = capture(output, terminal)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--files", type=int, default=8000)
    args = parser.parse_args()
    workspace = Path(__file__).resolve().parent.parent
    output, exe = args.output.resolve(), args.exe.resolve()
    if not output.is_relative_to(workspace / "target") or args.files < 1000:
        parser.error("Use a fresh output directory under target/ and at least 1000 files")
    output.mkdir(parents=True, exist_ok=False)
    report = {"exe_sha256": hashlib.sha256(exe.read_bytes()).hexdigest(),
              "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()), "viewport": [120, 28]}
    for name, action in [("round_trip", lambda: round_trip(exe, output / "round-trip", args.files)),
                         ("errors", lambda: errors(exe, output / "errors")),
                         ("quick", lambda: quick(exe, output / "quick"))]:
        report[name] = action()
        (output / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(json.dumps(report, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
