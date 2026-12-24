//! What the computers say to each other.

use mote_core::net::Player;
use serde::{Deserialize, Serialize};

/// Raise when messages change; only equal numbers can play together.
pub const PROTOCOL: u32 = 1;

/// An order on its way. The host sets the seat; what a guest writes there is ignored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub seat: u8,
    pub node: String,
    pub method: String,
    pub args: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Message {
    // From guests.
    Hello { protocol: u32, game: String, version: String, name: String },
    Orders(Vec<Order>),
    /// The guest has played up to here.
    Done { epoch: u32, beat: u64 },
    /// Fingerprint of the shared game after a beat.
    Check { epoch: u32, beat: u64, sum: u64, states: u32 },
    // From the host.
    Refused { why: String },
    Welcome { seat: u8 },
    /// The whole game after a beat, compressed. `epoch` counts the saved games that the host has loaded.
    State { epoch: u32, beat: u64, data: Vec<u8> },
    /// All orders up to a beat, each with the beat in which it runs.
    Turn { epoch: u32, to: u64, orders: Vec<(u64, Order)> },
    Players(Vec<Player>),
    /// The guest's game had parted from the host's after this beat; the fingerprints that the host has.
    Differs { beat: u64, parts: Vec<(String, u64)> },
    /// From both: the end was meant, so nobody should try again.
    Bye { why: String },
}

impl Message {
    pub fn write(&self) -> Vec<u8> {
        bincode::serialize(self).unwrap_or_default()
    }
    /// None for damaged or hostile data. Lengths are checked against the data before anything is reserved.
    pub fn read(b: &[u8]) -> Option<Message> {
        use bincode::Options;
        bincode::DefaultOptions::new().with_fixint_encoding().allow_trailing_bytes().with_limit(b.len() as u64).deserialize(b).ok()
    }
}

/// Squeeze a snapshot; quick rather than small.
pub fn squeeze(b: &[u8]) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec(b, 1)
}
pub fn unsqueeze(b: &[u8]) -> Option<Vec<u8>> {
    miniz_oxide::inflate::decompress_to_vec_with_limit(b, 1 << 30).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damaged_messages_are_refused() {
        let m = Message::Turn { epoch: 1, to: 9, orders: vec![(8, Order { seat: 1, node: "/a".into(), method: "Go".into(), args: vec![1, 2] })] };
        let b = m.write();
        assert_eq!(Message::read(&b), Some(m));
        for n in 0..b.len() {
            assert_eq!(Message::read(&b[..n]), None);
        }
        // A length that promises far more than there is.
        assert_eq!(Message::read(&[1, 0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 127]), None);
        assert_eq!(unsqueeze(&squeeze(b"hello hello hello")).as_deref(), Some(&b"hello hello hello"[..]));
    }
}
