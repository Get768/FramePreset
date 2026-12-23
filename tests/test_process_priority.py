"""Portable subsystem tests. Win32 APIs are never invoked by these fixtures."""
from contextlib import contextmanager
from dataclasses import replace
import os
from pathlib import Path
import tempfile
import unittest

from aethertune import games
from aethertune import process_priority as pp


class FakeProcesses:
    def __init__(self, path, pid):
        self.target = pp._Identity(pid, 123456, path, pp._Owner(b"fixture-user", 7), False, False)
        self.user = self.target.owner
        self.priority = pp.NORMAL
        self.active = set()
        self.events = []
        self.after = None
        self.denied = False
        self.gone = False
        self.read_error = False

    @contextmanager
    def open(self, pid, *, write=False):
        if self.denied:
            raise pp.PriorityError("Access denied")
        handle = object()
        self.active.add(handle)
        self.events.append(("open", pid, write, handle))
        try:
            self.alive(handle)
            yield handle
        finally:
            self.active.remove(handle)
            self.events.append(("close", handle))

    def alive(self, handle):
        assert handle in self.active
        if self.gone:
            raise pp._Gone("Process exited")

    def caller(self):
        return self.user

    def identity(self, handle):
        assert handle in self.active
        self.events.append(("verify", handle))
        return self.target

    def get(self, handle):
        assert handle in self.active
        if self.read_error:
            raise pp.PriorityError("Read-back failed")
        self.events.append(("get", self.priority, handle))
        return self.priority

    def change(self, handle, value):
        assert handle in self.active
        assert self.events and any(e[0] == "open" and e[2] is True and e[3] is handle for e in self.events)
        self.events.append(("set", value, handle))
        self.priority = value
        if self.after:
            self.after(self)


class PriorityTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        temp = Path(self.tmp.name).resolve()
        self.root = temp / "steamapps" / "common" / "Hollow Knight"
        self.root.mkdir(parents=True)
        self.exe = self.root / "hollow_knight.exe"
        self.exe.write_bytes(b"synthetic test marker")
        (self.root / "UnityPlayer.dll").write_bytes(b"synthetic test marker")
        self.manifest = self.root.parent.parent / "appmanifest_367520.acf"
        self.manifest.write_text('"AppState" {\n "appid" "367520"\n "installdir" "Hollow Knight"\n "StateFlags" "4"\n}', encoding="utf-8")
        self.game = games.Game("Untrusted display name", self.root, "Steam", "Unity", "high", False, "steam:367520")
        self.pid = 9011 if os.getpid() != 9011 else 9012
        self.api = FakeProcesses(self.exe, self.pid)
        self.now = 12.0
        self.ctrl = pp.GamePriority(_api=self.api, _clock=lambda: self.now)
        self.addCleanup(self.tmp.cleanup)

    def preview(self):
        return self.ctrl.preview(self.game, self.exe, self.pid)

    def changes(self):
        return [v for k, *v in self.api.events if k == "set"]

    def test_exact_consent_and_same_handle_verify_apply_restore(self):
        p = self.preview()
        self.assertEqual((p.name, p.path, p.pid, p.before, p.after),
                         ("Hollow Knight", self.exe, self.pid, pp.NORMAL, pp.ABOVE_NORMAL))
        self.assertEqual(self.changes(), [])
        self.assertFalse(self.api.events[0][2], "preview must open without write rights")
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=1)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(replace(p), confirmed=True)
        r = self.ctrl.apply(p, confirmed=True)
        self.assertIs(self.ctrl.pending, r)
        self.assertEqual(self.api.priority, pp.ABOVE_NORMAL)
        self.assertTrue(self.ctrl.restore(r))
        self.assertIsNone(self.ctrl.pending)
        self.assertEqual([x[0] for x in self.changes()], [pp.ABOVE_NORMAL, pp.NORMAL])
        for _, _, handle in [e for e in self.api.events if e[0] == "set"]:
            self.assertIn(("verify", handle), self.api.events)
            self.assertIn(("close", handle), self.api.events)

    def test_expired_preview(self):
        p = self.preview()
        self.now += 60
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertEqual(self.changes(), [])

    def test_reused_pid_after_consent_does_not_write(self):
        p = self.preview()
        self.api.target = replace(self.api.target, created=999999)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertEqual(self.changes(), [])

    def test_outside_priority_changes_block_write(self):
        p = self.preview()
        self.api.priority = 128
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertEqual(self.changes(), [])

    def test_wrong_owner_session_protection_and_unknown_identity(self):
        variants = [
            {"owner": pp._Owner(b"other-user", 7)},
            {"owner": pp._Owner(b"fixture-user", 8)},
            {"owner": pp._Owner(b"fixture-user", 7, elevated=True)},
            {"owner": pp._Owner(b"fixture-user", 7, app_container=True)},
            {"critical": True},
            {"protected": True},
            {"created": 0},
            {"pid": self.pid + 1},
            {"exe": self.exe.parent / "another.exe"},
        ]
        original = self.api.target
        for fields in variants:
            with self.subTest(fields=fields):
                self.api.target = replace(original, **fields)
                with self.assertRaises(pp.PriorityError):
                    self.preview()
        self.assertEqual(self.changes(), [])

    def test_elevated_caller_and_session_zero_block_writes(self):
        orig = self.api.target.owner
        for owner in (replace(orig, elevated=True), replace(orig, session=0), replace(orig, sid=b"")):
            with self.subTest(owner=owner):
                self.api.user = owner
                self.api.target = replace(self.api.target, owner=owner)
                with self.assertRaises(pp.PriorityError):
                    self.preview()
        self.assertEqual(self.changes(), [])

    def test_unknown_title_edition_launcher_and_pid_rejected_before_handle(self):
        for rec in (replace(self.game, game_id="steam:1234"), replace(self.game, launcher="Manual"),
                    replace(self.game, protected=True), replace(self.game, protected=None)):
            with self.subTest(rec=rec):
                with self.assertRaises(pp.PriorityError):
                    self.ctrl.preview(rec, self.exe, self.pid)
        for bad in (False, 0, "441", os.getpid()):
            with self.subTest(pid=bad):
                with self.assertRaises(pp.PriorityError):
                    self.ctrl.preview(self.game, self.exe, bad)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.preview(self.game, self.root / "Different.exe", self.pid)
        self.assertFalse(self.api.events)

    def test_wrong_or_incomplete_manifest_blocked(self):
        for bad in ("appid", "installdir", "StateFlags"):
            orig = self.manifest.read_text()
            self.manifest.write_text(orig.replace(bad, "absent"))
            with self.subTest(bad=bad), self.assertRaises(pp.PriorityError):
                self.preview()
            self.manifest.write_text(orig)
        self.assertFalse(self.api.events)

    def test_explicit_anti_cheat_marker_blocks_even_if_old_game_row_was_unmarked(self):
        probe = self.root / "hollow_knight_Data" / "Plugins"
        probe.mkdir(parents=True)
        (probe / "EasyAntiCheat").mkdir()
        with self.assertRaises(pp.PriorityError):
            self.preview()
        self.assertFalse(self.api.events)

    def test_changed_install_after_preview_blocks_write(self):
        p = self.preview()
        self.exe.write_bytes(b"new test marker")
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertEqual(self.changes(), [])

    def test_linked_executable_rejected(self):
        try:
            os.link(self.exe, self.root / "alias.exe")
        except OSError:
            self.skipTest("hard links unavailable in test filesystem")
        with self.assertRaises(pp.PriorityError):
            self.preview()
        self.assertFalse(self.api.events)

    def test_denied_never_escalates_or_creates_ownership(self):
        p = self.preview()
        self.api.denied = True
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertEqual(self.changes(), [])
        self.assertIsNone(self.ctrl.pending)

    def test_failed_write_does_not_own_an_external_transition(self):
        p = self.preview()
        def fail(handle, value):
            self.api.priority = pp.ABOVE_NORMAL  # A separate actor, not our write.
            raise pp.PriorityError("SetPriorityClass refused access")
        self.api.change = fail
        with self.assertRaises(pp.PriorityError):
            self.ctrl.apply(p, confirmed=True)
        self.assertIsNone(self.ctrl.pending)

    def test_readback_unavailable_after_acknowledged_apply_retains_receipt(self):
        p = self.preview()
        self.api.after = lambda me: setattr(me, "read_error", True)
        with self.assertRaises(pp.PriorityUnconfirmed):
            self.ctrl.apply(p, confirmed=True)
        receipt = self.ctrl.pending
        self.assertIsInstance(receipt, pp.PriorityReceipt)
        self.api.after = None
        self.api.read_error = False
        self.assertTrue(self.ctrl.restore(receipt))

    def test_other_priority_after_acknowledged_apply_ends_ownership(self):
        p = self.preview()
        self.api.after = lambda me: setattr(me, "priority", 128)
        with self.assertRaises(pp.PriorityUnconfirmed):
            self.ctrl.apply(p, confirmed=True)
        self.assertIsNone(self.ctrl.pending)

    def test_restore_refuses_pid_reuse_foreign_change_forged_receipt(self):
        p = self.preview()
        r = self.ctrl.apply(p, confirmed=True)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.restore(replace(r))
        original = self.api.target
        self.api.target = replace(original, created=888)
        with self.assertRaises(pp.PriorityError):
            self.ctrl.restore(r)
        self.api.target = original
        self.api.priority = 128
        with self.assertRaises(pp.PriorityError):
            self.ctrl.restore(r)
        self.assertEqual([x[0] for x in self.changes()], [pp.ABOVE_NORMAL])
        with self.assertRaises(pp.PriorityError):
            self.ctrl.forget(r)
        self.ctrl.forget(r, confirmed=True)
        self.assertEqual(self.api.priority, 128)
        self.assertIsNone(self.ctrl.pending)

    def test_restore_exited_game_is_noop(self):
        p = self.preview()
        r = self.ctrl.apply(p, confirmed=True)
        self.api.gone = True
        self.assertFalse(self.ctrl.restore(r))
        self.assertIsNone(self.ctrl.pending)
        self.assertEqual([x[0] for x in self.changes()], [pp.ABOVE_NORMAL])

    def test_already_normal_restore_is_noop(self):
        p = self.preview()
        r = self.ctrl.apply(p, confirmed=True)
        self.api.priority = pp.NORMAL
        self.assertTrue(self.ctrl.restore(r))
        self.assertEqual([x[0] for x in self.changes()], [pp.ABOVE_NORMAL])
