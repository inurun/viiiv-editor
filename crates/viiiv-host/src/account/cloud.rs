use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use viiiv_plugin_host::{Address, agent};

use crate::account::vault::Token;

const LIMIT: Duration = Duration::from_secs(20);
const MAX_BODY_BYTES: u64 = 4 << 20;
const MAX_CODE_CHARS: usize = 64;

/// Why the cloud did not do it. Clients turn the code into words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Offline,
    Unexpected,
    Refused { status: u16, code: String },
}

impl Failure {
    pub(crate) fn code(&self) -> &str {
        match self {
            Self::Offline => "offline",
            Self::Unexpected => "unexpected_response",
            Self::Refused { code, .. } => code,
        }
    }

    pub(crate) fn is_unauthorized(&self) -> bool {
        matches!(self, Self::Refused { status: 401, .. })
    }

    pub(crate) fn needs_subscription(&self) -> bool {
        matches!(self, Self::Refused { status: 403, code } if code == "subscription_required")
    }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        failure.code().to_owned()
    }
}

/// The path is fixed in the code, so nothing from outside chooses where a token goes.
#[derive(Clone, Copy)]
pub(crate) enum Call<'a> {
    Get(&'static str),
    Post(&'static str, &'a Value),
    /// A `POST` that the token alone explains.
    Ask(&'static str),
}

#[derive(Deserialize)]
struct Refusal {
    error: Reason,
}

#[derive(Deserialize)]
struct Reason {
    code: String,
}

pub(crate) struct Cloud {
    address: Address,
}

impl Cloud {
    pub(crate) fn new(address: Address) -> Self {
        Self { address }
    }

    pub(crate) fn is_for_development(&self) -> bool {
        self.address.is_for_development()
    }

    pub(crate) fn send<T: DeserializeOwned>(
        &self,
        call: Call,
        token: Option<&Token>,
    ) -> Result<T, Failure> {
        let base = self.address.as_str().trim_end_matches('/');
        let agent = agent(LIMIT);
        let bearer = token.map(|token| format!("Bearer {}", token.expose()));
        let sent = match call {
            Call::Get(path) => {
                let mut request = agent.get(format!("{base}{path}"));
                if let Some(bearer) = bearer {
                    request = request.header("Authorization", bearer);
                }
                request.call()
            }
            Call::Post(path, _) | Call::Ask(path) => {
                let mut request = agent.post(format!("{base}{path}"));
                if let Some(bearer) = bearer {
                    request = request.header("Authorization", bearer);
                }
                match call {
                    Call::Post(_, body) => request
                        .content_type("application/json")
                        .send(body.to_string()),
                    _ => request.send_empty(),
                }
            }
        };
        let mut response = sent.map_err(|_| Failure::Offline)?;
        let status = response.status();
        let body = response.body_mut().with_config().limit(MAX_BODY_BYTES);
        let body = body.read_to_vec().map_err(|_| Failure::Offline)?;
        if status.is_success() {
            return serde_json::from_slice(&body).map_err(|_| Failure::Unexpected);
        }
        let is_code = |code: &String| {
            let is_word = |byte: u8| byte.is_ascii_lowercase() || byte == b'_';
            (1..=MAX_CODE_CHARS).contains(&code.len()) && code.bytes().all(is_word)
        };
        let refusal = serde_json::from_slice::<Refusal>(&body).ok();
        let code = refusal.map(|refusal| refusal.error.code).filter(is_code);
        Err(Failure::Refused {
            status: status.as_u16(),
            code: code.unwrap_or_else(|| "unexpected_response".to_owned()),
        })
    }
}
