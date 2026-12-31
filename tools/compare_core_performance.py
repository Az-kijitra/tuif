"""Interleave two perf_baseline executables using identical existing fixtures.

Clones and fixture generation are outside the benchmark timers. Each executable
isolates APPDATA under its output directory. Uses only Python 3.11+ stdlib.
"""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import time
import tomllib


def summarize(values):
    return {"n": len(values), "median_ms": statistics.median(values),
            "p95_ms": sorted(values)[math.ceil(len(values) * .95) - 1],
            "samples_ms": values}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--before", type=Path, required=True)
    parser.add_argument("--after", type=Path, required=True)
    parser.add_argument("--fixtures", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--counts", type=int, nargs="+", default=[1000, 10000])
    parser.add_argument("--rounds", type=int, default=6)
    args = parser.parse_args()
    if args.rounds < 1 or min(args.counts) < 1:
        parser.error("Rounds and counts must be positive")
    output, fixtures = args.output.resolve(), args.fixtures.resolve()
    # Requiring a fresh directory preserves both reports and per-process TOMLs.
    output.mkdir(parents=True, exist_ok=False)
    executables = {"before": args.before.resolve(), "after": args.after.resolve()}
    report = {"schema": 1, "utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
              "os": platform.platform(), "processor": os.environ.get("PROCESSOR_IDENTIFIER"),
              "logical_cpus": os.cpu_count(), "python": platform.python_version(),
              "rounds": args.rounds, "warmups_per_metric_per_round": 2,
              "order": "before/after, after/before, alternating",
              "executable_sha256": {name: hashlib.sha256(exe.read_bytes()).hexdigest()
                                    for name, exe in executables.items()}, "results": []}
    for count in args.counts:
        root = fixtures / str(count)
        if not root.is_dir():
            parser.error(f"Generate fixtures with measure_performance.py first: {root}")
        runs = {name: [] for name in executables}
        for index in range(args.rounds):
            order = list(executables.items())
            if index % 2:
                order.reverse()
            for name, exe in order:
                directory = output / f"{count}-{index}-{name}"
                directory.mkdir()
                destination = directory / "core.toml"
                print(f"{count} entries, round {index + 1}/{args.rounds}, {name}", flush=True)
                subprocess.run([exe, root, destination], check=True)
                run = tomllib.loads(destination.read_text(encoding="utf-8"))
                if run["entries"] != count:
                    raise ValueError("Fixture entry count mismatch")
                runs[name].append(run)
        metrics = {}
        names = [metric["name"] for metric in runs["before"][0]["metrics"]]
        for phase, phase_runs in runs.items():
            if any([metric["name"] for metric in run["metrics"]] != names for run in phase_runs):
                raise ValueError("Both executables must contain identical benchmark cases")
            metrics[phase] = {
                name: summarize([sample for run in phase_runs for metric in run["metrics"]
                                 if metric["name"] == name for sample in metric["samples_ms"]])
                for name in names}
        report["results"].append({"entries": count, "metrics": metrics, "runs": runs})
    destination = output / "report.json"
    destination.write_text(json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"Saved {destination}", flush=True)


if __name__ == "__main__":
    main()
