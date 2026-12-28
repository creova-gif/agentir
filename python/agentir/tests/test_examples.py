"""Smoke tests for examples/ — the files must at least *parse* and,
when their heavy deps are installed, import cleanly. A docstring-grade
snippet that doesn't run is worse than none (DX-7).
"""

import py_compile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[3]
EXAMPLES = ["quickstart.py", "mlx_constrained.py"]


class TestExamplesParse(unittest.TestCase):
    def test_examples_compile(self):
        for name in EXAMPLES:
            src = REPO / "examples" / name
            self.assertTrue(src.exists(), f"missing {src}")
            # py_compile surfaces syntax errors without executing
            # (imports may pull heavy deps — mlx_lm, model weights).
            py_compile.compile(str(src), doraise=True)

    def test_quickstart_imports(self):
        try:
            import agentir  # noqa: F401
        except ImportError:
            self.skipTest("agentir native module not installed")
        import importlib.util

        spec = importlib.util.spec_from_file_location(
            "quickstart", REPO / "examples" / "quickstart.py"
        )
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)  # type: ignore[union-attr]
        self.assertTrue(callable(mod.main))


if __name__ == "__main__":
    unittest.main()
