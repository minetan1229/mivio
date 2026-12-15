from __future__ import annotations

import pathlib
import subprocess
import sys


def run_step(name: str, cmd: list[str], cwd: pathlib.Path) -> int:
    print(f"==> [{name}] {' '.join(cmd)}")
    proc = subprocess.run(cmd, cwd=cwd)
    if proc.returncode != 0:
        print(f"FAILED: {name} (exit {proc.returncode})")
    return proc.returncode


def main() -> int:
    root = pathlib.Path(__file__).resolve().parent.parent
    steps: list[tuple[str, list[str]]] = [
        ("tool-tests", [sys.executable, "-m", "unittest", "discover", "-s", "tools", "-p", "test_*.py", "-v"]),
        ("no-comments", [sys.executable, "tools/check_no_comments.py"]),
        ("code-guardrails", [sys.executable, "tools/check_guardrails.py"]),
    ]

    if (root / "Cargo.toml").exists():
        steps.extend(
            [
                ("rustfmt", ["cargo", "fmt", "--all", "--", "--check"]),
                ("clippy", ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"]),
                ("cargo-test", ["cargo", "test", "--workspace"]),
            ]
        )

    for name, cmd in steps:
        rc = run_step(name, cmd, root)
        if rc != 0:
            return rc

    print("ALL VERIFICATION GATES PASSED.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
