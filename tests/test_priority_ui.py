"""Headless consent and state-routing tests. They do not launch or write to a process."""
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import patch

from aethertune.priority_ui import PriorityPages
from aethertune.process_priority import PriorityError, PriorityUnconfirmed


class _Control:
    def __init__(self):
        self.events = []
        self.pending = None
        self.fail_change = False
        self.fail_restore = False
        self.preview_result = SimpleNamespace(name="Hollow Knight", pid=4511,
                                             path=Path("C:/Steam Library/Hollow Knight/hollow_knight.exe"))

    def preview(self, game, path, pid):
        self.events.append(("preview", game, path, pid))
        return self.preview_result

    def apply(self, preview, *, confirmed):
        self.events.append(("apply", preview, confirmed))
        self.pending = SimpleNamespace(preview=preview)
        if self.fail_change:
            raise PriorityUnconfirmed("Windows could not confirm the requested game priority.")
        return self.pending

    def restore(self, receipt):
        self.events.append(("restore", receipt))
        if self.fail_restore:
            raise PriorityError("External priority changed")
        self.pending = None
        return True

    def forget(self, receipt, *, confirmed):
        self.events.append(("forget", receipt, confirmed))
        self.pending = None


class _App(PriorityPages):
    def __init__(self):
        self.root = object()
        self._priority_controller = _Control()
        self.jobs = set()
        self.active = "power"
        self.closing = False
        self.qa = False
        self.notices = []
        self.renders = []
        self.errors = []

    def tr(self, text, **fields):
        return str(text).format(**fields)

    def notice(self, value):
        self.notices.append(value)

    def rerender(self, page):
        self.renders.append(page)

    def error(self, err):
        self.errors.append(err)

    def job(self, key, fn, done):
        self.jobs.add(key)
        try:
            result = fn()
        finally:
            self.jobs.remove(key)
        done(result)


class PriorityUiTests(unittest.TestCase):
    def setUp(self):
        self.app = _App()
        self.ctrl = self.app._priority_controller
        self.game = object()
        self.exe = self.ctrl.preview_result.path
        self.pid = self.ctrl.preview_result.pid

    def review(self, path=None, pid=None):
        self.app._review_game_priority(self.game, str(self.exe) if path is None else path,
                                       str(self.pid) if pid is None else pid)

    def test_confirm_displays_exact_pid_path_and_bounded_transition(self):
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=True) as ask:
            self.review()
        self.assertIn("4511", ask.call_args.args[1])
        self.assertIn(str(self.exe), ask.call_args.args[1])
        self.assertIn("Normal to Above normal", ask.call_args.args[1])
        self.assertEqual(self.ctrl.events, [("preview", self.game, self.exe, self.pid),
                                           ("apply", self.ctrl.preview_result, True)])
        self.assertEqual(self.app.renders, ["power"])

    def test_declined_confirmation_never_calls_apply(self):
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=False):
            self.review()
        self.assertEqual([x[0] for x in self.ctrl.events], ["preview"])
        self.assertIsNone(self.ctrl.pending)

    def test_missing_exe_or_invalid_pid_does_not_read_process(self):
        with patch("aethertune.priority_ui.messagebox.askyesno") as ask:
            self.review(path="")
            self.review(pid="bad")
        ask.assert_not_called()
        self.assertFalse(self.ctrl.events)

    def test_page_change_discards_pending_preview_without_confirming(self):
        self.app.active = "dashboard"
        with patch("aethertune.priority_ui.messagebox.askyesno") as ask:
            self.review()
        ask.assert_not_called()
        self.assertEqual([x[0] for x in self.ctrl.events], ["preview"])

    def test_uncertain_result_keeps_recovery_controls(self):
        self.ctrl.fail_change = True
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=True):
            self.review()
        self.assertIsNotNone(self.ctrl.pending)
        self.assertEqual(self.app.renders, ["power"])
        self.assertIsInstance(self.app.errors[0], PriorityUnconfirmed)

    def test_restore_and_forget_are_confirmed_separately(self):
        receipt = self.ctrl.pending = SimpleNamespace()
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=False):
            self.app._restore_game_priority(receipt)
            self.app._forget_game_priority(receipt)
        self.assertFalse(self.ctrl.events)
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=True):
            self.app._restore_game_priority(receipt)
            self.ctrl.pending = receipt
            self.app._forget_game_priority(receipt)
        self.assertEqual(self.ctrl.events, [("restore", receipt), ("forget", receipt, True)])

    def test_close_only_attempts_restore_of_own_receipt(self):
        self.assertTrue(self.app.priority_close())
        self.assertFalse(self.ctrl.events)
        self.app.jobs.add("game-priority")
        self.assertFalse(self.app.priority_close())
        self.app.jobs.clear()
        receipt = self.ctrl.pending = SimpleNamespace()
        self.assertTrue(self.app.priority_close())
        self.assertEqual(self.ctrl.events, [("restore", receipt)])

    def test_close_uncertain_restore_does_not_silently_exit(self):
        self.ctrl.pending = SimpleNamespace()
        self.ctrl.fail_restore = True
        with patch("aethertune.priority_ui.messagebox.askyesno", return_value=False) as ask:
            self.assertFalse(self.app.priority_close())
        self.assertIn("Restart the game", ask.call_args.args[1])
        self.assertIsNotNone(self.ctrl.pending)
