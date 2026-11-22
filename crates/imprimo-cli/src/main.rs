//! Command line: imprimo-cli input.pdf output.pdf --set mode=booklet --set bleed=3

use imprimo_core::export::impose_file;
use imprimo_core::{i18n, Settings};

fn usage() -> ! {
    eprintln!(
        "usage: imprimo-cli INPUT.pdf OUTPUT.pdf [--set KEY=VALUE]... [--lang sk|en]\n\n\
         a setting, e.g. mode=booklet, sheet_w=320, duplex=true\n\
         settings: {}",
        Settings::field_names().join(", ")
    );
    std::process::exit(2)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut pos = vec![];
    let mut s = Settings::default();
    while let Some(a) = args.next() {
        match a.as_str() {
            "--set" => {
                let kv = args.next().unwrap_or_else(|| usage());
                let (k, v) = kv.split_once('=').unwrap_or_else(|| usage());
                if let Err(e) = s.set_field(k, v) {
                    eprintln!("Error: {e}");
                    std::process::exit(2);
                }
            }
            "--lang" => i18n::set_language(&args.next().unwrap_or_else(|| usage())),
            "-h" | "--help" => usage(),
            _ if a.starts_with("--set=") => {
                let (k, v) = a[6..].split_once('=').unwrap_or_else(|| usage());
                if let Err(e) = s.set_field(k, v) {
                    eprintln!("Error: {e}");
                    std::process::exit(2);
                }
            }
            _ => pos.push(a),
        }
    }
    if pos.len() != 2 {
        usage();
    }
    match impose_file(&pos[0], &pos[1], &s) {
        Ok(plan) => {
            for w in &plan.warnings {
                println!("Warning: {w}");
            }
            println!(
                "{} | sheets: {} | PDF pages: {} | usage {:.0}%",
                plan.summary(&s),
                plan.n_sheets,
                plan.sides.len(),
                plan.utilization() * 100.0
            );
        }
        Err(e) => {
            eprintln!("Error: {e}");
            std::process::exit(1);
        }
    }
}
