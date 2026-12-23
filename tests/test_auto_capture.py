"""Auto HUD targeting exercises ownership and retargeting without launching an EXE."""
import os
from pathlib import Path
import threading
import time
import unittest
from unittest.mock import Mock, patch

from aethertune.auto_capture import AutoCapture, ForegroundTarget, _Focus, _provider_paths, _read_target
from aethertune.telemetry import Snapshot, TelemetryError


def target(pid, creation, name=None):
    n=name or f'App{pid}.exe'
    return ForegroundTarget(pid,n,n,creation)


class FakeCapture:
    def __init__(self):
        self.calls=[]
        self.current=Snapshot('idle','')
        self.block_stop=None
        self.fail=False

    def start(self,path,pid,*,confirmed=False,continuous=False):
        self.calls.append(('start',str(path),pid,confirmed,continuous))
        if self.fail:
            raise TelemetryError('Test provider refused')
        self.current=Snapshot('live','',pid=pid,fps=float(len(self.calls)+120))

    def stop(self):
        self.calls.append(('stop',))
        if self.block_stop:
            self.block_stop.wait(2)
        self.current=Snapshot('stopped','')

    def reset(self):
        self.calls.append(('reset',))
        self.current=Snapshot('waiting','',pid=self.current.pid)

    def snapshot(self):
        return self.current


class ForegroundApiTests(unittest.TestCase):
    def fake(self, *, exe='Unknown sample.exe', pid=37):
        api=Mock();api.foreground.return_value=7;api.shell.return_value=8;api.desktop.return_value=9
        api.visible.return_value=True;api.minimized.return_value=False;api.owner.return_value=pid
        api.kind.return_value='active-app';api.image_identity.return_value=(143138475,exe)
        return api

    def test_any_ordinary_app_even_without_profile(self):
        api=self.fake()
        found=_read_target(api,111)
        self.assertEqual(found,ForegroundTarget(37,'Unknown sample.exe','Unknown sample.exe',143138475,7))
        self.assertFalse('title' in [name for name,_,_ in api.method_calls])
        pid_only=self.fake(exe=None)
        fallback=_read_target(pid_only,111)
        self.assertEqual((fallback.title,fallback.hwnd),('PID 37',7))

    def test_ignore_own_process_shell_desktop_minimized_and_menu(self):
        cases=(('owner',111),('foreground',8),('foreground',9),('foreground',None),
               ('minimized',True),('visible',False),('kind','shell_traywnd'),('kind','#32768'))
        for name,val in cases:
            with self.subTest(name=name,val=val):
                api=self.fake();getattr(api,name).return_value=val
                self.assertIsNone(_read_target(api,111));api.image_identity.assert_not_called()
        self.assertIsNone(_read_target(self.fake(exe='StartMenuExperienceHost.exe'),111))
        self.assertIsNotNone(_read_target(self.fake(exe='explorer.exe'),111))

    def test_access_denied_and_focus_race_do_not_guess(self):
        api=self.fake();api.image_identity.return_value=None
        self.assertIsNone(_read_target(api,111))
        api=self.fake();api.foreground.side_effect=[7,91]
        self.assertIsNone(_read_target(api,111))
        api=self.fake();api.owner.side_effect=[37,90]
        self.assertIsNone(_read_target(api,111))

    def test_discovery_only_explicit_path_or_fixed_local_assets(self):
        app=Path('/app')
        self.assertEqual(_provider_paths('/other/PresentMon.exe',app),(Path('/other/PresentMon.exe'),))
        auto=_provider_paths(None,app)
        self.assertEqual(len(auto),3)
        self.assertTrue(all(x.parent==app/'assets' for x in auto))
        self.assertIn(app/'assets'/'PresentMon.exe',auto)

    def test_focus_requires_multiple_samples_and_creation_identity(self):
        f=_Focus();a=target(40,1);a2=target(40,2)
        self.assertFalse(f.see(a,0));self.assertFalse(f.see(a,.30));self.assertTrue(f.see(a,.66))
        self.assertFalse(f.see(a2,.67));self.assertFalse(f.see(a2,1.14));self.assertTrue(f.see(a2,1.33))
        self.assertFalse(f.see(None,1.34));self.assertFalse(f.see(a2,1.35))


class AutoTests(unittest.TestCase):
    def setUp(self):
        self.settle=patch('aethertune.auto_capture._SETTLE',.04)
        self.grace=patch('aethertune.auto_capture._ABSENCE_GRACE',.12)
        self.settle.start();self.grace.start()
        self.now=target(10,100)
        self.cap=FakeCapture()
        self.find=Mock(return_value=Path('fixture-presentmon.exe'))
        self.auto=AutoCapture(self.cap,target_source=lambda:self.now, finder=self.find,poll_interval=.01)

    def tearDown(self):
        if self.cap.block_stop:
            self.cap.block_stop.set()
        self.auto.stop(wait=True)
        self.settle.stop();self.grace.stop()

    def wait(self, fn):
        deadline=time.monotonic()+2
        while time.monotonic()<deadline:
            if fn():return
            time.sleep(.005)
        self.fail('condition not reached in two seconds')

    def test_one_click_follows_unknown_ordinary_pids_without_mixing(self):
        self.assertTrue(self.auto.start());self.assertTrue(self.auto.start())
        self.wait(lambda:self.auto.snapshot().status=='live')
        first=self.auto.snapshot();self.assertEqual(first.pid,10)
        self.assertEqual(self.auto.target.title,'App10.exe')
        self.cap.block_stop=threading.Event()
        self.now=target(20,200,'Unlisted app.exe')
        self.wait(lambda:self.auto.snapshot().fps is None)
        self.wait(lambda:('stop',) in self.cap.calls)
        self.assertIsNone(self.auto.snapshot().fps)
        self.cap.block_stop.set()
        self.wait(lambda:self.auto.snapshot().status=='live')
        later,label=self.auto.view();self.assertEqual(later.pid,20);self.assertNotEqual(first.fps,later.fps)
        self.assertEqual(label.identity,(20,200));self.assertEqual(label.title,'Unlisted app.exe')
        starts=[x for x in self.cap.calls if x[0]=='start']
        self.assertEqual(starts,[('start','fixture-presentmon.exe',10,True,True),('start','fixture-presentmon.exe',20,True,True)])

    def test_shell_grace_and_same_pid_reuse(self):
        self.auto.start();self.wait(lambda:self.auto.snapshot().status=='live')
        self.now=None
        self.wait(lambda:self.auto.snapshot().fps is None)
        self.assertNotIn(('stop',),self.cap.calls)
        self.now=target(10,100,'Changed local name.exe')
        self.wait(lambda:self.auto.snapshot().status=='live')
        self.assertEqual(len(self.cap.calls),1)
        self.now=target(10,101)
        self.wait(lambda:self.auto.snapshot().fps is None)
        self.wait(lambda:self.auto.target is not None and self.auto.target.created==101 and self.auto.snapshot().status=='live')
        self.assertEqual([x[0] for x in self.cap.calls],['start','stop','start'])
        self.now=None; self.wait(lambda:self.cap.calls[-1]==('stop',));self.assertIsNone(self.auto.snapshot().fps)

    def test_focus_changes_again_mid_teardown_so_stale_candidate_is_never_launched(self):
        self.auto.start(); self.wait(lambda:self.auto.snapshot().status=='live')
        self.cap.block_stop=threading.Event()
        self.now=target(20,200)
        self.wait(lambda:self.cap.calls[-1]==('stop',))
        self.now=target(30,300)
        self.cap.block_stop.set()
        self.wait(lambda:self.auto.snapshot().status=='live')
        self.assertEqual(self.auto.snapshot().pid,30)
        self.assertEqual([x[2] for x in self.cap.calls if x[0]=='start'],[10,30])

    def test_mismatched_pid_in_collector_is_fenced(self):
        self.auto.start(); self.wait(lambda:self.auto.snapshot().status=='live')
        self.cap.current=Snapshot('live','fake stale',pid=999,fps=222.)
        next_result,label=self.auto.view()
        self.assertEqual(label.identity,(10,100))
        self.assertEqual(next_result.status,'waiting')
        self.assertEqual(next_result.pid,10)
        self.assertIsNone(next_result.fps)

    def test_failed_provider_no_restart_storm_and_next_app_retried(self):
        self.cap.fail=True
        self.auto.start(); self.wait(lambda:self.auto.snapshot().status=='error')
        time.sleep(.15)
        self.assertEqual(len(self.cap.calls),1)
        self.cap.fail=False
        self.now=target(29,102)
        self.wait(lambda:self.auto.snapshot().status=='live')
        self.assertEqual(self.auto.snapshot().pid,29)

    def test_metrics_immediately_blank_even_while_owned_teardown_runs(self):
        self.auto.start();self.wait(lambda:self.auto.snapshot().status=='live')
        self.auto.reset();self.wait(lambda:self.auto.snapshot().status=='waiting')
        self.assertIn(('reset',),self.cap.calls)
        self.cap.block_stop=threading.Event()
        self.assertFalse(self.auto.stop(wait=False));self.assertIsNone(self.auto.snapshot().fps)
        self.assertEqual(self.auto.snapshot().status,'stopped');self.assertIsNone(self.auto.target)
        self.assertFalse(self.auto.start())
        self.cap.block_stop.set();self.assertTrue(self.auto.stop(wait=True))

    def test_absence_or_qa_without_provider_keeps_system_metrics_available(self):
        for disallow in (False,True):
            with self.subTest(disallow=disallow):
                find=Mock(return_value=None)
                auto=AutoCapture(self.cap, finder=find,target_source=lambda:self.now,
                                 allow_provider=not disallow,poll_interval=.01)
                try:
                    auto.start();self.wait(lambda:auto.target is not None)
                    self.assertEqual(auto.snapshot().status,'error')
                    self.assertIsNone(auto.snapshot().fps)
                    self.assertFalse(self.cap.calls)
                    self.assertEqual(find.call_count,0 if disallow else 1)
                finally:auto.stop(wait=True)


@unittest.skipUnless(os.name=='nt','Win32 metadata adapter requires Windows')
class NativeForegroundMetadataTests(unittest.TestCase):
    def test_native_reads_only_owned_process_creation_and_basename(self):
        from aethertune.auto_capture import _ForegroundApi
        api=_ForegroundApi()
        created,exe=api.image_identity(os.getpid())
        self.assertGreater(created,0)
        self.assertTrue(exe is None or exe.lower().endswith('.exe'))
        self.assertEqual(api.image_identity(os.getpid()),(created,exe))
