from __future__ import annotations

import pathlib
import unittest

from check_no_comments import scan_c_source, scan_python_source, scan_rust_source


class TestNoCommentsChecker(unittest.TestCase):
    def test_rust_detects_line_and_doc_comments(self) -> None:
        src = 'fn main() {\n    // bad\n    /// doc\n    let x = 1;\n}\n'
        violations = scan_rust_source(src, pathlib.Path("main.rs"))
        self.assertEqual([v.line for v in violations], [2, 3])

    def test_rust_detects_nested_block_comments(self) -> None:
        src = 'fn main() {\n    /* outer /* inner */ still outer */\n    let x = 1;\n}\n'
        violations = scan_rust_source(src, pathlib.Path("main.rs"))
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0].line, 2)

    def test_rust_ignores_urls_and_raw_strings(self) -> None:
        src = (
            'const URL: &str = "https://example.com/*not*/";\n'
            'const RAW: &str = r#"// not a comment /* nope */"#;\n'
            'const RAW2: &str = r##"quote "# // still string"##;\n'
            'const BYTES: &[u8] = br#"/* bytes */"#;\n'
            "const SLASH: char = '/';\n"
            "fn borrow<'a>(s: &'a str) -> &'a str { s }\n"
        )
        violations = scan_rust_source(src, pathlib.Path("clean.rs"))
        self.assertEqual(violations, [])

    def test_rust_detects_comment_after_raw_string(self) -> None:
        src = 'const RAW: &str = r#"ok"#; // trailing\n'
        violations = scan_rust_source(src, pathlib.Path("trailing.rs"))
        self.assertEqual(len(violations), 1)
        self.assertEqual(violations[0].line, 1)

    def test_python_ignores_hash_inside_strings_and_detects_comments(self) -> None:
        clean = 'COLOR = "#D4F238"\nURL = "https://example.com#anchor"\n'
        self.assertEqual(scan_python_source(clean, pathlib.Path("a.py")), [])
        dirty = 'x = 1 # bad\n'
        violations = scan_python_source(dirty, pathlib.Path("b.py"))
        self.assertEqual([v.line for v in violations], [1])

    def test_c_detects_line_and_block_comments_and_ignores_strings(self) -> None:
        clean = (
            'const char *url = "https://example.com/*ok*/";\n'
            "char slash = '/';\n"
            "int x = 10 / 2;\n"
        )
        self.assertEqual(scan_c_source(clean, pathlib.Path("clean.c")), [])
        dirty = (
            "int a = 1; /* block /* non-nesting */ int b = 2; // line\n"
            "int c = 3;\n"
        )
        violations = scan_c_source(dirty, pathlib.Path("dirty.c"))
        self.assertEqual(
            [(v.line, v.kind) for v in violations],
            [(1, "c_block_comment"), (1, "c_line_comment")],
        )


if __name__ == "__main__":
    unittest.main()
