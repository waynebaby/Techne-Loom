"""Run independent offline suites in isolated processes with a bounded worker pool."""
from concurrent.futures import ThreadPoolExecutor
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def run(suite):
    with tempfile.TemporaryDirectory() as scratch:
        env = dict(os.environ, TMPDIR=scratch, TMP=scratch, TEMP=scratch)
        return subprocess.run([sys.executable, "-B", suite], cwd=ROOT, env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


def main():
    suites = [Path("plans/rust-runtime/validate-registry.py")]
    for pattern in ("scripts/tests/*.test.py", "scripts/tests/test_*.py",
                    "plans/rust-runtime/test_*.py", "plans/loom-efficiency/test_*.py"):
        matches = sorted(ROOT.glob(pattern))
        if not matches:
            raise SystemExit(f"Missing offline suites matching {pattern}")
        suites.extend(path.relative_to(ROOT) for path in matches)
    capacity = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else os.cpu_count() or 1
    workers = min(4, capacity)
    print(f"Running {len(suites)} offline suites with {workers} workers", flush=True)
    failed = []
    with ThreadPoolExecutor(max_workers=workers) as pool:
        for suite, result in zip(suites, pool.map(run, suites), strict=True):
            print(f"--- {suite} (exit {result.returncode}) ---\n{result.stdout}", flush=True)
            if result.returncode:
                failed.append(str(suite))
    if failed:
        raise SystemExit("Offline checks failed: " + ", ".join(failed))


if __name__ == "__main__":
    main()
