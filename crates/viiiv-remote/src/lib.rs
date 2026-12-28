//! Lets paired devices work on the open script through a relay that cannot read anything.

mod channel;
mod guest;
mod link;
mod pairing;
mod remote;
mod store;
mod wire;

pub use link::Link;
pub use remote::{DeviceView, OFFICIAL_RELAY, OfferView, Remote, RemoteView};
