fn main() -> std::process::ExitCode {
    flesh_cli::run(std::env::args().skip(1)).unwrap_or(9.into())
}
