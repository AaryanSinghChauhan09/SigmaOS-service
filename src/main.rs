#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-service — systemd service record tool.

use service as lib;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!("usage: sigmaos-service <cmd> [args]");
    eprintln!("  list [--all]             list units with state");
    eprintln!("  show <unit>              detailed record");
    eprintln!("  summary                  state counts");
    std::process::exit(2);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "list" => {
            let all = args.iter().any(|a| a == "--all" || a == "-a");
            let units = lib::list_units(all);
            for u in units {
                println!(
                    "{:<45} {:<10} {:<8} {}",
                    u.unit,
                    u.state().as_str(),
                    u.sub_state,
                    u.description
                );
            }
            ExitCode::SUCCESS
        }
        "show" if args.len() == 3 => match lib::show(&args[2]) {
            Some(r) => {
                println!("unit: {}", r.unit);
                println!("  description: {}", r.description);
                println!(
                    "  state: {} ({}/{})",
                    r.state().as_str(),
                    r.active_state,
                    r.sub_state
                );
                println!("  load: {}  file: {}", r.load_state, r.unit_file_state);
                println!(
                    "  pid: {}  result: {}  restart: {}",
                    r.main_pid, r.result, r.restart
                );
                println!(
                    "  memory: {} bytes  cpu: {}ns  tasks: {}",
                    r.memory_current, r.cpu_usage_nsec, r.tasks_current
                );
                println!("  fragment: {}", r.fragment_path);
                ExitCode::SUCCESS
            }
            None => {
                eprintln!("error: cannot query {}", args[2]);
                ExitCode::FAILURE
            }
        },
        "summary" => {
            let units = lib::list_units(true);
            let s = lib::summarize(&units);
            let total: usize = s.values().sum();
            for (state, n) in &s {
                println!(
                    "{:<14} {:>4}  ({:.0}%)",
                    state.as_str(),
                    n,
                    *n as f64 * 100.0 / total.max(1) as f64
                );
            }
            println!("{:<14} {:>4}", "total", total);
            ExitCode::SUCCESS
        }
        _ => usage(),
    }
}
