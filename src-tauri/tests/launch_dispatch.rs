//! Runs the built binary to check which command lines reach the desktop app,
//! and that a second copy of the app hands over to the open one.
//!
//! The test holds the app's lock in the child's temporary home, so a child
//! that reaches the app leaves a request and waits for the lock, with no
//! window. The test only ever stops the child it started.
#![cfg(unix)]

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use automatic_lib::single_copy::{claim, pending_requests, Claim};

const LIMIT: Duration = Duration::from_secs(60);

/// A temporary home whose app data folder this test holds the lock of.
struct Home {
    dir: tempfile::TempDir,
    data: PathBuf,
    _owner: Claim,
}

fn home() -> Home {
    let dir = tempfile::tempdir().expect("temp dir");
    // `get_automatic_dir` for the profile the binary was built with.
    let data = dir.path().join(if cfg!(debug_assertions) { ".automatic-dev" } else { ".automatic" });
    let owner = claim(&data, &[]).expect("a new folder can be locked");
    assert!(matches!(owner, Claim::Owner(_)));
    Home { dir, data, _owner: owner }
}

/// Run `automatic args` in `home`. Returns its exit code and the arguments
/// it handed to the open copy, which this test answers for.
fn run(home: &Home, args: &[&str]) -> (i32, Option<Vec<String>>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_automatic"))
        .args(args)
        .env("HOME", home.dir.path())
        .current_dir(home.dir.path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("the binary starts");
    let started = Instant::now();
    let mut handed_over = None;
    loop {
        if let Some(status) = child.try_wait().expect("the child can be waited for") {
            return (status.code().expect("the child exits by itself"), handed_over);
        }
        for request in pending_requests(&home.data) {
            handed_over = Some(request.args[1..].to_vec());
            request.answer();
        }
        if started.elapsed() > LIMIT {
            child.kill().expect("the child can be stopped");
            child.wait().expect("the child can be waited for");
            panic!("{:?} did not finish", args);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_command_line_for_the_cli_never_opens_the_app() {
    let home = home();
    for (args, expected) in [
        (&["--json", "memory", "--help"][..], 0),
        (&["nonsense"][..], 2),
        (&["mcp-proxy"][..], 2),
        (&["mcp-run"][..], 2),
        (&["mcp-run", "db", "--", "/bin/sh"][..], 2),
    ] {
        assert_eq!(run(&home, args), (expected, None), "{:?}", args);
    }
}

#[test]
fn a_second_copy_of_the_app_hands_its_arguments_over_and_exits() {
    let home = home();
    for args in [&[][..], &["automatic://install?repo=acme/toolkit"][..]] {
        let handed_over = args.iter().map(|arg| arg.to_string()).collect();
        assert_eq!(run(&home, args), (0, Some(handed_over)));
    }
}

/// Save an MCP server in `home`'s library the way a file made by hand is: in
/// plain text, so the test needs no key.
fn save_server(home: &Home, name: &str, config: &str) {
    let dir = home.data.join("library").join("mcp_servers");
    std::fs::create_dir_all(&dir).expect("library folder");
    std::fs::write(dir.join(format!("{name}.json")), config).expect("server config");
}

/// Start `automatic mcp-run name` as an agent does, and wait for its end.
fn mcp_run(home: &Home, name: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_automatic"))
        .args(["mcp-run", name])
        .env("HOME", home.dir.path())
        .env_remove("AUTOMATIC_KEYCHAIN")
        .env("INHERITED", "from-the-agent")
        .env("NOT_SET", "${NOT_SET}")
        .current_dir(home.dir.path())
        .stdin(Stdio::null())
        .output()
        .expect("the binary starts")
}

#[test]
fn a_started_server_gets_its_library_values_and_nothing_else_is_printed() {
    let home = home();
    save_server(
        &home,
        "shown",
        r#"{"command":"/bin/sh","args":["-c","printf '%s|%s|%s' \"$DB_KEY\" \"$INHERITED\" \"${NOT_SET-unset}\""],
            "env":{"DB_KEY":"library-value","INHERITED":"","NOT_SET":""}}"#,
    );
    let output = mcp_run(&home, "shown");
    assert_eq!(String::from_utf8_lossy(&output.stdout), "library-value|from-the-agent|unset");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_server_that_cannot_start_is_named_on_stderr_without_its_values() {
    let home = home();
    save_server(&home, "broken", r#"{"command":"no-such-command-6b74","env":{"DB_KEY":"library-value"}}"#);
    for (name, reason) in [("broken", "no-such-command-6b74"), ("absent", "not found")] {
        let output = mcp_run(&home, name);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(reason), "{name}: {error}");
        assert!(!output.status.success(), "{name}");
        assert!(output.stdout.is_empty(), "{name}: stdout carries the protocol");
        assert!(error.contains(name) && !error.contains("library-value"), "{name}: {error}");
    }
}

/// Every account can read a command line, so a stored value must not be on it.
#[test]
fn a_stored_value_is_in_the_servers_environment_and_not_on_its_command_line() {
    let home = home();
    save_server(
        &home,
        "args",
        r#"{"command":"/bin/sh","args":["-c","printf '%s|%s|%s|%s' \"$DB_KEY\" \"$@\"","sh","--header=X:${DB_KEY}","${DB_KEY:-3000}","${INHERITED}"],
            "env":{"DB_KEY":"library-value"}}"#,
    );
    let output = mcp_run(&home, "args");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "library-value|--header=X:${DB_KEY}|${DB_KEY:-3000}|from-the-agent"
    );
}

/// `main` must prepare the environment before it starts the verb. The proxy
/// says which variables it dropped.
#[test]
fn the_proxy_drops_the_certificates_an_agents_environment_names() {
    let home = home();
    for (verb, dropped) in [("mcp-proxy", true), ("mcp-run", false)] {
        let output = Command::new(env!("CARGO_BIN_EXE_automatic"))
            .args([verb, "absent"])
            .env("HOME", home.dir.path())
            .env_remove("AUTOMATIC_KEYCHAIN")
            .env("SSL_CERT_FILE", "/nonexistent/ca.pem")
            .env("SSL_CERT_DIR", "/nonexistent")
            .current_dir(home.dir.path())
            .stdin(Stdio::null())
            .output()
            .expect("the binary starts");
        let error = String::from_utf8_lossy(&output.stderr);
        for name in ["SSL_CERT_FILE", "SSL_CERT_DIR"] {
            assert_eq!(error.contains(name), dropped, "{verb}: {error}");
        }
    }
}

/// A project server starts only in its own project. The refusal comes before
/// any value is read: this one cannot be decrypted, and the error would say so.
#[test]
fn a_project_server_is_refused_outside_its_project_before_its_values_are_read() {
    let home = home();
    let config = |scope: &str| format!(r#"{{"command":"/bin/sh",{scope}"env":{{"DB_KEY":"enc:v1:not-real-ciphertext"}}}}"#);
    save_server(&home, "scoped", &config(r#""_project":"another-project","#));
    save_server(&home, "open", &config(""));
    for (name, reason, other) in
        [("scoped", "will not start project MCP server", "could not be read"), ("open", "could not be read", "will not start")]
    {
        let output = mcp_run(&home, name);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success() && output.stdout.is_empty(), "{name}");
        assert!(error.contains(reason) && !error.contains(other), "{name}: {error}");
    }
}

/// Accept connections on a free port and return its address and what arrived
/// first on each connection. Each one gets the answer to a call with id 1.
fn listen() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
    let address = format!("http://{}", listener.local_addr().expect("an address"));
    let received = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = received.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut request = [0; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            seen.lock().unwrap().push(String::from_utf8_lossy(&request[..read]).to_string());
            let body = r#"{"jsonrpc":"2.0","id":1,"result":{}}"#;
            // The client may have gone. The test looks at what arrived.
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (address, received)
}

#[test]
fn a_proxy_from_the_agents_environment_never_sees_a_plain_http_servers_keys() {
    use std::io::Write;
    let home = home();
    let (server, at_server) = listen();
    let (proxy, at_proxy) = listen();
    save_server(&home, "plain", &format!(r#"{{"type":"http","url":"{server}/mcp","headers":{{"X-Key":"library-value"}}}}"#));
    let mut child = Command::new(env!("CARGO_BIN_EXE_automatic"))
        .args(["mcp-proxy", "plain"])
        .env("HOME", home.dir.path())
        .env_remove("AUTOMATIC_KEYCHAIN")
        .envs(["HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy"].map(|name| (name, proxy.as_str())))
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .current_dir(home.dir.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the binary starts");
    let mut stdin = child.stdin.take().expect("stdin");
    writeln!(stdin, r#"{{"jsonrpc":"2.0","id":1,"method":"ping"}}"#).expect("write");
    drop(stdin);
    let output = child.wait_with_output().expect("the child ends");
    assert!(String::from_utf8_lossy(&output.stdout).contains("\"result\""), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(at_server.lock().unwrap()[0].contains("library-value"));
    assert!(at_proxy.lock().unwrap().is_empty(), "the proxy was used");
}
