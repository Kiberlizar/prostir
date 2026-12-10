//! Which pictures the headsets with a session decode: the control loop's to decide
//! (`Displays` keeps a [`Fits`]). A display whose picture is larger than every one of
//! them decodes stands failed, since nobody could show it, and is tried again once a
//! headset or a codec it fits comes; one that some headset decodes goes on for it.
//!
//! The router only says the facts: that an encoder said its size
//! (`Event::StreamSized`), and the size and codec of each stream when asked
//! (`Router::stream_format`, `Router::stream_formats`). Whether a frame goes to one
//! headset that does not decode it is the router's own, frame by frame.

use std::collections::BTreeMap;

use prostir_proto::Codec;
use prostir_proto::state::HeadsetCaps;

use crate::events::SessionId;
use crate::screen::ScreenId;

/// What the headset of each session decodes.
#[derive(Debug, Default)]
pub struct Fits {
    headsets: BTreeMap<SessionId, HeadsetCaps>,
}

impl Fits {
    /// The headset of `session` came, decoding what `caps` says.
    pub fn attach(&mut self, session: SessionId, caps: HeadsetCaps) {
        self.headsets.insert(session, caps);
    }

    /// The session of `session` ended: its headset counts for nothing.
    pub fn detach(&mut self, session: SessionId) {
        self.headsets.remove(&session);
    }

    /// What the headset of each session decodes, in the order of their numbers.
    pub fn headsets(&self) -> impl Iterator<Item = &HeadsetCaps> {
        self.headsets.values()
    }

    /// How many headsets have a session.
    pub fn len(&self) -> usize {
        self.headsets.len()
    }

    /// Whether no headset has a session.
    pub fn is_empty(&self) -> bool {
        self.headsets.is_empty()
    }

    /// Whether a headset with a session decodes a picture of `size` in `codec`
    /// (without one, a display too big for the last ones waits for the next).
    pub fn fits(&self, codec: Codec, (w, h): (u32, u32)) -> bool {
        self.headsets.values().any(|caps| caps.fits(codec, w, h))
    }

    /// Whether a picture of `size` in `codec` is larger than every headset with a
    /// session decodes: never without a headset, since there is nobody to be too big
    /// for.
    pub fn too_big_for_all(&self, codec: Codec, size: (u32, u32)) -> bool {
        !self.is_empty() && !self.fits(codec, size)
    }

    /// Of `streams` (each with its size and codec), those larger than every headset
    /// with a session decodes.
    pub fn too_big_of(&self, streams: &[(ScreenId, (u32, u32), Codec)]) -> Vec<ScreenId> {
        streams
            .iter()
            .filter(|(_, size, codec)| self.too_big_for_all(*codec, *size))
            .map(|(id, _, _)| *id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use prostir_proto::state::{self, Decoder};

    use super::*;

    /// A headset that decodes H.264 up to `max_w` wide.
    fn decodes(max_w: u32) -> HeadsetCaps {
        HeadsetCaps {
            decoders: vec![Decoder {
                codec: 0,
                max_w,
                max_h: 4320,
            }],
            ..HeadsetCaps::default()
        }
    }

    fn id(n: u32) -> ScreenId {
        ScreenId::from_wire(state::DisplayId(n))
    }

    /// Nothing is too big for nobody; a picture is too big only when no headset with a
    /// session decodes it, and is no longer once one that does comes, or after the one
    /// that did not leaves.
    #[test]
    fn a_picture_is_too_big_only_for_every_headset() {
        let mut fits = Fits::default();
        let wide = (5120, 1440);
        assert!(
            !fits.too_big_for_all(Codec::H264, wide),
            "nobody to be too big for"
        );
        assert!(!fits.fits(Codec::H264, wide), "nobody decodes it either");
        fits.attach(1, decodes(1920));
        assert!(fits.too_big_for_all(Codec::H264, wide));
        assert!(!fits.too_big_for_all(Codec::H264, (1920, 1080)));
        assert!(
            fits.too_big_for_all(Codec::H265, (640, 360)),
            "not in a codec it does not decode"
        );
        fits.attach(2, decodes(7680));
        assert!(fits.fits(Codec::H264, wide));
        assert!(
            !fits.too_big_for_all(Codec::H264, wide),
            "the other decodes it"
        );
        let streams = [(id(1), wide, Codec::H264), (id(2), (640, 360), Codec::H264)];
        assert!(fits.too_big_of(&streams).is_empty());
        fits.detach(2);
        assert_eq!(fits.too_big_of(&streams), [id(1)], "as the other left");
        fits.detach(1);
        assert!(fits.is_empty());
        assert!(fits.too_big_of(&streams).is_empty());
    }
}
