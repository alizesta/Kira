//! Typed command grammar for `run`: argument lists only, never a shell string.
#[derive(Debug, Eq, PartialEq)]
pub enum CommandError {
    Empty,
    NotAllowed,
    UnsafeArgument(String),
}

#[derive(Debug, Eq, PartialEq)]
pub struct RunCommand {
    pub program: &'static str,
    pub args: Vec<String>,
}

fn unsafe_arg(a: &str) -> bool {
    a.contains('\0')
        || a.contains("..")
        || a.starts_with('/')
        || a.starts_with('\\')
        || a.chars().nth(1) == Some(':')
}

/// Allowed: `python -m unittest|pytest|compileall|py_compile …` and `cargo check|test|clippy|fmt`.
pub fn parse_run(argv: &[String]) -> Result<RunCommand, CommandError> {
    let [head, rest @ ..] = argv else {
        return Err(CommandError::Empty);
    };
    let program: &'static str = match head.as_str() {
        "python" | "python3" | "py" => "python",
        "cargo" => "cargo",
        _ => return Err(CommandError::NotAllowed),
    };
    match program {
        "python" => {
            let ok = matches!(rest, [m, module, ..]
                if m == "-m" && ["unittest", "pytest", "compileall", "py_compile"].contains(&module.as_str()));
            if !ok {
                return Err(CommandError::NotAllowed);
            }
        }
        _ => {
            if !matches!(
                rest.first().map(String::as_str),
                Some("check" | "test" | "clippy" | "fmt")
            ) {
                return Err(CommandError::NotAllowed);
            }
        }
    }
    if let Some(bad) = rest.iter().skip(1).find(|a| unsafe_arg(a)) {
        return Err(CommandError::UnsafeArgument(bad.clone()));
    }
    Ok(RunCommand {
        program,
        args: rest.to_vec(),
    })
}
