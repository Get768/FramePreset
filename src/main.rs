#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod design;
mod i18n;
mod model;
#[cfg(windows)]
mod native;

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut language=None;
    if let Some(position)=args.iter().position(|v|v=="--language") {
        language=args.get(position+1).and_then(|v|v.to_str()).and_then(i18n::id);
        if language.is_none() { eprintln!("Use --language en-US or --language ru."); return ExitCode::from(2); }
        args.drain(position..=position+1);
    }
    if args.len() == 1 && args[0] == "--self-test" {
        return if model::self_test() {
            println!("FramePreset Rust: arithmetic and window placement OK");
            ExitCode::SUCCESS
        } else {
            ExitCode::from(3)
        };
    }
    if args.len() == 1 && args[0] == "--version" {
        println!("FramePreset Rust {} (preview)", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    let smoke=args.len()==1 && args[0]=="--gui-smoke";
    let fixtures=if args.len()==3 && args[0]=="--foreground-smoke" {
        args[1].to_str().and_then(|n|n.parse::<u32>().ok())
            .zip(args[2].to_str().and_then(|n|n.parse::<u32>().ok()))
            .filter(|&(a,b)|a>4 && b>4 && a!=b && a!=std::process::id() && b!=std::process::id())
    } else {None};
    if !args.is_empty() && !smoke && fixtures.is_none() {
        eprintln!("Usage: FramePreset [--version | --self-test | --gui-smoke | --foreground-smoke PID_A PID_B] [--language en-US|ru]");
        return ExitCode::from(2);
    }
    #[cfg(windows)]
    {
        match native::open(smoke || fixtures.is_some(),language,fixtures) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                if !smoke && fixtures.is_none() {
                    native::report_error(&error);
                }
                eprintln!("{error}");
                ExitCode::from(3)
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (smoke,language,fixtures);
        eprintln!("The native desktop preview requires Windows x64.");
        ExitCode::from(2)
    }
}
