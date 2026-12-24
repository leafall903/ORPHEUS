use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::net::{SocketAddrV4, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ServerKind {
    CurrentRust,
    MemcpyRust,
    PythonZxym,
}

impl ServerKind {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::CurrentRust => "Current Rust (feat/memcpy-unified)",
            Self::MemcpyRust => "Memcpy Rust (2d2b2b57)",
            Self::PythonZxym => "Python ZXYM12.11",
        }
    }

    pub fn short_id(self) -> &'static str {
        match self {
            Self::CurrentRust => "current_rust",
            Self::MemcpyRust => "memcpy_rust",
            Self::PythonZxym => "python_zxym",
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
        let bnet_port = free_tcp_port()?;
        let rpc1_port = free_tcp_port()?;
        let rpc2_port = free_tcp_port()?;
        let stall_port = free_tcp_port()?;
        let debug_port = free_tcp_port()?;
        let dashboard_port = free_tcp_port()?;

        let mut debug_addr = None;
        let mut dashboard_addr = None;

        let mut cmd = match kind {
            ServerKind::CurrentRust | ServerKind::MemcpyRust => {
                let exe = if kind == ServerKind::CurrentRust {
                    current_rust_exe()
                } else {
                    memcpy_rust_exe()
                };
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
            ServerKind::PythonZxym => {
                let py = python_exe();
                let root = zxym_root();
                if !py.is_file() || !root.is_dir() {
                    return Err(format!(
                        "missing python {} or zxym dir {}",
                        py.display(),
                        root.display()
                    ));
                }
                let mut c = Command::new(&py);
                c.current_dir(&root)
                    .env("ORPHEUS_RUNTIME_DIR", runtime_dir)
                    .env("PYTHONUNBUFFERED", "1")
                    .env("PYTHONPATH", &root);
                if opts.enable_lockstep {
                    let wrapper = zxym_lockstep_wrapper();
                    if !wrapper.is_file() {
                        return Err(format!(
                            "missing python lockstep wrapper {}",
                            wrapper.display()
                        ));
                    }
                    c.arg(&wrapper);
                    c.env("ORPHEUS_PY_CONTROL_PORT", debug_port.to_string());
                    c.env("ORPHEUS_PY_START_PAUSED", "1");
                    if let Some(seed) = opts.seed {
                        c.env("ORPHEUS_PY_SEED", seed.to_string());
                    }
                    debug_addr = Some(
                        format!("127.0.0.1:{debug_port}")
                            .parse()
                            .map_err(|e| format!("py control addr: {e}"))?,
                    );
                } else {
                    c.args(["-m", "ow174"]);
                }
                dashboard_addr = Some(
                    format!("127.0.0.1:{dashboard_port}")
                        .parse()
                        .map_err(|e| format!("dashboard addr: {e}"))?,
                );
                c.args([
                    "--mode",
                    "retail",
                    "--no-launch",
                    "--host",
                    "127.0.0.1",
                    "--port",
                    &lobby_port.to_string(),
                    "--bnet-port",
                    &bnet_port.to_string(),
                    "--dashboard-port",
                    &dashboard_port.to_string(),
                    "--game-port",
                    &game_port.to_string(),
                    "--data-dir",
                ])
                .arg(data_dir.path());
                c
            }
        };

        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("spawn {}: {e}", kind.display_name()))?;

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

pub fn memcpy_rust_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("ORPHEUS_MEMCPY_EXE") {
        return PathBuf::from(p);
    }
    std::env::temp_dir().join("orpheus-memcpy.exe")
}

pub fn python_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("ORPHEUS_PYTHON_EXE") {
        return PathBuf::from(p);
    }
    PathBuf::from(r"C:\Users\dongl\AppData\Local\Programs\Python\Python312\python.exe")
}

pub fn zxym_root() -> PathBuf {
    if let Some(p) = std::env::var_os("ORPHEUS_ZXYM_DIR") {
        return PathBuf::from(p);
    }
    PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b\scratch\zxym\ZXYM12.11",
    )
}

pub fn zxym_lockstep_wrapper() -> PathBuf {
    if let Some(p) = std::env::var_os("ORPHEUS_PY_WRAPPER") {
        return PathBuf::from(p);
    }
    PathBuf::from(
        r"C:\Users\dongl\.gemini\antigravity\brain\e45f5f04-724e-40e6-8070-9f3acfb3359b\scratch\zxym\zxym_lockstep_wrapper.py",
    )
}
