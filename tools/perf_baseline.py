#!/usr/bin/env python3
"""Release-mode performance baseline for ReMajiro.

Runs the ignored `perf_baseline` integration test in `crates/vm`, parses its
`PERF name=... ns_per_iter=... iters=...` lines and compares them against a
stored JSON baseline. The first run (no baseline file) saves the baseline and
exits successfully; later runs report per-metric deltas and exit non-zero when
a metric regresses by more than `--threshold` percent (unless `--update`).
"""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_BASELINE = Path("target/perf-baseline.json")
RUN_COMMAND = [
    "cargo",
    "test",
    "--release",
    "-p",
    "vm",
    "--test",
    "perf_baseline",
    "--",
    "--ignored",
    "--nocapture",
]
BUILD_COMMAND = RUN_COMMAND[: RUN_COMMAND.index("--")] + ["--no-run"]
PERF_LINE = re.compile(r"^PERF\s+name=(\S+)\s+ns_per_iter=(\d+)\s+iters=(\d+)\s*$")


def utc_now() -> str:
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def run_capture(args: list[str], timeout: float = 30.0) -> subprocess.CompletedProcess[bytes] | None:
    try:
        return subprocess.run(args, cwd=ROOT, capture_output=True, timeout=timeout)
    except (OSError, subprocess.SubprocessError):
        return None


def collect_metadata() -> dict:
    head = run_capture(["git", "rev-parse", "HEAD"])
    status = run_capture(["git", "status", "--porcelain"])
    rustc = run_capture(["rustc", "--version"])
    status_bytes = status.stdout if status is not None and status.returncode == 0 else None
    return {
        "generated_at_utc": utc_now(),
        "git_head": head.stdout.decode("utf-8", "replace").strip() if head and head.returncode == 0 else None,
        "git_status_porcelain_sha256": hashlib.sha256(status_bytes).hexdigest() if status_bytes is not None else None,
        "git_dirty": bool(status_bytes.strip()) if status_bytes is not None else None,
        "rustc": rustc.stdout.decode("utf-8", "replace").strip() if rustc and rustc.returncode == 0 else None,
        "python": platform.python_version(),
        "platform": f"{platform.system().lower()}-{platform.machine()}",
    }


def run_cargo_step(label: str, command: list[str], timeout: float) -> tuple[bool, str]:
    env = dict(os.environ)
    env.setdefault("CARGO_TERM_COLOR", "never")
    print(f"[perf] {label}: {' '.join(command)}", flush=True)
    started = time.monotonic()
    try:
        completed = subprocess.run(
            command,
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            timeout=timeout,
            env=env,
        )
        output = completed.stdout or ""
        ok = completed.returncode == 0
    except subprocess.TimeoutExpired as exc:
        partial = exc.stdout or ""
        if isinstance(partial, bytes):
            partial = partial.decode("utf-8", "replace")
        output = f"{partial}\n[timeout] exceeded {timeout:g}s\n"
        ok = False
    except OSError as exc:
        output = f"[error] failed to launch command: {exc}\n"
        ok = False
    elapsed = time.monotonic() - started
    print(f"[perf] {label} {'ok' if ok else 'FAILED'} in {elapsed:.1f}s", flush=True)
    if not ok:
        tail = "\n".join(output.splitlines()[-30:])
        print(tail, file=sys.stderr)
    return ok, output


def parse_metrics(output: str) -> dict[str, dict[str, int]]:
    metrics: dict[str, dict[str, int]] = {}
    for line in output.splitlines():
        match = PERF_LINE.match(line.strip())
        if match:
            name, ns_per_iter, iters = match.groups()
            metrics[name] = {"ns_per_iter": int(ns_per_iter), "iters": int(iters)}
    return metrics


def print_metric_table(metrics: dict[str, dict[str, int]]) -> None:
    width = max([len("metric")] + [len(name) for name in metrics]) + 2
    print(f"{'metric':<{width}}{'ns/iter':>14}{'iters':>10}")
    print("-" * (width + 24))
    for name in sorted(metrics):
        entry = metrics[name]
        print(f"{name:<{width}}{entry['ns_per_iter']:>14}{entry['iters']:>10}")


def save_baseline(path: Path, payload: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2) + "\n", encoding="utf-8")
    print(f"[perf] baseline saved: {path}")


def compare_metrics(
    current: dict[str, dict[str, int]],
    previous: dict[str, dict[str, int]],
    threshold: float,
) -> tuple[list[tuple[str, int | None, int, float | None, str]], list[str]]:
    rows: list[tuple[str, int | None, int, float | None, str]] = []
    regressions: list[str] = []
    for name in sorted(current):
        new_value = current[name]["ns_per_iter"]
        old_entry = previous.get(name)
        old_value = old_entry.get("ns_per_iter") if isinstance(old_entry, dict) else None
        if old_value is None:
            rows.append((name, None, new_value, None, "new"))
            continue
        if old_value <= 0:
            rows.append((name, old_value, new_value, None, "baseline<=0"))
            continue
        change = (new_value - old_value) / old_value * 100.0
        if change > threshold:
            status = "REGRESSED"
            regressions.append(name)
        else:
            status = "ok"
        rows.append((name, old_value, new_value, change, status))
    return rows, regressions


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--baseline",
        default=str(DEFAULT_BASELINE),
        help=f"baseline JSON path (default: {DEFAULT_BASELINE})",
    )
    parser.add_argument(
        "--threshold",
        type=float,
        default=50.0,
        help="allowed slowdown in percent before reporting a regression (default: 50)",
    )
    parser.add_argument(
        "--update",
        action="store_true",
        help="write the current measurements as the new baseline (never fails on regression)",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=2400.0,
        help="timeout in seconds for the release build and for the test run (default: 2400)",
    )
    args = parser.parse_args(argv)

    baseline_path = Path(args.baseline)
    if not baseline_path.is_absolute():
        baseline_path = ROOT / baseline_path

    if baseline_path.is_file():
        try:
            baseline = json.loads(baseline_path.read_text(encoding="utf-8"))
            if not isinstance(baseline, dict) or not isinstance(baseline.get("metrics"), dict):
                raise ValueError("baseline JSON has no `metrics` object")
        except (OSError, ValueError) as exc:
            print(f"[perf] cannot read baseline {baseline_path}: {exc}", file=sys.stderr)
            return 2
    else:
        baseline = None

    ok, _ = run_cargo_step("build", BUILD_COMMAND, args.timeout)
    if not ok:
        return 2
    ok, output = run_cargo_step("run", RUN_COMMAND, args.timeout)
    if not ok:
        return 2

    metrics = parse_metrics(output)
    if not metrics:
        print("[perf] no PERF lines found in test output", file=sys.stderr)
        tail = "\n".join(output.splitlines()[-30:])
        print(tail, file=sys.stderr)
        return 2

    current = {
        "schema": 1,
        "tool": "tools/perf_baseline.py",
        "generated_at_utc": utc_now(),
        "metadata": collect_metadata(),
        "command": RUN_COMMAND,
        "metrics": metrics,
    }
    print()
    print_metric_table(metrics)
    print()

    if baseline is None:
        save_baseline(baseline_path, current)
        print("[perf] no previous baseline found; saved current measurements and exiting successfully")
        return 0

    previous = baseline["metrics"]
    rows, regressions = compare_metrics(metrics, previous, args.threshold)
    width = max([len("metric")] + [len(row[0]) for row in rows]) + 2
    print(f"{'metric':<{width}}{'baseline':>14}{'current':>14}{'change':>10}  status")
    print("-" * (width + 52))
    for name, old_value, new_value, change, status in rows:
        old_text = "-" if old_value is None else str(old_value)
        change_text = "n/a" if change is None else f"{change:+.1f}%"
        print(f"{name:<{width}}{old_text:>14}{new_value:>14}{change_text:>10}  {status}")

    removed = sorted(set(previous) - set(metrics))
    if removed:
        print(f"\n[perf] metrics absent from current run: {', '.join(removed)}")

    if args.update:
        save_baseline(baseline_path, current)
        print(f"[perf] baseline updated ({len(regressions)} metric(s) above +{args.threshold:g}% were accepted)")
        return 0
    if regressions:
        print(
            f"\n[perf] REGRESSION: {', '.join(regressions)} exceeded +{args.threshold:g}% "
            f"over the baseline; rerun with --update to accept the new numbers"
        )
        return 1
    print(f"\n[perf] ok: all metrics within +{args.threshold:g}% of baseline")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
