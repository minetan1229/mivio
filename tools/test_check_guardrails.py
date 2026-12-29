from __future__ import annotations

import pathlib
import tempfile
import unittest

from check_guardrails import check_repository


class TestGuardrails(unittest.TestCase):
    def test_flags_hardcoded_color_outside_theme(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ui = root / "crates/app/src/ui.rs"
            ui.parent.mkdir(parents=True)
            ui.write_text("let c = Color32::from_rgb(1, 2, 3);\n", encoding="utf-8")
            violations = check_repository(root)
            self.assertEqual([v.rule for v in violations], ["theme_token_only"])

    def test_allows_color_in_theme(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            theme = root / "crates/app/src/theme.rs"
            theme.parent.mkdir(parents=True)
            theme.write_text("pub const ACCENT: Color32 = Color32::from_rgb(212, 242, 56);\n", encoding="utf-8")
            self.assertEqual(check_repository(root), [])

    def test_flags_float_in_core_time_and_ui_sleep(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            time_rs = root / "crates/core/src/time.rs"
            time_rs.parent.mkdir(parents=True)
            time_rs.write_text("pub fn bad(x: f64) -> f64 { x }\n", encoding="utf-8")
            ui_rs = root / "crates/app/src/ui.rs"
            ui_rs.parent.mkdir(parents=True)
            ui_rs.write_text("std::thread::sleep(std::time::Duration::from_millis(10));\n", encoding="utf-8")
            rules = sorted(v.rule for v in check_repository(root))
            self.assertEqual(rules, ["no_float_time", "no_ui_sleep"])

    def test_flags_unmultiplied_color_and_float_in_core_format(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            ui = root / "crates/app/src/ui.rs"
            ui.parent.mkdir(parents=True)
            ui.write_text("let c = Color32::from_rgba_unmultiplied(1, 2, 3, 4);\n", encoding="utf-8")
            fmt = root / "crates/core/src/format.rs"
            fmt.parent.mkdir(parents=True)
            fmt.write_text("pub fn bad(v: f32) -> f32 { v }\n", encoding="utf-8")
            rules = sorted(v.rule for v in check_repository(root))
            self.assertEqual(rules, ["no_float_time", "theme_token_only"])

    def test_flags_egui_in_viewport_primitives_and_core_dependencies(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            vp = root / "crates/app/src/ui/viewport_primitives.rs"
            vp.parent.mkdir(parents=True)
            vp.write_text("use egui::Pos2;\n", encoding="utf-8")
            cargo = root / "crates/core/Cargo.toml"
            cargo.parent.mkdir(parents=True)
            cargo.write_text(
                '[package]\nname = "mivio-core"\n\n[dependencies]\nserde = "1"\n',
                encoding="utf-8",
            )
            rules = sorted(v.rule for v in check_repository(root))
            self.assertEqual(rules, ["core_zero_dependencies", "no_egui_in_viewport_primitives"])

    def test_flags_dotted_and_target_core_dependencies_and_ignores_comments(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            core_cargo = root / "crates/core/Cargo.toml"
            core_cargo.parent.mkdir(parents=True, exist_ok=True)
            core_cargo.write_text(
                '[package]\nname = "mivio-core"\n'
                '[dependencies]\n# foo = "1.0"\n'
                '[dependencies.serde]\nversion = "1.0"\n'
                "[target.'cfg(unix)'.dependencies]\nlibc = \"0.2\"\n",
                encoding="utf-8",
            )
            violations = check_repository(root)
            dep_lines = [v.line for v in violations if v.rule == "core_zero_dependencies"]
            self.assertNotIn(4, dep_lines)
            self.assertIn(5, dep_lines)
            self.assertIn(8, dep_lines)


if __name__ == "__main__":
    unittest.main()
