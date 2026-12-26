//! Exit 0 = clean, 1 = violations, 2 = the check could not run (never a silent pass).
use aone_dev_checks::run_repository_check;
use std::path::PathBuf;

fn main() {
    let repo = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
    });
    match run_repository_check(&repo) {
        Ok(errors) => {
            for error in &errors {
                println!("VIOLATION: {error}");
            }
            println!(
                "dependency-direction: {} ({} violation(s))",
                if errors.is_empty() { "OK" } else { "FAIL" },
                errors.len()
            );
            std::process::exit(if errors.is_empty() { 0 } else { 1 });
        }
        Err(error) => {
            eprintln!("dependency-direction: cannot run: {error}");
            std::process::exit(2);
        }
    }
}
