//! Command maestro is a terminal command center for coding agents.

use std::io;
use std::process;

fn main() {
    // Go's os.Args and os.Getenv carry any bytes; text that is not UTF-8 is read lossily here.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let code = maestro::cli::main(
        &args,
        io::stdin().lock(),
        io::stdout().lock(),
        io::stderr().lock(),
        getenv,
    );
    process::exit(code);
}

/// Returns the value of the environment variable `key`, or an empty string when it is not set,
/// as Go's `os.Getenv`.
fn getenv(key: &str) -> String {
    std::env::var_os(key)
        .map(|v| v.to_string_lossy().into_owned())
        .unwrap_or_default()
}
