// SPDX-License-Identifier: MIT
// SPDX-FileCopyrightText: 2026 Nick Volpison (aka Nelson Volpiano Neto) and contributors

//! Roadmap step 6: paint a big image on a small RAM budget and report what it cost.
//! The work is in `tile_undo::measure`; this file only reads the command line and prints.

use std::io::Write;
use tile_undo::measure::{self, Command};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match measure::parse_args(&args) {
        Ok(Command::Help) => {
            print!("{}", measure::HELP);
            return;
        }
        Ok(Command::Run(options)) => options,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };

    if cfg!(debug_assertions) {
        eprintln!("Warning: this is a debug build. The times mean nothing. Use --release.");
    }

    let mut progress = |line: &str| {
        eprintln!("{line}");
        let _ = std::io::stderr().flush();
    };
    match measure::run(&options, &mut progress) {
        Ok(results) => {
            println!("{}", measure::render_markdown(&options, &results));
            if !results.ok() {
                eprintln!("The check found wrong pixels. See the report above.");
                std::process::exit(1);
            }
        }
        Err(message) => {
            eprintln!("The test stopped: {message}");
            std::process::exit(1);
        }
    }
}
