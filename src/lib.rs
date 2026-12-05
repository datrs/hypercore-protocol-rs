//! ## Introduction
//!
//! Hypercore protocol is a streaming, message based protocol. This is a Rust port of the wire
//! protocol implementation in [the original Javascript version][holepunch-hypercore] aiming
//! for interoperability with LTS version 10.
//!
//! ## Design
//!
//! This crate multiplexes hypercore replication channels over a single connection and encodes
//! and decodes the hypercore wire messages. It does not do the Noise handshake or encryption:
//! [`Protocol::new`] takes an already-encrypted, message-framed connection, a
//! `Box<dyn hypercore_handshake::CipherTrait>` (for example a hyperswarm connection, or a
//! `hypercore_handshake::Cipher` over a framed TCP stream).
//!
//! After construction, each side can request any number of channels on the protocol. A
//! channel is opened with a [Key], a 32 byte buffer. Channels are only opened if both peers
//! opened a channel for the same key. It is automatically verified that both parties know the
//! key without transmitting the key itself, using the handshake hash from the underlying
//! connection.
//!
//! On a channel, the predefined messages, including a custom Extension message, of the Hypercore
//! protocol can be sent and received. The replication logic that decides which messages to send
//! lives in the [hypercore](https://crates.io/crates/hypercore) crate.
//!
//! [holepunch-hypercore]: https://github.com/holepunchto/hypercore

#![forbid(unsafe_code)]
#![deny(missing_debug_implementations, nonstandard_style)]
#![warn(
    unreachable_pub,
    missing_debug_implementations,
    missing_docs,
    redundant_lifetimes,
    non_local_definitions,
    clippy::needless_pass_by_value,
    clippy::needless_pass_by_ref_mut,
    clippy::enum_glob_use
)]

mod channels;
mod constants;
mod crypto;
mod error;
mod message;
mod mqueue;
mod protocol;
#[cfg(test)]
mod test_utils;
mod util;

/// The wire messages used by the protocol.
pub mod schema;
pub use error::Error;

pub use channels::Channel;
// Export the needed types for Channel::take_receiver, and Channel::local_sender()
pub use async_channel::{
    Receiver as ChannelReceiver, SendError as ChannelSendError, Sender as ChannelSender,
};
pub use message::Message;
pub use protocol::{Command, CommandTx, DiscoveryKey, Event, Key, Protocol};
pub use util::discovery_key;
// Export handshake result for constructing Protocol
pub use crypto::handshake::HandshakeResult;
