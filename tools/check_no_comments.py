from __future__ import annotations

import io
import pathlib
import sys
import tokenize
from dataclasses import dataclass


@dataclass(frozen=True)
class Violation:
    path: pathlib.Path
    line: int
    column: int
    kind: str


def scan_rust_source(source: str, path: pathlib.Path) -> list[Violation]:
    violations: list[Violation] = []
    n = len(source)
    i = 0
    line = 1
    col = 1

    def advance(steps: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(steps):
            if source[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        ch = source[i]

        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            violations.append(Violation(path, line, col, "rust_line_comment"))
            while i < n and source[i] != "\n":
                advance()
            continue

        if ch == "/" and i + 1 < n and source[i + 1] == "*":
            violations.append(Violation(path, line, col, "rust_block_comment"))
            advance(2)
            depth = 1
            while i < n and depth > 0:
                if source[i] == "/" and i + 1 < n and source[i + 1] == "*":
                    depth += 1
                    advance(2)
                elif source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    depth -= 1
                    advance(2)
                else:
                    advance()
            continue

        raw_prefix = _match_rust_raw_string_prefix(source, i)
        if raw_prefix is not None:
            prefix_len, hashes = raw_prefix
            advance(prefix_len)
            closing = '"' + ("#" * hashes)
            while i < n:
                if source.startswith(closing, i):
                    advance(len(closing))
                    break
                advance()
            continue

        if ch in ("b", "c") and i + 1 < n and source[i + 1] == '"':
            advance(2)
            _skip_quoted_string(source, advance, lambda: i < n, lambda: source[i])
            continue

        if ch == '"':
            advance()
            _skip_quoted_string(source, advance, lambda: i < n, lambda: source[i])
            continue

        if ch == "b" and i + 1 < n and source[i + 1] == "'":
            advance(2)
            _skip_char_literal(source, advance, lambda: i < n, lambda: source[i])
            continue

        if ch == "'":
            if _looks_like_char_literal(source, i):
                advance()
                _skip_char_literal(source, advance, lambda: i < n, lambda: source[i])
                continue
            advance()
            continue

        advance()

    return violations


def scan_c_source(source: str, path: pathlib.Path) -> list[Violation]:
    violations: list[Violation] = []
    n = len(source)
    i = 0
    line = 1
    col = 1

    def advance(steps: int = 1) -> None:
        nonlocal i, line, col
        for _ in range(steps):
            if source[i] == "\n":
                line += 1
                col = 1
            else:
                col += 1
            i += 1

    while i < n:
        ch = source[i]

        if ch == "/" and i + 1 < n and source[i + 1] == "/":
            violations.append(Violation(path, line, col, "c_line_comment"))
            while i < n and source[i] != "\n":
                advance()
            continue

        if ch == "/" and i + 1 < n and source[i + 1] == "*":
            violations.append(Violation(path, line, col, "c_block_comment"))
            advance(2)
            while i < n:
                if source[i] == "*" and i + 1 < n and source[i + 1] == "/":
                    advance(2)
                    break
                advance()
            continue

        if ch == '"':
            advance()
            _skip_quoted_string(source, advance, lambda: i < n, lambda: source[i])
            continue

        if ch == "'":
            advance()
            _skip_char_literal(source, advance, lambda: i < n, lambda: source[i])
            continue

        advance()

    return violations


def _match_rust_raw_string_prefix(source: str, idx: int) -> tuple[int, int] | None:
    n = len(source)
    pos = idx
    if pos < n and source[pos] in ("b", "c"):
        pos += 1
    if pos >= n or source[pos] != "r":
        return None
    if idx > 0 and (source[idx - 1].isalnum() or source[idx - 1] == "_"):
        return None
    pos += 1
    hashes = 0
    while pos < n and source[pos] == "#":
        hashes += 1
        pos += 1
    if pos < n and source[pos] == '"':
        return (pos + 1 - idx, hashes)
    return None


def _skip_quoted_string(source: str, advance, has_more, current) -> None:
    while has_more():
        ch = current()
        if ch == "\\":
            advance()
            if has_more():
                advance()
            continue
        advance()
        if ch == '"':
            return


def _looks_like_char_literal(source: str, idx: int) -> bool:
    n = len(source)
    if idx + 2 < n and source[idx + 1] != "\\" and source[idx + 2] == "'":
        return True
    if idx + 1 < n and source[idx + 1] == "\\":
        j = idx + 2
        while j < n and j - idx <= 12:
            if source[j] == "'":
                return True
            if source[j] == "\n":
                return False
            j += 1
    return False


def _skip_char_literal(source: str, advance, has_more, current) -> None:
    while has_more():
        ch = current()
        if ch == "\\":
            advance()
            if has_more():
                advance()
            continue
        advance()
        if ch == "'":
            return


def scan_python_source(source: str, path: pathlib.Path) -> list[Violation]:
    violations: list[Violation] = []
    reader = io.StringIO(source).readline
    for token in tokenize.generate_tokens(reader):
        if token.type == tokenize.COMMENT:
            violations.append(
                Violation(path, token.start[0], token.start[1] + 1, "python_comment")
            )
    return violations


def collect_target_files(root: pathlib.Path) -> list[pathlib.Path]:
    files: list[pathlib.Path] = []
    for folder in ("crates", "tools"):
        target_dir = root / folder
        if not target_dir.exists():
            continue
        for ext in ("*.rs", "*.py", "*.c", "*.h"):
            files.extend(sorted(target_dir.rglob(ext)))
    return files


def check_repository(root: pathlib.Path) -> list[Violation]:
    violations: list[Violation] = []
    for file_path in collect_target_files(root):
        text = file_path.read_text(encoding="utf-8")
        if file_path.suffix == ".rs":
            violations.extend(scan_rust_source(text, file_path))
        elif file_path.suffix == ".py":
            violations.extend(scan_python_source(text, file_path))
        elif file_path.suffix in (".c", ".h"):
            violations.extend(scan_c_source(text, file_path))
    return violations


def main(argv: list[str]) -> int:
    root = pathlib.Path(argv[1]).resolve() if len(argv) > 1 else pathlib.Path(__file__).resolve().parent.parent
    violations = check_repository(root)
    for v in violations:
        rel = v.path.relative_to(root) if v.path.is_relative_to(root) else v.path
        print(f"{rel}:{v.line}:{v.column}: forbidden {v.kind}")
    if violations:
        print(f"Found {len(violations)} forbidden comment(s).")
        return 1
    print("OK: zero comments detected.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
