use kse_supervisor::{supervisor::serve_stdio, SupervisorError};
use std::{
    env,
    io::{self, IsTerminal},
    process::ExitCode,
    path::PathBuf,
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
        arguments.next(),
        arguments.next(),
    ) {
        (Some(command), None, None, None, None, None, None) if command == "serve-stdio" => {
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
        (Some(command), Some(pipe_name), Some(client_pid), Some(client_sid), None, None, None)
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
        (Some(command), None, None, None, None, None, None) if command == "client-rollback" => {
            #[cfg(windows)]
            {
                return match kse_supervisor::windows_service::request_service_rollback() {
                    Ok(response) => {
                        println!("{}", response);
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("KSE supervisor rollback failed: {error}");
                        ExitCode::from(1)
                    }
                };
            }
            #[cfg(not(windows))]
            {
                eprintln!("Windows Service rollback is available only on Windows.");
                return ExitCode::from(64);
            }
        }
        (Some(command), Some(bundle_id), None, None, None, None, None)
            if command == "client-activate" =>
        {
            #[cfg(windows)]
            {
                let bundle_id = bundle_id.to_string_lossy();
                return match kse_supervisor::windows_service::request_service_activation(&bundle_id) {
                    Ok(response) => {
                        println!("{}", response);
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("KSE owner activation failed: {error}");
                        ExitCode::from(1)
                    }
                };
            }
            #[cfg(not(windows))]
            {
                eprintln!("Windows deployment activation is available only on Windows.");
                return ExitCode::from(64);
            }
        }
        (
            Some(command),
            Some(bundle_id),
            Some(source_commit),
            None,
            None,
            None,
            None,
        ) if command == "client-report-healthy" => {
            #[cfg(windows)]
            {
                let bundle_id = bundle_id.to_string_lossy();
                let source_commit = source_commit.to_string_lossy();
                return match kse_supervisor::windows_service::report_service_candidate_healthy(
                    &bundle_id,
                    &source_commit,
                ) {
                    Ok(response) => {
                        println!("{}", response);
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("KSE candidate health report failed: {error}");
                        ExitCode::from(1)
                    }
                };
            }
            #[cfg(not(windows))]
            {
                eprintln!("Windows Service candidate health is available only on Windows.");
                return ExitCode::from(64);
            }
        }
        (Some(command), None, None, None, None, None, None) if command == "client-health" => {
            #[cfg(windows)]
            {
                return match kse_supervisor::windows_service::query_service_health() {
                    Ok(response) => {
                        println!("{}", response);
                        ExitCode::SUCCESS
                    }
                    Err(error) => {
                        eprintln!("KSE supervisor health check failed: {error}");
                        ExitCode::from(1)
                    }
                };
            }
            #[cfg(not(windows))]
            {
                eprintln!("Windows Service health checks are available only on Windows.");
                return ExitCode::from(64);
            }
        }
        (
            Some(command),
            Some(_client_sid),
            Some(_service_sid),
            Some(_audit_root),
            None,
            None,
            None,
        ) if command == "service-run" => {
            #[cfg(windows)]
            {
                return match kse_supervisor::windows_service::run_service_mode() {
                    Ok(()) => ExitCode::SUCCESS,
                    Err(_) => ExitCode::from(1),
                };
            }
            #[cfg(not(windows))]
            {
                eprintln!("Windows Service Control Manager mode is available only on Windows.");
                return ExitCode::from(64);
            }
        }
        (Some(command), None, None, None, None, None, None) if command == "--version" => {
            print_version();
            ExitCode::SUCCESS
        }
        (
            Some(command),
            Some(pipe_name),
            Some(client_pid),
            Some(client_sid),
            Some(audit_root),
            Some(service_sid),
            None,
        ) if command == "serve-named-pipe-with-protected-audit" => {
            let expected_client_pid = match client_pid.to_string_lossy().parse::<u32>() {
                Ok(value) if value > 0 => value,
                _ => {
                    eprintln!("Expected client PID must be a positive integer.");
                    return ExitCode::from(64);
                }
            };
            let pipe_name = pipe_name.to_string_lossy();
            let client_sid = client_sid.to_string_lossy();
            let service_sid = service_sid.to_string_lossy();
            let audit_root = PathBuf::from(audit_root);
            match kse_supervisor::supervisor::serve_named_pipe_with_protected_audit(
                &pipe_name,
                expected_client_pid,
                &client_sid,
                &audit_root,
                &service_sid,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(SupervisorError::AuthenticationFailed) => ExitCode::from(77),
                Err(_) => ExitCode::from(1),
            }
        }
        _ => {
            eprintln!("Usage: kse-supervisor serve-stdio | serve-named-pipe <name> <client-pid> <client-sid> | serve-named-pipe-with-protected-audit <name> <client-pid> <client-sid> <audit-root> <service-sid> | service-run <client-sid> <service-sid> <audit-root> | client-health | client-activate <bundle-id> (elevated) | client-rollback | client-report-healthy <bundle-id> <source-commit> | --version");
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
