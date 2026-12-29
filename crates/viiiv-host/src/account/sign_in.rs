use std::io;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};
use url::Url;

use crate::account::vault::Client;

/// What the tokens of an account can be used for. A token is made for one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Resource {
    Api,
    Relay,
}

impl Resource {
    /// A fixed name, even if the servers are elsewhere for development.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Api => "https://api.viiiv.inurun.work",
            Self::Relay => "https://relay.viiiv.inurun.work",
        }
    }
}

const AUTHORIZE: &str = "/api/auth/oauth2/authorize";
/// The page of the sign-in server ends after as long.
const LIMIT: Duration = Duration::from_mins(30);

/// What the browser brings back.
pub(crate) enum Returned {
    Code(String),
    Denied,
    Failed,
}

/// A sign-in that waits for the browser. Only this one can use the code that comes back.
#[derive(Clone)]
pub(crate) struct Pending {
    pub(crate) client: Client,
    pub(crate) redirect_uri: String,
    pub(crate) verifier: String,
    state: String,
    until: Instant,
}

impl Pending {
    pub(crate) fn new(client: Client, redirect_uri: String) -> io::Result<Self> {
        Ok(Self {
            client,
            redirect_uri,
            verifier: random()?,
            state: random()?,
            until: Instant::now() + LIMIT,
        })
    }

    pub(crate) fn is_late(&self) -> bool {
        Instant::now() >= self.until
    }

    /// The page where the person signs in.
    pub(crate) fn page(&self, issuer: &str) -> String {
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&self.verifier));
        let query = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("response_type", "code")
            .append_pair("client_id", self.client.id())
            .append_pair("redirect_uri", &self.redirect_uri)
            .append_pair("scope", "offline_access")
            .append_pair("state", &self.state)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256")
            .append_pair("resource", Resource::Api.name())
            .append_pair("resource", Resource::Relay.name())
            .finish();
        format!("{issuer}{AUTHORIZE}?{query}")
    }

    /// Nothing if the URL does not belong to this sign-in.
    pub(crate) fn read(&self, url: &Url, issuer: &str) -> Option<Returned> {
        let mut target = url.clone();
        target.set_query(None);
        target.set_fragment(None);
        let only = |name: &str| {
            let mut values = url.query_pairs().filter(|(key, _)| key == name);
            let value = values.next().map(|(_, value)| value.into_owned());
            value.filter(|_| values.next().is_none())
        };
        let is_ours = target.as_str() == self.redirect_uri
            && only("state")? == self.state
            && only("iss")? == issuer;
        if !is_ours {
            return None;
        }
        match only("code").filter(|code| !code.is_empty()) {
            Some(code) => Some(Returned::Code(code)),
            None => only("error").map(|error| match error.as_str() {
                "access_denied" => Returned::Denied,
                _ => Returned::Failed,
            }),
        }
    }
}

fn random() -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(io::Error::other)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}
