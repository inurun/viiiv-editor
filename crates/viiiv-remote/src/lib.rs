//! Lets paired devices work on the scripts that are shared with them through a relay that cannot read anything.

mod channel;
mod grant;
mod guest;
mod link;
mod pairing;
mod remote;
mod store;
mod texts;
mod wire;

pub use grant::{Grant, Scope};
pub use link::Link;
pub use remote::{DeviceView, OFFICIAL_RELAY, OfferView, Remote, RemoteView};
