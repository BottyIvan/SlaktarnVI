import os
from pathlib import Path
import runpy
import unittest
from unittest.mock import patch

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import QEventLoop, QTimer
from PySide6.QtWidgets import QApplication


class ToolStepsTest(unittest.TestCase):
    def test_failures_stop_steps_and_restore_controls(self):
        launcher = runpy.run_path(str(Path(__file__).with_name("valhalla.py")))
        globals_ = launcher["run_window"].__globals__

        def exercise(app):
            window = next(w for w in app.topLevelWidgets() if hasattr(w, "run_steps"))

            def run(steps, play_after_prepare=False):
                window.console_out.clear()
                window.play_after_prepare = play_after_prepare
                window.run_steps(steps, dict(os.environ))
                loop = QEventLoop()
                timer = QTimer()
                timer.timeout.connect(lambda: loop.quit() if window.tool is None else None)
                timer.start(10)
                QTimer.singleShot(3000, loop.quit)
                loop.exec()
                timer.stop()
                self.assertIsNone(window.tool, "tool did not finish")
                return window.console_out.toPlainText()

            text = run([["bash", "-c", "exit 7"], ["bash", "-c", "echo SECOND_WAS_STARTED"]], True)
            self.assertIn("Failed: bash exited with code 7", text)
            self.assertNotIn("SECOND_WAS_STARTED", text)
            self.assertNotIn("Done.", text)
            self.assertFalse(window.play_after_prepare)
            self.assertTrue(window.prepare_button.isEnabled())
            self.assertTrue(window.setup_button.isEnabled())

            text = run([["/nonexistent/valhalla-test-command"]])
            self.assertIn("Failed: could not start", text)
            self.assertNotIn("Done.", text)

            text = run([["bash", "-c", "kill -s TERM $$"], ["bash", "-c", "echo SECOND_WAS_STARTED"]])
            self.assertIn("Failed: bash crashed", text)
            self.assertNotIn("SECOND_WAS_STARTED", text)
            self.assertNotIn("Done.", text)

            text = run([["bash", "-c", "echo SUCCESS"]])
            self.assertIn("Done.", text)
            return 0

        with patch.dict(globals_, {"log": lambda *_: None}), \
                patch.object(launcher["Settings"], "save", lambda self: None), \
                patch.object(QApplication, "exec", exercise):
            self.assertEqual(launcher["run_window"](), 0)


if __name__ == "__main__":
    unittest.main()
