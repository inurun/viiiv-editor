mod callback;
mod cloud;
mod vault;

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use viiiv_plugin_host::Address;

use crate::desk::Reported;
use callback::{Callback, Returned};
use cloud::{Call, Cloud, Failure};
use vault::{Issued, Plan, RelayPass, Session, Unlocked, User, Vault};

pub use vault::Token;

pub const OFFICIAL_CLOUD: &str = "https://api.viiiv.inurun.work";

const CODE_DIGITS: usize = 6;
const MAX_GOOGLE_LIMIT: Duration = Duration::from_mins(10);

/// Shows a URL to the person. It must not wait until the browser is closed.
pub type Browser = Box<dyn Fn(&str) -> io::Result<()> + Send + Sync>;

/// Problems that the cloud does not know. Clients turn the codes into words.
const ALREADY_SIGNED_IN: &str = "already_signed_in";
const CANCELED: &str = "sign_in_canceled";
const GOOGLE_DENIED: &str = "google_denied";
const GOOGLE_TIMEOUT: &str = "google_timeout";
const INVALID_CODE: &str = "invalid_code";
const NO_BROWSER: &str = "browser_not_opened";
const NOT_READABLE: &str = "not_readable";
const NOT_SAVED: &str = "not_saved";
const SESSION_ENDED: &str = "session_ended";
const SIGNED_OUT: &str = "signed_out";

fn not_saved<E>(_: E) -> String {
    NOT_SAVED.to_owned()
}

/// Why the cloud cannot be asked as the person, or did not do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoToken {
    SignedOut,
    /// It may work later.
    Unavailable(String),
}

impl From<NoToken> for String {
    fn from(reason: NoToken) -> Self {
        match reason {
            NoToken::SignedOut => SIGNED_OUT.to_owned(),
            NoToken::Unavailable(code) => code,
        }
    }
}

impl From<Failure> for NoToken {
    fn from(failure: Failure) -> Self {
        Self::Unavailable(failure.into())
    }
}

/// A sign-in that waits for the person.
enum Pending {
    /// Only this challenge accepts the code from the email. It stays on the Host.
    Code {
        email: String,
        challenge: String,
    },
    Google,
}

impl Pending {
    fn view(&self) -> SignIn {
        match self {
            Self::Code { email, .. } => SignIn::Code {
                email: email.clone(),
            },
            Self::Google => SignIn::Google,
        }
    }
}

/// What clients learn about `Pending`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum SignIn {
    Code { email: String },
    Google,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "plan", rename_all = "camelCase")]
enum Status {
    None,
    Free { email: String },
    Pro { email: String },
}

/// All that clients learn. It holds nothing that could be used in place of the person.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    #[serde(flatten)]
    status: Status,
    sign_in: Option<SignIn>,
    /// What went wrong while nobody waited for an answer.
    problem: Option<String>,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    relay_pass: Option<RelayPass>,
    sign_in: Option<Pending>,
    /// Tells the current sign-in from the ones that were given up.
    attempt: u64,
    /// The token that is still in the vault, because the session after it could not be saved.
    unsaved_over: Option<Token>,
    problem: Option<String>,
}

type Watcher = Box<dyn Fn() + Send>;

#[derive(Deserialize)]
struct EmailStart {
    challenge_id: String,
}

#[derive(Deserialize)]
struct GoogleStart {
    authorization_url: String,
    state: String,
    expires_in: u64,
}

/// The account of the person on this PC. Only this holds the tokens, and only this uses them.
pub struct Account {
    cloud: Cloud,
    vault: Vault,
    browser: Browser,
    /// Held while the session changes, because a refresh token works only once.
    turn: Mutex<()>,
    state: Mutex<State>,
    watchers: Mutex<HashMap<&'static str, Watcher>>,
}

impl Account {
    /// `dir` is the folder for data of this app on this PC. `cloud` may be `http` only on this PC.
    /// Starts signed out if the session cannot be read.
    pub fn open(dir: &Path, cloud: &str, browser: Browser) -> Reported<Arc<Self>> {
        let address = Address::parse_for_development(cloud).map_err(|error| error.to_string())?;
        let vault = Vault::new(dir.join("account.json"));
        let (session, problem) = match vault.read() {
            Ok(session) => (session, None),
            Err(error) => {
                warn!(kind = ?error.kind(), "the session cannot be read");
                (None, Some(NOT_READABLE.to_owned()))
            }
        };
        Ok(Arc::new(Self {
            cloud: Cloud::new(address),
            vault,
            browser,
            turn: Mutex::default(),
            state: Mutex::new(State {
                session,
                problem,
                ..State::default()
            }),
            watchers: Mutex::default(),
        }))
    }

    /// `changed` runs whenever the view may have changed. It must not wait for the account.
    /// A later watcher of the same name replaces this one.
    pub fn watch(&self, name: &'static str, changed: impl Fn() + Send + 'static) {
        self.watchers().insert(name, Box::new(changed));
    }

    pub fn view(&self) -> AccountView {
        let state = self.state();
        let status = match state.session.as_ref().map(|session| session.user.clone()) {
            None => Status::None,
            Some(User { email, plan, .. }) => match plan {
                Plan::Free => Status::Free { email },
                Plan::Pro => Status::Pro { email },
            },
        };
        AccountView {
            status,
            sign_in: state.sign_in.as_ref().map(Pending::view),
            problem: state.problem.clone(),
        }
    }

    /// Tells one signed-in person from another.
    pub fn user_id(&self) -> Option<String> {
        let state = self.state();
        state
            .session
            .as_ref()
            .map(|session| session.user.id.clone())
    }

    /// Sends a code to the address.
    pub fn start_email(&self, email: &str) -> Reported<()> {
        let email = email.trim();
        self.refuse_second_sign_in()?;
        let body = json!({ "email": email });
        let call = Call::Post("/v1/auth/email/start", &body);
        let start: EmailStart = self.cloud.send(call, None)?;
        self.begin(Pending::Code {
            email: email.to_owned(),
            challenge: start.challenge_id,
        })?;
        Ok(())
    }

    /// Signs in with the code that was sent last.
    pub fn verify_email(&self, code: &str) -> Reported<()> {
        let state = self.state();
        let Some(Pending::Code { challenge, .. }) = &state.sign_in else {
            return Err(CANCELED.to_owned());
        };
        let code = digits(code).ok_or(INVALID_CODE)?;
        let body = json!({ "challenge_id": challenge, "code": code });
        let attempt = state.attempt;
        drop(state);
        let call = Call::Post("/v1/auth/email/verify", &body);
        let issued = self.cloud.send(call, None)?;
        self.accept(attempt, issued)
    }

    /// Returns once the browser is asked to open. The view shows what comes of it.
    pub fn start_google(self: &Arc<Self>) -> Reported<()> {
        self.refuse_second_sign_in()?;
        let mut verifier = [0; 32];
        getrandom::fill(&mut verifier).map_err(|error| error.to_string())?;
        let verifier = URL_SAFE_NO_PAD.encode(verifier);
        let callback = Callback::bind().map_err(|error| error.to_string())?;
        let body = json!({
            "redirect_uri": callback.redirect_uri(),
            "code_challenge": URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier)),
            "code_challenge_method": "S256",
        });
        let call = Call::Post("/v1/auth/google/start", &body);
        let start: GoogleStart = self.cloud.send(call, None)?;
        // Anything but a web page would start another program.
        let url = if self.cloud.is_for_development() {
            Address::parse_for_development(&start.authorization_url)
        } else {
            Address::parse(&start.authorization_url)
        };
        let url = url.map_err(|_| String::from(Failure::Unexpected))?;
        let attempt = self.begin(Pending::Google)?;
        if (self.browser)(url.as_str()).is_err() {
            self.give_up(attempt, NO_BROWSER);
            return Err(NO_BROWSER.to_owned());
        }
        let account = self.clone();
        std::thread::spawn(move || {
            let finished = account.finish_google(attempt, &callback, &start, &verifier);
            if let Err(problem) = finished {
                account.give_up(attempt, &problem);
            }
        });
        Ok(())
    }

    fn finish_google(
        &self,
        attempt: u64,
        callback: &Callback,
        start: &GoogleStart,
        verifier: &str,
    ) -> Reported<()> {
        let limit = MAX_GOOGLE_LIMIT.min(Duration::from_secs(start.expires_in));
        let is_wanted = || self.state().attempt == attempt;
        let code = match callback.wait(&start.state, limit, is_wanted) {
            Some(Returned::Code(code)) => code,
            Some(Returned::Denied) => return Err(GOOGLE_DENIED.to_owned()),
            None => return Err(GOOGLE_TIMEOUT.to_owned()),
        };
        let body = json!({
            "state": start.state,
            "code": code,
            "code_verifier": verifier,
            "redirect_uri": callback.redirect_uri(),
        });
        let call = Call::Post("/v1/auth/google/exchange", &body);
        let issued = self.cloud.send(call, None)?;
        self.accept(attempt, issued)
    }

    pub fn cancel_sign_in(&self) {
        let mut state = self.state();
        state.attempt += 1;
        state.sign_in = None;
        state.problem = None;
        drop(state);
        self.changed();
    }

    /// Asks the cloud for the plan of today.
    pub fn refresh(&self) -> Reported<()> {
        let user: User = self.call(Call::Get("/v1/auth/me"))?;
        let session = self.state().session.clone();
        if let Some(session) = session.filter(|session| session.user != user) {
            // The token names the plan as well.
            self.renew(&session.access_token)?;
        }
        Ok(())
    }

    /// Forgets the session on this PC even if the cloud cannot be told.
    pub fn sign_out(&self) -> Reported<()> {
        let (session, cleared) = self.forget();
        if let Some(session) = session {
            self.revoke(&session.refresh_token);
        }
        cleared
    }

    /// Ends the sessions on every device, such as after one was lost. Nothing changes if the cloud cannot be told.
    pub fn sign_out_everywhere(&self) -> Reported<()> {
        self.call::<Value>(Call::Ask("/v1/auth/logout-all"))?;
        self.forget().1
    }

    /// Returns the session that has ended, and whether nothing of it is left on this PC.
    fn forget(&self) -> (Option<Session>, Reported<()>) {
        let turn = self.take_turn();
        let vault = match self.vault.unlock().map_err(not_saved) {
            Ok(vault) => vault,
            Err(error) => return (None, Err(error)),
        };
        // Another viiiv on this PC may have renewed the session.
        let saved = self.latest(&vault).ok().flatten();
        let cleared = vault.clear().map_err(not_saved);
        drop(vault);
        let mut state = self.state();
        let session = saved.or(state.session.take());
        *state = State {
            attempt: state.attempt + 1,
            ..State::default()
        };
        drop(state);
        drop(turn);
        info!("signed out");
        self.changed();
        (session, cleared)
    }

    /// A token that only the official relay accepts. It is kept, because the cloud gives out only so many.
    pub fn relay_token(&self) -> Result<Token, NoToken> {
        let user = self.user_id().ok_or(NoToken::SignedOut)?;
        let state = self.state();
        let kept = state.relay_pass.as_ref();
        if let Some(pass) = kept.filter(|pass| pass.is_fresh_for(&user)) {
            return Ok(pass.token.clone());
        }
        drop(state);
        let issued = self.call(Call::Ask("/v1/auth/relay-token"))?;
        let mut state = self.state();
        // The person may have signed out meanwhile.
        if state.session.as_ref().map(|session| &session.user.id) != Some(&user) {
            return Err(NoToken::SignedOut);
        }
        let pass = state.relay_pass.insert(RelayPass::new(user, issued));
        Ok(pass.token.clone())
    }

    /// Makes sure that a token which the relay refused is not used again.
    pub fn drop_relay_token(&self, refused: &Token) {
        let mut state = self.state();
        state.relay_pass.take_if(|pass| pass.token == *refused);
    }

    /// The token for the cloud. It is renewed if it is about to expire.
    fn token(&self) -> Result<Token, NoToken> {
        let session = self.state().session.clone().ok_or(NoToken::SignedOut)?;
        if session.is_fresh() {
            return Ok(session.access_token);
        }
        self.renew(&session.access_token)
    }

    /// Replaces a token that was refused or is about to expire, unless that has happened already.
    fn renew(&self, old: &Token) -> Result<Token, NoToken> {
        let unavailable = |_| NoToken::Unavailable(NOT_SAVED.to_owned());
        let _turn = self.take_turn();
        let vault = self.vault.unlock().map_err(unavailable)?;
        // Another viiiv on this PC may have renewed or ended the session.
        let Some(saved) = self.latest(&vault).map_err(unavailable)? else {
            self.set_session(None);
            return Err(NoToken::SignedOut);
        };
        if saved.access_token != *old && saved.is_fresh() {
            if self.state().unsaved_over.is_some() {
                return Ok(self.store(&vault, saved));
            }
            let token = saved.access_token.clone();
            self.set_session(Some(saved));
            return Ok(token);
        }
        let body = json!({ "refresh_token": saved.refresh_token });
        match self
            .cloud
            .send::<Issued>(Call::Post("/v1/auth/refresh", &body), None)
        {
            Ok(issued) => Ok(self.store(&vault, Session::from(issued))),
            Err(failure) if failure.is_unauthorized() => {
                warn!("the cloud ended the session");
                let _ = vault.clear();
                self.state().problem = Some(SESSION_ENDED.to_owned());
                self.set_session(None);
                Err(NoToken::SignedOut)
            }
            Err(failure) => Err(failure.into()),
        }
    }

    /// Asks the cloud as the person. Whoever needs the cloud goes through here and never sees a token.
    fn call<T: serde::de::DeserializeOwned>(&self, call: Call) -> Result<T, NoToken> {
        let token = self.token()?;
        let answer = self.cloud.send(call, Some(&token));
        match &answer {
            Err(failure) if failure.is_unauthorized() || failure.needs_subscription() => {}
            _ => return Ok(answer?),
        }
        // The plan may have changed since the token was made.
        let token = self.renew(&token)?;
        let answer = self.cloud.send(call, Some(&token));
        if matches!(&answer, Err(failure) if failure.needs_subscription()) {
            self.lower_plan(&token);
        }
        Ok(answer?)
    }

    fn lower_plan(&self, token: &Token) {
        let _turn = self.take_turn();
        let Ok(vault) = self.vault.unlock() else {
            return;
        };
        let saved = self.latest(&vault).ok().flatten();
        if let Some(mut session) = saved.filter(|session| session.access_token == *token) {
            session.user.plan = Plan::Free;
            self.store(&vault, session);
        }
    }

    fn refuse_second_sign_in(&self) -> Reported<()> {
        match self.state().session {
            Some(_) => Err(ALREADY_SIGNED_IN.to_owned()),
            None => Ok(()),
        }
    }

    /// Gives up the sign-in before.
    fn begin(&self, sign_in: Pending) -> Reported<u64> {
        self.refuse_second_sign_in()?;
        let mut state = self.state();
        state.attempt += 1;
        state.sign_in = Some(sign_in);
        state.problem = None;
        let attempt = state.attempt;
        drop(state);
        self.changed();
        Ok(attempt)
    }

    fn give_up(&self, attempt: u64, problem: &str) {
        let mut state = self.state();
        if state.attempt != attempt {
            return;
        }
        state.attempt += 1;
        state.sign_in = None;
        state.problem = Some(problem.to_owned());
        drop(state);
        warn!(problem, "not signed in");
        self.changed();
    }

    /// Ends the new session at once if the person gave up meanwhile.
    fn accept(&self, attempt: u64, issued: Issued) -> Reported<()> {
        let session = Session::from(issued);
        let refresh_token = session.refresh_token.clone();
        let kept = self.keep(attempt, session);
        if kept.is_err() {
            self.revoke(&refresh_token);
        }
        kept
    }

    fn keep(&self, attempt: u64, session: Session) -> Reported<()> {
        let _turn = self.take_turn();
        let vault = self.vault.unlock().map_err(not_saved)?;
        let mut state = self.state();
        if state.attempt != attempt {
            return Err(CANCELED.to_owned());
        }
        vault.save(&session).map_err(not_saved)?;
        info!(plan = ?session.user.plan, "signed in");
        *state = State {
            session: Some(session),
            attempt: attempt + 1,
            ..State::default()
        };
        drop(state);
        self.changed();
        Ok(())
    }

    fn revoke(&self, refresh_token: &Token) {
        let body = json!({ "refresh_token": refresh_token });
        let call = Call::Post("/v1/auth/logout", &body);
        if let Err(failure) = self.cloud.send::<Value>(call, None) {
            warn!(code = failure.code(), "the cloud was not told to sign out");
        }
    }

    /// What the vault holds, or what should have replaced it.
    fn latest(&self, vault: &Unlocked) -> io::Result<Option<Session>> {
        let saved = vault.read()?;
        let state = self.state();
        let kept = saved.as_ref().map(|saved| &saved.access_token);
        let is_old = kept.is_some() && kept == state.unsaved_over.as_ref();
        Ok(if is_old { state.session.clone() } else { saved })
    }

    /// Keeps the session even if it cannot be saved, because the one in the vault does not work anymore.
    fn store(&self, vault: &Unlocked, session: Session) -> Token {
        let token = session.access_token.clone();
        let saved = vault.save(&session);
        let mut state = self.state();
        if let Err(error) = saved {
            warn!(kind = ?error.kind(), "the session is not saved");
            let old = vault.read().ok().flatten();
            state.unsaved_over = old.map(|old| old.access_token);
            state.problem = Some(NOT_SAVED.to_owned());
        } else if state.unsaved_over.take().is_some() {
            state.problem = None;
        }
        state.session = Some(session);
        drop(state);
        self.changed();
        token
    }

    fn set_session(&self, session: Option<Session>) {
        let mut state = self.state();
        state.session = session;
        state.unsaved_over = None;
        drop(state);
        self.changed();
    }

    fn changed(&self) {
        self.watchers().values().for_each(|changed| changed());
    }

    fn take_turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn watchers(&self) -> MutexGuard<'_, HashMap<&'static str, Watcher>> {
        self.watchers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Japanese keyboards type wide digits, and people copy spaces along.
fn digits(code: &str) -> Option<String> {
    let narrow = |char: char| match char {
        '０'..='９' => char::from_u32(char as u32 - '０' as u32 + '0' as u32),
        char => Some(char),
    };
    let code: String = code
        .chars()
        .filter(|char| !char.is_whitespace())
        .filter_map(narrow)
        .collect();
    let is_code = code.len() == CODE_DIGITS && code.bytes().all(|byte| byte.is_ascii_digit());
    is_code.then_some(code)
}

#[cfg(test)]
mod tests;
