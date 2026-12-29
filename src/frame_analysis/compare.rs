//! Matched-slice measurements for two explicit, offline PresentMon v1 recordings.
//! This is not a displayed-frame counter, alignment by scene, or an optimization test.
use super::{number,parse_chain,parse_pid,parse_record,sum,Error,Header,Lines,MAX_FRAME_MS,MAX_ROWS};
use std::io::Read;

pub const SECONDS:f64=5.0;
const EDGE_EPSILON:f64=0.000_001;
const MIN_COVERAGE_MS:f64=4_500.0;
const MAX_INTERVALS:usize=8_192;
const INTERVAL_AGREEMENT_MS:f64=0.20;

#[derive(Clone,Copy,Debug,Eq,PartialEq)]
pub enum Reject {
    InvalidTrace, MixedStreams, MetadataChanges, ShortWindow, IncompleteWindow, TooDense,
    DifferentApplication, DifferentRuntime,
}
impl From<Error> for Reject {
    fn from(_:Error)->Self{Self::InvalidTrace}
}
#[derive(Clone,Copy,Debug)]
pub struct Metrics {
    pub samples:usize,
    pub present_rate:f64,
    pub mean_ms:f64,
    pub p95_ms:f64,
    pub coverage_ms:f64,
}
pub struct Matched {pub before:Metrics,pub after:Metrics,pub metadata_complete:bool}
pub struct Run {metrics:Metrics, app:Option<String>, runtime:Option<String>, complete:bool}

#[derive(Default)]
struct IdentityLabel { known:Option<String>, missing:bool }
impl IdentityLabel{
    fn note(&mut self,cell:Option<&str>)->Result<(),Reject>{
        let value=cell.map(str::trim).filter(|s|!s.is_empty() && !s.eq_ignore_ascii_case("<unknown>") && *s!="-" &&
            !s.eq_ignore_ascii_case("other") && !s.eq_ignore_ascii_case("unknown") && !s.eq_ignore_ascii_case("n/a"));
        let Some(value)=value else{self.missing=true;return Ok(());};
        if value.len()>512 || value.chars().any(|c|c.is_control()||c=='\u{fffd}'){
            return Err(Reject::InvalidTrace);
        }
        match &self.known{
            Some(old) if !old.eq_ignore_ascii_case(value)=>return Err(Reject::MetadataChanges),
            None=>self.known=Some(value.to_owned()),_=>{},
        }
        Ok(())
    }
}

pub fn analyze(reader:impl Read)->Result<Run,Reject>{
    let mut lines=Lines::new(reader)?;
    let mut header=None;
    let (mut origin,mut previous)=(0.0,0.0);
    let mut identity=None;
    let (mut app,mut runtime)=(IdentityLabel::default(),IdentityLabel::default());
    let mut intervals=Vec::new();
    let mut endpoint=0.0;
    for row_number in 0.. {
        let Some(line)=lines.line()? else{break;};
        if row_number>=MAX_ROWS{return Err(Reject::InvalidTrace);}
        if line.trim().is_empty(){continue;}
        let row=parse_record(&line)?;
        let Some((cols,app_col,runtime_col))=&header else{
            let cols=Header::decode(&row)?;
            let index=|name:&str|row.iter().position(|v|v.trim().eq_ignore_ascii_case(name));
            let (display,legacy_runtime,new_runtime)=(index("Application"),index("Runtime"),index("PresentRuntime"));
            if legacy_runtime.is_some() && new_runtime.is_some(){return Err(Reject::InvalidTrace);}
            header=Some((cols,display,legacy_runtime.or(new_runtime)));
            continue;
        };
        if row.len()!=cols.width{return Err(Reject::InvalidTrace);}
        let get=|idx:usize|row[idx].trim();
        let id=(parse_pid(get(cols.pid)).ok_or(Reject::InvalidTrace)?,
                parse_chain(get(cols.chain)).ok_or(Reject::InvalidTrace)?);
        if identity.is_some_and(|x|x!=id){return Err(Reject::MixedStreams);}
        app.note(app_col.map(get))?;
        runtime.note(runtime_col.map(get))?;
        // PresentMon v1's TimeInSeconds is a relative PresentStart timestamp.
        let stamp=number(get(cols.stamp),0.0,1e9).ok_or(Reject::InvalidTrace)?;
        let interval=number(get(cols.interval),0.0,MAX_FRAME_MS).ok_or(Reject::InvalidTrace)?;
        if identity.is_none(){identity=Some(id);origin=stamp;previous=stamp;continue;}
        if stamp<=previous{return Err(Reject::InvalidTrace);}
        let elapsed=stamp-origin;
        if previous-origin<SECONDS-EDGE_EPSILON {
            // Validate also the interval that straddles the right edge, but
            // do not count it in the window. Filtered/dropped rows are not gaps
            // that can silently be counted as better performance.
            let expected=(stamp-previous)*1000.0;
            if interval<0.001 || (interval-expected).abs()>INTERVAL_AGREEMENT_MS{
                return Err(Reject::IncompleteWindow);
            }
            if elapsed<=SECONDS+EDGE_EPSILON{
                if intervals.len()==MAX_INTERVALS{return Err(Reject::TooDense);}
                intervals.push(interval);
                endpoint=elapsed;
            }
        }
        previous=stamp;
    }
    if identity.is_none(){return Err(Reject::InvalidTrace);}
    if previous-origin<SECONDS-EDGE_EPSILON{return Err(Reject::ShortWindow);}
    if endpoint*1000.0<MIN_COVERAGE_MS || intervals.len()<2{return Err(Reject::IncompleteWindow);}
    let n=intervals.len();
    let coverage=sum(intervals.iter().copied());
    if coverage<MIN_COVERAGE_MS-0.01 || (coverage-endpoint*1000.0).abs()>2.0{
        return Err(Reject::IncompleteWindow);
    }
    intervals.sort_unstable_by(f64::total_cmp);
    let p95=(n*95).div_ceil(100)-1;
    let metrics=Metrics{samples:n,present_rate:n as f64*1000.0/coverage,mean_ms:coverage/n as f64,
                        p95_ms:intervals[p95],coverage_ms:coverage};
    // Keep known metadata for mismatch checks, even if a different row lacked it.
    let app_complete=!app.missing;
    let runtime_complete=!runtime.missing;
    Ok(Run{metrics,app:app.known,runtime:runtime.known,
           complete:app_complete&&runtime_complete})
}

pub fn pair(before:Run,after:Run)->Result<Matched,Reject>{
    fn matching(a:&Option<String>,b:&Option<String>,mismatch:Reject)->Result<bool,Reject>{
        match (a,b){
            (Some(a),Some(b)) if !a.eq_ignore_ascii_case(b)=>Err(mismatch),
            (Some(_),Some(_))=>Ok(true),_=>Ok(false),
        }
    }
    let app=matching(&before.app,&after.app,Reject::DifferentApplication)?;
    let runtime=matching(&before.runtime,&after.runtime,Reject::DifferentRuntime)?;
    Ok(Matched{before:before.metrics,after:after.metrics,
               metadata_complete:app&&runtime&&before.complete&&after.complete})
}

pub fn self_test()->bool{
    const BEFORE:&[u8]=include_bytes!("../../examples/synthetic-compare-before.csv");
    const AFTER:&[u8]=include_bytes!("../../examples/synthetic-compare-after.csv");
    analyze(BEFORE).and_then(|b|analyze(AFTER).and_then(|a|pair(b,a))).is_ok_and(|r|{
        (r.before.samples,r.after.samples)==(50,100)&&
        (r.before.present_rate-10.0).abs()<1e-8&&(r.after.present_rate-20.0).abs()<1e-8&&
        (r.before.p95_ms,r.after.p95_ms)==(100.0,50.0)&&r.metadata_complete
    })
}

#[cfg(test)]
mod tests{
    use super::*;
    const BEFORE:&str=include_str!("../../examples/synthetic-compare-before.csv");
    const AFTER:&str=include_str!("../../examples/synthetic-compare-after.csv");
    fn run(s:&str)->Result<Run,Reject>{analyze(s.as_bytes())}
    #[test]fn rejects_zero_swap_chain_address() {
        let first = BEFORE.lines().nth(1).unwrap();
        let chain = parse_record(first).unwrap()[2].clone();
        assert!(parse_chain(&chain).is_some());
        assert!(matches!(run(&BEFORE.replace(&chain,"0x0")),Err(Reject::InvalidTrace)));
    }

    #[test]fn compares_big_endian_recording_without_bom() {
        let be: Vec<u8> = BEFORE.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let same = pair(analyze(be.as_slice()).unwrap(), run(BEFORE).unwrap()).unwrap();
        assert_eq!(same.before.samples, same.after.samples);
        assert_eq!(same.before.present_rate, same.after.present_rate);
        let oversized = format!("{BEFORE}{}", "\u{3000}".repeat(super::super::MAX_LINE_CHARS + 1));
        assert!(matches!(run(&oversized), Err(Reject::InvalidTrace)));
    }


    #[test]fn damaged_unused_column_does_not_produce_comparison_metrics() {
        let control = BEFORE.lines().enumerate().map(|(i, row)| {
            if i == 0 { format!("{row},Notes\n") } else { format!("{row},ok\n") }
        }).collect::<String>();
        assert!(run(&control).is_ok());
        let target = control.find(",ok").unwrap() + 1;
        let mut bad = control.into_bytes();
        bad[target] = 0xff;
        assert!(matches!(analyze(bad.as_slice()), Err(Reject::InvalidTrace)));
    }

    #[test]fn compares_equal_elapsed_slices_at_different_timestamps_and_pids(){assert!(self_test());}
    #[test]fn second_process_or_chain_is_never_silently_discarded(){
        for extra in ["SyntheticDemo.exe,99,0x4,DXGI,11.0,100\n","SyntheticDemo.exe,17,0x9,DXGI,11.0,100\n"]{
            assert!(matches!(run(&(BEFORE.to_owned()+extra)),Err(Reject::MixedStreams)));
        }
    }
    #[test]fn application_and_runtime_must_not_conflict(){
        let other=AFTER.replace("SyntheticDemo.exe","Other.exe");
        let runtime=AFTER.replace("DXGI","D3D9");
        assert!(matches!(pair(run(BEFORE).unwrap(),run(&other).unwrap()),Err(Reject::DifferentApplication)));
        assert!(matches!(pair(run(BEFORE).unwrap(),run(&runtime).unwrap()),Err(Reject::DifferentRuntime)));
        let flipped=AFTER.replacen("DXGI","D3D9",1);
        assert!(matches!(run(&flipped),Err(Reject::MetadataChanges)));
    }
    #[test]fn omitted_metadata_is_explicit_instead_of_claiming_a_match(){
        let blank=AFTER.replace("DXGI","");
        assert!(!pair(run(BEFORE).unwrap(),run(&blank).unwrap()).unwrap().metadata_complete);
    }
    #[test]fn placeholder_metadata_is_case_insensitive(){
        let placeholder=AFTER.replace("DXGI"," <UnKnOwN> ");
        let result=pair(run(BEFORE).unwrap(),run(&placeholder).unwrap()).unwrap();
        assert!(!result.metadata_complete);

        let app_placeholder=AFTER.replace("SyntheticDemo.exe"," <UNKNOWN> ");
        let result=pair(run(BEFORE).unwrap(),run(&app_placeholder).unwrap()).unwrap();
        assert!(!result.metadata_complete);

        let actual_conflict=AFTER.replace("DXGI","Vulkan");
        assert!(matches!(pair(run(BEFORE).unwrap(),run(&actual_conflict).unwrap()),
            Err(Reject::DifferentRuntime)));
    }
    #[test]fn short_and_missing_present_rows_are_distinct_failures(){
        let short=BEFORE.lines().take(35).collect::<Vec<_>>().join("\n");
        assert!(matches!(run(&short),Err(Reject::ShortWindow)));
        let gap=BEFORE.lines().enumerate().filter(|(i,_)|*i!=5)
            .map(|(_,line)|line).collect::<Vec<_>>().join("\n");
        assert!(matches!(run(&gap),Err(Reject::IncompleteWindow)));
    }
    #[test]fn fractional_endpoint_does_not_count_an_interval_crossing_boundary(){
        let rows=(0..51).map(|i|format!("17,0x4,{:.6},101\n",i as f64*0.101)).collect::<String>();
        let text="ProcessID,SwapChainAddress,TimeInSeconds,MsBetweenPresents\n".to_owned()+&rows;
        let result=run(&text).unwrap();
        assert_eq!(result.metrics.samples,49);
        assert!((result.metrics.coverage_ms-4_949.0).abs()<1e-9);
        assert_eq!(result.metrics.p95_ms,101.0);
    }
    #[test]fn nearest_rank_p95_and_coverage_are_not_display_fps() {
        let mut seconds=0.0;
        let mut text="ProcessID,SwapChainAddress,TimeInSeconds,MsBetweenPresents\n17,0x4,0.0,0\n".to_owned();
        for i in 0..104 {
            let ms=if i%2==0{40}else{60};
            seconds+=ms as f64/1000.;
            text.push_str(&format!("17,0x4,{seconds:.6},{ms}\n"));
        }
        let m=run(&text).unwrap().metrics;
        assert_eq!((m.samples,m.present_rate,m.mean_ms,m.p95_ms,m.coverage_ms),(100,20.,50.,60.,5000.));
    }
    #[test]fn density_cap_is_explicit() {
        let rows=(0..10002).map(|i|format!("17,0x4,{:.6},0.5\n",i as f64*0.0005)).collect::<String>();
        let text="ProcessID,SwapChainAddress,TimeInSeconds,MsBetweenPresents\n".to_owned()+&rows;
        assert!(matches!(run(&text),Err(Reject::TooDense)));
    }
    #[test]fn supports_the_analysis_library_unicode_decoder() {
        let mut bytes=vec![0xff,0xfe];
        bytes.extend(BEFORE.encode_utf16().flat_map(u16::to_le_bytes));
        let m=analyze(&bytes[..]).unwrap().metrics;
        assert_eq!(m.samples,50);
    }
    #[test]fn invalid_trace_never_uses_an_alternate_clock_or_silent_error(){
        assert!(matches!(run(&BEFORE.replacen("TimeInSeconds","CPUStartTime",1)),Err(Reject::InvalidTrace)));
        assert!(matches!(run(&BEFORE.replacen(",100",",NaN",1)),Err(Reject::InvalidTrace)));
        let duplicate=BEFORE.lines().nth(2).unwrap();
        let dup=BEFORE.lines().take(3).collect::<Vec<_>>().join("\n")+"\n"+duplicate;
        assert!(matches!(run(&dup),Err(Reject::InvalidTrace)));
    }
}
