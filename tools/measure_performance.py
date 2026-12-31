"""Windows/CPython 3.11+: isolated release benchmarks through the real ConPTY API.

No GUI input, administrator rights, cache flushing, or third-party modules.
Generated data and child APPDATA stay under the supplied measurement directory.
"""

import argparse
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import threading
import time
import tomllib


class Coord(c.Structure):
    _fields_ = [("x", c.c_short), ("y", c.c_short)]


class StartupInfo(c.Structure):
    _fields_ = [("cb", w.DWORD), ("reserved", w.LPWSTR), ("desktop", w.LPWSTR),
                ("title", w.LPWSTR)] + [(name, w.DWORD) for name in
                ("x", "y", "xsize", "ysize", "xchars", "ychars", "fill", "flags")] + [
                ("show", w.WORD), ("reserved_size", w.WORD), ("reserved_bytes", c.c_void_p),
                ("stdin", w.HANDLE), ("stdout", w.HANDLE), ("stderr", w.HANDLE)]


class StartupInfoEx(c.Structure):
    _fields_ = [("startup", StartupInfo), ("attributes", c.c_void_p)]


class ProcessInfo(c.Structure):
    _fields_ = [("process", w.HANDLE), ("thread", w.HANDLE),
                ("pid", w.DWORD), ("tid", w.DWORD)]


class MemoryInfo(c.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, c.c_size_t) for name in ("peak_working_set", "working_set", "peak_paged",
        "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile", "private")]


def win_api(name, args, result=w.BOOL, library="kernel32"):
    function = getattr(c.WinDLL(library, use_last_error=True), name)
    function.argtypes, function.restype = args, result
    return function


create_pipe = win_api("CreatePipe", [c.POINTER(w.HANDLE), c.POINTER(w.HANDLE), c.c_void_p, w.DWORD])
create_pty = win_api("CreatePseudoConsole", [Coord, w.HANDLE, w.HANDLE, w.DWORD, c.POINTER(w.HANDLE)], c.c_long)
close_pty = win_api("ClosePseudoConsole", [w.HANDLE], None)
close_handle = win_api("CloseHandle", [w.HANDLE])
init_attributes = win_api("InitializeProcThreadAttributeList", [c.c_void_p, w.DWORD, w.DWORD, c.POINTER(c.c_size_t)])
update_attributes = win_api("UpdateProcThreadAttribute", [c.c_void_p, w.DWORD, c.c_size_t, c.c_void_p, c.c_size_t, c.c_void_p, c.c_void_p])
delete_attributes = win_api("DeleteProcThreadAttributeList", [c.c_void_p], None)
create_process = win_api("CreateProcessW", [w.LPCWSTR, w.LPWSTR, c.c_void_p, c.c_void_p, w.BOOL, w.DWORD, c.c_void_p, w.LPCWSTR, c.POINTER(StartupInfo), c.POINTER(ProcessInfo)])
read_file = win_api("ReadFile", [w.HANDLE, c.c_void_p, w.DWORD, c.POINTER(w.DWORD), c.c_void_p])
write_file = win_api("WriteFile", [w.HANDLE, c.c_void_p, w.DWORD, c.POINTER(w.DWORD), c.c_void_p])
wait_process = win_api("WaitForSingleObject", [w.HANDLE, w.DWORD], w.DWORD)
exit_code = win_api("GetExitCodeProcess", [w.HANDLE, c.POINTER(w.DWORD)])
terminate = win_api("TerminateProcess", [w.HANDLE, w.UINT])
process_times = win_api("GetProcessTimes", [w.HANDLE] + [c.POINTER(w.FILETIME)] * 4)
process_memory = win_api("GetProcessMemoryInfo", [w.HANDLE, c.POINTER(MemoryInfo), w.DWORD], library="psapi")


def checked(result):
    if not result:
        raise c.WinError(c.get_last_error())
    return result


class Terminal:
    def __init__(self, argv, environment, cwd):
        self.handles, self.pc, self.process = [], None, None
        self.condition, self.data = threading.Condition(), bytearray()
        self.reader = None
        try:
            input_read, self.input = self.pipe()
            self.output, output_write = self.pipe()
            pc = w.HANDLE()
            hr = create_pty(Coord(120, 28), input_read, output_write, 0, c.byref(pc))
            if hr < 0:
                raise OSError(f"CreatePseudoConsole HRESULT {hr:#x}")
            self.pc = pc
            size = c.c_size_t()
            init_attributes(None, 1, 0, c.byref(size))
            attributes = c.create_string_buffer(size.value)
            checked(init_attributes(attributes, 1, 0, c.byref(size)))
            try:
                checked(update_attributes(attributes, 0, 0x20016, pc, c.sizeof(pc), None, None))
                startup = StartupInfoEx()
                startup.startup.cb = c.sizeof(startup)
                # Explicit NULL standard handles let console attachment create
                # ConPTY handles instead of copying this runner's redirected I/O.
                startup.startup.flags = 0x100  # STARTF_USESTDHANDLES
                startup.attributes = c.cast(attributes, c.c_void_p)
                command = c.create_unicode_buffer(subprocess.list2cmdline([str(x) for x in argv]))
                env = c.create_unicode_buffer("\0".join(f"{k}={v}" for k, v in sorted(environment.items(), key=lambda item: item[0].upper())) + "\0\0")
                info = ProcessInfo()
                self.reader = threading.Thread(target=self.read, daemon=True)
                self.reader.start()
                self.started = time.perf_counter()
                checked(create_process(str(argv[0]), command, None, None, False,
                                       0x80000 | 0x400, env, str(cwd),
                                       c.byref(startup.startup), c.byref(info)))
                self.process = info.process
                close_handle(info.thread)
            finally:
                delete_attributes(attributes)
            for handle in (input_read, output_write):
                close_handle(handle)
                self.handles.remove(handle)
        except BaseException:
            self.close()
            raise

    def pipe(self):
        read, write = w.HANDLE(), w.HANDLE()
        checked(create_pipe(c.byref(read), c.byref(write), None, 0))
        self.handles.extend((read.value, write.value))
        return read.value, write.value

    def read(self):
        buffer, count = c.create_string_buffer(65536), w.DWORD()
        while read_file(self.output, buffer, len(buffer), c.byref(count), None):
            with self.condition:
                self.data.extend(buffer.raw[:count.value])
                self.condition.notify_all()

    def wait_text(self, text, offset=0, timeout=15):
        deadline = time.perf_counter() + timeout
        with self.condition:
            while text not in self.data[offset:]:
                remaining = deadline - time.perf_counter()
                if remaining <= 0:
                    raise TimeoutError(f"Missing {text!r}: {bytes(self.data[-1500:])!r}")
                self.condition.wait(remaining)
        return (time.perf_counter() - self.started) * 1000

    def send(self, data):
        count = w.DWORD()
        checked(write_file(self.input, data, len(data), c.byref(count), None))
        if count.value != len(data):
            raise OSError("Partial terminal input write")

    def wait(self):
        if wait_process(self.process, 5000) != 0:
            raise TimeoutError("Terminal child did not exit")
        code = w.DWORD()
        checked(exit_code(self.process, c.byref(code)))
        if code.value:
            raise RuntimeError(f"Terminal child exit code {code.value}: {bytes(self.data[-2000:])!r}")

    def resources(self):
        creation, end, kernel, user = (w.FILETIME() for _ in range(4))
        checked(process_times(self.process, c.byref(creation), c.byref(end), c.byref(kernel), c.byref(user)))
        cpu = sum((item.dwHighDateTime << 32) | item.dwLowDateTime for item in (kernel, user)) / 10_000_000
        memory = MemoryInfo()
        memory.cb = c.sizeof(memory)
        checked(process_memory(self.process, c.byref(memory), c.sizeof(memory)))
        return cpu, memory.working_set, memory.peak_working_set

    def close(self):
        if self.process and wait_process(self.process, 100) != 0:
            terminate(self.process, 99)
            wait_process(self.process, 2000)
        if self.pc:
            close_pty(self.pc)
            self.pc = None
        for handle in self.handles:
            close_handle(handle)
        self.handles.clear()
        if self.reader:
            self.reader.join(timeout=2)
        if self.process:
            close_handle(self.process)
            self.process = None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()


def summary(values):
    ordered = sorted(values)
    return {"n": len(values), "median_ms": statistics.median(values),
            "p95_ms": ordered[math.ceil(len(values) * .95) - 1], "samples_ms": values}


def fixture(root, count):
    root.mkdir(parents=True, exist_ok=True)
    marker = root / ".fixture.json"
    if marker.exists():
        if json.loads(marker.read_text()) != {"version": 1, "entries": count}:
            raise ValueError(f"Unexpected fixture marker: {marker}")
        return
    if any(root.iterdir()):
        raise ValueError(f"Refusing to modify a nonempty fixture directory: {root}")
    for index in range(count):
        if index % 100 == 0:
            (root / f"dir_{index:05}").mkdir()
        else:
            prefix = "日本語" if index % 10 == 0 else "file"
            (root / f"{prefix}_{index:05}.txt").write_bytes(b"x" * 256)
    marker.write_text(json.dumps({"version": 1, "entries": count}))


def native_measure(executables, root, environment, samples, idle_seconds):
    # One process warmup; OS file caches are deliberately not flushed.
    for exe in executables.values():
        with Terminal([exe, root], environment, root) as terminal:
            terminal.wait_text(b"Items:")
            terminal.send(b"q")
            terminal.wait()
    results = {name: {"startup": [], "response": [], "idle": None} for name in executables}
    for index in range(samples):
        order = list(executables.items())
        if index % 2:
            order.reverse()
        for name, exe in order:
            result = results[name]
            with Terminal([exe, root], environment, root) as terminal:
                result["startup"].append(terminal.wait_text(b"Items:"))
                offset = len(terminal.data)
                sent = time.perf_counter()
                terminal.send(b"/")
                terminal.wait_text(b"Search Filter", offset)
                result["response"].append((time.perf_counter() - sent) * 1000)
                terminal.send(b"\x1b")
                time.sleep(.15)
                if index == 0:
                    cpu_before, _, _ = terminal.resources()
                    start = time.perf_counter()
                    time.sleep(idle_seconds)
                    cpu_after, working_set, peak = terminal.resources()
                    seconds = time.perf_counter() - start
                    result["idle"] = {"seconds": seconds, "cpu_seconds": cpu_after - cpu_before,
                                      "cpu_one_core_percent": (cpu_after - cpu_before) / seconds * 100,
                                      "working_set_bytes": working_set, "peak_working_set_bytes": peak}
                terminal.send(b"q")
                terminal.wait()
            if b"\x1b[?1049l" not in terminal.data or b"\x1b[?25h" not in terminal.data:
                raise RuntimeError("Normal exit did not restore alternate screen/cursor")
    return {name: {"process_to_first_status": summary(result["startup"]),
                   "search_key_to_output": summary(result["response"]), "idle": result["idle"]}
            for name, result in results.items()}


def verify_guard(probe, environment, cwd):
    results = []
    for mode in ("normal", "error", "panic", "external", "external-error", "worker-panic"):
        with Terminal([probe, mode], environment, cwd) as terminal:
            terminal.wait()
        data = bytes(terminal.data)
        if f"GUARD_PROBE_OK {mode} raw=false".encode() not in data:
            raise RuntimeError(f"Raw-mode recovery check failed: {mode}: {data[-1500:]!r}")
        alternate = data.find(b"\x1b[?1049l")
        if alternate < 0 or b"\x1b[?25h" not in data:
            raise RuntimeError(f"Screen/cursor recovery check failed: {mode}")
        if mode == "panic" and not alternate < data.find(b"expected UI panic"):
            raise RuntimeError("Panic diagnostic was printed before leaving alternate screen")
        if mode == "external" and b"EXTERNAL_COOKED_OK" not in data:
            raise RuntimeError("External child did not inherit cooked terminal mode")
        results.append({"mode": mode, "raw_restored": True,
                        "alternate_restored": True, "cursor_restored": True})
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", required=True, type=Path)
    parser.add_argument("--core-exe", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--fixtures", required=True, type=Path)
    parser.add_argument("--counts", nargs="+", type=int, default=[1000, 10000])
    parser.add_argument("--samples", type=int, default=20)
    parser.add_argument("--idle-seconds", type=float, default=10)
    parser.add_argument("--guard-probe", type=Path)
    parser.add_argument("--probe-only", action="store_true")
    parser.add_argument("--compare-exe", type=Path,
                        help="Interleave a reference binary with --exe, reversing order every trial")
    args = parser.parse_args()
    if min(args.counts) < 1 or args.samples < 1 or args.idle_seconds <= 0:
        parser.error("Counts, samples and idle duration must be positive")
    for name in ("exe", "core_exe", "output", "fixtures"):
        setattr(args, name, getattr(args, name).resolve())
    args.output.mkdir(parents=True, exist_ok=True)
    if (args.output / "report.json").exists():
        parser.error("Choose a fresh output directory; report.json already exists")
    environment = dict(os.environ, APPDATA=str(args.output / "native-appdata"), TERM="xterm-256color")
    environment.pop("NO_COLOR", None)
    environment.pop("TUIF_CONFIG_DIR", None)
    config = Path(environment["APPDATA"]) / "tuif"
    config.mkdir(parents=True, exist_ok=True)
    (config / "config.toml").write_text("[layout]\nicons = 'ascii'\n", encoding="utf-8")
    report = {"schema": 1, "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
              "os": platform.platform(), "processor": os.environ.get("PROCESSOR_IDENTIFIER"),
              "logical_cpus": os.cpu_count(), "python": platform.python_version(),
              "exe_sha256": hashlib.sha256(args.exe.read_bytes()).hexdigest(),
              "core_exe_sha256": hashlib.sha256(args.core_exe.read_bytes()).hexdigest(),
              "viewport": [120, 28], "results": []}
    executables = {}
    if args.compare_exe:
        reference = args.compare_exe.resolve()
        report["reference_exe_sha256"] = hashlib.sha256(reference.read_bytes()).hexdigest()
        report["comparison_order"] = "reference/current, current/reference, alternating"
        executables["reference"] = reference
    executables["current"] = args.exe
    if args.probe_only and not args.guard_probe:
        parser.error("--probe-only requires --guard-probe")
    if args.guard_probe:
        report["guard_probe_sha256"] = hashlib.sha256(args.guard_probe.read_bytes()).hexdigest()
        report["guard_checks"] = verify_guard(args.guard_probe.resolve(), environment, args.output)
        print(json.dumps(report["guard_checks"]), flush=True)
    counts = [] if args.probe_only else args.counts
    for count in counts:
        fixture(args.fixtures / str(count), count)
    for count in counts:
        root = args.fixtures / str(count)
        core_output = args.output / f"core-{count}.toml"
        print(f"Measuring core operations: {count} entries", flush=True)
        subprocess.run([args.core_exe, root, core_output], env=environment, check=True)
        core = tomllib.loads(core_output.read_text(encoding="utf-8"))
        if core["entries"] != count:
            raise RuntimeError("Fixture entry count mismatch")
        print(f"Measuring ConPTY startup/input/idle: {count} entries", flush=True)
        native = native_measure(executables, root, environment, args.samples, args.idle_seconds)
        result = {"entries": count, "core": core, "native": native["current"]}
        if "reference" in native:
            result["reference_native"] = native["reference"]
        report["results"].append(result)
        print(json.dumps({"entries": count, "native": native}, ensure_ascii=False), flush=True)
    (args.output / "report.json").write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"Saved {args.output / 'report.json'}", flush=True)


if __name__ == "__main__":
    main()
