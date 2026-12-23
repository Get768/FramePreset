//! Portable input rules for local recording paths, PID filters, and plot geometry.

pub fn local_csv_parts(path:&str)->Option<(&str,Vec<&str>)> {
    let b=path.as_bytes();
    if b.len()<8 || b.len()>4096 || !b[0].is_ascii_alphabetic() || b[1]!=b':' || b[2]!=b'\\' {
        return None;
    }
    let parts=path[3..].split('\\').collect::<Vec<_>>();
    if parts.len()>80 || !parts.iter().all(|p|legal(p)) { return None; }
    let (_,ext)=parts.last()?.rsplit_once('.')?;
    if !ext.eq_ignore_ascii_case("csv"){ return None; }
    Some((&path[..3],parts))
}

fn legal(part:&str)->bool {
    if part.is_empty() || part.ends_with(['.',' ']) || part.len()>255*4 ||
        part.chars().any(|c|c.is_control() || "<>:\"|?*/".contains(c)) { return false; }
    let base=part.split('.').next().unwrap_or("").trim_end_matches(' ').to_ascii_uppercase();
    if matches!(base.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$") { return false; }
    if let Some(tail)=base.strip_prefix("COM").or_else(||base.strip_prefix("LPT")) {
        if matches!(tail,"0"|"1"|"2"|"3"|"4"|"5"|"6"|"7"|"8"|"9"|"¹"|"²"|"³"){ return false; }
    }
    true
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
