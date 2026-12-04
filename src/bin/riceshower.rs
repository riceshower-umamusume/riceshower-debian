use clap::Parser;

#[cfg(unix)]
fn restore_sigpipe() {
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}

#[cfg(not(unix))]
fn restore_sigpipe() {}

fn main() -> anyhow::Result<()> {
    restore_sigpipe();
    noctalia_setup::commands::run(noctalia_setup::cli::Cli::parse())
}
