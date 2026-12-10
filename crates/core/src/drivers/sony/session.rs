//! Sony's conversation with one headset.
//!
//! One request may be in flight; the headset ACKs it with the sequence
//! number to use next, and every message the headset sends must be ACKed
//! back. Both protocols talk this way; only their messages differ.

use std::mem::{Discriminant, discriminant};
use std::time::Instant;

use super::command::{Reply, Request, parse, parse_table_2};
use super::frame::{FrameReader, Message, kind};
use super::{Protocol, command_v1};
use crate::driver::Frame;
use crate::queue::StopAndWait;

pub(super) struct Session {
    protocol: Protocol,
    seq: u8,
    reader: FrameReader,
    requests: StopAndWait<Outgoing>,
}

/// A request in its protocol's bytes. Its sequence number is only known once
/// it goes out.
#[derive(Clone, Debug)]
struct Outgoing {
    request: Discriminant<Request>,
    kind: u8,
    payload: Vec<u8>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Received {
    pub writes: Vec<Frame>,
    pub replies: Vec<Reply>,
}

impl Session {
    pub fn new(protocol: Protocol) -> Self {
        Self { protocol, seq: 0, reader: FrameReader::default(), requests: StopAndWait::default() }
    }

    /// Queues a request and returns any frame to write now. A noise-control
    /// or equalizer change replaces one of its kind that hasn't gone out yet.
    /// Requests the headset's protocol has no message for are dropped.
    pub fn request(&mut self, request: Request, now: Instant) -> Vec<Frame> {
        let Some(outgoing) = self.outgoing(&request) else { return Vec::new() };
        let coalesces = matches!(request, Request::SetNoiseControl(_) | Request::SetEqualizerBands(_));
        self.requests.push(outgoing, |queued| coalesces && queued.request == discriminant(&request));
        self.send_next(now)
    }

    pub fn receive(&mut self, bytes: &[u8], now: Instant) -> Received {
        let mut received = Received::default();
        for message in self.reader.push(bytes).into_iter().flatten() {
            if message.is_ack() {
                self.seq = message.seq;
                self.requests.complete();
            } else {
                received.writes.push(Message::ack_for(message.seq).encode());
                received.replies.extend(self.parse(&message));
            }
        }
        received.writes.extend(self.send_next(now));
        received
    }

    pub fn tick(&mut self, now: Instant) -> Vec<Frame> {
        self.requests.tick(now).map(|outgoing| self.encode(outgoing)).into_iter().collect()
    }

    fn send_next(&mut self, now: Instant) -> Vec<Frame> {
        self.requests.next(now).map(|outgoing| self.encode(outgoing)).into_iter().collect()
    }

    fn outgoing(&self, request: &Request) -> Option<Outgoing> {
        let (kind, payload) = match self.protocol {
            Protocol::V2 => (request.kind(), request.payload()?),
            // The tables are the same in both.
            Protocol::V1 => (request.kind(), command_v1::payload(request)?),
        };
        Some(Outgoing { request: discriminant(request), kind, payload })
    }

    fn encode(&self, outgoing: Outgoing) -> Frame {
        Message { kind: outgoing.kind, seq: self.seq, payload: outgoing.payload }.encode()
    }

    /// The two tables share opcodes, and so do the two protocols: each
    /// message is read by the parser of its own.
    fn parse(&self, message: &Message) -> Option<Reply> {
        match (self.protocol, message.kind) {
            (Protocol::V2, kind::COMMAND) => parse(&message.payload),
            (Protocol::V2, kind::COMMAND_2) => parse_table_2(&message.payload),
            (Protocol::V1, kind::COMMAND) => command_v1::parse(&message.payload),
            (Protocol::V1, kind::COMMAND_2) => command_v1::parse_table_2(&message.payload),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::device::{Battery, ListeningMode};
    use crate::drivers::sony::command::{NoiseControl, NoiseLayout};
    use crate::drivers::sony::frame::kind;

    fn ack(seq: u8) -> Frame {
        Message { kind: kind::ACK, seq, payload: Vec::new() }.encode()
    }

    #[test]
    fn sends_one_request_at_a_time() {
        let now = Instant::now();
        let mut s = Session::new(Protocol::V2);
        assert_eq!(s.request(Request::Init, now), [Message::command(0, vec![0x00, 0x00]).encode()]);
        assert!(s.request(Request::Battery, now).is_empty());

        // The ACK carries the sequence number for the next request.
        let received = s.receive(&ack(1), now);
        assert_eq!(received.writes, [Message::command(1, vec![0x22, 0x00]).encode()]);
    }

    #[test]
    fn acks_and_parses_what_the_headset_sends() {
        let now = Instant::now();
        let mut s = Session::new(Protocol::V2);
        let reply = Message::command(0, vec![0x23, 0x00, 0x21, 0x00]).encode();
        let received = s.receive(&reply, now);
        assert_eq!(received.writes, [Message::ack_for(0).encode()]);
        assert_eq!(received.replies, [Reply::Battery(Battery { level: 33, charging: false })]);
    }

    #[test]
    fn reads_each_table_with_its_own_parser() {
        let now = Instant::now();
        let mut s = Session::new(Protocol::V2);
        // In the second table, f7 0c is another setting, not Speak-to-Chat.
        let received = s.receive(&Message::command_2(0, vec![0xf7, 0x0c, 0x00]).encode(), now);
        assert_eq!(received.writes, [Message::ack_for(0).encode()]);
        assert!(received.replies.is_empty());
        let received = s.receive(&Message::command(0, vec![0xf7, 0x0c, 0x00, 0x01]).encode(), now);
        assert_eq!(received.replies, [Reply::SpeakToChat(true)]);
        // Requests go out in their own table.
        assert_eq!(s.request(Request::Table2Functions, now), [Message::command_2(0, vec![0x06, 0x00]).encode()]);
    }

    #[test]
    fn keeps_only_the_latest_pending_noise_change() {
        let now = Instant::now();
        let mut s = Session::new(Protocol::V2);
        s.request(Request::Init, now);
        for level in [5, 10, 15] {
            let nc = NoiseControl {
                mode: ListeningMode::Ambient,
                focus_on_voice: false,
                ambient_level: level,
                layout: NoiseLayout::Standard,
            };
            s.request(Request::SetNoiseControl(nc), now);
        }
        let received = s.receive(&ack(1), now);
        assert_eq!(received.writes, [Message::command(1, vec![0x68, 0x17, 0x01, 1, 1, 0, 15]).encode()]);
    }

    #[test]
    fn speaks_the_older_protocol_to_older_headsets() {
        let now = Instant::now();
        let mut s = Session::new(Protocol::V1);
        assert_eq!(s.request(Request::Init, now), [Message::command(0, vec![0x00, 0x00]).encode()]);
        // It has no message for switching which device plays.
        assert!(s.request(Request::PlayFrom(*b"AA:BB:CC:DD:EE:FF"), now).is_empty());
        s.request(Request::Battery, now);
        let received = s.receive(&ack(1), now);
        assert_eq!(received.writes, [Message::command(1, vec![0x10, 0x00]).encode()]);
        // Nothing else was queued.
        assert!(s.receive(&ack(0), now).writes.is_empty());

        let received = s.receive(&Message::command(1, vec![0x11, 0x00, 0x46, 0x00]).encode(), now);
        assert_eq!(received.replies, [Reply::Battery(Battery { level: 70, charging: false })]);
        // A newer headset's battery reply means something else here.
        assert!(s.receive(&Message::command(0, vec![0x23, 0x00, 0x21, 0x00]).encode(), now).replies.is_empty());
    }

    #[test]
    fn resends_an_unanswered_request_with_the_same_sequence_number() {
        let start = Instant::now();
        let mut s = Session::new(Protocol::V2);
        let init = s.request(Request::Init, start);
        assert_eq!(s.tick(start + Duration::from_secs(1)), init);
    }
}
