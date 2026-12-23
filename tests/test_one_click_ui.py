"""The production HUD button does not require or prompt for a collector."""
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from aethertune.capture_ui import CapturePages
from aethertune.state import Preferences
from aethertune.telemetry import Snapshot
from aethertune.i18n import Translator


class OneClickTests(unittest.TestCase):
    def make_app(self, base):
        app=CapturePages()
        app.prefs=Preferences(base)
        app.tr=Translator("en-US")
        app.active="osd"
        app.closing=False
        app.offline=None
        app.display_paused=False
        app.auto_hud_active=False
        app._auto_generation=0
        app.root=Mock()
        app.overlay=Mock()
        app.auto_capture=Mock()
        app.auto_capture.start.return_value=True
        app.draw_overlay=Mock()
        app.rerender=Mock()
        app.notice=Mock()
        app.error=Mock()
        return app

    def test_primary_control_starts_and_stops_without_pid_or_collector_or_dialog(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            self.assertFalse(hasattr(app,"trace_pid"))
            with patch("aethertune.capture_ui.filedialog.askopenfilename",side_effect=AssertionError("unexpected picker")):
                app.toggle_overlay()
                self.assertTrue(app.auto_hud_active)
                app.overlay.open.assert_called_once_with()
                app.auto_capture.start.assert_called_once_with(None)
                app.draw_overlay.assert_called_once()
                app.error.assert_not_called()
                self.assertFalse(app.prefs.path.exists())
                app.toggle_overlay()
                self.assertFalse(app.auto_hud_active)
                app.overlay.close.assert_called_once()
                app.auto_capture.stop.assert_called_once_with(wait=False)

    def test_fast_restart_retries_teardown_without_reopening_or_persisting(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            app.auto_capture.start.side_effect=[False,True]
            app.start_auto_overlay()
            self.assertTrue(app.auto_hud_active)
            retry=app.root.after.call_args.args[1]
            retry()
            self.assertEqual(app.auto_capture.start.call_count,2)
            app.overlay.open.assert_called_once()
            self.assertFalse(app.prefs.path.exists())

    def test_retired_retry_cannot_restart_a_stopped_overlay(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            app.auto_capture.start.return_value=False
            app.start_auto_overlay()
            retry=app.root.after.call_args.args[1]
            app.stop_auto_overlay()
            retry()
            app.auto_capture.start.assert_called_once()

    def test_failed_overlay_never_starts_automatic_collector(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            app.overlay.open.side_effect=OSError("test window unavailable")
            app.start_auto_overlay()
            self.assertFalse(app.auto_hud_active)
            app.auto_capture.start.assert_not_called()
            app.error.assert_called_once()

    def test_verified_provider_selection_is_optional_and_saved_as_a_path_string(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            app.job=lambda key,work,done: done(work())
            chosen=str(Path(place)/"PresentMon.exe")
            with patch("aethertune.capture_ui.filedialog.askopenfilename",return_value=chosen), patch(
                    "aethertune.capture_ui.discover_presentmon",return_value=Path(chosen)) as verifying:
                app.choose_pm()
            verifying.assert_called_once_with(chosen)
            self.assertEqual(Preferences(Path(place)).values["presentmon_path"],chosen)
            app.auto_capture.start.assert_not_called()
            app.set_provider("")
            self.assertEqual(Preferences(Path(place)).values["presentmon_path"],"")

    def test_provider_preference_does_not_close_or_clear_replay(self):
        with tempfile.TemporaryDirectory() as place:
            app=self.make_app(Path(place))
            app.offline=recording=Snapshot("offline","",42,fps=101)
            app.set_provider("")
            self.assertIs(app.offline,recording)
            app.start_auto_overlay()
            self.assertIsNone(app.offline)
