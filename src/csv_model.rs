//! Portable path rules, PID filtering, chart geometry, and offline summary output.

use crate::frame_analysis::{Snapshot,Status,MAX_SAMPLES};

pub fn local_csv_parts(path:&str)->Option<(&str,Vec<&str>)> {
    local_file_parts(path,"csv")
}

pub fn local_summary_parts(path:&str)->Option<(&str,Vec<&str>)> {
    if path.encode_utf16().count()>1900 {return None;}
    local_file_parts(path,"txt")
}

fn local_file_parts<'a>(path:&'a str,extension:&str)->Option<(&'a str,Vec<&'a str>)> {
    let b=path.as_bytes();
    if b.len()<8 || b.len()>4096 || !b[0].is_ascii_alphabetic() || b[1]!=b':' || b[2]!=b'\\' {
        return None;
    }
    let parts=path[3..].split('\\').collect::<Vec<_>>();
    if parts.len()>80 || !parts.iter().all(|p|legal(p)) { return None; }
    let (_,ext)=parts.last()?.rsplit_once('.')?;
    if !ext.eq_ignore_ascii_case(extension){ return None; }
    Some((&path[..3],parts))
}

fn legal(part:&str)->bool {
    if part.is_empty() || part.ends_with(['.',' ']) || part.encode_utf16().count()>255 ||
        part.chars().any(|c|c.is_control() || "<>:\"|?*/".contains(c)) { return false; }
    let base=part.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(base.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$") { return false; }
    if let Some(tail)=base.strip_prefix("COM").or_else(||base.strip_prefix("LPT")) {
        if matches!(tail,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"){ return false; }
    }
    true
}

/// A stable English text report. No path, window title, application name,
/// swap-chain address, raw CSV cells or frame series are copied into it.
pub fn summary(sample:&Snapshot)->Option<String> {
    let metric=|value:Option<f64>,unit:&str| {
        value.filter(|x|x.is_finite()&&*x>0.0).map_or_else(
            || "Unavailable".into(),|x|format!("{x:.3} {unit}"))
    };
    let pid=sample.pid.filter(|&pid|pid>0)?;
    if sample.status!=Status::Offline || !(1..=MAX_SAMPLES).contains(&sample.samples)
        || ![sample.fps,sample.avg_fps,sample.frame_ms].into_iter()
            .all(|v|v.is_some_and(|x|x.is_finite()&&x>0.0)) {return None;}
    Some(format!(concat!(
        "FramePreset - offline frame summary (v1)\r\n",
        "Source: PresentMon v1 CSV; recorded Presents, not displayed frames or live FPS.\r\n",
        "Process ID: {}\r\n",
        "Frame intervals in the analysis window: {}\r\n",
        "Rejected CSV rows: {}\r\n",
        "Latest window rate: {}\r\n",
        "Average rate: {}\r\n",
        "1% low: {}\r\n",
        "0.1% low: {}\r\n",
        "Last frame interval: {}\r\n",
        "Last reported render latency: {}\r\n"),
        pid,sample.samples,sample.skipped_rows,metric(sample.fps,"FPS"),
        metric(sample.avg_fps,"FPS"),metric(sample.low_1,"FPS"),metric(sample.low_01,"FPS"),
        metric(sample.frame_ms,"ms"),metric(sample.render_latency_ms,"ms")))
}

pub fn optional_pid(input:&str)->Result<Option<u32>,()> {
    let raw=input.trim();
    if raw.is_empty() { return Ok(None); }
    if raw.len()>10 || !raw.bytes().all(|b|b.is_ascii_digit()) { return Err(()); }
    raw.parse::<u32>().ok().filter(|n|*n>0).map(|p|Some(p)).ok_or(())
}

/// Return measured sample points (rightward sample order, bottom-up elapsed time);
/// no smoothing, interpolation or samples from a second process.
pub fn plot(samples:&[f64], width:i32, height:i32)->Option<(Vec<(i32,i32)>,f64)> {
    if width<2 || height<2 { return None; }
    let values=samples.iter().rev().take(120).rev().copied()
        .filter(|v|v.is_finite()&&*v>0.0).collect::<Vec<_>>();
    if values.len()<2 { return None; }
    let peak=values.iter().copied().fold(0.0_f64,f64::max);
    let scale=if peak<=16.7 {16.7}else if peak<=33.3{33.3}else{peak.max(50.0)};
    let last_i=values.len()-1;
    let points=values.into_iter().enumerate().map(|(i,v)|(
        (i as i64*i64::from(width-1)/last_i as i64) as i32,
        height-1-((height-1) as f64*(v/scale)).round() as i32
    )).collect();
    Some((points,scale))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn only_plain_local_absolute_csv_paths() {
        for ok in [r"C:\Users\Гость\Frame test.CSV",r"D:\trace.csv"] {assert!(local_csv_parts(ok).is_some());}
        for bad in [r"\\server\share\trace.csv",r"\\?\C:\trace.csv",r"C:trace.csv",r"\trace.csv",
                    r"C:\a\..\trace.csv",r"C:\NUL.csv",r"C:\COM¹.csv",r"C:\trace.csv:stream",
                    r"C:\trail.\trace.csv",r"C:\gap \trace.csv",r"C:\foo.exe",r"C:\x\trace.csv."] {
            assert!(local_csv_parts(bad).is_none(),"{bad}");
        }
    }
    #[test] fn each_windows_component_is_bounded_in_utf16_units() {
        for (extension, admit) in [("csv",local_csv_parts as fn(&str)->Option<(&str,Vec<&str>)>),
                                   ("txt",local_summary_parts)] {
            for stem in ["a".repeat(251), "я".repeat(251), format!("{}я", "🎮".repeat(125))] {
                assert!(admit(&format!("C:\\{stem}.{extension}")).is_some());
                assert!(admit(&format!("C:\\{stem}x.{extension}")).is_none());
            }
            let dir = "🎮".repeat(128);
            assert!(admit(&format!("C:\\{dir}\\file.{extension}")).is_none());
        }
    }

    #[test] fn summary_path_is_a_new_local_text_filename() {
        for ok in [r"C:\Users\Гость\Frame summary.TXT",r"D:\result.txt"] {
            assert!(local_summary_parts(ok).is_some());
        }
        for bad in [r"\\server\share\r.txt",r"\\?\C:\r.txt",r"C:r.txt",r"C:\a\..\r.txt",
                    r"C:\NUL.txt",r"C:\COM¹.txt",r"C:\r.txt:stream",r"C:\r.txt.",r"C:\r.csv"] {
            assert!(local_summary_parts(bad).is_none(),"{bad}");
        }
    }

    #[test] fn summary_is_deterministic_and_does_not_copy_csv_fields() {
        let data=include_bytes!("../examples/synthetic-frames.csv");
        let mut sample=crate::frame_analysis::analyze_csv(&data[..],None).unwrap();
        sample.swapchain=Some("never include source cells".into());
        let report=summary(&sample).unwrap();
        assert_eq!(report, concat!(
            "FramePreset - offline frame summary (v1)\r\n",
            "Source: PresentMon v1 CSV; recorded Presents, not displayed frames or live FPS.\r\n",
            "Process ID: 42\r\n",
            "Frame intervals in the analysis window: 10\r\n",
            "Rejected CSV rows: 0\r\n",
            "Latest window rate: 61.350 FPS\r\n",
            "Average rate: 61.350 FPS\r\n",
            "1% low: Unavailable\r\n",
            "0.1% low: Unavailable\r\n",
            "Last frame interval: 20.000 ms\r\n",
            "Last reported render latency: 13.000 ms\r\n"));
        assert!(!report.contains("source cells"));
        assert!(report.len()<1024);
    }

    #[test] fn summary_requires_a_valid_offline_selection() {
        let data=include_bytes!("../examples/synthetic-frames.csv");
        let mut sample=crate::frame_analysis::analyze_csv(&data[..],None).unwrap();
        sample.render_latency_ms=Some(f64::INFINITY);
        assert!(summary(&sample).unwrap().ends_with("Last reported render latency: Unavailable\r\n"));
        sample.status=Status::Live;
        assert!(summary(&sample).is_none());
        sample.status=Status::Offline;
        sample.samples=0;
        assert!(summary(&sample).is_none());
        sample.samples=1;
        sample.fps=Some(f64::NAN);
        assert!(summary(&sample).is_none());
    }

    #[test] fn no_report_for_ambiguous_pid_without_an_explicit_selection() {
        let data=b"ProcessID,SwapChainAddress,TimeInSeconds,msBetweenPresents\n1,0x1,0.010,10\n2,0x2,0.050,50\n1,0x1,0.040,30\n2,0x2,0.150,100\n";
        use crate::frame_analysis::{analyze_csv,Error};
        assert!(matches!(analyze_csv(&data[..],None),Err(Error::MultiplePids)));
        let selected=summary(&analyze_csv(&data[..],Some(2)).unwrap()).unwrap();
        assert!(selected.contains("Process ID: 2")&&selected.contains("Average rate: 13.333 FPS"));
        assert!(!selected.contains("Process ID: 1"));
    }

    #[test] fn pid_filter_never_guesses() {
        assert_eq!(optional_pid(" "),Ok(None));
        assert_eq!(optional_pid(" 321 "),Ok(Some(321)));
        for bad in ["0","-1","+1","1.1","4294967296","0x20"] { assert!(optional_pid(bad).is_err()); }
    }
    #[test] fn charts_keep_measured_spikes_and_blank_gaps() {
        let (p,scale)=plot(&[8.,70.,4.],101,71).unwrap();
        assert_eq!(scale,70.);
        assert_eq!(p,[(0,62),(50,0),(100,66)]);
        assert!(plot(&[0.,f64::NAN],100,100).is_none());
        assert_eq!(plot(&[1.;180],100,100).unwrap().0.len(),120);
    }
}
