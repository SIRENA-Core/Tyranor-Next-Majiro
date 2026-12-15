#!/usr/bin/env python3
"""Unified ReMajiro check runner: runs cargo suites with timeouts and writes a JSON report."""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DEFAULT_JSON = Path("target/checks-report.json")

SUITES = [
    {
        "name": "check-workspace",
        "description": "cargo check --workspace --all-targets",
        "command": ["cargo", "check", "--workspace", "--all-targets"],
        "slow": False,
    },
    {
        "name": "test-workspace-lib",
        "description": "cargo test --workspace --lib",
        "command": ["cargo", "test", "--workspace", "--lib"],
        "slow": False,
    },
    {
        "name": "test-integration",
        "description": "cargo test --workspace --tests (unit + integration test targets)",
        "command": ["cargo", "test", "--workspace", "--tests"],
        "slow": False,
    },
    {
        "name": "check-web-wasm",
        "description": "cargo check -p platform-web --target wasm32-unknown-unknown",
        "command": ["cargo", "check", "-p", "platform-web", "--target", "wasm32-unknown-unknown"],
        "requires_target": "wasm32-unknown-unknown",
        "slow": True,
    },
    {
        "name": "check-desktop-windows",
        "description": "cargo check -p platform-desktop --target x86_64-pc-windows-msvc",
        "command": ["cargo", "check", "-p", "platform-desktop", "--target", "x86_64-pc-windows-msvc"],
        "requires_target": "x86_64-pc-windows-msvc",
        "slow": True,
    },
]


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
    cargo = run_capture(["cargo", "--version"])
    status_bytes = status.stdout if status is not None and status.returncode == 0 else None
    return {
        "generated_at_utc": utc_now(),
        "git_head": head.stdout.decode("utf-8", "replace").strip() if head and head.returncode == 0 else None,
        "git_status_porcelain_sha256": hashlib.sha256(status_bytes).hexdigest() if status_bytes is not None else None,
        "git_dirty": bool(status_bytes.strip()) if status_bytes is not None else None,
        "rustc": rustc.stdout.decode("utf-8", "replace").strip() if rustc and rustc.returncode == 0 else None,
        "cargo": cargo.stdout.decode("utf-8", "replace").strip() if cargo and cargo.returncode == 0 else None,
        "python": platform.python_version(),
        "platform": f"{platform.system().lower()}-{platform.machine()}",
    }


def installed_rustup_targets() -> set[str] | None:
    result = run_capture(["rustup", "target", "list", "--installed"])
    if result is None or result.returncode != 0:
        return None
    return {line.strip() for line in result.stdout.decode("utf-8", "replace").splitlines() if line.strip()}


def summarize(output: str, passed: bool) -> tuple[str, str | None]:
    raw_lines = [line.rstrip() for line in output.splitlines() if line.strip()]
    stripped = [line.strip() for line in raw_lines]
    if passed:
        results = [line for line in stripped if line.startswith("test result:")]
        if results:
            summary = f"{len(results)} test binaries: " + "; ".join(results)
        else:
            finished = [line for line in stripped if line.startswith("Finished ")]
            summary = finished[-1] if finished else (stripped[-1] if stripped else "")
        if len(summary) > 4000:
            summary = summary[:2000] + " ... " + summary[-1500:]
        return summary, None
    tail = "\n".join(raw_lines[-60:])
    if len(tail) > 12000:
        tail = tail[-12000:]
    first_error = next(
        (line for line in stripped if line.startswith("error")),
        stripped[-1] if stripped else "",
    )
    return first_error[:500], tail


def skipped_row(suite: dict, reason: str) -> dict:
    return {
        "name": suite["name"],
        "description": suite["description"],
        "command": suite["command"],
        "slow": suite["slow"],
        "status": "skipped",
        "returncode": None,
        "duration_secs": 0.0,
        "summary": reason,
        "failure_tail": None,
    }


def execute_suite(suite: dict, timeout: float, targets: set[str] | None) -> dict:
    required = suite.get("requires_target")
    if required is not None and (targets is None or required not in targets):
        return skipped_row(suite, f"rust target {required} is not installed")
    env = dict(os.environ)
    env.setdefault("CARGO_TERM_COLOR", "never")
    started = time.monotonic()
    print(f"[run] {suite['name']}: {' '.join(suite['command'])}", flush=True)
    try:
        completed = subprocess.run(
            suite["command"],
            cwd=ROOT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
            timeout=timeout,
            env=env,
        )
        returncode = completed.returncode
        output = completed.stdout or ""
        status = "passed" if returncode == 0 else "failed"
    except subprocess.TimeoutExpired as exc:
        returncode = -1
        partial = exc.stdout or ""
        if isinstance(partial, bytes):
            partial = partial.decode("utf-8", "replace")
        output = f"{partial}\n[timeout] exceeded {timeout:g}s\n"
        status = "timeout"
    except OSError as exc:
        returncode = -1
        output = f"[error] failed to launch command: {exc}\n"
        status = "error"
    duration = round(time.monotonic() - started, 2)
    passed = status == "passed"
    summary, failure_tail = summarize(output, passed)
    print(f"[{status}] {suite['name']} ({duration:g}s)", flush=True)
    return {
        "name": suite["name"],
        "description": suite["description"],
        "command": suite["command"],
        "slow": suite["slow"],
        "status": status,
        "returncode": returncode,
        "duration_secs": duration,
        "summary": summary,
        "failure_tail": failure_tail,
    }


def print_table(report: dict) -> None:
    rows = report["suites"]
    width = max([len("suite")] + [len(row["name"]) for row in rows]) + 2
    print()
    print(f"{'suite':<{width}}{'status':<10}{'time':>9}{'rc':>5}")
    print("-" * (width + 24))
    for row in rows:
        rc = "-" if row["returncode"] is None else str(row["returncode"])
        print(f"{row['name']:<{width}}{row['status']:<10}{row['duration_secs']:>8.2f}s{rc:>5}")
    for row in rows:
        if row["status"] in ("failed", "timeout", "error") and row.get("failure_tail"):
            print(f"\n--- {row['name']} failure tail ---")
            tail_lines = row["failure_tail"].splitlines()
            print("\n".join(tail_lines[-25:]))
    overall = report["overall"]
    verdict = "PASS" if overall["success"] else "FAIL"
    print(
        f"\noverall: {verdict} ({overall['passed']} passed, {overall['failed']} failed, "
        f"{overall['skipped']} skipped, {overall['total']} suites) in {report['duration_secs']:g}s"
    )


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--suite",
        action="append",
        choices=[suite["name"] for suite in SUITES],
        help="run only the selected suite(s); may be repeated",
    )
    parser.add_argument(
        "--json",
        default=str(DEFAULT_JSON),
        help=f"path for the JSON report (default: {DEFAULT_JSON})",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=1800.0,
        help="per-suite timeout in seconds (default: 1800)",
    )
    parser.add_argument("--list", action="store_true", help="list suites and exit")
    parser.add_argument(
        "--skip-slow",
        action="store_true",
        help="skip optional slow suites (cross-target platform checks)",
    )
    args = parser.parse_args(argv)

    if args.list:
        for suite in SUITES:
            flag = " [slow]" if suite["slow"] else ""
            extra = f" (requires target {suite['requires_target']})" if suite.get("requires_target") else ""
            print(f"{suite['name']}{flag}: {' '.join(suite['command'])}{extra}")
        return 0

    requested = set(args.suite or [])
    selected = [
        suite
        for suite in SUITES
        if (not requested or suite["name"] in requested) and not (args.skip_slow and suite["slow"])
    ]

    report_path = Path(args.json)
    if not report_path.is_absolute():
        report_path = ROOT / report_path

    started = time.monotonic()
    metadata = collect_metadata()
    targets = installed_rustup_targets()
    rows = [execute_suite(suite, args.timeout, targets) for suite in selected]
    failed = [row["name"] for row in rows if row["status"] in ("failed", "timeout", "error")]
    report = {
        "schema": 1,
        "tool": "tools/run_checks.py",
        "generated_at_utc": metadata["generated_at_utc"],
        "completed_at_utc": utc_now(),
        "duration_secs": round(time.monotonic() - started, 2),
        "metadata": metadata,
        "suites": rows,
        "overall": {
            "success": not failed,
            "total": len(rows),
            "passed": sum(1 for row in rows if row["status"] == "passed"),
            "failed": sum(1 for row in rows if row["status"] in ("failed", "timeout", "error")),
            "skipped": sum(1 for row in rows if row["status"] == "skipped"),
            "failed_suites": failed,
        },
    }
    report_path.parent.mkdir(parents=True, exist_ok=True)
    report_path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print_table(report)
    print(f"report: {report_path}")
    return 0 if report["overall"]["success"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
