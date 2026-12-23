"""Measured-signal geometry and visibly distinct capture states."""
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from aethertune.capture_ui import CapturePages
from aethertune.graphs import draw, layout
from aethertune.i18n import Translator
from aethertune.telemetry import Snapshot


class GraphTests(unittest.TestCase):
    def test_exact_value_order_and_limits(self):
        series=layout([0,25,100],219,88,ceiling=100)
        self.assertEqual(series.limit,100)
        points=list(zip(series.points[::2],series.points[1::2]))
        self.assertEqual(points[0],(10,75))
        self.assertEqual(points[-1],(210,15))
        self.assertEqual(points[1],(110,60))

    def test_invalid_or_empty_input_never_invents_chart_data(self):
        series=layout([None,True,float("nan"),float("inf"),-3,"10"],500,140)
        self.assertFalse(series.points)
        c=Mock()
        c.winfo_width.return_value=500
        c.winfo_height.return_value=140
        draw(c,[],empty="No frames",suffix=" ms")
        c.create_polygon.assert_not_called()
        c.create_oval.assert_not_called()
        self.assertEqual(c.create_text.call_args.kwargs["text"],"No frames")

    def test_live_chart_uses_bounded_positive_sample_history(self):
        capped=layout(list(range(300)),1000,250)
        self.assertEqual(len(capped.points),240)
        self.assertGreater(capped.limit,299.0)
        self.assertGreater(capped.points[1],capped.points[-1])


class CapturePresentationTests(unittest.TestCase):
    def prepare(self):
        app=CapturePages()
        app.tr=Translator("en-US")
        app.offline=None
        app.display_paused=False
        app.auto_capture=SimpleNamespace(target=None,snapshot=lambda: Snapshot(
            "live","ETW: intervals between the game’s Present calls.",42,
            samples=1100,fps=144,avg_fps=119,low_1=85,low_01=64,
            frame_ms=6.9,history_ms=(6.1,7.2,6.9)))
        app.auto_capture.view=lambda:(app.auto_capture.snapshot(), app.auto_capture.target)
        app.page_widgets={k:Mock() for k in ("capture_status","capture_metrics","capture_sub","capture_graph")}
        return app

    def test_live_pause_resume_and_stale(self):
        app=self.prepare()
        with patch("aethertune.capture_ui.draw_signal") as draw:
            app.update_capture()
            self.assertIn("144",app.page_widgets["capture_metrics"].configure.call_args.kwargs["text"])
            self.assertEqual(draw.call_args.args[1],(6.1,7.2,6.9))
            app.display_paused=True
            app.update_capture()
            self.assertEqual(draw.call_args.args[1],())
            self.assertNotIn("144",app.page_widgets["capture_metrics"].configure.call_args.kwargs["text"])
            self.assertIn("Display paused",app.page_widgets["capture_status"].configure.call_args.kwargs["text"])
            app.display_paused=False
            app.update_capture()
            self.assertEqual(draw.call_args.args[1],(6.1,7.2,6.9))
            app.auto_capture.snapshot=lambda: Snapshot("stale","No recent frames. Stale FPS values are hidden.",42,
                                                 samples=1100,fps=144,history_ms=(6.1,7.2,6.9))
            app.update_capture()
            self.assertEqual(draw.call_args.args[1],())
            self.assertIn("Stale",app.page_widgets["capture_status"].configure.call_args.kwargs["text"])

    def test_csv_replay_is_labeled_and_independent_from_live_pause(self):
        app=self.prepare()
        app.display_paused=True
        app.offline=Snapshot("offline","Recorded CSV, not live.",12,
                             samples=1200,fps=123,history_ms=(9.0,12.0,10.0))
        with patch("aethertune.capture_ui.draw_signal") as draw:
            app.update_capture()
        self.assertEqual(draw.call_args.args[1],(9.0,12.0,10.0))
        self.assertIn("CSV RECORDING",app.page_widgets["capture_status"].configure.call_args.kwargs["text"])
        self.assertIn("123",app.page_widgets["capture_metrics"].configure.call_args.kwargs["text"])
        self.assertNotIn("144",app.page_widgets["capture_metrics"].configure.call_args.kwargs["text"])
