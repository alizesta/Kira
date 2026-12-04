use kse_supervisor::{supervisor::serve_stdio, SupervisorError};
use zeroize::Zeroize;
use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

fn main() -> ExitCode {
    let mut arguments = env::args_os();
    let _program = arguments.next();

    match (arguments.next(), arguments.next()) {
        (Some(command), None) if command == "serve-stdio" => {
            let stdin = io::stdin();
            let stdout = io::stdout();
            if stdin.is_terminal() || stdout.is_terminal() {
                eprintln!("KSE supervisor requires inherited private stdin/stdout pipes.");
                return ExitCode::from(64);
            }
            let mut input = stdin.lock();
            let mut output = stdout.lock();
            match serve_stdio(&mut input, &mut output) {
                Ok(()) => ExitCode::SUCCESS,
                Err(SupervisorError::AuthenticationFailed) => ExitCode::from(77),
                Err(_) => ExitCode::from(1),
            }
        }
        (Some(command), None) if command == "--version" => {
            println!("kse-supervisor 0.1.0 (IPC protocol v1; execution disabled)");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Usage: kse-supervisor serve-stdio | --version");
            ExitCode::from(64)
        }
    }
}
