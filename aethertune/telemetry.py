"""Bounded, process-specific PresentMon interval analysis. No hook, driver or network access."""
from __future__ import annotations

import csv
import ctypes
import hashlib
import io
import math
import os
import re
import stat
import subprocess
import tempfile
import threading
import time
import uuid
from collections import deque
from dataclasses import dataclass
from pathlib import Path
from .i18n import Message, exception_text


class TelemetryError(ValueError):
    """Actionable capture/import error, safe to show in the UI."""


# Digests published on Intel's GitHub release pages, not inferred from filenames.
_CONSOLE_DIGESTS = {
    '364e5d98d4d134bd54dd25c22ed2ca2f4883f8bc3ed6502bee0c151e3436d30c': '2.3.1',
    '809c339627136cb618b1c702a330045614d90bed42a9a4c74f0d817d8142845a': '2.6.1',
}
_MAX_LINE, _MAX_CSV, _MAX_ROWS = 16384, 64 * 1024 * 1024, 600000
_MAX_SAMPLES, _MAX_CHAINS, _STALE = 4096, 32, 2.5


@dataclass(frozen=True)
class Snapshot:
    status: str
    detail: str
    pid: int | None = None
    swapchain: str | None = None
    samples: int = 0
    fps: float | None = None
    avg_fps: float | None = None
    low_1: float | None = None
    low_01: float | None = None
    frame_ms: float | None = None
    render_latency_ms: float | None = None
    history_ms: tuple[float, ...] = ()


def _pid(value):
    if isinstance(value, bool) or not re.fullmatch(r'[0-9]{1,10}', str(value)):
        raise TelemetryError('Enter the numeric PID of the running game.')
    n = int(value)
    if not 0 < n <= 0xffffffff:
        raise TelemetryError('Invalid PID.')
    return n


def _number(s, low, high):
    try:
        v = float(s)
        return v if math.isfinite(v) and low <= v <= high else None
    except (TypeError, ValueError, OverflowError):
        return None


class _Stream:
    def __init__(self):
        self.times = deque(maxlen=_MAX_SAMPLES)
        self.stamp = -1.0
        self.seen = 0.0
        self.latency = None
        self.total = 0


class _Analysis:
    def __init__(self, pid=None):
        self.pid = None if pid is None else _pid(pid)
        self.autopid = pid is None
        self.fields = None
        self.width = 0
        self.chains = {}
        self.skipped = 0

    def feed(self, line, now):
        if not line.strip():
            return
        if len(line) > _MAX_LINE:
            raise TelemetryError('The CSV line exceeds the length limit.')
        try:
            row = next(csv.reader([line.lstrip('\ufeff')], strict=True))
        except (csv.Error, StopIteration) as exc:
            raise TelemetryError('Invalid PresentMon CSV record.') from exc
        if self.fields is None:
            names = [s.strip().lower() for s in row]
            required = {'processid', 'swapchainaddress', 'timeinseconds', 'msbetweenpresents'}
            if not required.issubset(names) or len(names) != len(set(names)):
                raise TelemetryError('Use a PresentMon CSV with ProcessID, SwapChainAddress, TimeInSeconds and msBetweenPresents (--v1_metrics).')
            self.fields = {s: i for i, s in enumerate(names)}
            self.width = len(names)
            return
        if len(row) != self.width:
            self.skipped += 1
            return
        get = lambda k: row[self.fields[k]].strip()
        try:
            pid = _pid(get('processid'))
        except TelemetryError:
            self.skipped += 1
            return
        if self.pid is not None and pid != self.pid:
            if self.autopid:
                raise TelemetryError('The CSV contains multiple PIDs. Enter the PID of the game you want to analyze.')
            return
        chain = get('swapchainaddress').lower()
        stamp = _number(get('timeinseconds'), 0, 1e15)
        delta = _number(get('msbetweenpresents'), 0.001, 86400000)
        if not re.fullmatch(r'0x[0-9a-f]{1,16}', chain) or stamp is None or delta is None:
            self.skipped += 1
            return
        if self.pid is None:
            self.pid = pid
        # Normalize leading zeroes, never combine different swap chains or PIDs.
        chain = hex(int(chain, 16))
        if chain not in self.chains:
            if len(self.chains) >= _MAX_CHAINS:
                self.skipped += 1
                return
            self.chains[chain] = _Stream()
        stream = self.chains[chain]
        if stamp <= stream.stamp:
            self.skipped += 1
            return
        stream.times.append(delta)
        stream.stamp, stream.seen = stamp, now
        stream.total += 1
        field = next((k for k in ('msuntilrendercomplete', 'msrenderpresentlatency') if k in self.fields), None)
        stream.latency = _number(get(field), 1e-9, 86400000) if field else None

    def reset(self):
        # Preserve the last seen timestamp to reject duplicated samples after reset.
        for stream in self.chains.values():
            stream.times.clear()
            stream.total = 0
            stream.latency = None
        self.skipped = 0

    def summary(self, now, offline=False):
        streams = [(k, v) for k, v in self.chains.items() if v.times]
        if not streams:
            return Snapshot('waiting', 'No valid frame intervals for the selected process.', self.pid)
        if not offline:
            streams = [(k, v) for k, v in streams if now-v.seen <= _STALE]
            if not streams:
                return Snapshot('stale', 'No recent frames. Stale FPS values are hidden.', self.pid)
        # Dominant independently tracked chain; chronological intervals, not a mix of streams.
        key, stream = max(streams, key=lambda a: (a[1].total, a[1].stamp))
        times = tuple(stream.times)
        n = len(times)
        tail = sorted(times, reverse=True)
        def low(denom):
            if n < denom:
                return None
            k = (n+denom-1)//denom
            return 1000*k/sum(tail[:k])
        recent_ms = 0.0
        for i, interval in enumerate(reversed(times), 1):
            recent_ms += interval
            if recent_ms >= 500:
                break
        note = 'Recorded CSV, not live.' if offline else 'ETW: intervals between the game’s Present calls.'
        if self.skipped:
            note = Message("{base} {extra}", base=Message(note), extra=Message("Skipped rows: {count}.", count=self.skipped))
        return Snapshot('offline' if offline else 'live', note, self.pid, key, n,
                        1000*i/recent_ms, 1000*n/sum(times), low(100), low(1000),
                        times[-1], stream.latency, times[-120:])


def analyze_csv(path: str | Path, pid: int | None = None) -> Snapshot:
    """Read a bounded local CSV without executing anything or modifying the source."""
    path = Path(path)
    try:
        if os.name == 'nt':
            path = _windows_csv_path(path, Path.cwd())
        _local_file(path)
        if not path.is_file() or path.stat().st_size > _MAX_CSV:
            raise TelemetryError('Choose a regular CSV file no larger than 64 MiB.')
        analysis = _Analysis(pid)
        with path.open('rb') as raw:
            prefix = raw.read(4); raw.seek(0)
            enc = ('utf-16' if prefix.startswith((b'\xff\xfe',b'\xfe\xff')) else
                   'utf-16-le' if prefix[1:2] == b'\x00' else 'utf-8-sig')
            with io.TextIOWrapper(raw, encoding=enc, errors='replace', newline='') as f:
                for n in range(_MAX_ROWS+1):
                    line = f.readline(_MAX_LINE+1)
                    if not line: break
                    if n == _MAX_ROWS:
                        raise TelemetryError('The CSV exceeds the 600,000-line limit.')
                    analysis.feed(line, 0.)
        result = analysis.summary(0., offline=True)
        if result.status != 'offline':
            raise TelemetryError('The CSV has no valid frame intervals for the selected PID.')
        return result
    except OSError as exc:
        raise TelemetryError('Could not read the CSV file.') from exc


def _windows_local_syntax(p):
    # Inspect before doing filesystem I/O. Preserve each component for the later
    # lstat reparse checks rather than resolving links away with Path.resolve().
    local_drive = re.fullmatch(r'[A-Za-z]:',p.drive)
    if not p.is_absolute() or not local_drive or ':' in str(p)[2:] or '..' in p.parts:
        raise TelemetryError('Choose a regular local file, not a network or device path.')
    # Some DOS device names are recognized even on a normal drive path, and
    # Win32 can normalize trailing dots/spaces in path components.
    for component in p.parts[1:]:
        dos = component.partition('.')[0].rstrip(' ').upper()
        if (component.endswith(('.', ' ')) or '?' in component or '*' in component or
                re.fullmatch(r'CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|(?:COM|LPT)[1-9¹²³]', dos)):
            raise TelemetryError('Choose a regular local file, not a network or device path.')
    return p


def _windows_csv_path(p, cwd):
    if not p.is_absolute():
        # Ordinary relative CSV paths are part of our CLI contract. Do not
        # reinterpret drive-relative C:foo or root-relative \foo as ordinary.
        if p.anchor:
            raise TelemetryError('Choose a regular local file, not a network or device path.')
        p = cwd / p
    return _windows_local_syntax(p)


def _local_file(p: Path):
    if os.name != 'nt':
        return
    # Reject UNC, devices/ADS, mapped network drives, and links (including directory
    # junctions). Do not traverse redirected directories to inspect what they point to.
    _windows_local_syntax(p)
    drive_type = ctypes.WinDLL('kernel32', use_last_error=True).GetDriveTypeW
    drive_type.argtypes, drive_type.restype = [ctypes.c_wchar_p], ctypes.c_uint
    if drive_type(p.anchor) not in (2, 3):
        raise TelemetryError('Only files on local drives are supported.')
    for component in (*reversed(p.parents), p):
        info = component.lstat()
        if getattr(info, 'st_file_attributes', 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise TelemetryError('Choose a local file outside links and redirected folders.')


def _read_verified(exe):
    p = Path(exe)
    try:
        _local_file(p)
        if not p.is_absolute() or p.suffix.lower() != '.exe' or not p.is_file():
            raise TelemetryError('Choose a local PresentMon x64 .exe file.')
        with p.open('rb') as f:
            b = f.read(2*1024*1024+1)
    except OSError as exc:
        raise TelemetryError('Could not read the PresentMon executable.') from exc
    if hashlib.sha256(b).hexdigest() not in _CONSOLE_DIGESTS:
        raise TelemetryError('The file does not match the official PresentMon Console x64 2.3.1 or 2.6.1 release. Launch canceled.')
    return b


def _arguments(exe, pid, session, *, continuous=False):
    args = [str(exe), '--process_id', str(_pid(pid)), '--session_name', session, '--v1_metrics',
            '--output_stdout', '--no_console_stats', '--no_track_input', '--terminate_on_proc_exit']
    if not continuous:
        args.extend(('--timed', '1800', '--terminate_after_timed'))
    return args


class PresentMonCapture:
    """One explicit, bounded, in-memory ETW consumer. Call stop() when closing the UI."""
    def __init__(self):
        self._lock = threading.RLock()
        self._life = threading.Lock()
        self._run = None
        self._analysis = _Analysis()
        self._status, self._detail = 'idle', 'Capture has not started.'

    def start(self, executable: str | Path, pid: int, *, confirmed: bool = False, continuous: bool = False):
        if os.name != 'nt':
            raise TelemetryError('Live ETW capture is only available on Windows.')
        if confirmed is not True:
            raise TelemetryError('Confirm that the selected PresentMon can capture this PID.')
        pid = _pid(pid)
        with self._life:
            if self._run is not None:
                raise TelemetryError('Stop the existing capture first.')
            data = _read_verified(executable)
            tmp = tempfile.TemporaryDirectory(prefix='aethertune-pm-')
            try:
                exe = Path(tmp.name)/'PresentMon.exe'
                # Execute only a verified copy in an otherwise empty directory; never trust PATH.
                exe.write_bytes(data)
                name = 'FramePreset-'+uuid.uuid4().hex
                proc = subprocess.Popen(_arguments(exe,pid,name,continuous=continuous), stdin=subprocess.DEVNULL,
                                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=tmp.name,
                                        creationflags=subprocess.CREATE_NO_WINDOW, shell=False)
            except OSError as exc:
                tmp.cleanup()
                raise TelemetryError('Could not start PresentMon. Automatic elevation is disabled.') from exc
            run = (proc, name, exe, tmp, threading.Lock())
            with self._lock:
                self._run = run
                self._analysis = _Analysis(pid)
                self._status, self._detail = 'waiting', 'Waiting for ETW frames from the selected PID.'
            # Keep draining both pipes; retain only a bounded diagnostic tail.
            err = deque(maxlen=6)
            def drain():
                with proc.stderr as pipe:
                    while block := pipe.read(256):
                        err.append(block.decode('utf-8',errors='replace'))
            t = threading.Thread(target=drain, daemon=True); t.start()
            threading.Thread(target=self._read, args=(run,err,t,continuous), daemon=True).start()

    def _read(self, run, err, err_reader, continuous):
        proc, name, exe, tmp, cleanup_gate = run
        fault = ''
        try:
            with proc.stdout as pipe:
                while line := pipe.readline(_MAX_LINE+1):
                    # Standalone v2.3.1/2.6.1 writes narrow text to a pipe. Application names
                    # may be local codepage; only the ASCII metric columns/values are consumed.
                    with self._lock:
                        if self._run is not run: continue
                        self._analysis.feed(line.decode('utf-8', errors='replace'), time.monotonic())
        except (OSError, TelemetryError) as exc:
            fault = exception_text(exc)
            self._end_session(run)
        code = proc.wait()
        err_reader.join(timeout=1)
        with self._lock:
            if self._run is run:
                self._status = 'error' if code or fault else 'stopped'
                reason = ''.join(err).strip().replace('\x00', '')[-300:]
                if self._status == 'error':
                    self._detail = fault or reason or Message("PresentMon exited with code {code}. Check the PID and ETW permissions.", code=code)
                else:
                    self._detail = 'Capture stopped.' if continuous else 'Capture ended (game exited or 30-minute limit reached).'
                self._run = None
        with cleanup_gate:
            try:
                tmp.cleanup()
            except OSError:
                pass  # Delayed file removal may be blocked temporarily by Windows AV.

    @staticmethod
    def _end_session(run):
        proc, session, exe, tmp, cleanup_gate = run
        with cleanup_gate:
            if proc.poll() is not None: return
            # Request closure of our random session only. Never terminate the target game.
            args = [str(exe), '--session_name', session, '--terminate_existing_session']
            options = dict(cwd=tmp.name, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                           stderr=subprocess.DEVNULL, creationflags=subprocess.CREATE_NO_WINDOW,
                           shell=False, timeout=2, check=False)
            try:
                subprocess.run(args, **options)
                proc.wait(timeout=1.5)
            except (OSError, subprocess.TimeoutExpired):
                # Handle Stop immediately after Start (session not yet registered on first try).
                if proc.poll() is None:
                    try: proc.terminate(); proc.wait(timeout=1.5)
                    except (OSError, subprocess.TimeoutExpired): pass
                try: subprocess.run(args, **options)
                except (OSError, subprocess.TimeoutExpired): pass

    def stop(self):
        with self._life:
            with self._lock:
                run = self._run
                self._run = None
                self._status, self._detail = 'stopped', 'Capture stopped.'
            if run is not None:
                self._end_session(run)

    def reset(self):
        with self._lock:
            self._analysis.reset()

    def snapshot(self) -> Snapshot:
        with self._lock:
            if self._run is None:
                return Snapshot(self._status,self._detail,self._analysis.pid)
            return self._analysis.summary(time.monotonic())
