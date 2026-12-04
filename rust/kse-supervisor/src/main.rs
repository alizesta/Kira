use kse_supervisor::{supervisor::serve_stdio, SupervisorError};
use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
};

fn main() -> ExitCode {
    let mut arguments = env::args_os();
    let _program = arguments.next();

    match (
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
        arguments.next(),
    ) {
        (Some(command), None, None, None, None) if command == "serve-stdio" => {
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
        (Some(command), Some(pipe_name), Some(client_pid), Some(client_sid), None)
            if command == "serve-named-pipe" =>
        {
            let expected_client_pid = match client_pid.to_string_lossy().parse::<u32>() {
                Ok(value) if value > 0 => value,
                _ => {
                    eprintln!("Expected client PID must be a positive integer.");
                    return ExitCode::from(64);
                }
            };
            let pipe_name = pipe_name.to_string_lossy();
            let client_sid = client_sid.to_string_lossy();
            match kse_supervisor::supervisor::serve_named_pipe(
                &pipe_name,
                expected_client_pid,
                &client_sid,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(SupervisorError::AuthenticationFailed) => ExitCode::from(77),
                Err(_) => ExitCode::from(1),
            }
        }
        (Some(command), None, None, None, None) if command == "--version" => {
            print_version();
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("Usage: kse-supervisor serve-stdio | serve-named-pipe <name> <client-pid> <client-sid> | --version");
            ExitCode::from(64)
        }
    }
}


#[cfg(windows)]
fn print_version() {
    println!("kse-supervisor 0.1.0 (IPC v1; Windows named-pipe backend enabled; privileged execution disabled)");
}

#[cfg(not(windows))]
fn print_version() {
    println!("kse-supervisor 0.1.0 (IPC v1; Windows named-pipe backend unavailable on this target; privileged execution disabled)");
}
