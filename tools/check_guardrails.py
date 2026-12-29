from __future__ import annotations

import pathlib
import re
import sys
from dataclasses import dataclass


@dataclass(frozen=True)
class GuardViolation:
    path: pathlib.Path
    line: int
    rule: str
    detail: str


COLOR32_PATTERN = re.compile(r"\bColor32::from_[a-z0-9_]+\b")
SLEEP_PATTERN = re.compile(r"\b(?:std::)?thread::sleep\b")
FLOAT_TYPE_PATTERN = re.compile(r"\b(?:f32|f64)\b")
EGUI_IMPORT_PATTERN = re.compile(r"\b(?:egui|eframe)\b")


def check_file(path: pathlib.Path, rel: pathlib.Path) -> list[GuardViolation]:
    violations: list[GuardViolation] = []
    rel_posix = rel.as_posix()
    lines = path.read_text(encoding="utf-8").splitlines()

    is_app_non_theme = rel_posix.startswith("crates/app/src/") and rel_posix != "crates/app/src/theme.rs"
    is_app_ui_non_adapter = (
        rel_posix.startswith("crates/app/src/")
        and rel_posix != "crates/app/src/adapters.rs"
    )
    is_core_time = rel_posix in (
        "crates/core/src/time.rs",
        "crates/core/src/index.rs",
        "crates/core/src/format.rs",
    )

    for idx, text in enumerate(lines, start=1):
        if is_app_non_theme and COLOR32_PATTERN.search(text):
            violations.append(
                GuardViolation(rel, idx, "theme_token_only", "Hardcoded Color32 outside theme.rs")
            )
        if is_app_ui_non_adapter and SLEEP_PATTERN.search(text):
            violations.append(
                GuardViolation(rel, idx, "no_ui_sleep", "thread::sleep forbidden in UI code")
            )
        if is_core_time and FLOAT_TYPE_PATTERN.search(text):
            violations.append(
                GuardViolation(
                    rel,
                    idx,
                    "no_float_time",
                    "Floating-point type forbidden in core time/index/format",
                )
            )
        if rel_posix == "crates/app/src/ui/viewport_primitives.rs" and EGUI_IMPORT_PATTERN.search(text):
            violations.append(
                GuardViolation(
                    rel,
                    idx,
                    "no_egui_in_viewport_primitives",
                    "egui/eframe dependency forbidden in viewport_primitives.rs",
                )
            )

    return violations


def check_repository(root: pathlib.Path) -> list[GuardViolation]:
    violations: list[GuardViolation] = []
    crates_dir = root / "crates"
    if not crates_dir.exists():
        return violations
    for rs_file in sorted(crates_dir.rglob("*.rs")):
        rel = rs_file.relative_to(root)
        violations.extend(check_file(rs_file, rel))
    core_cargo = root / "crates/core/Cargo.toml"
    if core_cargo.exists():
        violations.extend(check_core_zero_dependencies(core_cargo, core_cargo.relative_to(root)))
    return violations


CORE_DEPS_TABLE_PATTERN = re.compile(
    r"^\[(?:target\.[^\]]+\.)?dependencies(?:\.[^\]]+)?\]$"
)


def check_core_zero_dependencies(path: pathlib.Path, rel: pathlib.Path) -> list[GuardViolation]:
    violations: list[GuardViolation] = []
    in_deps = False
    for idx, raw_line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        line = raw_line.split("#", 1)[0].strip()
        if not line:
            continue
        if line.startswith("["):
            in_deps = bool(CORE_DEPS_TABLE_PATTERN.match(line))
            if in_deps and line.startswith("[dependencies."):
                violations.append(
                    GuardViolation(
                        rel,
                        idx,
                        "core_zero_dependencies",
                        "External dependency table forbidden in crates/core/Cargo.toml",
                    )
                )
            continue
        if in_deps and "=" in line:
            violations.append(
                GuardViolation(
                    rel,
                    idx,
                    "core_zero_dependencies",
                    "External dependency forbidden in crates/core/Cargo.toml",
                )
            )
    return violations


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1]).resolve() if len(argv) > 1 else pathlib.Path(__file__).resolve().parent.parent
    violations = check_repository(root)
    for v in violations:
        print(f"{v.path}:{v.line}: [{v.rule}] {v.detail}")
    if violations:
        print(f"Found {len(violations)} guardrail violation(s).")
        return 1
    print("OK: all architectural guardrails passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
