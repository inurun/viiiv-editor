use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, interval, sleep, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::header::{
    AUTHORIZATION, RETRY_AFTER, SEC_WEBSOCKET_PROTOCOL,
};
use tokio_tungstenite::tungstenite::http::{HeaderValue, StatusCode, Uri};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async_with_config};
use viiiv_host::{Account, NoToken, Token};

use crate::channel::{Assembly, Channel, Greeting, Refused, accept};
use crate::guest::Outlet;
use crate::remote::Remote;
use crate::store::{DeviceKey, Relay, Secret};
use crate::wire::{FromDevice, Hello};

const CONNECT_LIMIT: Duration = Duration::from_secs(10);
const HELLO_LIMIT: Duration = Duration::from_secs(10);
const PING_INTERVAL: Duration = Duration::from_secs(20);
/// The relay answers every ping, so a longer silence means that the connection is gone.
const SILENCE_LIMIT: Duration = Duration::from_secs(45);
const SWEEP_INTERVAL: Duration = Duration::from_secs(5);
const MIN_RETRY: Duration = Duration::from_millis(500);
const MAX_RETRY: Duration = Duration::from_secs(15);
const MAX_FRAME_BYTES: usize = 128 << 10;
const MAX_WAITING_FRAMES: usize = 64;

/// The first byte of every frame between the Host and the relay. The number of the connection follows.
const DATA: u8 = 0;
const OPENED: u8 = 1;
const CLOSED: u8 = 2;
const HEADER_BYTES: usize = 5;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "camelCase")]
pub enum Link {
    Off,
    Connecting,
    Online,
    /// The official relay needs an account.
    SignedOut,
    Failed(String),
}

impl Link {
    /// The state without the reason, which may name the relay.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Connecting => "connecting",
            Self::Online => "online",
            Self::SignedOut => "signedOut",
            Self::Failed(_) => "failed",
        }
    }
}

pub(crate) fn parse(relay: &str) -> Result<String, String> {
    let relay = relay.trim().trim_end_matches('/');
    let invalid = || format!("not of the form wss://<host>: {relay:?}");
    let request = relay.into_client_request().map_err(|_| invalid())?;
    let uri = request.uri();
    let is_plain = uri.path() == "/" && uri.query().is_none() && !relay.contains(['@', '#']);
    if !matches!(uri.scheme_str(), Some("ws" | "wss")) || !is_plain {
        return Err(invalid());
    }
    Ok(relay.to_owned())
}

/// Whether nobody on the way can read what is sent there.
pub(crate) fn is_private(relay: &str) -> bool {
    let address = relay.parse::<Uri>();
    address.is_ok_and(|address| {
        let host = address.host().unwrap_or_default().trim_matches(['[', ']']);
        let is_here = host.parse().is_ok_and(|ip: IpAddr| ip.is_loopback());
        address.scheme_str() == Some("wss") || is_here
    })
}

fn frame(kind: u8, connection: u32, payload: &[u8]) -> Message {
    let mut frame = Vec::with_capacity(HEADER_BYTES + payload.len());
    frame.push(kind);
    frame.extend_from_slice(&connection.to_be_bytes());
    frame.extend_from_slice(payload);
    Message::Binary(frame.into())
}

/// Leads the frames of one connection to the relay.
pub(crate) struct Frames {
    connection: u32,
    queue: mpsc::Sender<Message>,
}

impl Frames {
    /// Waits while too many frames wait for the relay. Returns whether the connection is still there.
    pub(crate) fn send(&self, payload: &[u8]) -> bool {
        let frame = frame(DATA, self.connection, payload);
        self.queue.blocking_send(frame).is_ok()
    }
}

/// Why the relay closes a connection. The numbers are those of `relay/src/limits.ts`.
const TOO_LARGE: u16 = 1009;
const TIMEOUT: u16 = 4408;
const REPLACED: u16 = 4409;
const TOO_MANY: u16 = 4429;

/// The names that the relay knows from `relay/src/auth.ts`.
const PROTOCOL: &str = "viiiv.relay.v1";
const TOKEN_PREFIX: &str = "viiiv.jwt.";

const NO_ANSWER: &str = "the relay does not answer";
const REPLACED_ERROR: &str =
    "another viiiv on this PC took over the relay. Set the relay again to take it back";

const TOO_MANY_ERROR: &str = "the relay has no room left for this account";
const TOO_OFTEN_ERROR: &str = "the relay was asked too often from this network";
const REFUSED_ERROR: &str = "the relay did not accept the account";

/// How a connection to the relay ended.
enum End {
    Unreachable(String),
    Lost(String),
    SignedOut,
    /// Coming back by itself would throw the other Host out, which would do the same.
    Replaced,
}

impl End {
    fn closed(code: Option<u16>) -> Self {
        Self::Lost(match code {
            Some(REPLACED) => return Self::Replaced,
            // Trying again at once would only make it worse.
            Some(TOO_MANY) => return Self::Unreachable(TOO_MANY_ERROR.to_owned()),
            Some(TIMEOUT) => "the relay heard nothing for too long".to_owned(),
            Some(TOO_LARGE) => "the relay refused a frame that is too large".to_owned(),
            Some(code) => format!("the relay closed the connection ({code})"),
            None => "the relay closed the connection".to_owned(),
        })
    }
}

/// Runs until the last `Arc` of the remote is dropped.
pub(crate) fn start(
    remote: Weak<Remote>,
    mut relays: watch::Receiver<Option<Relay>>,
    mut dismissals: mpsc::UnboundedReceiver<DeviceKey>,
) -> io::Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    std::thread::spawn(move || {
        runtime.block_on(async {
            let mut retry = MIN_RETRY;
            let mut can_renew = true;
            loop {
                let relay = relays.borrow_and_update().clone();
                let Some(current) = remote.upgrade() else {
                    return;
                };
                let Some(relay) = relay else {
                    current.set_link(Link::Off);
                    drop(current);
                    if relays.changed().await.is_err() {
                        return;
                    }
                    continue;
                };
                current.set_link(Link::Connecting);
                let session = Session {
                    remote: remote.clone(),
                    peers: HashMap::new(),
                };
                let route = current.route(&relay);
                drop(current);
                tokio::select! {
                    changed = relays.changed() => {
                        if changed.is_err() {
                            return;
                        }
                        retry = MIN_RETRY;
                        continue;
                    }
                    end = session.run(route, &mut can_renew, &mut dismissals) => {
                        let Some(current) = remote.upgrade() else {
                            return;
                        };
                        let error = match end {
                            End::Unreachable(error) => error,
                            End::Lost(error) => {
                                retry = MIN_RETRY;
                                error
                            }
                            waiting @ (End::Replaced | End::SignedOut) => {
                                current.set_link(match waiting {
                                    End::SignedOut => Link::SignedOut,
                                    _ => Link::Failed(REPLACED_ERROR.to_owned()),
                                });
                                drop(current);
                                if relays.changed().await.is_err() {
                                    return;
                                }
                                continue;
                            }
                        };
                        current.set_link(Link::Failed(error));
                    }
                }
                tokio::select! {
                    changed = relays.changed() => {
                        if changed.is_err() {
                            return;
                        }
                    }
                    () = sleep(retry) => retry = MAX_RETRY.min(retry * 2),
                }
            }
        });
    });
    Ok(())
}

/// What is known about one connection that the relay opened for a device.
enum Peer {
    Unknown {
        since: Instant,
    },
    /// Proves with its first message that it is there, and is not only a copy of a greeting.
    Greeted {
        since: Instant,
        secured: Secured,
        offered: Option<Secret>,
    },
    Welcome(Secured),
}

struct Secured {
    device: DeviceKey,
    channel: Arc<Channel>,
    assembly: Assembly,
}

/// Where the room is and what opens it.
pub(crate) struct Route {
    pub(crate) relay: String,
    pub(crate) room: String,
    pub(crate) secret: String,
    /// Only for the official relay. No other may see a token.
    pub(crate) account: Option<Arc<Account>>,
}

impl Route {
    async fn token(&self) -> Result<Option<Token>, End> {
        match self.account.clone() {
            Some(account) => ask(move || account.relay_token()).await.map(Some),
            None => Ok(None),
        }
    }

    /// `can_renew` keeps a relay that accepts no token at all from using up the tokens of the account.
    async fn open(&self, can_renew: &mut bool) -> Result<Socket, End> {
        let token = self.token().await?;
        let error = match timeout(CONNECT_LIMIT, connect(self, token.as_ref())).await {
            Ok(Ok(socket)) => {
                *can_renew = true;
                return Ok(socket);
            }
            Ok(Err(Error::Http(response))) => match response.status() {
                StatusCode::TOO_MANY_REQUESTS if response.headers().contains_key(RETRY_AFTER) => {
                    TOO_OFTEN_ERROR.to_owned()
                }
                StatusCode::TOO_MANY_REQUESTS => TOO_MANY_ERROR.to_owned(),
                StatusCode::UNAUTHORIZED => {
                    if let (Some(account), Some(token), true) = (&self.account, &token, *can_renew)
                    {
                        *can_renew = false;
                        account.drop_relay_token(token);
                    }
                    REFUSED_ERROR.to_owned()
                }
                status => format!("the relay answered {status}"),
            },
            Ok(Err(error)) => error.to_string(),
            Err(_) => NO_ANSWER.to_owned(),
        };
        Err(End::Unreachable(error))
    }
}

/// The account may have to wait for the cloud.
async fn ask(
    token: impl FnOnce() -> Result<Token, NoToken> + Send + 'static,
) -> Result<Token, End> {
    let asked = tokio::task::spawn_blocking(token).await;
    match asked {
        Ok(Ok(token)) => Ok(token),
        Ok(Err(NoToken::SignedOut)) => Err(End::SignedOut),
        Ok(Err(NoToken::Unavailable(code))) => Err(End::Unreachable(format!(
            "the account cannot be used now ({code})"
        ))),
        Err(error) => Err(End::Unreachable(error.to_string())),
    }
}

/// One connection to the relay.
struct Session {
    remote: Weak<Remote>,
    peers: HashMap<u32, Peer>,
}

impl Drop for Session {
    fn drop(&mut self) {
        for connection in self.peers.keys().copied().collect::<Vec<_>>() {
            self.part(connection);
        }
    }
}

impl Session {
    /// Runs until the connection ends.
    async fn run(
        mut self,
        route: Route,
        can_renew: &mut bool,
        dismissals: &mut mpsc::UnboundedReceiver<DeviceKey>,
    ) -> End {
        let mut socket = match route.open(can_renew).await {
            Ok(socket) => socket,
            Err(end) => return end,
        };
        let Some(remote) = self.remote.upgrade() else {
            return End::Lost(String::new());
        };
        remote.set_link(Link::Online);
        drop(remote);

        let (queue, mut waiting) = mpsc::channel(MAX_WAITING_FRAMES);
        let mut ping = interval(PING_INTERVAL);
        let mut sweep = interval(SWEEP_INTERVAL);
        let mut heard = Instant::now();
        loop {
            let outgoing = tokio::select! {
                message = socket.next() => {
                    heard = Instant::now();
                    match message {
                        Some(Ok(Message::Binary(frame))) => self.receive(&frame, &queue),
                        Some(Ok(Message::Close(reason))) => {
                            return End::closed(reason.map(|reason| reason.code.into()));
                        }
                        Some(Ok(_)) => Vec::new(),
                        Some(Err(error)) => return End::Lost(error.to_string()),
                        None => return End::closed(None),
                    }
                }
                Some(frame) = waiting.recv() => vec![frame],
                Some(device) = dismissals.recv() => self.close_all(|peer| peer.is(&device)),
                _ = ping.tick() => vec![Message::text("ping")],
                _ = sweep.tick() => {
                    if heard.elapsed() > SILENCE_LIMIT {
                        return End::Lost(NO_ANSWER.to_owned());
                    }
                    self.close_all(Peer::is_late)
                }
            };
            for frame in outgoing {
                match timeout(SILENCE_LIMIT, socket.send(frame)).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => return End::Lost(error.to_string()),
                    Err(_) => return End::Lost(NO_ANSWER.to_owned()),
                }
            }
        }
    }

    /// Returns the answer to the relay.
    fn receive(&mut self, frame: &[u8], queue: &mpsc::Sender<Message>) -> Vec<Message> {
        let Some((header, payload)) = frame.split_at_checked(HEADER_BYTES) else {
            return Vec::new();
        };
        let connection = u32::from_be_bytes([header[1], header[2], header[3], header[4]]);
        match header[0] {
            OPENED => {
                self.part(connection);
                let since = Instant::now();
                self.peers.insert(connection, Peer::Unknown { since });
                Vec::new()
            }
            CLOSED => {
                self.part(connection);
                Vec::new()
            }
            DATA => {
                let Some(peer) = self.peers.remove(&connection) else {
                    return Vec::new();
                };
                let answer = self.advance(connection, peer, payload, queue);
                answer.unwrap_or_else(|Refused| vec![self::frame(CLOSED, connection, &[])])
            }
            _ => Vec::new(),
        }
    }

    /// Puts the peer back only if it did nothing wrong.
    fn advance(
        &mut self,
        connection: u32,
        peer: Peer,
        payload: &[u8],
        queue: &mpsc::Sender<Message>,
    ) -> Result<Vec<Message>, Refused> {
        let remote = self.remote.upgrade().ok_or(Refused)?;
        let mut answer = Vec::new();
        let peer = match peer {
            Peer::Unknown { since } => {
                let (offered, message) = match Greeting::parse(payload)? {
                    Greeting::Pairing(message) => (Some(remote.offered().ok_or(Refused)?), message),
                    Greeting::Connection(message) => (None, message),
                };
                let accepted = accept(&remote.keys(), offered.as_ref(), message)?;
                if offered.is_none() && !remote.is_paired(&accepted.device) {
                    return Err(Refused);
                }
                answer.push(frame(DATA, connection, &accepted.reply));
                let secured = Secured {
                    device: accepted.device,
                    channel: Arc::new(accepted.channel),
                    assembly: Assembly::default(),
                };
                Peer::Greeted {
                    since,
                    secured,
                    offered,
                }
            }
            Peer::Greeted {
                since,
                mut secured,
                offered,
            } => match secured.read::<Hello>(payload)? {
                None => Peer::Greeted {
                    since,
                    secured,
                    offered,
                },
                Some(hello) => {
                    let outlet = Outlet {
                        channel: secured.channel.clone(),
                        frames: Frames {
                            connection,
                            queue: queue.clone(),
                        },
                        turn: Mutex::default(),
                    };
                    let device = secured.device;
                    let number = connection.into();
                    if !remote.welcome(number, device, offered.as_ref(), &hello.name, outlet) {
                        return Err(Refused);
                    }
                    answer = self.close_all(|peer| peer.is(&device));
                    Peer::Welcome(secured)
                }
            },
            Peer::Welcome(mut secured) => {
                let number = connection.into();
                let message = secured.read::<FromDevice>(payload);
                let received = message.and_then(|message| match message {
                    Some(message) => remote.receive(number, &secured.device, message),
                    None => Ok(()),
                });
                if received.is_err() {
                    remote.part(number, &secured.device);
                }
                received?;
                Peer::Welcome(secured)
            }
        };
        self.peers.insert(connection, peer);
        Ok(answer)
    }

    fn close_all(&mut self, is_unwanted: impl Fn(&Peer) -> bool) -> Vec<Message> {
        let unwanted = self.peers.iter().filter(|(_, peer)| is_unwanted(peer));
        let unwanted: Vec<_> = unwanted.map(|(connection, _)| *connection).collect();
        let close = |connection| {
            self.part(connection);
            frame(CLOSED, connection, &[])
        };
        unwanted.into_iter().map(close).collect()
    }

    fn part(&mut self, connection: u32) {
        if let Some(Peer::Welcome(secured)) = self.peers.remove(&connection)
            && let Some(remote) = self.remote.upgrade()
        {
            remote.part(connection.into(), &secured.device);
        }
    }
}

impl Peer {
    fn is(&self, device: &DeviceKey) -> bool {
        match self {
            Self::Unknown { .. } => false,
            Self::Greeted { secured, .. } | Self::Welcome(secured) => secured.device == *device,
        }
    }

    fn is_late(&self) -> bool {
        match self {
            Self::Unknown { since } | Self::Greeted { since, .. } => since.elapsed() > HELLO_LIMIT,
            Self::Welcome(_) => false,
        }
    }
}

impl Secured {
    fn read<T: DeserializeOwned>(&mut self, frame: &[u8]) -> Result<Option<T>, Refused> {
        let fragment = self.channel.open(frame)?;
        let message = self.assembly.add(&fragment)?;
        let parse = |message: Vec<u8>| serde_json::from_slice(&message).map_err(|_| Refused);
        message.map(parse).transpose()
    }
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

fn hidden(value: &str) -> Result<HeaderValue, Error> {
    let mut value = HeaderValue::from_str(value)?;
    value.set_sensitive(true);
    Ok(value)
}

async fn connect(route: &Route, token: Option<&Token>) -> Result<Socket, Error> {
    let Route {
        relay,
        room,
        secret,
        ..
    } = route;
    let mut request = format!("{relay}/host/{room}").into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(AUTHORIZATION, hidden(&format!("Bearer {secret}"))?);
    if let Some(token) = token {
        let offer = format!("{PROTOCOL}, {TOKEN_PREFIX}{}", token.expose());
        headers.insert(SEC_WEBSOCKET_PROTOCOL, hidden(&offer)?);
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME_BYTES))
        .max_frame_size(Some(MAX_FRAME_BYTES));
    let (socket, _) = connect_async_with_config(request, Some(config), true).await?;
    Ok(socket)
}

#[cfg(test)]
mod tests;
