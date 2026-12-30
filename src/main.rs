#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod csv_model;
mod compare_copy;
mod design;
mod frame_analysis;
mod i18n;
mod model;
mod steam_discovery;
#[cfg(windows)]
mod windows_abi;
mod prefs_model;
mod preset_copy;
mod preset_planner;
#[cfg(windows)]
mod native;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut language=None;
    if let Some(position)=args.iter().position(|v|v=="--language") {
        language=args.get(position+1).and_then(|v|v.to_str()).and_then(i18n::id);
        if language.is_none() { eprintln!("Unsupported locale. Choose a language from the app."); return ExitCode::from(2); }
        args.drain(position..=position+1);
    }
    if args.len() == 2 && args[0] == "--scan-game-folder" {
        use steam_discovery::standalone_catalog::scan;
        return match scan(std::path::Path::new(&args[1])) {
            Ok(rows) => {
                for row in &rows { println!("{:?}\t{:?}", row.hint, row.executable); }
                println!("Standalone monitoring candidates: {} (no settings changed)", rows.len());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("Folder scan refused: {error:?}");
                ExitCode::from(2)
            }
        };
    }
    if args.len() == 2 && args[0] == "--standalone-unity-check" {
        return if steam_discovery::standalone_unity_monitor_hint(std::path::Path::new(&args[1])) {
            println!("Unity standalone x64: monitoring only");
            ExitCode::SUCCESS
        } else {
            eprintln!("No supported standalone Unity evidence.");
            ExitCode::from(2)
        };
    }
    if args.len() == 1 && args[0] == "--self-test" {
        return if model::self_test() {
            println!("FramePreset Rust: arithmetic and window placement OK");
            ExitCode::SUCCESS
        } else {
            ExitCode::from(3)
        };
    }
    if args.len() == 1 && args[0] == "--csv-self-test" {
        let data=include_bytes!("../examples/synthetic-frames.csv");
        match frame_analysis::analyze_csv(&data[..],None) {
            Ok(sample) if sample.status==frame_analysis::Status::Offline && sample.samples>=5 && sample.fps.is_some()
                && csv_model::plot(&sample.history_ms,200,80).is_some()=>{
                println!("FramePreset Rust: recorded frame interval analysis and chart OK");
                return ExitCode::SUCCESS;
            }
            _=>return ExitCode::from(3),
        }
    }
    if args.len()==1 && args[0]=="--steam-self-test" {
        use steam_discovery::{discover_steam,LauncherPath,ProfileStatus};
        let Ok(current)=std::env::current_dir() else{return ExitCode::from(3);};
        let report=discover_steam(&[LauncherPath::SteamLibrary(current.join("examples/steam-fixture"))]);
        if report.games.len()==1 && report.games[0].app_id==989_898_901
            && matches!(report.games[0].profile,ProfileStatus::Unsupported) && report.issues.is_empty() {
            println!("FramePreset Rust: read-only Steam fixture OK");
            return ExitCode::SUCCESS;
        }
        return ExitCode::from(3);
    }
    if args.len() == 1 && args[0] == "--version" {
        println!("FramePreset Rust {} (preview)", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    if args.len()==1 && args[0]=="--csv-export-self-test" {
        let data=include_bytes!("../examples/synthetic-frames.csv");
        let text=frame_analysis::analyze_csv(&data[..],None).ok().and_then(|sample|csv_model::summary(&sample));
        return if text.is_some_and(|s|s.contains("Average rate: 61.350 FPS")&&s.contains("0.1% low: Unavailable")) {
            println!("FramePreset Rust: offline summary formatting OK");
            ExitCode::SUCCESS
        }else{ExitCode::from(3)};
    }
    if args.len()==1 && args[0]=="--compare-self-test" {
        return if frame_analysis::compare::self_test(){
            println!("FramePreset Rust: matched offline trace measurements OK");
            ExitCode::SUCCESS
        }else{ExitCode::from(3)};
    }
    let smoke=args.len()==1 && args[0]=="--gui-smoke";
    let compare_with_hud=args.first().is_some_and(|arg|arg=="--compare-hud-gui-smoke");
    let compares=if args.len()==3 && (args[0]=="--compare-gui-smoke" || compare_with_hud) {
        args[1].to_str().zip(args[2].to_str()).map(|(before,after)|(before.to_owned(),after.to_owned()))
    }else{None};
    let csv_export_smoke=args.len()==1 && args[0]=="--csv-export-gui-smoke";
    let pair=|flag:&str| if args.len()==3 && args[0]==flag {
        args[1].to_str().and_then(|n|n.parse::<u32>().ok())
            .zip(args[2].to_str().and_then(|n|n.parse::<u32>().ok()))
            .filter(|&(a,b)|a>4 && b>4 && a!=b && a!=std::process::id() && b!=std::process::id())
    } else {None};
    let fixtures=pair("--foreground-smoke");
    let lifetime_fixtures=pair("--hud-minimize-foreground-smoke");
    let hud_lifetime=(args.len()==1 && args[0]=="--hud-minimize-smoke") || lifetime_fixtures.is_some();
    let csv_smoke=if args.len()==2 && args[0]=="--csv-gui-smoke" {args[1].to_str().map(str::to_owned)}else{None};
    let steam_smoke=if args.len()==2 && args[0]=="--steam-gui-smoke" {Some(std::path::PathBuf::from(&args[1]))}else{None};
    let preset_smoke=args.len()==1 && args[0]=="--preset-gui-smoke";
    let test=smoke || fixtures.is_some() || csv_smoke.is_some() || steam_smoke.is_some() || preset_smoke
        || csv_export_smoke || hud_lifetime || compares.is_some();
    if !args.is_empty() && !test {
        eprintln!("Usage: FramePreset [--version | --self-test | --gui-smoke | --hud-minimize-smoke | --hud-minimize-foreground-smoke PID_A PID_B | --foreground-smoke PID_A PID_B | --csv-self-test | --csv-gui-smoke FILE | --csv-export-self-test | --csv-export-gui-smoke | --compare-self-test | --compare-gui-smoke BEFORE AFTER | --compare-hud-gui-smoke BEFORE AFTER | --standalone-unity-check EXE | --steam-self-test | --steam-gui-smoke LIBRARY | --preset-gui-smoke] [--language LOCALE]");
        return ExitCode::from(2);
    }
    #[cfg(windows)]
    {
        let comparison=compares.map(|(before,after)|native::ComparisonFixture{before,after,with_hud:compare_with_hud});
        match native::open(test,language,fixtures,csv_smoke,steam_smoke,preset_smoke,csv_export_smoke,hud_lifetime,lifetime_fixtures,comparison) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                if !test {
                    native::report_error(&error);
                }
                eprintln!("{error}");
                ExitCode::from(3)
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = language;
        eprintln!("The native desktop preview requires Windows x64.");
        ExitCode::from(2)
    }
}
