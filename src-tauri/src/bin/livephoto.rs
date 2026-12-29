//! The command line of LivePhoto Studio. See `cli.rs`.
fn main() {
    std::process::exit(livephoto_studio_lib::run_command_line(std::env::args().skip(1).collect()));
}
