//! Dependency-free standalone PresentMon v1 application frame intervals.
//!
//! This module neither launches capture tools nor opens user paths. Give
//! analyze_csv a reader already opened and approved by the host. Live callers
//! decode complete lines and provide a nondecreasing local monotonic clock.
pub mod compare;

use std::collections::{HashSet, VecDeque};
use std::fmt;
use std::io::{self, BufReader, Cursor, Read};

pub const MAX_LINE_CHARS: usize = 16_384;
pub const MAX_CSV_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_ROWS: usize = 600_000;
pub const MAX_SAMPLES: usize = 4096;
pub const MAX_CHAINS: usize = 32;
pub const STALE_AFTER_SECONDS: f64 = 2.5;
const HISTORY: usize = 120;
const MAX_FRAME_MS: f64 = 86_400_000.0;

#[derive(Debug)]
pub enum Error {
    Io(io::Error), InvalidPid, InvalidReceiptTime, LimitBytes, LimitRows, LimitLine, LimitChains,
    InvalidRecord, InvalidHeader, MultiplePids, NoValidIntervals,
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Error::Io(error) = self {
            return write!(out, "Could not read the CSV file: {error}");
        }
        out.write_str(match self {
            Self::InvalidPid => "Invalid PID.",
            Self::InvalidReceiptTime => "Receipt time must be finite and monotonically nondecreasing.",
            Self::LimitBytes => "CSV exceeds the 64 MiB limit.",
            Self::LimitRows => "The CSV exceeds the 600,000-line limit.",
            Self::LimitLine => "The CSV line exceeds the length limit.",
            Self::LimitChains => "More than 32 swap chains in the selected process. Record a shorter interval.",
            Self::InvalidRecord => "Invalid PresentMon CSV record.",
            Self::InvalidHeader => "Expected PresentMon v1 ProcessID, SwapChainAddress, TimeInSeconds and msBetweenPresents columns.",
            Self::MultiplePids => "The CSV contains multiple PIDs. Enter the PID of the game you want to analyze.",
            Self::NoValidIntervals => "The CSV has no valid frame intervals for the selected PID.",
            Self::Io(_) => unreachable!(),
        })
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self { Self::Io(error) => Some(error), _ => None }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self { Self::Io(error) }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Status { Waiting, Stale, Live, Offline, Incomplete }

impl Status {
    pub fn as_str(self) -> &'static str {
        match self { Self::Waiting => "waiting", Self::Stale => "stale", Self::Live => "live", Self::Offline => "offline", Self::Incomplete => "incomplete" }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub status: Status,
    pub pid: Option<u32>,
    pub swapchain: Option<String>,
    pub samples: usize,
    pub fps: Option<f64>,
    pub avg_fps: Option<f64>,
    pub low_1: Option<f64>,
    pub low_01: Option<f64>,
    pub frame_ms: Option<f64>,
    pub render_latency_ms: Option<f64>,
    pub history_ms: Vec<f64>,
    pub skipped_rows: usize,
}

impl Snapshot {
    fn blank(status: Status, pid: Option<u32>, skipped_rows: usize) -> Self {
        Self { status, pid, swapchain: None, samples: 0, fps: None, avg_fps: None, low_1: None,
            low_01: None, frame_ms: None, render_latency_ms: None, history_ms: Vec::new(), skipped_rows }
    }
}

struct Header { width: usize, pid: usize, chain: usize, stamp: usize, interval: usize, latency: Option<usize> }

impl Header {
    fn decode(row: &[String]) -> Result<Self, Error> {
        let cols: Vec<String> = row.iter().map(|name| name.trim().to_lowercase()).collect();
        if cols.iter().collect::<HashSet<_>>().len() != cols.len() { return Err(Error::InvalidHeader); }
        let index = |name| cols.iter().position(|col| col == name);
        let required = |name| index(name).ok_or(Error::InvalidHeader);
        Ok(Self { width: row.len(), pid: required("processid")?, chain: required("swapchainaddress")?,
            stamp: required("timeinseconds")?, interval: required("msbetweenpresents")?,
            latency: index("msuntilrendercomplete").or_else(|| index("msrenderpresentlatency")) })
    }
}

struct Stream { history: VecDeque<f64>, stamp: f64, seen: f64, latency: Option<f64>, total: usize }

impl Stream {
    fn new() -> Self { Self { history: VecDeque::new(), stamp: -1.0, seen: 0.0, latency: None, total: 0 } }
}

pub struct FrameAnalyzer {
    pid: Option<u32>,
    autopid: bool,
    header: Option<Header>,
    streams: Vec<(u64, Stream)>, // Insertion order preserves the baseline's tie break.
    skipped: usize,
    receipt_time: Option<f64>,
    chain_limit_reached: bool,
}

impl FrameAnalyzer {
    pub fn new(pid: Option<u32>) -> Result<Self, Error> {
        if pid == Some(0) { return Err(Error::InvalidPid); }
        Ok(Self { pid, autopid: pid.is_none(), header: None, streams: Vec::new(), skipped: 0, receipt_time: None, chain_limit_reached: false })
    }

    fn skip(&mut self) -> Result<(), Error> {
        self.skipped = self.skipped.saturating_add(1);
        Ok(())
    }

    /// Ingest one complete physical CSV line. Embedded newlines and NUL are rejected.
    pub fn ingest_line(&mut self, line: &str, receipt_time_seconds: f64) -> Result<(), Error> {
        if self.chain_limit_reached { return Err(Error::LimitChains); }
        if !receipt_time_seconds.is_finite() || receipt_time_seconds < 0.0
            || self.receipt_time.is_some_and(|last| receipt_time_seconds < last) {
            return Err(Error::InvalidReceiptTime);
        }
        ensure_line_limit(line)?;
        if line.trim().is_empty() { return Ok(()); }
        self.receipt_time = Some(receipt_time_seconds);
        let row = parse_record(line.trim_start_matches('\u{feff}'))?;
        let Some(fields) = &self.header else {
            self.header = Some(Header::decode(&row)?);
            return Ok(());
        };
        if row.len() != fields.width { return self.skip(); }
        let get = |i: usize| row[i].trim();
        let Some(pid) = parse_pid(get(fields.pid)) else { return self.skip(); };
        if self.pid.is_some_and(|selected| selected != pid) {
            return if self.autopid { Err(Error::MultiplePids) } else { Ok(()) };
        }
        let (Some(chain), Some(stamp), Some(interval)) = (parse_chain(get(fields.chain)),
            number(get(fields.stamp), 0.0, 1e15), number(get(fields.interval), 0.001, MAX_FRAME_MS))
            else { return self.skip(); };
        let latency = fields.latency.and_then(|col| number(get(col), 1e-9, MAX_FRAME_MS));
        if self.pid.is_none() { self.pid = Some(pid); }
        let i = match self.streams.iter().position(|(id, _)| *id == chain) {
            Some(found) => found,
            None if self.streams.len() == MAX_CHAINS => {
                // A later stream may be the dominant one. Never report a
                // winner from an incomplete set, even if a live caller keeps
                // reading after the error. A new capture needs a new analyzer.
                self.chain_limit_reached = true;
                return Err(Error::LimitChains);
            },
            None => { self.streams.push((chain, Stream::new())); self.streams.len() - 1 },
        };
        let stream = &mut self.streams[i].1;
        if stamp <= stream.stamp { return self.skip(); }
        if stream.history.len() == MAX_SAMPLES { stream.history.pop_front(); }
        stream.history.push_back(interval);
        stream.stamp = stamp;
        stream.seen = receipt_time_seconds;
        stream.latency = latency;
        stream.total = stream.total.saturating_add(1);
        Ok(())
    }

    pub fn reset(&mut self) {
        for (_, stream) in &mut self.streams {
            stream.history.clear();
            stream.total = 0;
            stream.latency = None;
        }
        self.skipped = 0;
    }

    /// Live snapshots hide all numbers if no eligible stream is fresh. A clock
    /// moving backwards is never interpreted to mean a sample is fresh.
    pub fn snapshot(&self, now_seconds: f64, offline: bool) -> Snapshot {
        if self.chain_limit_reached {
            return Snapshot::blank(Status::Incomplete, self.pid, self.skipped);
        }
        let mut have_data = false;
        let mut best: Option<&(u64, Stream)> = None;
        for candidate in &self.streams {
            let stream = &candidate.1;
            if stream.history.is_empty() { continue; }
            have_data = true;
            if !offline && (!now_seconds.is_finite() || now_seconds < stream.seen
                || now_seconds - stream.seen > STALE_AFTER_SECONDS) { continue; }
            if best.is_none_or(|current| stream.total > current.1.total
                || stream.total == current.1.total && stream.stamp > current.1.stamp) {
                best = Some(candidate);
            }
        }
        let Some((id, stream)) = best else {
            return Snapshot::blank(if have_data { Status::Stale } else { Status::Waiting }, self.pid, self.skipped);
        };
        let n = stream.history.len();
        let mut tail: Vec<f64> = stream.history.iter().copied().collect();
        tail.sort_unstable_by(|a, b| b.total_cmp(a));
        let low = |denom: usize| (n >= denom).then(|| {
            let k = n.div_ceil(denom);
            1000.0 * k as f64 / sum(tail[..k].iter().copied())
        });
        let mut recent_ms = 0.0;
        let mut count = 0;
        for interval in stream.history.iter().rev() {
            recent_ms += interval;
            count += 1;
            if recent_ms >= 500.0 { break; }
        }
        Snapshot { status: if offline { Status::Offline } else { Status::Live }, pid: self.pid,
            swapchain: Some(format!("0x{id:x}")), samples: n, fps: Some(1000.0 * count as f64 / recent_ms),
            avg_fps: Some(1000.0 * n as f64 / sum(stream.history.iter().copied())), low_1: low(100),
            low_01: low(1000), frame_ms: stream.history.back().copied(), render_latency_ms: stream.latency,
            history_ms: stream.history.iter().skip(n.saturating_sub(HISTORY)).copied().collect(), skipped_rows: self.skipped }
    }
}

fn sum(samples: impl Iterator<Item = f64>) -> f64 {
    // Compensated sum for similar numerical results across Python/Rust hosts.
    let (mut value, mut err) = (0.0, 0.0);
    for x in samples {
        let adjusted = x - err;
        let next = value + adjusted;
        err = (next - value) - adjusted;
        value = next;
    }
    value
}

fn parse_pid(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 10 || !s.bytes().all(|c| c.is_ascii_digit()) { return None; }
    s.parse().ok().filter(|n| *n != 0)
}

fn parse_chain(s: &str) -> Option<u64> {
    let digits = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"))?;
    if digits.is_empty() || digits.len() > 16 || !digits.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
    u64::from_str_radix(digits, 16).ok().filter(|&address| address != 0)
}

fn number(s: &str, low: f64, high: f64) -> Option<f64> {
    s.parse::<f64>().ok().filter(|x| x.is_finite() && (low..=high).contains(x))
}

fn without_record_ending(line: &str) -> &str {
    let line = line.strip_suffix('\n').unwrap_or(line);
    line.strip_suffix('\r').unwrap_or(line)
}

fn ensure_line_limit(line: &str) -> Result<(), Error> {
    let content = without_record_ending(line);
    if content.len() > MAX_LINE_CHARS * 4 || content.chars().count() > MAX_LINE_CHARS {
        return Err(Error::LimitLine);
    }
    Ok(())
}

fn parse_record(line: &str) -> Result<Vec<String>, Error> {
    #[derive(PartialEq)]
    enum Mode { Start, Bare, Quote, AfterQuote }
    let line = without_record_ending(line);
    let mut mode = Mode::Start;
    let mut out = Vec::new();
    let mut current = String::new();
    for c in line.chars() {
        if matches!(c, '\n' | '\r' | '\0') { return Err(Error::InvalidRecord); }
        match (&mode, c) {
            (Mode::Start, '"') => mode = Mode::Quote,
            (Mode::Quote, '"') => mode = Mode::AfterQuote,
            (Mode::AfterQuote, '"') => { current.push('"'); mode = Mode::Quote; },
            (Mode::Quote, x) => current.push(x),
            (Mode::Start | Mode::Bare | Mode::AfterQuote, ',') => {
                out.push(std::mem::take(&mut current)); mode = Mode::Start;
            },
            (Mode::AfterQuote, _) | (Mode::Bare, '"') => return Err(Error::InvalidRecord),
            (_, x) => { current.push(x); mode = Mode::Bare; },
        }
    }
    if mode == Mode::Quote { return Err(Error::InvalidRecord); }
    out.push(current);
    Ok(out)
}

#[derive(Clone, Copy)]
enum Encoding { Utf8, Utf16Le, Utf16Be }

struct Lines<R> {
    reader: BufReader<std::io::Take<std::io::Chain<Cursor<Vec<u8>>, R>>>,
    encoding: Encoding,
    pending: Option<u16>,
    read: usize,
}

impl<R: Read> Lines<R> {
    fn new(mut reader: R) -> Result<Self, Error> {
        let mut prefix = [0; 4];
        let mut n = 0;
        while n < prefix.len() {
            match reader.read(&mut prefix[n..]) {
                Ok(0) => break,
                Ok(size) => n += size,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
        }
        let (encoding, skip) = match &prefix[..n] {
            [0xff, 0xfe, ..] => (Encoding::Utf16Le, 2),
            [0xfe, 0xff, ..] => (Encoding::Utf16Be, 2),
            [0xef, 0xbb, 0xbf, ..] => (Encoding::Utf8, 3),
            [0, a, 0, b] if a.is_ascii_graphic() && b.is_ascii_graphic() => (Encoding::Utf16Be, 0),
            [_, 0, ..] => (Encoding::Utf16Le, 0),
            _ => (Encoding::Utf8, 0),
        };
        let prefix = Cursor::new(prefix[skip..n].to_vec());
        // Permit one sentinel byte for an exact oversized-input error; cap
        // the BufReader itself so read-ahead cannot overrun the byte budget.
        let input = prefix.chain(reader).take((MAX_CSV_BYTES + 1 - skip) as u64);
        Ok(Self { reader: BufReader::new(input), encoding, pending: None, read: skip })
    }

    fn byte(&mut self) -> Result<Option<u8>, Error> {
        let mut b = [0u8];
        loop {
            match self.reader.read(&mut b) {
                Ok(0) => return Ok(None),
                Ok(_) => {
                    self.read += 1;
                    if self.read > MAX_CSV_BYTES { return Err(Error::LimitBytes); }
                    return Ok(Some(b[0]));
                },
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn unit(&mut self) -> Result<Option<u16>, Error> {
        if let Some(unit) = self.pending.take() { return Ok(Some(unit)); }
        let Some(first) = self.byte()? else { return Ok(None); };
        if matches!(self.encoding, Encoding::Utf8) { return Ok(Some(first as u16)); }
        let second = self.byte()?.ok_or(Error::InvalidRecord)?;
        Ok(Some(match self.encoding {
            Encoding::Utf16Le => u16::from_le_bytes([first, second]),
            Encoding::Utf16Be => u16::from_be_bytes([first, second]),
            Encoding::Utf8 => unreachable!(),
        }))
    }

    fn line(&mut self) -> Result<Option<String>, Error> {
        let mut units = Vec::new();
        let max_units = if matches!(self.encoding, Encoding::Utf8) { 4 } else { 2 } * MAX_LINE_CHARS;
        while let Some(c) = self.unit()? {
            units.push(c);
            // Reserve room for CRLF without relaxing the record-content limit.
            if units.len() > max_units + 2 { return Err(Error::LimitLine); }
            if c == 10 { break; }
            if c == 13 {
                match self.unit()? {
                    Some(10) => units.push(10),
                    next => self.pending = next,
                }
                break;
            }
        }
        if units.is_empty() { return Ok(None); }
        let line = match self.encoding {
            Encoding::Utf8 => String::from_utf8(units.into_iter().map(|u| u as u8).collect())
                .map_err(|_| Error::InvalidRecord)?,
            Encoding::Utf16Le | Encoding::Utf16Be => String::from_utf16(&units)
                .map_err(|_| Error::InvalidRecord)?,
        };
        ensure_line_limit(&line)?;
        Ok(Some(line))
    }
}

/// Analyze an approved stream as an offline recording. No filesystem/network policy
/// is implied: callers must validate file kind and scope before opening a path.
pub fn analyze_csv(reader: impl Read, pid: Option<u32>) -> Result<Snapshot, Error> {
    let mut frames = FrameAnalyzer::new(pid)?;
    let mut lines = Lines::new(reader)?;
    let mut rows = 0;
    while let Some(line) = lines.line()? {
        rows += 1;
        if rows > MAX_ROWS { return Err(Error::LimitRows); }
        frames.ingest_line(&line, 0.0)?;
    }
    let result = frames.snapshot(0.0, true);
    if result.status == Status::Offline { Ok(result) } else { Err(Error::NoValidIntervals) }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HEADER: &str = "Application,ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents,msUntilRenderComplete\n";
    fn row(pid: u32, chain: &str, stamp: impl fmt::Display, ms: impl fmt::Display) -> String {
        format!("\"A game, \"\"Unicode 測定\"\"\",{pid},{chain},{stamp},{ms},5\r\n")
    }
    fn near(a: f64, b: f64) { assert!((a-b).abs() <= 1e-12_f64.max(b.abs()*1e-12), "{a} != {b}"); }

    #[test]
    fn rejects_damaged_encoding_even_in_unused_columns() {
        let control = format!("{HEADER}{}", row(17, "0x4", 1, 16));
        assert!(analyze_csv(control.as_bytes(), None).is_ok());
        let mut bad_utf8 = control.as_bytes().to_vec();
        bad_utf8[HEADER.len() + 1] = 0xff; // Application is not a metric.
        assert!(matches!(analyze_csv(bad_utf8.as_slice(), None), Err(Error::InvalidRecord)));

        for little in [true, false] {
            let encode = |unit: u16| if little { unit.to_le_bytes() } else { unit.to_be_bytes() };
            let mut input = encode(0xfeff).to_vec();
            input.extend(control.encode_utf16().flat_map(encode));
            assert!(analyze_csv(input.as_slice(), None).is_ok());
            let offset = 2 + 2 * (HEADER.len() + 1);
            let mut unmatched = input.clone();
            unmatched[offset..offset+2].copy_from_slice(&encode(0xd800));
            assert!(matches!(analyze_csv(unmatched.as_slice(), None), Err(Error::InvalidRecord)));
            input.push(0x20);
            assert!(matches!(analyze_csv(input.as_slice(), None), Err(Error::InvalidRecord)));
        }
    }

    #[test]
    fn exact_tiers_and_instant_500_ms() {
        let mut f=FrameAnalyzer::new(None).unwrap(); f.ingest_line(HEADER,0.).unwrap();
        for i in 0..1000 {
            let ms=if i<990 {10} else if i<999 {20} else {100};
            f.ingest_line(&row(42,"0X0010",i,ms),0.).unwrap();
            if i==98 || i==998 {
                let s=f.snapshot(0.,true); assert!(s.low_01.is_none());
                if i==98 { assert!(s.low_1.is_none()); }
            }
        }
        let s=f.snapshot(0.,true);
        assert_eq!((s.pid,s.samples,s.swapchain.as_deref()),(Some(42),1000,Some("0x10")));
        near(s.avg_fps.unwrap(),1000.*1000./10180.);
        near(s.low_1.unwrap(),1000.*10./280.);
        near(s.low_01.unwrap(),10.);
        near(s.fps.unwrap(),1000.*32./500.);
        assert_eq!((s.frame_ms,s.render_latency_ms,s.history_ms.len()),(Some(100.),Some(5.),120));
    }

    #[test]
    fn stale_and_backwards_clock_never_publish() {
        let mut f=FrameAnalyzer::new(Some(42)).unwrap(); f.ingest_line(HEADER,10.).unwrap();
        f.ingest_line(&row(42,"0x10",0,10),11.).unwrap();
        for t in [f64::NAN,f64::INFINITY,10.999,13.501] {
            let s=f.snapshot(t,false);
            assert_eq!(s.status,Status::Stale);
            assert!(s.fps.is_none() && s.history_ms.is_empty() && s.render_latency_ms.is_none());
        }
        assert_eq!(f.snapshot(13.5,false).status,Status::Live);
        assert!(matches!(f.ingest_line(&row(42,"0x10",2,10),10.99),Err(Error::InvalidReceiptTime)));
        f.reset();
        assert_eq!(f.snapshot(13.6,false).status,Status::Waiting);
        f.ingest_line(&row(42,"0x10",0,10),13.7).unwrap();
        assert_eq!(f.snapshot(13.8,false).samples,0);
        f.ingest_line(&row(42,"0x10",1,20),13.9).unwrap();
        assert_eq!(f.snapshot(14.,false).fps,Some(50.));
    }

    #[test]
    fn duplicate_nonmonotonic_and_poison_values_do_not_skew_metrics() {
        let mut f=FrameAnalyzer::new(Some(42)).unwrap(); f.ingest_line(HEADER,0.).unwrap();
        for (t,ms) in [(0,"nan"),(1,"inf"),(2,"0"),(3,"-1"),(4,"200000000"),(5,"0.0009"),(6,"-inf"),(7," ")] {
            f.ingest_line(&row(42,"0x10",t,ms),0.).unwrap();
        }
        for (t,ms) in [(8,16),(7,40),(8,40000),(9,20)] {
            f.ingest_line(&row(42,"0x10",t,ms),0.).unwrap();
        }
        let s=f.snapshot(1.,false);
        assert_eq!((s.history_ms,s.skipped_rows),(vec![16.,20.],10));
        assert!(s.low_1.is_none() && s.low_01.is_none());
        near(s.avg_fps.unwrap(),2000./36.);
    }

    #[test]
    fn strict_csv_and_bounded_input_fail_closed() {
        for record in ["\"unclosed,42,0x10,0,10,5", "\"quoted\"junk,42,0x10,0,10,5",
            "bad\0field,42,0x10,0,10,5","un\"quoted,42,0x10,0,10,5","\"multi\nline\",42,0x10,0,10,5"] {
            let mut f=FrameAnalyzer::new(None).unwrap(); f.ingest_line(HEADER,0.).unwrap();
            assert!(matches!(f.ingest_line(record,0.),Err(Error::InvalidRecord)));
        }
        let mut f=FrameAnalyzer::new(None).unwrap();
        assert!(matches!(f.ingest_line(&"x".repeat(MAX_LINE_CHARS+1),0.),Err(Error::LimitLine)));
        assert!(matches!(f.ingest_line(&format!("{}, processid",HEADER.trim()),0.),Err(Error::InvalidHeader)));
        assert!(matches!(f.ingest_line("Application,ProcessID,CPUStartTime,FrameTime,SwapChainAddress",0.),Err(Error::InvalidHeader)));
        assert!(matches!(analyze_csv(io::repeat(b'\n').take(MAX_ROWS as u64+1),None),Err(Error::LimitRows)));
        let mut decoder=Lines::new(&b"abcdxy"[..]).unwrap();
        decoder.read=MAX_CSV_BYTES-1;
        assert!(matches!(decoder.line(),Err(Error::LimitBytes)));
    }

    #[test]
    fn pid_filters_and_dominant_chains_are_not_blended() {
        let fixture=format!("{HEADER}{}{}{}{}",row(42,"0x10",0,10),row(42,"0x0030",0,55),
                            row(42,"0x10",1,12),row(43,"0x10",0,100));
        assert!(matches!(analyze_csv(fixture.as_bytes(),None),Err(Error::MultiplePids)));
        assert!(matches!(analyze_csv(fixture.as_bytes(),Some(44)),Err(Error::NoValidIntervals)));
        let s=analyze_csv(fixture.as_bytes(),Some(42)).unwrap();
        assert_eq!((s.swapchain.as_deref(),s.samples,s.history_ms),(Some("0x10"),2,vec![10.,12.]));
        assert_eq!(analyze_csv(fixture.as_bytes(),Some(43)).unwrap().fps,Some(10.));
        assert!(matches!(FrameAnalyzer::new(Some(0)),Err(Error::InvalidPid)));
    }

    #[test]
    fn zero_address_rows_do_not_form_a_swap_chain() {
        let unknown=row(42,"0x0000",0,250);
        let fixture=format!("{HEADER}{unknown}{}{}",
                            row(42,"0X0",1,500),row(42,"0x30",2,16));
        for pid in [None,Some(42)] {
            let got=analyze_csv(fixture.as_bytes(),pid).unwrap();
            assert_eq!(got.swapchain.as_deref(),Some("0x30"));
            assert_eq!((got.samples,got.skipped_rows,got.frame_ms),(1,2,Some(16.)));
            assert!(matches!(analyze_csv(format!("{HEADER}{unknown}").as_bytes(),pid),
                             Err(Error::NoValidIntervals)));
        }
    }

    #[test]
    fn first_inserted_wins_equal_count_timestamp_and_ring_is_bounded() {
        let mut f=FrameAnalyzer::new(None).unwrap(); f.ingest_line(HEADER,0.).unwrap();
        for i in 0..MAX_CHAINS {
            f.ingest_line(&row(42,&format!("0x{:x}",90-i),1,10),0.).unwrap();
        }
        let s=f.snapshot(0.,false);
        assert_eq!((s.swapchain.as_deref(),s.skipped_rows),(Some("0x5a"),0));
        for i in 2..(MAX_SAMPLES+100) { f.ingest_line(&row(42,"0x5a",i,10),0.).unwrap(); }
        assert_eq!(f.snapshot(0.,false).samples,MAX_SAMPLES);
    }

    #[test]
    fn excessive_swap_chains_never_publish_a_partial_winner() {
        let mut text=HEADER.to_owned();
        for address in 1..=MAX_CHAINS {
            text.push_str(&row(42,&format!("0x{address:x}"),1,16));
        }
        let boundary=analyze_csv(text.as_bytes(),None).unwrap();
        assert_eq!((boundary.swapchain.as_deref(),boundary.samples),(Some("0x1"),1));
        // Alternate spelling of the same chain, zero addresses and other
        // process rows must not consume the selected PID's remaining slots.
        let mut filtered=text.clone();
        filtered.push_str(&row(42,"0X0001",2,16));
        filtered.push_str(&row(42,"0x0",3,16));
        for address in 1..=MAX_CHAINS+4 {
            filtered.push_str(&row(43,&format!("0x{address:x}"),1,10));
        }
        let selected=analyze_csv(filtered.as_bytes(),Some(42)).unwrap();
        assert_eq!((selected.samples,selected.skipped_rows),(2,1));
        // The extra stream would win if the early 32 had not exhausted the cap.
        for stamp in 2..12 { text.push_str(&row(42,"0x21",stamp,100)); }
        for pid in [None,Some(42)] {
            assert!(matches!(analyze_csv(text.as_bytes(),pid),Err(Error::LimitChains)));
        }
        let mut live=FrameAnalyzer::new(Some(42)).unwrap();
        live.ingest_line(HEADER,0.).unwrap();
        for address in 1..=MAX_CHAINS {
            live.ingest_line(&row(42,&format!("0x{address:x}"),1,16),1.).unwrap();
        }
        assert_eq!(live.snapshot(1.,false).status,Status::Live);
        assert!(matches!(live.ingest_line(&row(42,"0x21",2,100),2.),Err(Error::LimitChains)));
        for offline in [false,true] {
            let blank=live.snapshot(2.,offline);
            assert_eq!(blank.status,Status::Incomplete);
            assert_eq!(blank.samples,0);
            assert!(blank.fps.is_none()&&blank.avg_fps.is_none()&&blank.history_ms.is_empty());
            assert!(crate::csv_model::summary(&blank).is_none());
        }
        live.reset(); // Clearing history cannot reconstruct the omitted identity.
        assert_eq!(live.snapshot(3.,false).status,Status::Incomplete);
        assert!(matches!(live.ingest_line(&row(42,"0x1",4,10),3.),Err(Error::LimitChains)));
        let fresh=analyze_csv(format!("{HEADER}{}",row(42,"0x21",1,100)).as_bytes(),Some(42)).unwrap();
        assert_eq!(fresh.fps,Some(10.));
    }

    #[test]
    fn fresh_secondary_is_not_hidden_by_stale_dominant_chain() {
        let mut f=FrameAnalyzer::new(None).unwrap(); f.ingest_line(HEADER,0.).unwrap();
        f.ingest_line(&row(42,"0x10",0,10),1.).unwrap();
        f.ingest_line(&row(42,"0x10",1,11),1.).unwrap();
        f.ingest_line(&row(42,"0x20",1,50),4.).unwrap();
        assert_eq!(f.snapshot(4.,false).fps,Some(20.));
        assert_eq!(f.snapshot(4.,true).history_ms,[10.,11.]);
    }

    #[test]
    fn byte_encodings_bom_unicode_and_all_line_endings() {
        let text=format!("{}\r{}",HEADER.trim_end(),row(42,"0x10",0,16));
        let mut utf8=vec![0xef,0xbb,0xbf];utf8.extend_from_slice(text.as_bytes());
        let mut le_bom=vec![0xff,0xfe]; let mut be_bom=vec![0xfe,0xff]; let mut le=Vec::new(); let mut be=Vec::new();
        for code in text.encode_utf16() {
            le_bom.extend(code.to_le_bytes()); be_bom.extend(code.to_be_bytes()); le.extend(code.to_le_bytes()); be.extend(code.to_be_bytes());
        }
        for bytes in [text.as_bytes(),&utf8,&le_bom,&be_bom,&le,&be] {
            let s=analyze_csv(bytes,None).unwrap();
            assert_eq!((s.fps,s.render_latency_ms),(Some(62.5),Some(5.)));
        }
    }

    #[test]
    fn exact_record_limit_excludes_line_endings_in_both_paths() {
        for suffix in ["", "\r", "\n", "\r\n"] {
            let at_limit = format!("{}{}", "😀".repeat(MAX_LINE_CHARS), suffix);
            let above = format!("{}{}", "😀".repeat(MAX_LINE_CHARS + 1), suffix);
            assert!(ensure_line_limit(&at_limit).is_ok());
            let mut reader = Lines::new(at_limit.as_bytes()).unwrap();
            assert_eq!(reader.line().unwrap().as_deref(), Some(at_limit.as_str()));
            assert!(reader.line().unwrap().is_none());
            assert!(matches!(Lines::new(above.as_bytes()).unwrap().line(), Err(Error::LimitLine)));
        }
        let long_blank = "\u{3000}".repeat(MAX_LINE_CHARS + 1);
        let mut f = FrameAnalyzer::new(None).unwrap();
        assert!(matches!(f.ingest_line(&long_blank, 0.), Err(Error::LimitLine)));
        let fixture=format!("{HEADER}{}{long_blank}", row(42, "0x1", 0, 10));
        assert!(matches!(analyze_csv(fixture.as_bytes(), None), Err(Error::LimitLine)));
    }

    #[test]
    fn no_latency_estimate_and_legacy_latency_alias() {
        let s=analyze_csv(&b"ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents,MsRenderPresentLatency\n42,0x1,0,10,NA\n"[..],None).unwrap();
        assert!(s.render_latency_ms.is_none());
        let s=analyze_csv(&b"ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents,MsRenderPresentLatency\n42,0x1,0,10,2.1\n"[..],None).unwrap();
        assert_eq!(s.render_latency_ms,Some(2.1));
    }
}
