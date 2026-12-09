# Transport and encryption

Status: encryption (key rotation, hybrid post-quantum handshake) is done in `dev/0.2.0`. The datagram transport (UDP) has a design; in 0.2.0 or 0.3.0, a measurement will decide.

## Decided

### Encryption
- Noise XX (`Noise_XXpsk3_25519_AESGCM_BLAKE2s`), SPAKE2 pairing (6-digit code) inside the Noise session, no accounts. Video, sound, input and clipboard are always encrypted.
- Key rotation: a mandatory part of protocol 2, without a compatibility bit. Each side changes the key (Noise `rekey()`) after every 2^20 records per direction, by counter only, without a timer and without messages. Reason: the AES-GCM limit of use per key (video gives hundreds to thousands of records per second). Tests: at the limit, before and after, e2e with a small threshold (`rekey-often`).
- Hybrid post-quantum exchange: ML-KEM-768 (FIPS 203, as `X25519MLKEM768` in TLS and `mlkem768x25519-sha256` in OpenSSH) on top of X25519. The headset sends the KEM key in the payload of the first message, the PC sends the ciphertext in the second, the shared secret goes into `psk3`; the keys depend on all three DH and on the KEM secret; there is no own KDF. Threat: "record now, decrypt later".
- Library `libcrux-ml-kem` (Apache-2.0, portable verified code, only `mlkem768`, without SIMD); RustCrypto `ml-kem` only in tests. The hfs mode in `snow` does not fit (Kyber round 3, not ML-KEM). `snow` 0.10.3.
- Cost: +2.3 KB and under 2 ms per connection; the hybrid handshake connects over Wi-Fi.
- Versions: the headset's first frame carries a suite byte; the PC recognises the old suite (32 bytes) and refuses through `Incompatible`; a new headset with a PC 0.1 shows "Update Prostir on the PC" by the reply length of 96 B, without retrying with the old suite. Downgrading the suite is impossible: the suite is in the prologue.
- Post-quantum authentication (SPAKE2 and static keys) is postponed: there is no standard PQ-PAKE; the suite byte will allow adding it as a new suite. A future quantum attacker can learn which devices paired, but not the content.
- Implicit nonces only on TCP (reliable order); datagrams have their own format with an explicit 8-byte counter and an anti-replay window.

### Transport
- TCP+Noise stays forever: USB through `adb reverse` knows only `tcp:`, and TCP is the fallback path when UDP is blocked. UDP is a second transport, not a replacement: protocol 2 stays, datagrams are added through `caps`.
- TCP already has: lanes and 16 KB fragments, priority control > cursor > sound > video, dropping of frames older than 120 ms, a keyframe drops older ones, pacing by RTT (`pacing.rs`), `TCP_NOTSENT_LOWAT` 32 KB, AF41 on the PC socket.
- UDP design: its own datagram format for video (sound and cursor position as a second step); keys are derived from the Noise session (the secret goes in `Datagrams` inside TCP+Noise); retransmission of lost pieces on the headset's request (NACK, ~1 RTT); one congestion controller with adaptive bitrate; FEC only as an experiment; the setting "Video path: Auto / TCP only" becomes the default "Auto" only after A/B tests in three places; BBR optionally; Windows (`IP_UNICAST_IF`, firewall) is checked by hand. This design applies if a measurement says UDP is needed (#260). QUIC (quinn) does not fit: a second TLS stack, a runtime, the Cubic controller competes with Prostir's own. RTP and SRTP do not fit: without DTLS and ICE they give no compatibility. The scheme "after a loss, only until the keyframe" does not work at Prostir's frame sizes.
- TCP measurements on Wi-Fi: 0.1-0.2% of segments are retransmitted; on good Wi-Fi the harm is small; the real need for UDP will come with PCVR.
- Before the freeze, existing things change: `Audio` and `Up` with a number and time (`seq:u32, at:u64` and a chunk length limit of ≈ 100 ms), the wording in `PROTOCOL.md` about lanes and "after a hole, a keyframe", the signal interface for adaptive bitrate. Datagrams add the rest through capabilities (`protocol.md`).
- Adaptive bitrate and diagnostics are built on one interface of signals from the transport: TCP gives them now (queue, retransmits, RTT), datagrams later (loss and delay from the headset's reports). The interface settles before the freeze (#204).
- In 0.2.0 nothing new from the transport ideas: the decoder's `operating-rate` is already at maximum from an A/B in selftest (`decoder.rs`); binding the socket to an interface (`SO_BINDTODEVICE` or bind to an address) for PCs with a VPN only on complaint; VBV of one frame, codec choice by decoder measurement, DSCP from the headset side, copies of frames n−2 and n−4 in sound packets, input as state, bitrate by queue latency and invalidation of reference frames together with UDP.

## Open
- Datagram video in 0.2.0 or 0.3.0 (gaps between frames over 50 ms next to TCP retransmits near the router, in another room, on 2.4 GHz). Open, decided by measurement: #96.
