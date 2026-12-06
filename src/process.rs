use anyhow::{Context, Result};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub success: bool,
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

fn normalized_path() -> OsString {
    let mut paths =
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect::<Vec<_>>();
    for directory in [
        "/usr/local/sbin",
        "/usr/local/bin",
        "/usr/sbin",
        "/usr/bin",
        "/sbin",
        "/bin",
    ]
    .into_iter()
    .rev()
    {
        let path = std::path::PathBuf::from(directory);
        if !paths.contains(&path) {
            paths.insert(0, path);
        }
    }
    std::env::join_paths(paths).unwrap_or_else(|_| {
        OsString::from("/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
    })
}

pub trait Runner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput>;
    fn run_with_stdin(&self, program: &str, args: &[&str], input: &str) -> Result<CommandOutput>;
    fn run_with_timeout(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        let mut command = Command::new(program);
        command
            .env("PATH", normalized_path())
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("starting {program}"))?;
        let stdout_reader =
            spawn_pipe_reader(child.stdout.take().context("capturing subprocess stdout")?);
        let stderr_reader =
            spawn_pipe_reader(child.stderr.take().context("capturing subprocess stderr")?);
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                let stdout = collect_pipe_reader(stdout_reader, "stdout")?;
                let stderr = collect_pipe_reader(stderr_reader, "stderr")?;
                return Ok(command_output_parts(status, stdout, stderr));
            }
            if started.elapsed() >= timeout {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(not(unix))]
                {
                    let _ = child.kill();
                }
                let status = child
                    .wait()
                    .with_context(|| format!("reaping timed-out {program}"))?;
                let stdout = collect_pipe_reader(stdout_reader, "stdout")?;
                let stderr = collect_pipe_reader(stderr_reader, "stderr")?;
                let mut result = command_output_parts(status, stdout, stderr);
                let details = result.stderr.trim();
                result.stderr = if details.is_empty() {
                    format!("timed out after {}s", timeout.as_secs())
                } else {
                    format!("timed out after {}s; {details}", timeout.as_secs())
                };
                result.stdout.clear();
                result.success = false;
                result.code = None;
                return Ok(result);
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn run_streaming(
        &self,
        program: &str,
        args: &[&str],
        _timeout: Duration,
    ) -> Result<CommandOutput> {
        self.run(program, args)
    }

    fn run_streaming_env(
        &self,
        program: &str,
        args: &[&str],
        _env: &[(String, String)],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        self.run_streaming(program, args, timeout)
    }
}

fn configure_build_command(command: &mut Command, env: &[(String, String)]) {
    command.envs(env.iter().map(|(key, value)| (key, value)));
    for variable in [
        "GCC_EXEC_PREFIX",
        "COMPILER_PATH",
        "RUSTFLAGS",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        command.env_remove(variable);
    }
}

pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
        let output = Command::new(program)
            .env("PATH", normalized_path())
            .args(args)
            .output()
            .with_context(|| format!("starting {program}"))?;
        Ok(command_output(output))
    }

    fn run_with_stdin(&self, program: &str, args: &[&str], input: &str) -> Result<CommandOutput> {
        let mut child = Command::new(program)
            .env("PATH", normalized_path())
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("starting {program}"))?;
        let stdout_reader =
            spawn_pipe_reader(child.stdout.take().context("capturing subprocess stdout")?);
        let stderr_reader =
            spawn_pipe_reader(child.stderr.take().context("capturing subprocess stderr")?);
        let write_result = if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(input.as_bytes())
                .with_context(|| format!("writing stdin for {program}"))
        } else {
            Ok(())
        };
        let status = child
            .wait()
            .with_context(|| format!("waiting for {program}"))?;
        let stdout = collect_pipe_reader(stdout_reader, "stdout")?;
        let stderr = collect_pipe_reader(stderr_reader, "stderr")?;
        write_result?;
        Ok(command_output_parts(status, stdout, stderr))
    }

    fn run_streaming(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        self.run_streaming_env(program, args, &[], timeout)
    }

    fn run_streaming_env(
        &self,
        program: &str,
        args: &[&str],
        env: &[(String, String)],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        let mut command = Command::new(program);
        command.env("PATH", normalized_path()).args(args);
        configure_build_command(&mut command, env);
        command.stdout(Stdio::inherit()).stderr(Stdio::inherit());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        let mut child = command
            .spawn()
            .with_context(|| format!("starting {program}"))?;
        let started = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(CommandOutput {
                    success: status.success(),
                    code: status.code(),
                    stdout: String::new(),
                    stderr: String::new(),
                });
            }
            if started.elapsed() >= timeout {
                #[cfg(unix)]
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(not(unix))]
                {
                    let _ = child.kill();
                }
                let _ = child.wait();
                return Ok(CommandOutput {
                    success: false,
                    code: None,
                    stdout: String::new(),
                    stderr: format!("timed out after {}s", timeout.as_secs()),
                });
            }
            thread::sleep(Duration::from_millis(50));
        }
    }
}

fn spawn_pipe_reader<R>(mut pipe: R) -> thread::JoinHandle<std::io::Result<Vec<u8>>>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut output = Vec::new();
        pipe.read_to_end(&mut output)?;
        Ok(output)
    })
}

fn collect_pipe_reader(
    reader: thread::JoinHandle<std::io::Result<Vec<u8>>>,
    stream: &str,
) -> Result<Vec<u8>> {
    reader
        .join()
        .map_err(|_| anyhow::anyhow!("{stream} reader thread panicked"))?
        .with_context(|| format!("reading subprocess {stream}"))
}

fn command_output_parts(
    status: std::process::ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
) -> CommandOutput {
    CommandOutput {
        success: status.success(),
        code: status.code(),
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
    }
}

fn command_output(output: std::process::Output) -> CommandOutput {
    CommandOutput {
        success: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

pub struct SudoRunner<R> {
    inner: R,
    kitty: bool,
}

impl<R: Runner> SudoRunner<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            kitty: std::env::var_os("KITTY_WINDOW_ID").is_some(),
        }
    }
}

fn sudo_prefix(program: &str, kitty: bool) -> Vec<String> {
    let mut prefix = if kitty {
        ["kitty", "--wait", "-e", "sudo", "--"]
            .map(str::to_string)
            .to_vec()
    } else {
        ["sudo", "--"].map(str::to_string).to_vec()
    };
    prefix.push(program.to_string());
    prefix
}

fn polkit_prefix(program: &str) -> Vec<String> {
    ["pkexec", "--disable-internal-agent", program]
        .map(str::to_string)
        .to_vec()
}

fn gui_polkit_enabled() -> bool {
    std::env::var_os("RICESHOWER_GUI_POLKIT").is_some()
}

fn privileged_command(program: &str, args: &[&str], kitty: bool) -> Vec<String> {
    let mut full = if gui_polkit_enabled() {
        polkit_prefix(program)
    } else {
        sudo_prefix(program, kitty)
    };
    full.extend(args.iter().map(|arg| (*arg).to_string()));
    full
}

impl<R: Runner> Runner for SudoRunner<R> {
    fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
        let full = privileged_command(program, args, self.kitty);
        let tail = full[1..].iter().map(String::as_str).collect::<Vec<_>>();
        self.inner.run(&full[0], &tail)
    }

    fn run_with_stdin(&self, program: &str, args: &[&str], input: &str) -> Result<CommandOutput> {
        let full = privileged_command(program, args, false);
        let tail = full[1..].iter().map(String::as_str).collect::<Vec<_>>();
        self.inner.run_with_stdin(&full[0], &tail, input)
    }

    fn run_with_timeout(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        let full = privileged_command(program, args, false);
        let tail = full[1..].iter().map(String::as_str).collect::<Vec<_>>();
        self.inner.run_with_timeout(&full[0], &tail, timeout)
    }

    fn run_streaming(
        &self,
        program: &str,
        args: &[&str],
        timeout: Duration,
    ) -> Result<CommandOutput> {
        let full = privileged_command(program, args, false);
        let tail = full[1..].iter().map(String::as_str).collect::<Vec<_>>();
        self.inner.run_streaming(&full[0], &tail, timeout)
    }
}

#[cfg(test)]
mod tests {
    use super::{Runner, SystemRunner};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn build_commands_ignore_ambient_gcc_and_cargo_linker_overrides() {
        let mut command = std::process::Command::new("true");
        command
            .env("GCC_EXEC_PREFIX", "/tmp/broken-gcc-prefix")
            .env("COMPILER_PATH", "/tmp/broken-compiler-path")
            .env("RUSTFLAGS", "-C linker=/tmp/missing-linker")
            .env("CARGO_ENCODED_RUSTFLAGS", "-C linker=/tmp/missing-linker");

        super::configure_build_command(&mut command, &[]);

        for key in [
            "GCC_EXEC_PREFIX",
            "COMPILER_PATH",
            "RUSTFLAGS",
            "CARGO_ENCODED_RUSTFLAGS",
        ] {
            assert!(
                command
                    .get_envs()
                    .any(|(name, value)| name == std::ffi::OsStr::new(key) && value.is_none()),
                "{key} must be removed from the build process environment"
            );
        }
    }

    #[test]
    fn normalized_path_includes_sbin() {
        let path = super::normalized_path();
        assert!(
            std::env::split_paths(&path).any(|entry| entry == std::path::Path::new("/usr/sbin"))
        );
    }

    #[test]
    fn stdin_runner_drains_child_output_while_writing_large_input() {
        let input = "x".repeat(8 * 1024 * 1024);
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = SystemRunner.run_with_stdin("cat", &[], &input);
            let _ = sender.send(result);
        });

        let output = receiver
            .recv_timeout(Duration::from_secs(5))
            .expect("run_with_stdin deadlocked while the child filled its stdout pipe")
            .unwrap();
        assert!(output.success);
        assert_eq!(output.stdout.len(), 8 * 1024 * 1024);
    }

    #[test]
    fn timeout_runner_drains_large_output_without_false_timeout() {
        let output = SystemRunner
            .run_with_timeout(
                "sh",
                &["-c", "head -c 8388608 /dev/zero"],
                Duration::from_secs(5),
            )
            .unwrap();

        assert!(
            output.success,
            "large-output command was reported as timed out"
        );
        assert_eq!(output.stdout.len(), 8 * 1024 * 1024);
    }
}

#[cfg(test)]
mod privilege_escalation_tests {
    use super::{polkit_prefix, sudo_prefix};

    #[test]
    fn graphical_frontend_uses_polkit_agent_without_internal_fallback() {
        assert_eq!(
            polkit_prefix("apt-get"),
            ["pkexec", "--disable-internal-agent", "apt-get"].map(str::to_string)
        );
    }

    #[test]
    fn terminal_cli_keeps_the_existing_kitty_password_prompt() {
        assert_eq!(
            sudo_prefix("apt-get", true),
            ["kitty", "--wait", "-e", "sudo", "--", "apt-get"].map(str::to_string)
        );
    }

    #[test]
    fn non_graphical_cli_uses_regular_sudo() {
        assert_eq!(
            sudo_prefix("apt-get", false),
            ["sudo", "--", "apt-get"].map(str::to_string)
        );
    }
}
