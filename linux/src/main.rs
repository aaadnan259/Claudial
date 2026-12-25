//! Entry point for Claudial on Linux: command-line flags, diagnostics, installer, snapshots and the GTK4 app.

#![allow(clippy::too_many_arguments)]

mod alerts;
mod config;
mod data;
mod model;
#[cfg(test)]
mod parity_tests;
mod platform;
mod ui;

use std::path::PathBuf;

fn print_help() {
    println!(
        "Claudial {} — Your Claude plan limits, always in view.\n\n\
         Usage:\n\
         \tclaudial                   Run in the top bar (clicking opens the details card)\n\
         \tclaudial --demo            Run with synthetic demo numbers (never writes settings)\n\
         \tclaudial --window          Keep the details card open as a normal window\n\
         \tclaudial --diagnose        Check Claude Code sign-in and connectivity in the terminal\n\
         \tclaudial --install         Install to ~/.local/bin, desktop menu, and autostart\n\
         \tclaudial --uninstall       Remove installed binary, icons, desktop entry, and autostart\n\
         \tclaudial --snapshot <dir>  Render demo card PNGs headlessly into <dir>\n\
         \tclaudial --version         Print version and exit\n",
        config::VERSION
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "--help" || a == "-h") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("{}", config::VERSION);
        return;
    }
    if args.iter().any(|a| a == "--diagnose") {
        std::process::exit(platform::diagnose::run());
    }
    if args.iter().any(|a| a == "--install") {
        std::process::exit(platform::install::install());
    }
    if args.iter().any(|a| a == "--uninstall") {
        std::process::exit(platform::install::uninstall());
    }
    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let Some(dir) = args.get(pos + 1) else {
            eprintln!("Usage: claudial --snapshot <output-dir>");
            std::process::exit(2);
        };
        if let Err(e) = ui::app::snapshot(&PathBuf::from(dir)) {
            eprintln!("Snapshot failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    let demo = args.iter().any(|a| a == "--demo");
    let window_mode = args.iter().any(|a| a == "--window");

    if let Err(e) = ui::app::run(demo, window_mode) {
        logf!("ERROR start-up failed: {e}");
        eprintln!("Claudial couldn't start: {e}");
        std::process::exit(1);
    }
}
