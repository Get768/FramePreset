"""Portable HUD behavior plus explicitly opted-in, read-only Windows hit testing."""
import ctypes
from ctypes import wintypes
import math
import os
import tkinter as tk
import unittest
from unittest.mock import Mock, patch

from aethertune.i18n import Translator
from aethertune.overlay import (
    Overlay, _chart_series, _desired_style, _panel_rect, _panel_size, _signal, _stat,
    _WindowsHud, GWL_EXSTYLE, GWL_STYLE, WS_CHILD, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
)
from aethertune.state import BASE_SETTINGS
from aethertune.telemetry import Snapshot


SAMPLE = Snapshot('live', '', 42, '0x10', 100, 103.2, 94.1, 44., None,
                  11.6, None, (9.5, 10.1, 58., 11.6))


class OverlayTests(unittest.TestCase):
    def test_styles_preserve_unrelated_bits_and_remove_taskbar_appwindow(self):
        previous = WS_EX_APPWINDOW | 0x10000
        desired = _desired_style(previous)
        self.assertEqual(desired, 0x10000 | WS_EX_TRANSPARENT | WS_EX_LAYERED |
                         WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW)
        self.assertEqual(_desired_style(desired), desired)

    def test_native_move_and_frame_refresh_never_request_activation(self):
        shim = _WindowsHud.__new__(_WindowsHud)
        shim.set_pos = Mock(return_value=1)
        shim.position(123, (31, 11, 212, 89), style_changed=True)
        shim.set_pos.assert_called_with(123, HWND_TOPMOST, 31, 11, 212, 89, SWP_NOACTIVATE|SWP_FRAMECHANGED)
        shim.position(123)
        shim.set_pos.assert_called_with(123, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOSIZE)

    def test_refuse_main_window_and_unwrapped_child(self):
        shim = _WindowsHud.__new__(_WindowsHud)
        widget = Mock()
        widget.winfo_id.return_value = 123
        widget.master.winfo_id.return_value = 456
        shim.get_ancestor = Mock(side_effect=[456,456,456,456])
        shim.get_style = Mock(return_value=0)
        self.assertIsNone(shim.decoration(widget, require_outer=False))
        with self.assertRaises(OSError): shim.decoration(widget)
        shim.get_ancestor = Mock(side_effect=[123,456,123,456])
        shim.get_style = Mock(return_value=WS_CHILD)
        self.assertIsNone(shim.decoration(widget, require_outer=False))
        with self.assertRaises(OSError): shim.decoration(widget)

    def test_verify_native_styles_or_refuse(self):
        shim = _WindowsHud.__new__(_WindowsHud)
        style = _desired_style(0)
        shim.get_style = Mock(side_effect=[style, style | WS_EX_TOPMOST])
        shim.set_style = Mock()
        shim.position = Mock()
        shim.configure(123, (10, 10, 80, 60))
        shim.position.assert_called_once_with(123, (10, 10, 80, 60), style_changed=False)
        shim.set_style.assert_not_called()
        self.assertEqual([x.args[1] for x in shim.get_style.call_args_list], [GWL_EXSTYLE]*2)
        shim.get_style = Mock(side_effect=[style, style])
        with self.assertRaisesRegex(OSError,'click-through style'):
            shim.configure(123)

    def test_primary_work_rectangle_respects_taskbar_and_high_dpi(self):
        self.assertEqual(_panel_size('fps',15,1),(186,72))
        self.assertEqual(_panel_size('fps',15,2),(372,144))
        work = (0, 47, 1920, 1050)
        self.assertEqual(_panel_rect(work,(318,106),'top-left',20),(20,67,318,106))
        self.assertEqual(_panel_rect(work,(318,106),'bottom-right',20),(1582,924,318,106))
        self.assertEqual(_panel_rect((-8,-2,62,58),(400,200),'bottom-right',99),(-8,-2,70,60))
        self.assertNotEqual(_panel_size('fps',15,1),_panel_size('line',15,1))
        self.assertGreater(_panel_size('graph',15,1)[1],_panel_size('line',15,1)[1])

    def test_follow_window_moves_between_monitors_without_jumping_to_shell(self):
        hud=Overlay(Mock(),dict(BASE_SETTINGS)); hud.window=Mock()
        hud._api=Mock(); hud.reposition=Mock()
        first=(0,30,1920,1080)
        second=(-1600,20,0,1000)
        hud._api.work_area.side_effect=[first,first,second,None]
        hud.follow_window(100)
        hud.follow_window(100)
        hud.follow_window(100)  # App was moved without changing its HWND.
        hud.follow_window(0)    # Own window, shell, or no ordinary foreground.
        hud.follow_window(100)  # App disappeared before native geometry query.
        self.assertEqual(hud._target_work_area,second)
        self.assertEqual(hud.reposition.call_count,2)

    def test_chart_preserves_peaks_and_scales_honestly(self):
        series = (0, float('nan'), 9., 67.5, 4., float('inf'))
        actual, top = _chart_series(series)
        self.assertEqual(actual, (9.,67.5,4.))
        self.assertGreaterEqual(top, max(actual))
        self.assertEqual(_chart_series((10.,11.)), ((10.,11.),16.7))
        self.assertEqual(len(_chart_series(tuple(range(1000)))[0]),96)
        self.assertEqual(_chart_series((8., 33.)), ((8.,33.),33.3))
        self.assertEqual(_stat(None,'.1f',' GiB'),'—')
        self.assertEqual(_stat(0,'.0f','%'),'0%')
        self.assertEqual(_stat(0,'.0f','%',zero=False),'—')

    def test_all_no_signal_modes_hide_fps(self):
        self.assertTrue(_signal(SAMPLE).live)
        for status,label in [('stale','No recent frames'), ('stopped','Capture stopped.'),
                             ('waiting','Waiting for frames'), ('error','FPS unavailable'),
                             ('offline','CSV view · no live FPS'), ('paused','Display paused')]:
            snapshot = Snapshot(status,'',fps=199.,history_ms=(2.,3.))
            info = _signal(snapshot)
            self.assertEqual(info.label,label)
            self.assertFalse(info.live)
        self.assertFalse(_signal(SAMPLE,recording_view=True).live)
        self.assertFalse(_signal(SAMPLE,paused=True).live)
        self.assertFalse(_signal(Snapshot('live','',fps=float('nan'))).live)

    def test_canvas_redraw_clears_old_numbers_and_trace_then_caches_unchanged(self):
        class Font:
            def __init__(self,*args,**kwargs): pass
            def measure(self,s): return len(s)*5
        hud=Overlay(Mock(),dict(BASE_SETTINGS)); hud.canvas=canvas=Mock()
        canvas.winfo_width.return_value=408
        canvas.winfo_height.return_value=222
        def output(): return [call.kwargs['text'] for call in canvas.create_text.call_args_list]
        with patch('aethertune.overlay.tkfont.Font',Font), patch('aethertune.overlay.time.strftime',return_value='12:34:56'):
            hud.draw(SAMPLE,{'cpu_percent':0, 'gpu_percent':82, 'ram_used_gib':10.2})
            self.assertIn('103',output())
            self.assertIn('LIVE ETW',output())
            self.assertTrue(any(x.endswith('10.2 GiB') for x in output()))
            self.assertTrue(any(call.kwargs.get('tags')==('frame-trace',) for call in canvas.create_line.call_args_list))
            canvas.reset_mock()
            hud.draw(SAMPLE,{'cpu_percent':0, 'gpu_percent':82, 'ram_used_gib':10.2})
            canvas.delete.assert_not_called()
            canvas.reset_mock()
            hud.draw(SAMPLE,{},recording_view=True)
            canvas.delete.assert_called_once_with('all')
            self.assertNotIn('103',output())
            self.assertIn('—',output())
            self.assertIn(Translator('en-US')('CSV view · no live FPS'),output())
            canvas.create_line.assert_not_called()


@unittest.skipUnless(os.name=='nt' and os.environ.get('FRAMEPRESET_NATIVE_HUD_TEST')=='1',
                     'requires explicitly opted-in, isolated interactive Windows desktop')
class NativeHudTests(unittest.TestCase):
    def test_own_two_windows_hit_test_only(self):
        # No SendInput, mouse clicks, global hotkeys or game needed. Both windows
        # belong to this isolated process; interaction is only a hit-test query.
        root=tk.Tk()
        hud=Overlay(root,dict(BASE_SETTINGS,mode='fps',corner='top-left',margin=48))
        try:
            root.geometry('420x300+20+20')
            root.update()
            native=_WindowsHud()
            root_hwnd=native.decoration(Mock(master=Mock(**{'winfo_id.return_value':0}),
                                               **{'winfo_id.return_value':root.winfo_id()}))
            previous_style=native.get_style(root_hwnd,GWL_EXSTYLE)
            hud.open()
            root.update()
            self.assertEqual(native.get_style(root_hwnd,GWL_EXSTYLE),previous_style)
            self.assertNotEqual(native.foreground(),hud._hwnd)
            u=ctypes.WinDLL('user32',use_last_error=True)
            u.WindowFromPoint.argtypes=[wintypes.POINT];u.WindowFromPoint.restype=wintypes.HWND
            u.GetWindowRect.argtypes=[wintypes.HWND,ctypes.POINTER(wintypes.RECT)];u.GetWindowRect.restype=wintypes.BOOL
            r=wintypes.RECT(); self.assertTrue(u.GetWindowRect(hud._hwnd,ctypes.byref(r)))
            x=(r.left+r.right)//2; y=(r.top+r.bottom)//2
            self.assertTrue(u.GetWindowRect(root_hwnd,ctypes.byref(r)))
            self.assertTrue(r.left<=x<r.right and r.top<=y<r.bottom,'fixtures must overlap')
            found=u.WindowFromPoint(wintypes.POINT(x,y))
            self.assertTrue(found)
            self.assertEqual(native.get_ancestor(found,2) or found,root_hwnd)
        finally:
            hud.close(); root.destroy()
