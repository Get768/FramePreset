"""UAC dialog and state-machine tests: no system power change, even on Windows CI."""
from dataclasses import replace
from pathlib import Path, PureWindowsPath
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from aethertune.i18n import Translator
from aethertune.power import PowerSession
from aethertune import power_elevation as uac
from aethertune.workbench import WorkbenchPages

A="381b4222-f694-41f0-9685-ff5bb260df2e"
B="8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"
C="a1841308-3541-4fab-bc81-f71556f20b4a"
CUSTOM="abcdefab-1234-5678-abcd-efabcd123456"

class SafePowerTests(unittest.TestCase):
    def setUp(self):
        td=TemporaryDirectory()
        self.addCleanup(td.cleanup)
        self.root=Path(td.name)
        self.active=A
        self.plans={A:"Balanced",B:"High performance",C:"Power saver",CUSTOM:"Other"}
        self.commands=[]
        self.broker=[]
        self.power=PowerSession(self.root,self.standard,elevator=self.elevate)

    def standard(self, *args):
        self.commands.append(args)
        if args==("/getactivescheme",):
            return self.active
        if args==("/list",):
            return "\n".join(f"GUID: {key} ({label})" for key,label in self.plans.items())
        if len(args)==2 and args[0]=="/setactive":
            self.active=args[1]
            return ""
        raise AssertionError(args)

    def elevate(self, scheme):
        self.assertIn(scheme, uac.STANDARD_SCHEMES)
        self.assertTrue(self.power.pending()["elevation_pending"])
        self.broker.append(scheme)
        self.active=scheme

    def test_preview_read_only_and_exact_activate_restore(self):
        preview=self.power.preview_elevated_change(B)
        self.assertEqual((preview.source,preview.target), (A,B))
        self.assertEqual((preview.source_label,preview.target_label),("Balanced","High performance"))
        self.assertFalse(self.power.journal.exists())
        self.assertEqual(self.broker,[])
        for approval in (False,1,"yes",None):
            with self.assertRaises(ValueError):
                self.power.apply_elevated(preview,confirmed=approval)
        self.assertEqual(self.broker,[])
        self.assertEqual(self.active,A)
        self.assertTrue(self.power.apply_elevated(preview,confirmed=True))
        self.assertEqual(self.active,B)
        self.assertEqual(self.broker,[B])
        self.assertEqual(self.power.pending()["before"],A)
        self.assertNotIn("elevation_pending",self.power.pending())
        restored=self.power.preview_elevated_restore()
        self.assertEqual((restored.source,restored.target),(B,A))
        self.assertTrue(self.power.apply_elevated(restored,confirmed=True))
        self.assertEqual(self.broker,[B,A])
        self.assertEqual(self.active,A)
        self.assertIsNone(self.power.pending())
        self.assertFalse(any(args[0]=="/setactive" for args in self.commands))

    def test_invalid_guid_parameters_and_custom_active_plan_never_elevate(self):
        for value in (CUSTOM,B.upper(),"/list",B+" /delete "+A,Path("powercfg.exe"),None,42):
            with self.assertRaises(ValueError):
                uac.scheme_parameters(value)
            with self.assertRaises(ValueError):
                self.power.preview_elevated_change(value)
        self.active=CUSTOM
        with self.assertRaises(ValueError):
            self.power.preview_elevated_change(A)
        self.assertFalse(self.power.journal.exists())
        self.assertEqual(self.broker,[])

    def test_preview_rechecks_current_installed_labels_and_exact_journal(self):
        p=self.power.preview_elevated_change(B)
        for test in (replace(p,target_label="spoof"),
                     replace(p,source=C),
                     replace(p,source_label="spoof")):
            with self.assertRaises(RuntimeError):
                self.power.apply_elevated(test,confirmed=True)
        self.active=C
        with self.assertRaises(RuntimeError):
            self.power.apply_elevated(p,confirmed=True)
        self.active=A
        del self.plans[B]
        with self.assertRaises(ValueError):
            self.power.apply_elevated(p,confirmed=True)
        self.assertFalse(self.power.journal.exists())
        self.assertEqual(self.broker,[])

    def test_cancellation_keeps_activation_and_restore_bytes_unchanged(self):
        p=self.power.preview_elevated_change(B)
        with patch.object(self.power,"_elevator",side_effect=uac.ElevationNotStarted(uac.CANCELED)):
            with self.assertRaisesRegex(uac.ElevationNotStarted,"canceled"):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,A)
        self.assertIsNone(self.power.pending())
        self.power.apply_elevated(p,confirmed=True)
        p=self.power.preview_elevated_restore()
        original=self.power.journal.read_bytes()
        with patch.object(self.power,"_elevator",side_effect=uac.ElevationNotStarted(uac.CANCELED)):
            with self.assertRaisesRegex(uac.ElevationNotStarted,"canceled"):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,B)
        self.assertEqual(self.power.journal.read_bytes(),original)

    def test_uncertain_helper_keeps_journal_even_if_read_back_looks_old(self):
        p=self.power.preview_elevated_change(B)
        with patch.object(self.power,"_elevator",side_effect=uac.ElevationUncertain(uac.UNCONFIRMED)):
            with self.assertRaises(uac.ElevationUncertain):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,A)
        self.assertTrue(self.power.pending()["elevation_pending"])
        # Fresh instance cannot discard via normal/elevated rollback when helper might still run.
        fresh=PowerSession(self.root,self.standard,elevator=Mock())
        with self.assertRaises(uac.ElevationUncertain): fresh.restore()
        with self.assertRaises(uac.ElevationUncertain): fresh.preview_elevated_restore()
        self.assertFalse(any(args[0]=="/setactive" for args in self.commands))
        self.active=B
        self.assertTrue(fresh.pending()["elevation_pending"])
        self.assertEqual(fresh.pending()["before"],A)

    def test_zero_exit_with_no_effect_not_reported_as_success(self):
        p=self.power.preview_elevated_change(B)
        with patch.object(self.power,"_elevator"):
            with self.assertRaisesRegex(RuntimeError,"did not confirm"):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,A)
        self.assertFalse(self.power.journal.exists())

    def test_readback_exception_and_external_conflict_are_safe(self):
        p=self.power.preview_elevated_change(B)
        before=self.power.active
        calls=0
        def read():
            nonlocal calls
            calls+=1
            if calls>=2: raise OSError("test read-back failed")
            return before()
        with patch.object(self.power,"active",side_effect=read):
            with self.assertRaises(uac.ElevationUncertain):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,B)
        self.assertTrue(self.power.pending()["elevation_pending"])

    def test_known_bad_exit_reports_error_but_safely_retains_actual_change(self):
        p=self.power.preview_elevated_change(B)
        def fail_after_write(key):
            self.elevate(key)
            raise uac.ElevationExited("returned 1")
        with patch.object(self.power,"_elevator",side_effect=fail_after_write):
            with self.assertRaises(uac.ElevationExited):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,B)
        self.assertNotIn("elevation_pending",self.power.pending())
        self.active=C
        with self.assertRaisesRegex(RuntimeError,"Another app changed"):
            self.power.preview_elevated_restore()
        self.assertEqual(self.active,C)

    def test_cannot_restore_named_preview_if_its_journal_has_changed(self):
        p=self.power.preview_elevated_change(B)
        self.power.apply_elevated(p,confirmed=True)
        restore=self.power.preview_elevated_restore()
        self.active=A
        self.power.restore()
        self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,B)
        with self.assertRaises(RuntimeError):
            self.power.apply_elevated(restore,confirmed=True)
        self.assertEqual(self.broker,[B,B])

    def test_detected_concurrent_journal_write_prevents_any_start(self):
        p=self.power.preview_elevated_change(B)
        foreign={"before":C,"after":B,"id":"e"*32}
        import json
        old=self.power.plans
        def plans():
            self.power.journal.write_text(json.dumps(foreign),encoding="utf-8")
            return old()
        with patch.object(self.power,"plans",side_effect=plans):
            with self.assertRaises(RuntimeError):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.power.pending(),foreign)
        self.assertEqual(self.active,A)
        self.assertEqual(self.broker,[])

    def test_failed_journal_write_prevents_any_start(self):
        p=self.power.preview_elevated_change(B)
        with patch("aethertune.power.atomic_json",side_effect=OSError("test: no writes")):
            with self.assertRaises(OSError):
                self.power.apply_elevated(p,confirmed=True)
        self.assertEqual(self.active,A)
        self.assertEqual(self.broker,[])

    def test_ui_consent_contains_full_guids_for_both_actions(self):
        class UI(WorkbenchPages):
            def __init__(self,power):
                self.power=power; self.root=object(); self.jobs=set()
                self.closing=False; self.tr=Translator("en-US")
                self.trace=[]
            def job(self,key,fn,done):
                self.trace.append(key);done(fn())
            def notice(self, s): self.trace.append(str(s))
            def rerender(self,s): pass
            def error(self,e): raise e
        ui=UI(self.power)
        with patch("aethertune.workbench.messagebox.askyesno",return_value=False) as confirm:
            ui._request_power_elevation("change",B)
        self.assertEqual(self.active,A)
        self.assertNotIn("power-elevation",ui.trace)
        self.assertTrue(all(v in confirm.call_args.args[1] for v in (A,B,"Balanced","High performance")))
        with patch("aethertune.workbench.messagebox.askyesno",return_value=True):
            ui._request_power_elevation("change",B)
        self.assertEqual(self.active,B)
        with patch("aethertune.workbench.messagebox.askyesno",return_value=True) as confirm:
            ui._request_power_elevation("restore")
        self.assertEqual(self.active,A)
        prompt=confirm.call_args.args[1]
        self.assertLess(prompt.index(B),prompt.index(A))


class MockBrokerTests(unittest.TestCase):
    def mock_bridge(self,*,launch=True,wait=0,handle=123,exit_code=0,last_error=0):
        captured={}
        def execute(ptr):
            i=ptr._obj
            captured.update(verb=i.lpVerb,file=i.lpFile,args=i.lpParameters,cwd=i.lpDirectory)
            i.hProcess=handle
            return launch
        def code(h,ptr):
            ptr._obj.value=exit_code
            return True
        shell=SimpleNamespace(ShellExecuteExW=Mock(side_effect=execute))
        kernel=SimpleNamespace(WaitForSingleObject=Mock(return_value=wait),
                               GetExitCodeProcess=Mock(side_effect=code),
                               CloseHandle=Mock())
        ole=SimpleNamespace(CoInitializeEx=Mock(return_value=0),CoUninitialize=Mock())
        dll={"kernel32":kernel,"shell32":shell,"ole32":ole}
        return captured, kernel, ole, (
            patch("aethertune.power_elevation.system_directory",return_value=PureWindowsPath(r"C:\Windows\System32")),
            patch("aethertune.power_elevation._system_dll",side_effect=dll.__getitem__),
            patch.object(uac.ctypes,"set_last_error",create=True),
            patch.object(uac.ctypes,"get_last_error",return_value=last_error,create=True),
        )

    def test_system_directory_comes_from_windows_api(self):
        def supplied(buf, n):
            effective=r"D:\Windows\System32"
            buf.value=effective
            return len(effective)
        get=Mock(side_effect=supplied)
        with patch.object(uac,"os",SimpleNamespace(name="nt")), \
             patch.object(uac,"_system_dll",return_value=SimpleNamespace(GetSystemDirectoryW=get)):
            self.assertEqual(uac.system_directory(),PureWindowsPath(r"D:\Windows\System32"))
        get.assert_called_once()

    def test_only_exact_builtin_executable_verb_command_and_working_dir(self):
        import contextlib
        observed,kernel,ole,mocks=self.mock_bridge()
        with contextlib.ExitStack() as stack:
            for m in mocks: stack.enter_context(m)
            uac.elevate_standard_scheme(B)
        self.assertEqual(observed,dict(verb="runas",file=r"C:\Windows\System32\powercfg.exe",
                                      args="/setactive "+B,cwd=r"C:\Windows\System32"))
        kernel.WaitForSingleObject.assert_called_once_with(123,20000)
        kernel.CloseHandle.assert_called_once_with(123)
        ole.CoUninitialize.assert_called_once()

    def test_broker_cancellation_timeout_no_handle_and_nonzero_exit(self):
        import contextlib
        for kwargs,error in (
            (dict(launch=False,handle=0,last_error=1223),uac.ElevationNotStarted),
            (dict(launch=False,handle=0,last_error=5),uac.ElevationUncertain),
            (dict(wait=258),uac.ElevationUncertain),
            (dict(handle=0),uac.ElevationUncertain),
            (dict(exit_code=3),uac.ElevationExited),
        ):
            with self.subTest(kwargs=kwargs):
                _,kernel,ole,mocks=self.mock_bridge(**kwargs)
                with contextlib.ExitStack() as stack:
                    for m in mocks: stack.enter_context(m)
                    with self.assertRaises(error): uac.elevate_standard_scheme(B)
                if kwargs.get("handle",123):
                    kernel.CloseHandle.assert_called_once_with(123)
                else:
                    kernel.CloseHandle.assert_not_called()
                ole.CoUninitialize.assert_called_once()
