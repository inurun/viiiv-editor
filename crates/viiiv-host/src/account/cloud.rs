use std::io::ErrorKind;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ureq::http::Response;
use ureq::{Body, Error, Timeout};
use viiiv_plugin_host::{Address, Text, agent};

use crate::account::vault::Token;

const LIMIT: Duration = Duration::from_secs(20);
/// The API takes up to two minutes for a check.
const API_LIMIT: Duration = Duration::from_secs(150);
const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const MAX_BODY_BYTES: u64 = 4 << 20;
const MAX_CODE_CHARS: usize = 64;
const DEFAULT_REST: Duration = Duration::from_secs(10);

const RATE_LIMITED: &str = "rate_limited";
const UNEXPECTED: &str = "unexpected_response";

/// Why the cloud did not do it. Clients turn the code into words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The request did not leave this PC.
    Offline,
    /// The cloud may have done it, but the answer did not arrive.
    Lost,
    Unexpected,
    Refused {
        status: u16,
        code: String,
    },
}

impl Failure {
    pub(crate) fn code(&self) -> &str {
        match self {
            Self::Offline | Self::Lost => "offline",
            Self::Unexpected => UNEXPECTED,
            Self::Refused { code, .. } => code,
        }
    }

    pub(crate) fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Refused { status: 401, .. })
    }

    pub(crate) fn needs_subscription(&self) -> bool {
        matches!(self, Self::Refused { status: 403, code } if code == "subscription_required")
    }

    pub(crate) fn is_invalid_grant(&self) -> bool {
        matches!(self, Self::Refused { status: 400, code } if code == "invalid_grant")
    }

    /// The cloud may have done what was asked all the same.
    pub(crate) fn leaves_doubt(&self) -> bool {
        matches!(
            self,
            Self::Lost
                | Self::Unexpected
                | Self::Refused {
                    status: 500..=599,
                    ..
                }
        )
    }
}

impl From<Failure> for Text {
    fn from(failure: Failure) -> Self {
        Self::Plain(failure.code().to_owned())
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        let is_unsent = match &error {
            Error::HostNotFound
            | Error::ConnectionFailed
            | Error::Timeout(Timeout::Resolve | Timeout::Connect) => true,
            Error::Io(error) => matches!(
                error.kind(),
                ErrorKind::ConnectionRefused
                    | ErrorKind::HostUnreachable
                    | ErrorKind::NetworkUnreachable
                    | ErrorKind::NetworkDown
            ),
            _ => false,
        };
        if is_unsent { Self::Offline } else { Self::Lost }
    }
}

#[derive(Deserialize)]
struct Refusal {
    error: Reason,
}

/// The sign-in server names the code itself, and the API describes it.
#[derive(Deserialize)]
#[serde(untagged)]
enum Reason {
    Name(String),
    Described { code: String },
}

/// Both servers of viiiv. The paths are fixed in the code or declared by an official plugin, so nothing from outside chooses where a token goes.
pub(crate) struct Cloud {
    auth: Address,
    api: Address,
    /// The sign-in server does not want to be asked before.
    rests_until: Mutex<Option<Instant>>,
}

impl Cloud {
    pub(crate) fn new(auth: Address, api: Address) -> Self {
        Self {
            auth,
            api,
            rests_until: Mutex::default(),
        }
    }

    /// The name of the sign-in server, which is also the start of its addresses.
    pub(crate) fn issuer(&self) -> &str {
        self.auth.as_str().trim_end_matches('/')
    }

    /// Asks the sign-in server.
    pub(crate) fn auth(
        &self,
        path: &'static str,
        form: &[(&str, &str)],
    ) -> Result<Vec<u8>, Failure> {
        let limited = Failure::Refused {
            status: 429,
            code: RATE_LIMITED.to_owned(),
        };
        if self.rest().is_some_and(|until| Instant::now() < until) {
            return Err(limited);
        }
        let url = format!("{}{path}", self.issuer());
        let request = agent(LIMIT).post(url).config();
        let request = request.timeout_connect(Some(CONNECT_LIMIT)).build();
        let response = request.send_form(form.iter().copied())?;
        if response.status().as_u16() == 429 {
            let after = response.headers().get("retry-after");
            let seconds = after.and_then(|after| after.to_str().ok()?.parse().ok());
            let rest = seconds.map_or(DEFAULT_REST, Duration::from_secs);
            *self.rest() = Instant::now().checked_add(rest);
            return Err(limited);
        }
        read(response)
    }

    fn rest(&self) -> MutexGuard<'_, Option<Instant>> {
        self.rests_until
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Asks the API as the person.
    pub(crate) fn api<T: DeserializeOwned>(
        &self,
        path: &str,
        body: &Value,
        token: &Token,
    ) -> Result<T, Failure> {
        let base = self.api.as_str().trim_end_matches('/');
        let request = agent(API_LIMIT)
            .post(format!("{base}{path}"))
            .header("Authorization", format!("Bearer {}", token.expose()))
            .config()
            .timeout_connect(Some(CONNECT_LIMIT))
            .build()
            .content_type("application/json");
        parse(&read(request.send(body.to_string())?)?)
    }
}

pub(crate) fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(body).map_err(|_| Failure::Unexpected)
}

fn read(mut response: Response<Body>) -> Result<Vec<u8>, Failure> {
    let status = response.status();
    let body = response.body_mut().with_config().limit(MAX_BODY_BYTES);
    let body = body.read_to_vec().map_err(|_| Failure::Lost)?;
    if status.is_success() {
        return Ok(body);
    }
    let is_code = |code: &String| {
        let is_word = |byte: u8| byte.is_ascii_lowercase() || byte == b'_';
        (1..=MAX_CODE_CHARS).contains(&code.len()) && code.bytes().all(is_word)
    };
    let refusal = serde_json::from_slice::<Refusal>(&body).ok();
    let code = refusal.map(|refusal| match refusal.error {
        Reason::Name(code) | Reason::Described { code } => code,
    });
    Err(Failure::Refused {
        status: status.as_u16(),
        code: code
            .filter(is_code)
            .unwrap_or_else(|| UNEXPECTED.to_owned()),
    })
}
