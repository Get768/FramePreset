"""Fixtures use PresentMon's documented standalone v1 CSV schema; no game/ETW needed."""
import math
import os
import tempfile
import unittest
from pathlib import Path, PureWindowsPath
from aethertune.telemetry import (PresentMonCapture, TelemetryError, analyze_csv,
                                  _Analysis, _arguments, _read_verified, _MAX_LINE, _windows_csv_path, _windows_local_syntax)

HEADER = 'Application,ProcessID,SwapChainAddress,Runtime,SyncInterval,PresentFlags,Dropped,TimeInSeconds,msInPresentAPI,msBetweenPresents,msUntilRenderComplete\n'


def row(t, ms, pid=42, chain='0x0000000000000010', name='Game.exe', latency=5):
    return f'{name},{pid},{chain},DXGI,0,0,0,{t},0.1,{ms},{latency}\n'


class TelemetryTests(unittest.TestCase):
    def analyze(self, lines, *, pid=None, enc='utf-8-sig', header=HEADER):
        with tempfile.TemporaryDirectory() as d:
            p = Path(d)/'сцена.csv'
            p.write_bytes((header+''.join(lines)).encode(enc))
            return analyze_csv(p, pid)

    def test_exact_metrics_and_slows(self):
        # 990×10 ms, 9×20 ms, 1×100 ms. Harmonic of FPS = reciprocal of mean duration.
        ms = [10.]*990 + [20.]*9 + [100.]
        got = self.analyze([row(i, x) for i,x in enumerate(ms)])
        self.assertEqual((got.pid,got.status,got.samples,got.swapchain),(42,'offline',1000,'0x10'))
        self.assertAlmostEqual(got.avg_fps, 1_000_000/10180)
        self.assertAlmostEqual(got.low_1, 10000/(9*20+100))
        self.assertEqual((got.low_01,got.frame_ms,got.render_latency_ms),(10,100,5))
        self.assertEqual(len(got.history_ms),120)

    def test_single_process_streams_not_blended(self):
        records = [row(i,10) for i in range(120)]+[row(i,100,chain='0x20') for i in range(119)]
        g=self.analyze(records); self.assertEqual((g.samples,g.avg_fps,g.swapchain),(120,100,'0x10'))
        self.assertEqual(g.low_1,100); self.assertIsNone(g.low_01)

    def test_multiple_pids_must_be_explicit(self):
        records = [row(0,10),row(0,20,pid=43)]
        with self.assertRaisesRegex(TelemetryError,'multiple PIDs'): self.analyze(records)
        self.assertEqual(self.analyze(records,pid=43).fps,50)
        with self.assertRaisesRegex(TelemetryError,'no valid frame intervals'): self.analyze(records,pid=44)

    def test_quoted_app_and_unicode(self):
        for enc in ['utf-16','utf-8-sig','utf-16-le']:
            g=self.analyze([row(0,16,name='"Игра, 2.exe"')],enc=enc)
            self.assertEqual(g.fps,62.5)

    def test_stale_and_reset(self):
        a=_Analysis(42); a.feed(HEADER,1);a.feed(row(10,10),2)
        self.assertEqual(a.summary(4.4).status,'live')
        old=a.summary(4.6); self.assertEqual(old.status,'stale');self.assertIsNone(old.fps)
        a.reset();self.assertEqual(a.summary(4.7).status,'waiting')
        a.feed(row(10,10),4.8);self.assertEqual(a.summary(4.8).samples,0)
        a.feed(row(11,10),4.9);self.assertEqual(a.summary(4.9).samples,1)

    def test_tail_bounds_and_no_premature_low(self):
        records=[row(i,4) for i in range(4100)]
        self.assertEqual(self.analyze(records).samples,4096)
        self.assertIsNone(self.analyze(records[:99]).low_1)
        self.assertIsNone(self.analyze(records[:999]).low_01)

    def test_parser_refuses_bad_layout_and_bad_measurements(self):
        for header in ['FPS,application\n',HEADER.rstrip()+',ProcessID\n']:
            with self.assertRaises(TelemetryError): self.analyze([],header=header)
        g=self.analyze([row(0,'NaN'),row(1,0),row(3,10,latency='NA'),row(2,999),row(3,999),row(4,'inf')]);
        self.assertEqual(g.samples,1); self.assertIsNone(g.render_latency_ms)
        with self.assertRaises(TelemetryError): self.analyze(['z'*(_MAX_LINE+1)])

    def test_pid_option_and_no_escalation_or_injection(self):
        argv=_arguments('/tmp/test',42,'FramePreset-xyz')
        self.assertEqual(argv[argv.index('--process_id')+1],'42')
        self.assertNotIn('--restart_as_admin',argv);self.assertNotIn('--stop_existing_session',argv)
        self.assertIn('--no_track_input',argv);self.assertIn('--v1_metrics',argv)
        self.assertIn('--terminate_after_timed',argv)
        for pid in (True,0,'-1','--process_name',2**32):
            with self.assertRaises(TelemetryError): _arguments('x',pid,'s')

    def test_automatic_capture_has_no_app_imposed_timer_and_keeps_pid_exit(self):
        manual=_arguments('PresentMon.exe',42,'FramePreset-test')
        auto=_arguments('PresentMon.exe',42,'FramePreset-test',continuous=True)
        self.assertEqual(auto,manual[:-3])
        self.assertEqual(manual[-3:],['--timed','1800','--terminate_after_timed'])
        self.assertIn('--terminate_on_proc_exit',auto)
        self.assertNotIn('--restart_as_admin',auto)
        self.assertNotIn('--stop_existing_session',auto)

    def test_wrong_executable_never_executes(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/'PresentMon-2.6.1-x64.exe';p.write_bytes(b'Not a release executable')
            with self.assertRaisesRegex(TelemetryError,'does not match'): _read_verified(p)

    def test_windows_csv_paths_preserve_regular_relative_parent_chain(self):
        cwd=PureWindowsPath(r'C:\actions\work\FramePreset')
        self.assertEqual(_windows_csv_path(PureWindowsPath('examples/synthetic-frames.csv'),cwd),
                         PureWindowsPath(r'C:\actions\work\FramePreset\examples\synthetic-frames.csv'))
        direct=PureWindowsPath(r'D:\資料\scene.csv')
        self.assertEqual(_windows_csv_path(direct,cwd),direct)

    def test_windows_csv_refuses_drive_relative_unc_devices_ads_and_ambiguous_names(self):
        cwd=PureWindowsPath(r'C:\actions\work\FramePreset')
        for raw in (r'Q:trace.csv',r'\trace.csv',r'\\example.invalid\share\trace.csv',
                    r'\\?\C:\trace.csv',r'\\.\COM1',r'D:\trace.csv:other',r'..\trace.csv',
                    r'D:\fixtures.\trace.csv',r'D:\con.csv',r'D:\com².csv',r'D:\fi*e.csv'):
            with self.subTest(path=raw),self.assertRaises(TelemetryError):
                _windows_csv_path(PureWindowsPath(raw),cwd)
        with self.assertRaises(TelemetryError): _windows_local_syntax(PureWindowsPath('trace.csv'))
        with self.assertRaises(TelemetryError):
            _windows_csv_path(PureWindowsPath('trace.csv'),PureWindowsPath(r'\\server\share\project'))

    def test_idle_lifecycle_and_platform_guard(self):
        c=PresentMonCapture(); self.assertEqual(c.snapshot().status,'idle');c.reset()
        c.stop(); self.assertEqual(c.snapshot().status,'stopped');self.assertIsNone(c.snapshot().fps)
        with self.assertRaises(TelemetryError): c.start('unused',42,confirmed=False)
        if os.name!='nt':
            with self.assertRaisesRegex(TelemetryError,'Windows'): c.start('/tmp/x.exe',42,confirmed=True)


if __name__=='__main__': unittest.main()
