//! `--host` opt-in LAN bind: CLI parsing, startup validation, and the
//! listeners and referral host a concrete bind actually produces.

use std::{
    net::Ipv4Addr,
    path::{Path, PathBuf},
    process::Command,
};

use orpheus::server::{Server, ServerConfig, bind_host, bind_host_or_wildcard};

fn bin_output(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_orpheus"))
        .env_remove("ORPHEUS_RUNTIME_DIR")
        .arg("serve")
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn help_documents_the_concrete_bind_option() {
    let output = bin_output(&["--help"]);
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("[--host <ipv4>]"));
    assert!(help.contains("private or loopback IPv4"));
}

#[test]
fn cli_refuses_non_concrete_and_malformed_bind_addresses() {
    for value in [
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "192.0.2.10",
        "169.254.0.10",
        "not-an-address",
        "192.0.2",
        "[::1]",
    ] {
        let output = bin_output(&["--host", value, "--data-dir", "unused"]);
        assert!(!output.status.success(), "--host {value} accepted");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr.contains("must name a concrete private or loopback IPv4"),
            "--host {value}: unexpected error {stderr}"
        );
    }
    let output = bin_output(&["--host"]);
    assert!(!output.status.success());
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("missing option value")
    );
}

#[test]
fn bind_host_accepts_concrete_addresses_and_defaults_stay_loopback() {
    assert_eq!(
        bind_host("192.168.50.10").unwrap(),
        Ipv4Addr::new(192, 168, 50, 10)
    );
    assert_eq!(bind_host(" 10.0.0.5 ").unwrap(), Ipv4Addr::new(10, 0, 0, 5));
    assert_eq!(bind_host("127.0.0.1").unwrap(), Ipv4Addr::LOCALHOST);
    let config = ServerConfig::new(PathBuf::new(), PathBuf::new());
    assert_eq!(config.host, Ipv4Addr::LOCALHOST);
}

#[test]
fn startup_rejects_non_concrete_hosts_before_touching_state() {
    let dir = tempfile::tempdir().unwrap();
    let state = dir.path().join("local-state");
    let mut config = ServerConfig::new(dir.path().to_owned(), state.clone());
    config.host = Ipv4Addr::UNSPECIFIED;
    let error = Server::start(config).err().expect("unspecified bind");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("private or loopback IPv4"));
    assert!(!state.exists());
}

#[test]
#[ignore = "tier:t3a-runtime: requires a prepared 104319 runtime and an alternate loopback address"]
fn concrete_bind_drives_server_listeners() {
    let runtime = PathBuf::from(std::env::var_os("ORPHEUS_RUNTIME_DIR").unwrap());
    start_bind_matrix(&runtime, None);
    start_bind_matrix(&runtime, Some(alternate_loopback()));
}

fn alternate_loopback() -> Ipv4Addr {
    let alternate = Ipv4Addr::new(127, 0, 0, 2);
    // Darwin only allows binds to configured addresses, even within 127/8.
    #[cfg(target_os = "macos")]
    if matches!(std::net::TcpListener::bind((alternate, 0)), Err(e) if e.kind() == std::io::ErrorKind::AddrNotAvailable)
    {
        let output = Command::new("/sbin/ifconfig").arg("lo0").output().unwrap();
        assert!(output.status.success());
        return String::from_utf8(output.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                if fields.next()? != "inet" {
                    return None;
                }
                fields.next()?.parse::<Ipv4Addr>().ok()
            })
            .find(|ip| *ip != Ipv4Addr::LOCALHOST && (ip.is_loopback() || ip.is_private()))
            .expect("this test requires a second local IPv4 address on lo0");
    }
    alternate
}

fn start_bind_matrix(runtime: &Path, override_host: Option<Ipv4Addr>) {
    let dir = tempfile::tempdir().unwrap();
    let mut config = ServerConfig::new(runtime.to_owned(), dir.path().join("local-state"));
    config.lobby_port = 0;
    config.game_port = 0;
    config.stall_port = 0;
    config.rpc_port = 0;
    if let Some(host) = override_host {
        config.host = host;
    }
    let host = override_host.unwrap_or(Ipv4Addr::LOCALHOST);
    let server = Server::start(config).expect("server binds the concrete address");
    assert_eq!(server.lobby_addr().ip(), &host);
    assert_eq!(server.game_addr().ip(), host);
    assert_eq!(server.stall_addr().ip(), host);
    assert_eq!(server.rpc_addr().ip(), host);
}

#[test]
fn host_subcommand_accepts_wildcard_bind_and_game_host() {
    assert_eq!(
        bind_host_or_wildcard("0.0.0.0").unwrap(),
        Ipv4Addr::UNSPECIFIED
    );
    let output = Command::new(env!("CARGO_BIN_EXE_orpheus"))
        .env_remove("ORPHEUS_RUNTIME_DIR")
        .args(["host", "--game-host", "play.example.com", "--dry-run"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("bind=0.0.0.0"));
    assert!(stdout.contains("game_host=play.example.com"));
}
