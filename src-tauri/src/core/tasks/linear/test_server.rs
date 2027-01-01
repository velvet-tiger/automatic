//! A stand-in for Linear on this machine. It gives the prepared answers in
//! order, or makes each from its request, and keeps every request.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::Value;

use super::LinearClient;

pub(crate) struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    /// `None` keeps the connection open and says nothing.
    body: Option<String>,
    says_length: bool,
    hold: Option<Receiver<()>>,
}

impl Answer {
    pub(crate) fn json(status: u16, body: Value) -> Self {
        Self::text(status, &body.to_string())
    }

    pub(crate) fn text(status: u16, body: &str) -> Self {
        Self { status, headers: Vec::new(), body: Some(body.to_string()), says_length: true, hold: None }
    }

    pub(crate) fn silence() -> Self {
        Self { status: 200, headers: Vec::new(), body: None, says_length: true, hold: None }
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        // A length given here replaces the true one.
        self.says_length &= name != "content-length";
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    /// Keep the answer back until the sender is used or dropped.
    pub(crate) fn held(mut self) -> (Self, Sender<()>) {
        let (release, hold) = channel();
        self.hold = Some(hold);
        (self, release)
    }

    /// Leave out the length, for a body that is already in chunks.
    pub(crate) fn without_length(mut self) -> Self {
        self.says_length = false;
        self
    }
}

pub(crate) struct TestServer {
    pub url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl TestServer {
    pub(crate) fn start(answers: Vec<Answer>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/graphql", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = requests.clone();
        std::thread::spawn(move || {
            let mut silent = Vec::new();
            for answer in answers {
                let Ok((mut stream, _)) = listener.accept() else { return };
                let request = read_request(&stream);
                kept.lock().expect("requests").push(request);
                if answer.body.is_none() {
                    silent.push(stream);
                    continue;
                }
                // Its own thread, so an answer held back holds up no other.
                std::thread::spawn(move || {
                    if let Some(hold) = &answer.hold {
                        let _ = hold.recv();
                    }
                    reply(&mut stream, &answer);
                });
            }
            // Past the prepared answers, a request is still counted.
            while let Ok((stream, _)) = listener.accept() {
                let request = read_request(&stream);
                kept.lock().expect("requests").push(request);
            }
        });
        Self { url, requests }
    }

    /// A server that makes each answer from the request, one at a time.
    /// `None` hangs up without one.
    pub(crate) fn answering(mut answer: impl FnMut(&str) -> Option<Answer> + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let url = format!("http://{}/graphql", listener.local_addr().expect("address"));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let kept = requests.clone();
        std::thread::spawn(move || {
            while let Ok((mut stream, _)) = listener.accept() {
                let request = read_request(&stream);
                let made = answer(&request);
                kept.lock().expect("requests").push(request);
                if let Some(made) = made {
                    reply(&mut stream, &made);
                }
            }
        });
        Self { url, requests }
    }

    pub(crate) fn client(&self) -> LinearClient {
        LinearClient::for_test_server(&self.url, Duration::from_secs(30))
    }

    /// Every request so far, head and body.
    pub(crate) fn requests(&self) -> Vec<String> {
        self.requests.lock().expect("requests").clone()
    }
}

fn read_request(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream);
    let mut text = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
        let ends_head = line.trim().is_empty();
        text.push_str(&line);
        if ends_head {
            break;
        }
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    text.push_str(&String::from_utf8_lossy(&body));
    text
}

fn reply(stream: &mut TcpStream, answer: &Answer) {
    let body = answer.body.as_deref().unwrap_or_default();
    let mut head = format!("HTTP/1.1 {} Prepared\r\nConnection: close\r\n", answer.status);
    if answer.says_length {
        head.push_str(&format!("content-length: {}\r\n", body.len()));
    }
    for (name, value) in &answer.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    // The client may hang up on an answer it refuses.
    let _ = stream.write_all(format!("{head}\r\n{body}").as_bytes());
}
