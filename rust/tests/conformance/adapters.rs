use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddrV4, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerKind {
    CurrentRust,
}

impl ServerKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::CurrentRust => "Current Rust",
        }
    }

    pub fn short_id(self) -> &'static str {
        match self {
            Self::CurrentRust => "current_rust",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ServerEndpoints {
    pub kind: ServerKind,
    pub lobby_addr: SocketAddrV4,
    pub game_port: u16,
    pub stall_port: u16,
    pub rpc_port: u16,
    pub debug_addr: Option<SocketAddrV4>,
    pub dashboard_addr: Option<SocketAddrV4>,
    pub runtime_dir: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct SpawnOptions {
    pub mod_script: Option<PathBuf>,
    pub seed: Option<u64>,
    pub enable_lockstep: bool,
}

pub struct ManagedServer {
    pub endpoints: ServerEndpoints,
    child: Child,
    // Keep the server's stdin open. The test harness itself may run without an
    // interactive stdin, and ORPHEUS treats EOF as a request to stop serving.
    _stdin: Option<ChildStdin>,
    _data_dir: TempDir,
    logs: Arc<Mutex<VecDeque<String>>>,
}

impl ManagedServer {
    pub fn spawn(kind: ServerKind, runtime_dir: &Path) -> Result<Self, String> {
        Self::spawn_with_options(kind, runtime_dir, &SpawnOptions::default())
    }

    pub fn spawn_with_options(
        kind: ServerKind,
        runtime_dir: &Path,
        opts: &SpawnOptions,
    ) -> Result<Self, String> {
        Self::spawn_with_env(kind, runtime_dir, opts, &[])
    }

    pub fn spawn_with_env(
        kind: ServerKind,
        runtime_dir: &Path,
        opts: &SpawnOptions,
        extra_env: &[(&str, &str)],
    ) -> Result<Self, String> {
        let data_dir = TempDir::new().map_err(|e| format!("tempdir: {e}"))?;
        let lobby_port = free_tcp_port()?;
        let game_port = free_udp_port()?;
        let rpc1_port = free_tcp_port()?;
        let rpc2_port = free_tcp_port()?;
        let stall_port = free_tcp_port()?;
        let debug_port = free_tcp_port()?;

        let mut debug_addr = None;
        let dashboard_addr = None;

        let mut cmd = match kind {
            ServerKind::CurrentRust => {
                let exe = current_rust_exe();
                if !exe.is_file() {
                    return Err(format!(
                        "missing {} binary at {}",
                        kind.display_name(),
                        exe.display()
                    ));
                }
                let mut c = Command::new(&exe);
                c.args(["serve", "--runtime"])
                    .arg(runtime_dir)
                    .arg("--data-dir")
                    .arg(data_dir.path())
                    .args([
                        "--host",
                        "127.0.0.1",
                        "--lobby-port",
                        &lobby_port.to_string(),
                        "--game-port",
                        &game_port.to_string(),
                        "--rpc-port",
                        &rpc1_port.to_string(),
                        "--second-rpc-port",
                        &rpc2_port.to_string(),
                        "--stall-port",
                        &stall_port.to_string(),
                    ]);
                if opts.enable_lockstep {
                    c.args(["--debug-port", &debug_port.to_string(), "--debug-control"]);
                    debug_addr = Some(
                        format!("127.0.0.1:{debug_port}")
                            .parse()
                            .map_err(|e| format!("debug addr: {e}"))?,
                    );
                }
                if let Some(script) = &opts.mod_script {
                    c.arg("--mod-script").arg(script);
                }
                for &(k, v) in extra_env {
                    c.env(k, v);
                }
                c
            }
        };

        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", kind.display_name()))?;
        let stdin = child.stdin.take();

        let logs = Arc::new(Mutex::new(VecDeque::with_capacity(200)));
        if let Some(stdout) = child.stdout.take() {
            spawn_log_reader(stdout, Arc::clone(&logs));
        }
        if let Some(stderr) = child.stderr.take() {
            spawn_log_reader(stderr, Arc::clone(&logs));
        }

        let lobby_addr: SocketAddrV4 = format!("127.0.0.1:{lobby_port}")
            .parse()
            .map_err(|e| format!("addr: {e}"))?;
        wait_for_tcp(lobby_addr, &mut child, &logs, Duration::from_secs(20))?;
        if let Some(d_addr) = debug_addr {
            wait_for_tcp(d_addr, &mut child, &logs, Duration::from_secs(10))?;
        }
        if let Some(dash) = dashboard_addr {
            wait_for_tcp(dash, &mut child, &logs, Duration::from_secs(10))?;
        }

        Ok(Self {
            endpoints: ServerEndpoints {
                kind,
                lobby_addr,
                game_port,
                stall_port,
                rpc_port: rpc1_port,
                debug_addr,
                dashboard_addr,
                runtime_dir: runtime_dir.to_path_buf(),
            },
            child,
            _stdin: stdin,
            _data_dir: data_dir,
            logs,
        })
    }

    pub fn recent_logs(&self) -> Vec<String> {
        self.logs
            .lock()
            .map(|guard| guard.iter().cloned().collect())
            .unwrap_or_default()
    }
}

impl Drop for ManagedServer {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn spawn_log_reader<R: std::io::Read + Send + 'static>(
    reader: R,
    logs: Arc<Mutex<VecDeque<String>>>,
) {
    thread::spawn(move || {
        let buf = BufReader::new(reader);
        for line in buf.lines().map_while(Result::ok) {
            if let Ok(mut guard) = logs.lock() {
                if guard.len() >= 200 {
                    guard.pop_front();
                }
                guard.push_back(line);
            }
        }
    });
}

fn wait_for_tcp(
    addr: SocketAddrV4,
    child: &mut Child,
    logs: &Arc<Mutex<VecDeque<String>>>,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            let tail = logs
                .lock()
                .map(|g| g.iter().cloned().collect::<Vec<_>>().join("\n"))
                .unwrap_or_default();
            return Err(format!("server exited early ({status}):\n{tail}"));
        }
        if std::net::TcpStream::connect_timeout(&addr.into(), Duration::from_millis(120)).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(80));
    }
    let tail = logs
        .lock()
        .map(|g| g.iter().cloned().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    Err(format!("timed out waiting for {addr}:\n{tail}"))
}

fn free_tcp_port() -> Result<u16, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("tcp bind: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("tcp local_addr: {e}"))?
        .port();
    Ok(port)
}

fn free_udp_port() -> Result<u16, String> {
    let sock = UdpSocket::bind("127.0.0.1:0").map_err(|e| format!("udp bind: {e}"))?;
    let port = sock
        .local_addr()
        .map_err(|e| format!("udp local_addr: {e}"))?
        .port();
    Ok(port)
}

pub fn default_runtime_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("ORPHEUS_RUNTIME_DIR") {
        return PathBuf::from(dir);
    }
    orpheus_core::default_runtime_dir().unwrap_or_else(|| PathBuf::from("runtime-104319"))
}

pub fn current_rust_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("ORPHEUS_CURRENT_EXE") {
        return PathBuf::from(p);
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("playtest")
        .join("orpheus.exe")
}
