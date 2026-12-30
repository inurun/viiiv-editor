mod callback;
mod cloud;
mod sign_in;
mod vault;

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tracing::{info, warn};
use url::Url;
use viiiv_plugin_host::{Address, FALLBACK, Text};

use crate::desk::Reported;
use callback::Callback;
use cloud::{Cloud, Failure, parse};
use sign_in::{Pending, Resource, Returned};
use vault::{Client, Issued, Pass, Plan, Session, Unlocked, User, Vault};

pub use vault::Token;

/// The servers of viiiv that the account talks to.
#[derive(Clone, Copy, Debug)]
pub struct Servers<'a> {
    /// Signs people in and gives out the tokens.
    pub auth: &'a str,
    pub api: &'a str,
}

impl Servers<'static> {
    pub const OFFICIAL: Self = Self {
        auth: "https://auth.viiiv.inurun.work",
        api: "https://api.viiiv.inurun.work",
    };
}

const TOKEN: &str = "/api/auth/oauth2/token";
const REVOKE: &str = "/api/auth/oauth2/revoke";
const ACCOUNT_PAGE: &str = "/account";

/// Where the browser of a phone goes back to the app. The app registers the scheme.
const DEVICE_REDIRECT_URI: &str = "work.inurun.viiiv:/oauth/callback";
const DEVICE_POLL: Duration = Duration::from_secs(1);

/// The sign-in server repeats its answer to a refresh for 60 seconds. Later, the same request counts as
/// theft and ends the sessions of the person on every device, so a slow network needs some time to spare.
const RESEND_LIMIT: Duration = if cfg!(test) {
    Duration::from_millis(400)
} else {
    Duration::from_secs(45)
};
/// It may still be busy with the request whose answer was lost, and refuses the same one meanwhile.
const RESEND_PAUSE: Duration = if cfg!(test) {
    Duration::from_millis(20)
} else {
    Duration::from_millis(2_500)
};

/// Shows a URL to the person. It must not wait until the browser is closed.
pub type Browser = Box<dyn Fn(&str) -> io::Result<()> + Send + Sync>;

/// Problems that the cloud does not know. Clients turn the codes into words of their language.
const ALREADY_SIGNED_IN: &str = "already_signed_in";
const CANCELED: &str = "sign_in_canceled";
const DENIED: &str = "sign_in_denied";
const FAILED: &str = "sign_in_failed";
const NO_BROWSER: &str = "browser_not_opened";
const NOT_READABLE: &str = "not_readable";
const NOT_SAVED: &str = "not_saved";
const SESSION_ENDED: &str = "session_ended";
const SIGNED_OUT: &str = "signed_out";
const TIMEOUT: &str = "sign_in_timeout";
const WRONG_RETURN: &str = "wrong_return";

fn coded(code: &str) -> Text {
    Text::Plain(code.to_owned())
}

fn not_saved<E>(_: E) -> Text {
    coded(NOT_SAVED)
}

/// Why the cloud cannot be asked as the person, or did not do it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoToken {
    SignedOut,
    /// It may work later.
    Unavailable(String),
}

impl From<NoToken> for Text {
    fn from(reason: NoToken) -> Self {
        match reason {
            NoToken::SignedOut => coded(SIGNED_OUT),
            NoToken::Unavailable(code) => Self::Plain(code),
        }
    }
}

impl From<Failure> for NoToken {
    fn from(failure: Failure) -> Self {
        Self::Unavailable(failure.code().to_owned())
    }
}

struct SignIn {
    pending: Pending,
    /// The browser came back, and the code may be used only once.
    is_finishing: bool,
}

/// The browser came back from the current sign-in.
enum Taken {
    First {
        attempt: u64,
        pending: Pending,
        returned: Returned,
    },
    Again,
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
    is_signing_in: bool,
    /// What went wrong while nobody waited for an answer.
    problem: Option<String>,
}

#[derive(Default)]
struct State {
    session: Option<Session>,
    passes: HashMap<Resource, Pass>,
    sign_in: Option<SignIn>,
    /// Tells the current sign-in from the ones that were given up.
    attempt: u64,
    /// The refresh token that is still in the vault, because the one after it could not be saved.
    unsaved_over: Option<Token>,
    problem: Option<String>,
}

impl State {
    /// Whoever comes first with a valid return uses it, since a code that is used twice ends the session.
    fn take(&mut self, url: &Url, issuer: &str) -> Option<Taken> {
        let attempt = self.attempt;
        let sign_in = self.sign_in.as_mut()?;
        let returned = sign_in.pending.read(url, issuer)?;
        if std::mem::replace(&mut sign_in.is_finishing, true) {
            return Some(Taken::Again);
        }
        Some(Taken::First {
            attempt,
            pending: sign_in.pending.clone(),
            returned,
        })
    }
}

type Watcher = Box<dyn Fn() + Send>;

/// The account of the person on this PC. Only this holds the tokens, and only this uses them.
pub struct Account {
    cloud: Cloud,
    vault: Vault,
    browser: Browser,
    /// Held while the session changes, because a refresh token works only once.
    turn: Mutex<()>,
    state: Mutex<State>,
    watchers: Mutex<HashMap<String, Watcher>>,
}

impl Account {
    /// `dir` is the folder for data of this app on this PC. The servers may be `http` only on this PC.
    /// Starts signed out if the session cannot be read.
    pub fn open(dir: &Path, servers: Servers, browser: Browser) -> Reported<Arc<Self>> {
        let address = |url| Address::parse_for_development(url).map_err(Text::from);
        let cloud = Cloud::new(address(servers.auth)?, address(servers.api)?);
        let vault = Vault::new(dir.join("account.json"));
        let (session, problem) = match vault.read() {
            Ok(session) => (session, None),
            Err(error) => {
                warn!(kind = ?error.kind(), "the session cannot be read");
                (None, Some(NOT_READABLE.to_owned()))
            }
        };
        Ok(Arc::new(Self {
            cloud,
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
    pub fn watch(&self, name: &str, changed: impl Fn() + Send + 'static) {
        self.watchers().insert(name.to_owned(), Box::new(changed));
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
            is_signing_in: state.sign_in.is_some(),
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

    /// Returns once the browser of this PC is asked to open. The view shows what comes of it.
    pub fn start_sign_in(self: &Arc<Self>) -> Reported<()> {
        let callback = Callback::bind().map_err(Text::from)?;
        let pending = Pending::new(Client::Desktop, callback.redirect_uri());
        let (attempt, page) = self.begin(pending)?;
        if (self.browser)(&page).is_err() {
            self.give_up(attempt, NO_BROWSER);
            return Err(coded(NO_BROWSER));
        }
        let account = self.clone();
        std::thread::spawn(move || {
            let taken = callback.wait(|url| account.take(url), || account.is_waiting(attempt));
            drop(callback);
            match taken {
                // The view shows the problem.
                Some(taken) => drop(account.finish(taken)),
                None => account.give_up_waiting(attempt),
            }
        });
        Ok(())
    }

    /// Returns the page that a phone opens in its own browser. The phone hands what comes back to
    /// `finish_sign_in`, which is worth nothing without the verifier that stays here.
    pub fn start_sign_in_on_device(self: &Arc<Self>) -> Reported<String> {
        let pending = Pending::new(Client::Mobile, DEVICE_REDIRECT_URI.to_owned());
        let (attempt, page) = self.begin(pending)?;
        let account = self.clone();
        std::thread::spawn(move || {
            while account.is_waiting(attempt) {
                sleep(DEVICE_POLL);
            }
            account.give_up_waiting(attempt);
        });
        Ok(page)
    }

    /// `url` is where the browser went back to, even if a person had to copy it.
    /// The same one may come twice, such as after a lost connection.
    pub fn finish_sign_in(&self, url: &str) -> Reported<()> {
        let mut state = self.state();
        if state.session.is_some() {
            return Err(coded(ALREADY_SIGNED_IN));
        }
        if state.sign_in.is_none() {
            return Err(coded(CANCELED));
        }
        let url = Url::parse(url.trim()).map_err(|_| coded(WRONG_RETURN))?;
        let taken = state
            .take(&url, self.cloud.issuer())
            .ok_or_else(|| coded(WRONG_RETURN))?;
        drop(state);
        self.finish(taken)
    }

    fn take(&self, url: &Url) -> Option<Taken> {
        self.state().take(url, self.cloud.issuer())
    }

    fn finish(&self, taken: Taken) -> Reported<()> {
        let Taken::First {
            attempt,
            pending,
            returned,
        } = taken
        else {
            return Ok(());
        };
        let finished = match returned {
            Returned::Code(code) => self.exchange(attempt, &pending, &code),
            Returned::Denied => Err(coded(DENIED)),
            Returned::Failed => Err(coded(FAILED)),
        };
        if let Err(problem) = &finished {
            self.give_up(attempt, problem.get(FALLBACK));
        }
        finished
    }

    /// It is never repeated, because a second use of the code would end the session.
    fn exchange(&self, attempt: u64, pending: &Pending, code: &str) -> Reported<()> {
        let form = [
            ("grant_type", "authorization_code"),
            ("client_id", pending.client.id()),
            ("code", code),
            ("redirect_uri", &pending.redirect_uri),
            ("code_verifier", &pending.verifier),
            ("resource", Resource::Api.name()),
        ];
        let issued: Issued = parse(&self.cloud.auth(TOKEN, &form)?)?;
        self.accept(attempt, pending.client, issued)
    }

    fn is_waiting(&self, attempt: u64) -> bool {
        let state = self.state();
        let sign_in = state.sign_in.as_ref();
        let is_open =
            sign_in.is_some_and(|sign_in| !sign_in.is_finishing && !sign_in.pending.is_late());
        state.attempt == attempt && is_open
    }

    /// Whoever has the return already goes on.
    fn give_up_waiting(&self, attempt: u64) {
        let is_finishing = self
            .state()
            .sign_in
            .as_ref()
            .is_some_and(|sign_in| sign_in.is_finishing);
        if !is_finishing {
            self.give_up(attempt, TIMEOUT);
        }
    }

    pub fn cancel_sign_in(&self) {
        let mut state = self.state();
        state.attempt += 1;
        state.sign_in = None;
        state.problem = None;
        drop(state);
        self.changed();
    }

    /// Shows where the person changes the account itself, such as to sign out everywhere or to delete it.
    pub fn open_account_page(&self) -> Reported<()> {
        let page = format!("{}{ACCOUNT_PAGE}", self.cloud.issuer());
        (self.browser)(&page).map_err(|_| coded(NO_BROWSER))
    }

    /// Asks the cloud for the plan of today, which comes with a new token.
    pub fn refresh(&self) -> Reported<()> {
        let old = self.kept(Resource::Api);
        self.renew(Resource::Api, old.as_ref())?;
        Ok(())
    }

    /// Forgets the session on this PC even if the cloud cannot be told.
    pub fn sign_out(&self) -> Reported<()> {
        let (session, cleared) = self.forget();
        if let Some(session) = session {
            self.revoke(session.client, &session.refresh_token);
        }
        cleared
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

    /// A token that only the official relay accepts.
    pub fn relay_token(&self) -> Result<Token, NoToken> {
        self.token(Resource::Relay)
    }

    /// Makes sure that a token which the relay refused is not used again.
    pub fn drop_relay_token(&self, refused: &Token) {
        let mut state = self.state();
        let kept = state.passes.get(&Resource::Relay);
        if kept.is_some_and(|pass| pass.token == *refused) {
            state.passes.remove(&Resource::Relay);
        }
    }

    /// Asks the API as the person. Whoever needs it goes through here and never sees a token.
    pub fn call<T: DeserializeOwned>(&self, path: &str, body: &Value) -> Result<T, NoToken> {
        let token = self.token(Resource::Api)?;
        let answer = self.cloud.api(path, body, &token);
        let may_be_old = match &answer {
            Err(failure) if failure.is_unauthorized() => true,
            // The plan may have changed since the token was made.
            Err(failure) if failure.needs_subscription() => !self.is_refused_for_plan(&token),
            _ => false,
        };
        if !may_be_old {
            return Ok(answer?);
        }
        let token = self.renew(Resource::Api, Some(&token))?;
        let answer = self.cloud.api(path, body, &token);
        if matches!(&answer, Err(failure) if failure.needs_subscription()) {
            self.lower_plan(&token);
        }
        Ok(answer?)
    }

    fn kept(&self, resource: Resource) -> Option<Token> {
        let state = self.state();
        let pass = state.passes.get(&resource).filter(|pass| pass.is_fresh());
        pass.map(|pass| pass.token.clone())
    }

    /// The token for the server. It is renewed if it is about to expire.
    fn token(&self, resource: Resource) -> Result<Token, NoToken> {
        self.kept(resource)
            .map_or_else(|| self.renew(resource, None), Ok)
    }

    /// Gets a token that is not the `refused` one, unless somebody else has done so meanwhile.
    fn renew(&self, resource: Resource, refused: Option<&Token>) -> Result<Token, NoToken> {
        let unavailable = |_| NoToken::Unavailable(NOT_SAVED.to_owned());
        let _turn = self.take_turn();
        if self.state().session.is_none() {
            return Err(NoToken::SignedOut);
        }
        let kept = self.kept(resource);
        if let Some(token) = kept.filter(|token| Some(token) != refused) {
            return Ok(token);
        }
        let vault = self.vault.unlock().map_err(unavailable)?;
        // Another viiiv on this PC may have used the refresh token or ended the session.
        let Some(saved) = self.latest(&vault).map_err(unavailable)? else {
            self.end_session(None);
            return Err(NoToken::SignedOut);
        };
        match self.rotate(resource, &saved) {
            Ok(issued) => {
                let (session, pass) = issued.split(saved.client);
                let token = pass.token.clone();
                self.store(&vault, session, Some((resource, pass)));
                Ok(token)
            }
            Err(failure) if failure.is_invalid_grant() => {
                warn!("the cloud ended the session");
                let _ = vault.clear();
                self.end_session(Some(SESSION_ENDED));
                Err(NoToken::SignedOut)
            }
            Err(failure) => Err(failure.into()),
        }
    }

    /// Uses up the refresh token. If the answer is lost, the token may be used up all the same,
    /// so the same request is sent again while the cloud still repeats its answer.
    fn rotate(&self, resource: Resource, session: &Session) -> Result<Issued, Failure> {
        let form = [
            ("grant_type", "refresh_token"),
            ("client_id", session.client.id()),
            ("refresh_token", session.refresh_token.expose()),
            ("resource", resource.name()),
        ];
        // Unlike `Instant`, it goes on while the PC sleeps.
        let start = SystemTime::now();
        let mut is_in_doubt = false;
        loop {
            let answer = self.cloud.auth(TOKEN, &form);
            let failure = match answer.and_then(|body| parse(&body)) {
                Ok(issued) => return Ok(issued),
                Err(failure) => failure,
            };
            is_in_doubt |= failure.leaves_doubt();
            let is_in_time = |spent: Duration| spent + RESEND_PAUSE < RESEND_LIMIT;
            if !is_in_doubt || !start.elapsed().is_ok_and(is_in_time) {
                return Err(failure);
            }
            sleep(RESEND_PAUSE);
        }
    }

    fn is_refused_for_plan(&self, token: &Token) -> bool {
        let state = self.state();
        let pass = state.passes.get(&Resource::Api);
        pass.is_some_and(|pass| pass.token == *token && pass.is_refused_for_plan)
    }

    /// Believes the API rather than the token, and does not renew this token for the plan again.
    fn lower_plan(&self, token: &Token) {
        let _turn = self.take_turn();
        let Ok(vault) = self.vault.unlock() else {
            return;
        };
        let mut state = self.state();
        let pass = state.passes.get_mut(&Resource::Api);
        let Some(pass) = pass.filter(|pass| pass.token == *token) else {
            return;
        };
        pass.is_refused_for_plan = true;
        drop(state);
        if let Ok(Some(mut session)) = self.latest(&vault) {
            session.user.plan = Plan::Free;
            self.store(&vault, session, None);
        }
    }

    fn refuse_second_sign_in(&self) -> Reported<()> {
        match self.state().session {
            Some(_) => Err(coded(ALREADY_SIGNED_IN)),
            None => Ok(()),
        }
    }

    /// Gives up the sign-in before. Returns the page to open.
    fn begin(&self, pending: io::Result<Pending>) -> Reported<(u64, String)> {
        let pending = pending.map_err(Text::from)?;
        self.refuse_second_sign_in()?;
        let page = pending.page(self.cloud.issuer());
        let mut state = self.state();
        state.attempt += 1;
        state.sign_in = Some(SignIn {
            pending,
            is_finishing: false,
        });
        state.problem = None;
        let attempt = state.attempt;
        drop(state);
        self.changed();
        Ok((attempt, page))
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
    fn accept(&self, attempt: u64, client: Client, issued: Issued) -> Reported<()> {
        let (session, pass) = issued.split(client);
        let refresh_token = session.refresh_token.clone();
        let kept = self.keep(attempt, session, pass);
        if kept.is_err() {
            self.revoke(client, &refresh_token);
        }
        kept
    }

    fn keep(&self, attempt: u64, session: Session, pass: Pass) -> Reported<()> {
        let _turn = self.take_turn();
        let vault = self.vault.unlock().map_err(not_saved)?;
        let mut state = self.state();
        if state.attempt != attempt {
            return Err(coded(CANCELED));
        }
        vault.save(&session).map_err(not_saved)?;
        info!(plan = ?session.user.plan, "signed in");
        *state = State {
            session: Some(session),
            passes: HashMap::from([(Resource::Api, pass)]),
            attempt: attempt + 1,
            ..State::default()
        };
        drop(state);
        self.changed();
        Ok(())
    }

    fn revoke(&self, client: Client, refresh_token: &Token) {
        let form = [
            ("client_id", client.id()),
            ("token_type_hint", "refresh_token"),
            ("token", refresh_token.expose()),
        ];
        if let Err(failure) = self.cloud.auth(REVOKE, &form) {
            warn!(code = failure.code(), "the cloud was not told to sign out");
        }
    }

    /// What the vault holds, or what should have replaced it.
    fn latest(&self, vault: &Unlocked) -> io::Result<Option<Session>> {
        let saved = vault.read()?;
        let state = self.state();
        let kept = saved.as_ref().map(|saved| &saved.refresh_token);
        let is_old = kept.is_some() && kept == state.unsaved_over.as_ref();
        Ok(if is_old { state.session.clone() } else { saved })
    }

    /// Keeps the session even if it cannot be saved, because the one in the vault does not work anymore.
    fn store(&self, vault: &Unlocked, session: Session, pass: Option<(Resource, Pass)>) {
        let saved = vault.save(&session);
        let mut state = self.state();
        if let Err(error) = saved {
            warn!(kind = ?error.kind(), "the session is not saved");
            let old = vault.read().ok().flatten();
            state.unsaved_over = old.map(|old| old.refresh_token);
            state.problem = Some(NOT_SAVED.to_owned());
        } else if state.unsaved_over.take().is_some() {
            state.problem = None;
        }
        let before = state.session.replace(session);
        // Another viiiv on this PC may have signed in somebody else.
        if before.map(|before| before.user.id)
            != state.session.as_ref().map(|now| now.user.id.clone())
        {
            state.passes.clear();
        }
        state.passes.extend(pass);
        drop(state);
        self.changed();
    }

    fn end_session(&self, problem: Option<&str>) {
        let mut state = self.state();
        *state = State {
            attempt: state.attempt,
            problem: problem.map(str::to_owned),
            ..State::default()
        };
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

    fn watchers(&self) -> MutexGuard<'_, HashMap<String, Watcher>> {
        self.watchers.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
pub(crate) mod tests;
