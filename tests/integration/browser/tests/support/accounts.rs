use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cookie::{Cookie, SameSite};
use serde_json::{Value, json};
use time::OffsetDateTime;
use ureq::Agent;
use ureq::http::Response;

use crate::support::{check_toolchain, command, root};

const TIMEOUT: Duration = Duration::from_secs(15);
pub const EMAIL: &str = "player@example.invalid";
pub const NAME: &str = "Player";

pub fn directory() -> PathBuf {
    root().join("prototypes/account-service")
}

/// Keep one disposable account service, SMTP listener, and mailbox per test.
pub struct Fixture {
    child: Child,
    input: Option<ChildStdin>,
    replies: Receiver<String>,
    reader: Option<JoinHandle<()>>,
}

impl Fixture {
    pub fn spawn(database: Option<&Path>) -> Self {
        check_toolchain();
        let mut command = command(&directory(), "node", &["test/fixture-process.ts"]);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .env_remove("NODE_OPTIONS")
            .env_remove("STREAM_IO_TEST_ACCOUNT_DATABASE");
        if let Some(database) = database {
            command.env("STREAM_IO_TEST_ACCOUNT_DATABASE", database);
        }
        let mut child = command.spawn().expect("start the account fixture");
        let input = child.stdin.take().expect("fixture stdin");
        let output = child.stdout.take().expect("fixture stdout");
        let (sender, replies) = mpsc::channel();
        let reader = thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input: Some(input),
            replies,
            reader: Some(reader),
        }
    }

    fn exchange(&mut self, operation: &str, data: Value) -> Value {
        let input = self.input.as_mut().expect("fixture stdin");
        writeln!(input, "{data}").expect("write fixture command");
        let reply = self.replies.recv_timeout(TIMEOUT).unwrap_or_else(|_| {
            panic!("No response to fixture {operation}. Check pnpm install --frozen-lockfile --ignore-scripts in the service directory.")
        });
        serde_json::from_str(&reply).expect("decode private fixture response")
    }

    pub fn start(&mut self) -> Client {
        let reply = self.exchange("start", json!({"operation": "start"}));
        let origin = field(&reply, "origin");
        let socket: SocketAddrV4 = origin
            .strip_prefix("http://")
            .expect("fixture is HTTP")
            .parse()
            .expect("fixture origin is an IPv4 socket");
        assert!(socket.ip().is_loopback());
        let smtp_port = reply["smtpPort"].as_u64().expect("fixture SMTP port");
        let smtp_port = u16::try_from(smtp_port).expect("valid SMTP port");
        Client {
            origin: origin.to_owned(),
            http_address: socket,
            smtp_address: SocketAddrV4::new(*socket.ip(), smtp_port),
            request_origin: origin.to_owned(),
            agent: Agent::config_builder()
                .proxy(None)
                .max_redirects(0)
                .http_status_as_error(false)
                .timeout_global(Some(TIMEOUT))
                .build()
                .into(),
            cookies: BTreeMap::new(),
        }
    }

    pub fn stop(&mut self) {
        assert!(
            self.exchange("stop", json!({"operation": "stop"}))
                .is_null()
        );
    }

    pub fn mail_token(&mut self, client: &Client, kind: &str) -> String {
        let reply = self.exchange("mail", json!({"operation": "mail", "kind": kind}));
        let link = reply.as_str().expect("fixture returned a mail link");
        // Matching the full prefix also checks that the token is in the
        // fragment, with no preceding query string or other origin.
        let fragment = link
            .strip_prefix(&format!("{}/#", client.origin))
            .expect("mail token belongs in the loopback URL fragment");
        let (key, token) = form_urlencoded::parse(fragment.as_bytes())
            .next()
            .expect("mail token in URL");
        assert_eq!(key, kind);
        assert!(!token.is_empty());
        token.into_owned()
    }

    pub fn totp(&mut self, uri: &Value, offset: i32) -> Value {
        let code = self.exchange(
            "totp",
            json!({"operation": "totp", "uri": uri, "offset": offset}),
        );
        assert!(code.as_str().is_some_and(|code| {
            code.len() == 6 && code.bytes().all(|byte| byte.is_ascii_digit())
        }));
        code
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // EOF asks Node to close SQLite and both listeners. A hung fixture
        // still gets killed and reaped before its temporary database is removed.
        self.input.take();
        if wait_for_exit(&mut self.child, TIMEOUT).is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

pub fn wait_for_exit(child: &mut Child, timeout: Duration) -> Option<std::process::ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().expect("check Node process status") {
            return Some(status);
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Clone)]
pub struct Client {
    origin: String,
    pub http_address: SocketAddrV4,
    pub smtp_address: SocketAddrV4,
    pub request_origin: String,
    agent: Agent,
    cookies: BTreeMap<String, String>,
}

impl Client {
    pub fn entry(&self) -> Response<ureq::Body> {
        self.agent
            .get(&self.origin)
            .call()
            .expect("load account entry")
    }

    fn send(&mut self, path: &str, input: Option<&str>, expected: Option<u16>) -> (u16, Value) {
        let url = format!("{}/api/auth{path}", self.origin);
        let cookie = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect::<Vec<_>>()
            .join("; ");
        let mut response = if let Some(input) = input {
            self.agent
                .post(&url)
                .header("Origin", &self.request_origin)
                .header("Content-Type", "application/json")
                .header("Cookie", &cookie)
                .send(input)
        } else {
            self.agent
                .get(&url)
                .header("Origin", &self.request_origin)
                .header("Cookie", &cookie)
                .call()
        }
        .unwrap_or_else(|_| panic!("HTTP request to {path} failed"));
        let status = response.status().as_u16();
        if let Some(expected) = expected {
            assert_eq!(status, expected, "{path}");
        }
        assert_eq!(response.headers().get("cache-control").unwrap(), "no-store");
        for header in response.headers().get_all("set-cookie") {
            let cookie = Cookie::parse(header.to_str().expect("ASCII cookie"))
                .expect("well-formed session cookie");
            assert_eq!(cookie.http_only(), Some(true));
            assert_eq!(cookie.same_site(), Some(SameSite::Strict));
            if let Some(age) = cookie.max_age() {
                if !age.is_positive() {
                    self.cookies.remove(cookie.name());
                    continue;
                }
            } else if cookie
                .expires_datetime()
                .is_some_and(|expires| expires <= OffsetDateTime::now_utc())
            {
                self.cookies.remove(cookie.name());
                continue;
            }
            self.cookies
                .insert(cookie.name().to_owned(), cookie.value().to_owned());
        }
        let body = response
            .body_mut()
            .with_config()
            .limit(16 * 1024)
            .read_to_vec()
            .unwrap_or_else(|_| panic!("Could not read the response from {path}"));
        let data: Value = serde_json::from_slice(&body)
            .unwrap_or_else(|_| panic!("Invalid JSON response from {path}"));
        if status != 200 {
            let error = data.as_object().expect("error payload is an object");
            assert!(error.len() == 1 && error["code"].is_string(), "{path}");
        }
        (status, data)
    }

    pub fn session(&mut self) -> Value {
        self.send("/get-session", None, Some(200)).1
    }

    pub fn post(&mut self, path: &str, body: Value) -> Value {
        self.send(path, Some(&body.to_string()), Some(200)).1
    }

    pub fn error(&mut self, path: &str, body: Value, status: u16, code: &str) {
        let result = self.send(path, Some(&body.to_string()), Some(status)).1;
        assert!(result["code"] == code, "{path} should report {code}");
    }

    pub fn raw(&mut self, path: &str, body: &str, status: u16) {
        self.send(path, Some(body), Some(status));
    }

    pub fn reset_status(&mut self, body: &str) -> u16 {
        self.send("/reset-password", Some(body), None).0
    }

    pub fn login(&mut self, password: &str) -> Value {
        self.post(
            "/sign-in/email",
            json!({"email": EMAIL, "password": password, "rememberMe": false}),
        )
    }

    pub fn signup(&mut self, password: &str) -> Value {
        self.post(
            "/sign-up/email",
            json!({"email": EMAIL, "password": password, "name": NAME}),
        )
    }
}

pub fn field<'a>(response: &'a Value, field: &str) -> &'a str {
    response[field]
        .as_str()
        .unwrap_or_else(|| panic!("Missing string field {field}"))
}

pub fn password() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("generate a disposable password");
    format!("{:032x}", u128::from_ne_bytes(bytes))
}

pub fn verified(fixture: &mut Fixture, client: &mut Client, password: &str) {
    client.signup(password);
    let token = fixture.mail_token(client, "verify");
    client.post("/verify-email", json!({"token": token}));
}
