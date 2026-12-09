//! sigmaos-ed — ed(1)-compatible CLI.

use sigmaos_ed::run;
use std::env;
use std::io::{self, BufReader, BufWriter};
use std::process::ExitCode;

const USAGE: &str = "ed [OPTIONS] [FILE]
The standard editor.

Options:
  -h, --help    show this help
  -V, --version show version
";

fn main() -> ExitCode {
    let mut files = Vec::new();
    for a in env::args().skip(1) {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "-V" | "--version" => {
                println!("ed 0.1.0 (SigmaOS)");
                return ExitCode::SUCCESS;
            }
            _ if a.starts_with('-') => {
                eprintln!("ed: invalid option: {a}");
                return ExitCode::from(1);
            }
            _ => files.push(a),
        }
    }
    if files.len() > 1 {
        eprintln!("ed: too many files");
        return ExitCode::from(1);
    }
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = BufReader::new(stdin.lock());
    let mut out = BufWriter::new(stdout.lock());
    match run(&mut input, &mut out, &files) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ed: {e}");
            ExitCode::from(1)
        }
    }
}
