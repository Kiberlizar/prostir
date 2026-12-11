# Prostir protocol, version 2

The key words "MUST", "MUST NOT", "REQUIRED", "SHALL", "SHALL NOT", "SHOULD", "SHOULD NOT",
"RECOMMENDED", "NOT RECOMMENDED", "MAY", and "OPTIONAL" in this document are to be
interpreted as described in BCP 14 ([RFC 2119](https://www.rfc-editor.org/rfc/rfc2119),
[RFC 8174](https://www.rfc-editor.org/rfc/rfc8174)) when, and only when, they appear in
all capitals, as shown here.

This document describes how the PC program (`crates/prostir/`) and the Meta Quest app (`crates/prostir-client/`)
talk to each other. It is meant for anyone who wants to understand the connection or
write their own client or host. How programs on the PC talk to the PC program
(`prostir ctl`, the settings window, D-Bus) is in [LOCAL-API.md](LOCAL-API.md).

The source of truth is the code: [`crates/prostir-proto/src/lib.rs`](crates/prostir-proto/src/lib.rs) (messages),
[`crates/prostir-proto/src/state.rs`](crates/prostir-proto/src/state.rs) (the state each side keeps),
[`crates/prostir-proto/src/request.rs`](crates/prostir-proto/src/request.rs) (requests, commands and replies),
[`crates/prostir-proto/src/volume.rs`](crates/prostir-proto/src/volume.rs) (the shared volume),
[`crates/prostir-proto/src/wire.rs`](crates/prostir-proto/src/wire.rs) (how values are encoded),
[`crates/prostir-proto/src/packet.rs`](crates/prostir-proto/src/packet.rs) (packets),
[`crates/prostir-proto/src/handshake.rs`](crates/prostir-proto/src/handshake.rs) (the version handshake on records),
[`crates/prostir-proto/src/link/tcp.rs`](crates/prostir-proto/src/link/tcp.rs) (encryption),
[`crates/prostir-proto/src/secure.rs`](crates/prostir-proto/src/secure.rs) (keys and pairing) and
[`crates/prostir-proto/src/discovery.rs`](crates/prostir-proto/src/discovery.rs) (finding a PC).

Version 2 (Prostir 0.2) is a clean break from version 1 (Prostir 0.1.x): only the
version handshake is the same, so the two can tell the user which side to update
(see [The version handshake](#the-version-handshake-frozen)). Behaviour that comes from `crates/prostir/` or `crates/prostir-client/` rather than from `crates/prostir-proto/` is
what the current apps do; it is marked **implementation-defined** where another
implementation may reasonably differ. A value marked so is the current apps' choice:
another implementation MAY choose another one, but MUST keep the rule the value belongs
to (a limit stays a limit). Every rule is stated with the key words above; sentences
without them explain, or describe what the current apps do.

Words used below:

- **host**: the PC program. It listens for connections.
- **client** or **headset**: the Quest app. It connects to the host.
- **display**: a virtual monitor, a window panel or a display of the PC itself (the
  laptop's panel, a monitor on a cable), identified by a `DisplayId`.
- **stream**: the encoded video of one display, from one `StreamStart` on (one
  generation).
- **part**: a piece of one side's state, sent whole whenever it changes.
- **frozen**: kept byte for byte in every protocol version, past and future.

Contents:

1. [Overview](#1-overview)
2. [Security](#2-security)
3. [Framing](#3-framing): the layers and the order a receiver may rely on, records,
   packets
4. [Session flow](#4-session-flow): opening, state, requests and commands,
   capabilities, rights, volume, end of session
5. [Message reference](#5-message-reference)
6. [Streams, sound and microphone](#6-streams-sound-and-microphone)
7. [Layout](#7-layout)
8. [What a headset decides for itself](#8-what-a-headset-decides-for-itself)
9. [Security considerations](#9-security-considerations): threats, replay, denial of
   service, what an observer learns, what is out of scope, residual risks

## 1. Overview

### Transport

| What | Value |
|---|---|
| Connection | TCP, client connects to host |
| Host TCP port | `47830` (`TCP_PORT`; the host's `--port` option changes it) |
| Discovery | UDP port `47831` (`DISCOVERY_PORT`): the headset asks, the PC answers |
| Connections | Set up in parallel, up to 16 at once and 3 from one address (implementation-defined, see [Limits and timeouts](#limits-and-timeouts)) |
| Sessions | Several headsets may have one at once; the current host serves one |

The connection is plain TCP carrying encrypted records (see [Security](#2-security)
and [Framing](#3-framing)). TCP is the one transport of this version; the messages do
not depend on it, and promise nothing that only TCP gives (see [Layers](#layers)).
There are two ways to reach the host:

- **Wi-Fi or Ethernet**: the client connects to the host's address on the local network.
- **USB**: the host keeps `adb reverse tcp:47830 tcp:47830` set up for every headset
  attached over USB, so the client reaches the host at `127.0.0.1:47830`. The protocol
  is the same. The host's `--no-adb` option turns this off. How the current host does
  it is implementation-defined: it learns of a headset plugged in from the kernel's USB
  events (every 10 s it looks instead where there are none) and of its USB debugging
  being allowed from `adb track-devices`, tries a failed `adb reverse` again after 5,
  10, 20 up to 60 s, and removes the reverses it set up when it quits with nothing left
  to listen on the port, so a headset is not left with a port that nobody answers on.
  Because a reverse can still outlive the program behind it (it was killed, or adb
  restarted), a client SHOULD treat a connection to `127.0.0.1:47830` that closes before
  the host says anything as "no PC on the cable", not as a PC that refused it.

### Discovery

A headset finds PCs by **asking** (the query below) on UDP port `47831`
(`DISCOVERY_PORT`). A host MUST NOT send anything on its own, only answers: the beacon
of earlier development builds (`PROSTIR1`, its port and name, every second) is gone
since step 7.9 of 0.2.0, and a host drops one from an older PC unread (it is not a
query, see the limits below).

#### Asking

A headset sends a query (`PRSQ`) to port `47831`: as a broadcast, straight to the
addresses of PCs it knows (an address typed in, or the last one it reached, a VPN
address such as Tailscale or WireGuard too), or both. A host MUST send its answer
(`PRSA`) to the address and port the query came from, and only there. Nothing else is needed for a VPN: no UPnP,
no port opened on a router. Source: [`crates/prostir-proto/src/discovery.rs`](crates/prostir-proto/src/discovery.rs).

Query, at least 128 and at most 512 bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `PRSQ` in ASCII |
| 4 | 1 | version, `1` |
| 5 | 16 | nonce, random, new for every query |
| 21 | 1 | `count`, 0 to 32 (a headset sends at least 8, see below) |
| 22 | 8 × `count` | a tag for each PC looked for, random ones up to 8, in a random order |
| . | 1 | `name_len`, 0 to 32 |
| . | `name_len` | the headset's name, UTF-8; empty except while it looks for a PC to pair with |
| . | . | zeros, up to 128 bytes at least |

`tag = SHA-256("prostir-find" ‖ find_secret ‖ nonce)[0..8]`, where `find_secret` is
the PC's find secret: 32 random bytes. A host MUST give its find secret only to the
headsets it trusts, inside the encrypted session (`FindSecret`, right after the
`Snapshot` of every session), and MUST make a new one whenever it forgets a headset
(the others get the new one at their next session). Not the PC's static key: Noise
`XX` shows that key to anyone who connects, so it would let anyone make tags. A
headset makes a tag for each PC it trusts and keeps each PC's secret with its key.

Writing a query, a headset MUST draw a new random nonce for every query, MUST put in
at least 8 tags, filling up with random ones, in a random order, MUST leave the name
empty except while it looks for a PC to pair with, and MUST pad the query with zeros
to 128 bytes at least (`Query::renew`, `Query::encode_into`). What the tags hide
(below) rests on these.

Reading a query, a host MUST drop the datagram without an answer when it is shorter
than 128 or longer than 512 bytes, does not start with `PRSQ`, has version 0, a
`count` over 32 or a `name_len` over 32, a name that is not UTF-8, or ends inside a
field. It MUST read a query of a newer version by the fields of version 1 (a newer
version only adds after them), and MUST ignore the bytes after the name, the padding
included, whatever they are (`QueryRef::read`).

A trusted headset that was not in a session when the PC made a new secret still asks
with the one it has. The PC keeps that one valid for it (answering its tags, with the
same secret's tag in the answer) until a session of that headset gave it the current
one, or the PC forgot that headset too. A host MAY keep such older secrets valid; the
current host keeps at most 4 (`STALE_KEPT`, implementation-defined), and a headset
beyond them reaches the PC by its last address (below). A headset the PC forgot may still get answers while an older secret lives,
but gains nothing by them: the handshake shows its key, which the PC no longer trusts.

Answer, at most 97 bytes:

| Offset | Size | Field |
|---|---|---|
| 0 | 4 | `PRSA` in ASCII |
| 4 | 1 | version, `1` |
| 5 | 16 | the query's nonce |
| 21 | 8 | `SHA-256("prostir-here" ‖ find_secret ‖ nonce)[0..8]` |
| 29 | 2 | the PC's TCP port, `u16` little-endian |
| 31 | 1 | flags: `1` pairing open, `2` the PC answers every query |
| 32 | 1 | `name_len`, 0 to 64 |
| 33 | `name_len` | the PC's name, UTF-8 |

The tag of an answer tells the headset which of the PCs it knows answered, before it
connects.

A host MUST NOT send an answer longer than 97 bytes (it cuts its name to 64 bytes).
Reading an answer, a headset MUST drop it when it does not start with `PRSA`, has
version 0, a `name_len` over 64, a name that is not UTF-8, or ends inside a field,
and when its nonce is not the nonce of a query it sent (the current headset takes
only its last query's). It MUST ignore the bytes after the name and the flag bits it
does not know (`AnswerRef::read`).

Whom a host answers, and it MUST NOT answer any other query:

- every query while it has no paired headset, or while its pairing window is open
  ("Pair a new headset" in the tray, the settings window or `prostir ctl pair`, 3
  minutes in the current host (implementation-defined), closed early by a pairing that
  succeeds or by "Stop pairing");
- otherwise only a query that carries its own tag (made with its current find secret
  or an older one it still keeps).

What the tags hide, and what they do not:

- Someone without the PC's find secret cannot make a tag the PC answers: knowing its
  public key, or having connected to it, is not enough, and a headset the PC forgot
  can no longer make one (the secret changed).
- Someone listening does not learn which PC is looked for (the nonce changes every
  time), nor tell headsets apart by how many PCs they know (8 tags at least, random
  ones among them, in a random order); the PC does not learn which other PCs the
  headset knows. A query that gives no name (a paired headset without this PC's tag,
  say right after an update) brings no notice on a PC (see below).
- Not hidden: that a headset asks, from which address, its name while it looks for a
  PC to pair with, and that a PC answers (with its name and port). A query is not
  bound to a time: a PC answers each nonce once within 10 s (the same query sent as a
  broadcast and straight to it gets one answer), but someone who captured a headset's
  query can send it again later and get the same PC's answer, which tells them that
  PC is still there.

Limits: a host MUST drop without an answer a datagram that is not a whole query of 128
to 512 bytes (the current host on Linux drops it in the kernel, with a socket filter,
`platform::sockets::filter_queries`); an answer is always smaller than the smallest
query, so a forged sender address gets less than it sent and a PC cannot be used to
amplify traffic. A host SHOULD answer each nonce at most once within a short time: the
current host remembers a nonce it answered for 10 s whatever comes (`NONCES_KEPT_FOR`), and with no room left
to remember one, a query gets no answer. A host SHOULD bound how many queries it looks
at and answers. The current host (implementation-defined values in
`crates/prostir/src/find.rs`; the others are dropped) always looks at a query with its
own tag and answers it once for each nonce, 100 a second at most
(`OWN_ANSWERS_PER_SECOND`); of the rest, it looks at 20 a second from one address
(`READ_PER_SOURCE`) and 200 in all (`READ_PER_SECOND`) at most, and answers 20 a
second at most (`ANSWERS_PER_SECOND`). A query MUST NOT change what a host keeps: who
is trusted, the find secrets and the pairing window change only by the person at the
PC or inside an encrypted session.

Neither is encrypted: an answer is a hint where to connect, and trust comes from the
handshake. A headset MUST NOT trust a PC, or change what it keeps of one (its find
secret, its last address), because of an answer. Typing the PC's address and USB work whether the PC answers or not
(pairing needs its code, and with the current host its pairing window open).

**Implementation-defined**, the host: a query from a headset that is not its own and
looks for a PC to pair with (it gives its name), while the host does not answer it
(paired, pairing closed), shows a notification on the PC, "New headset nearby. Pair it?",
with a button that opens the pairing window, at most once a minute. A query without a
name (a paired headset that has no tag of this PC yet, say right after an update)
brings no notice. The headsets that asked with a name recently are the local API's
`nearby`. A query from one of its own headsets, answered, lets a sleeping PC start
ahead of the connection that follows.

**Implementation-defined**, a sleeping host: nothing of it wakes while nobody on the
network talks to it. Queries that get no answer wake only a light part of it (the
sockets' watcher, or under systemd a short-lived process that stays a minute after
the last query, so a stream of them does not hit systemd's limit on starts). Any TCP
connection to port 47830, though, wakes the whole program: under systemd it first
waits 3 s for the peer to say something and lets a silent one go (a port scan); the
sockets' watcher starts the program for any connection.

#### How the current client picks a host (implementation-defined)

Nothing in this subsection is a requirement: another client MAY pick hosts in another
way, within the rules above. Source: `crates/prostir-client/src/session/mod.rs` (whom and when) and
`crates/prostir-client/src/net/discovery.rs` (the queries). The headset names each PC it
trusts by a `PcId`: the first 8 bytes of the SHA-256 of the PC's public key (16 hex
digits in its files). It is never sent; the headset knows it from the handshake, and a
PC is the same PC at every address and over every link. The headset keeps, for each PC
it trusts, the find secret its sessions gave and the last address it had a session at
(written only once that PC proved its key in the handshake and its session opened;
never from an answer). A round of its search goes:

1. `127.0.0.1:47830` (USB), once its rest is over (see below);
2. a PC picked in the menu (or its address typed there);
3. a query, as a broadcast (to `255.255.255.255` and to the broadcast address of each
   interface) and straight to the last address of each trusted PC, the address in
   `host.txt` and the one picked in the menu, all on port `47831`; the answers that
   come within 300 ms count. An answer with the tag of a trusted PC leads to its
   connection at once;
4. a trusted PC that answered;
5. the address in `host.txt`;
6. a trusted PC's last address by TCP, at most every 10 s for each PC while it does
   not answer (a TCP connection wakes a sleeping PC whole, so not more often). This is
   how the first connection works after an update, before the headset has a find
   secret, and with a secret gone stale beyond what the PC keeps;
7. while it trusts no PC, the one PC that answered every query (unpaired, or its
   pairing window open), if exactly one did: a PC the headset does not trust is
   offered to the user, never paired on its own. With trusted PCs, such answers are
   only listed for the user to pick.

"Not now" to a PC offered leaves that PC alone (it is not dialed on its own until the
user picks something, and should it come again another way it is let go without
asking), while trusted PCs are still connected to by themselves: a trusted PC's answer
is matched to the PC declined by its tag, never by its address. Of the answers with
one trusted PC's tag, a query takes 4 at most, and one from the address the PC had its
last session at stays before one from elsewhere. Each
query goes from a new UDP port, so the port does not tie one query to the next.

A round goes once a second for the first 30 s of a search, then every 3 s. Nothing is
asked while the headset is off the head or while it is in a session with as many PCs as
it takes (one): a PC in use and the other PCs around are left alone. While no PC
answers, the search screen says what to do: with no trusted PC (or while the user picks
another), after 5 s, how to open pairing on the PC, to type its address (the PC's
settings window shows it where it pairs) or to use a USB cable; with trusted PCs, after
30 s without an answer or a connection, that the PC does not answer, to check that
Prostir runs there and is on the same network.

**The cable.** The cable's end is dialed first in every round, but it is not known whose
PC is there until the handshake shows the key. So the dial carries the PCs it may take
(`Takes`): any PC that is not already in a session or being connected to (a PC on Wi-Fi
gets no handshake each round); after "Change PC" or a forget, any but the PC just left
on the cable; for a PC the user picked (or, once a session opened from a pick, for the
PCs picked), that PC alone. A PC the dial may not take is let go right after the
handshake, before a word, and the cable then rests for 10 s, so a PC that is not wanted
is not knocked on every second; a pick ends the rest. A session running over Wi-Fi is
never moved to the cable by itself. The menu's list marks a PC the last dial found at
the cable's end, and picking it goes over USB to that PC alone; a mark that went stale
(the cable was pulled) costs one dial that finds nothing, and the pick then goes over
the network.

**A stale `adb reverse`.** A reverse that outlives the PC program makes
`127.0.0.1:47830` accept a connection that closes before any word. The client counts that as no PC at the cable: the round goes on with the next
step instead of starting over at USB, so the PC is reached on Wi-Fi.

**Picking and "Change PC".** A PC picked in the menu (or typed) is tried before anything
else, and the PCs a session opened from a pick for are the only ones the search then
connects to by itself (their answers, their last addresses, the cable when the
handshake shows one of them), until the user picks again or forgets one. "Change PC"
leaves the PC in use (goodbye `3` from the headset); nothing then connects on its own
over the network until the user picks, but the cable is still tried (a cable is a
choice of its own), except back to the PC just left on it. A PC the user forgot is not
connected to on its own either.

There is no probe of the local network: a home network carries the broadcast; a VPN
and separate subnets carry neither a broadcast nor a probe, but the direct query to
the last (or typed) address works there; client isolation on an access point blocks
all of them (a cable or another network helps); an access point that drops only
broadcasts is covered by an address typed once, kept as that PC's last address after
its first session.

### Connections and sessions

The host sets up each connection on a thread of its own (implementation-defined): the
Noise handshake, the version handshake, pairing and `Open`. A connection that waits for
the person at the PC, or sends its bytes slowly, holds only itself. A host MUST bound
how many connections it sets up at once, and SHOULD bound how many from one address:
the current host sets up at most 16 at once and 3 from one IPv4 address, and closes
one more at once (see [Limits and timeouts](#limits-and-timeouts)).

A host MUST run at most one pairing attempt at a time, across all its connections (the
limit on wrong codes counts attempts one after another, see
[Limits and timeouts](#limits-and-timeouts)). It MUST answer a `PairBegin` while another
connection pairs with `PairResult` without a tag; the current host waits up to 1 s for
the other attempt to end (`PAIRING_HANDOVER`), then sends `Error` ("Another headset is
pairing with this PC right now") and that `PairResult`, and keeps the connection open,
so a client MAY send another `PairBegin` on it. A pairing attempt SHOULD end when its
connection ends (the headset hung up while the PC asks for its code): the current host
closes its dialog, and a headset that dials again (for the other way round, say) pairs
at once.

A connection set up and trusted opens a session. The protocol lets several headsets
have a session at once, each with every display and its own state (see
[Rights](#rights)); a host MAY take fewer, and the current host takes one: a session of another headset is turned
away with `Error` ("Another headset is already connected to this PC"), and the same
headset connecting again takes over its own earlier session.

## 2. Security

This section gives the rules. The threats they answer, and what they leave open, are
collected in [Security considerations](#9-security-considerations).

### Noise handshake

Every connection MUST start with a Noise handshake, before any protocol message. Its
suite is hybrid: classic X25519 together with the post-quantum ML-KEM-768 (FIPS 203),
so that whoever records a connection today has to break both to read it later:

```
Noise_XXpsk3_25519_AESGCM_BLAKE2s
```

- Pattern `XX`: mutual authentication; both static keys travel encrypted. Modifier
  `psk3`: a pre-shared key is mixed in at the end of the third message.
- DH: Curve25519. Cipher: AES-256-GCM. Hash: BLAKE2s.
- The client (the side that connects) is the **initiator**, the host the **responder**.
- Prologue: the 13 ASCII bytes `prostir suite` followed by the suite's byte (`1`), 14
  bytes in all.
- The pre-shared key is not shared beforehand: it is the secret of an ML-KEM-768
  exchange whose two halves travel as the payloads of the first two messages.

```
client -> host   suite, e, payload(ek)          ek: a new ML-KEM-768 encapsulation key, 1184 bytes
host -> client   e, ee, s, es, payload(ct)      ct, ss = ML-KEM.Encaps(ek); ct: 1088 bytes
client -> host   s, se, psk, payload()          ss = ML-KEM.Decaps(dk, ct); psk = ss (32 bytes)
```

The client MUST make a new ML-KEM key pair for every connection. The host MUST check
the encapsulation key as FIPS 203 (section 7.2) requires (its length, and every number
in it below the modulus) before it encapsulates, and MUST end the handshake when the
check fails (`link::kem::encapsulate_with`). A payload of another length than these
(1184, 1088 and 0 bytes) MUST end the handshake. As Noise does in a
`psk` pattern, the first payload is already encrypted, but under a key derived from the
client's ephemeral key alone, which travels in the clear: anyone can read `ek`, as
anyone may (it is a public key). The handshake hash covers it all the same, so `ek`
cannot be swapped on the way. Only `ct`, in the second message, is confidential.

Each handshake message is sent as a 2-byte **big-endian** length followed by the Noise
message (at most 65535 bytes); in the client's first message the suite's byte comes
first, then the Noise message, both inside the length. With their lengths the three
messages are 1235, 1186 and 66 bytes; inside their lengths, 1233 (the suite's byte
included), 1184 and 64. Each side MUST check the length of each message it reads, and
a message of another length MUST end the handshake (for the first message the table
below says how the host does it, for the second see the older host below). A
reader waits for all the bytes a length says, within its read timeout (see
[Limits and timeouts](#limits-and-timeouts)), and MUST NOT read a message from fewer.
After the third message both sides switch to transport mode (see [Records](#records)).

The second message shows the client the host's static key before the third shows the
host the client's. A client SHOULD NOT send the third message to a host whose key it
neither trusts nor is to pair with as its user agreed: it closes the connection after
the second message instead, so such a host never learns the client's key, which would
tell the device apart on any network. The bytes of the first two messages are the same
either way. The current client sends the third message only to a trusted host and to
the one its user agreed to pair with, and offers any other to its user by the key the
second message showed (`go_on` of `NoiseTcp::connect`, `KeyWithheld` in
`crates/prostir-proto/src/link/tcp.rs`; `until_welcome` in
`crates/prostir-client/src/net/link.rs`). A host takes a connection closed after its
second message (closed or reset) as any other closed connection; the current host
keeps nothing of it and logs it at debug only, as it does a client that closes before
`Hello` (`HungUpBeforeKey` in `link/tcp.rs`, `listen::quiet` in
`crates/prostir/src/listen.rs`): a searching client does so every few seconds.

Each side MUST end the handshake when an X25519 key of the other's, ephemeral or
static, is of low order (order 1, 2, 4 or 8, in any encoding): a Diffie-Hellman result
with such a key is all zeros, whatever the private key, so it gives no secret, and a
static key of low order could be presented by anyone without a private key. No honest
device has such a key. X25519 of the key with any fixed clamped scalar is all zeros
exactly when the key is of low order, which is how the current apps test it
(`secure::low_order`). The ephemeral key travels in the clear at the start of its
message, so the current host checks it before any other work of the first message
(`refuse_low_order` in `link/tcp.rs`). A key of low order is never paired or trusted
either.

Why this is hybrid: mixing the pre-shared key in sets the chaining key to
`HKDF(ck, ss)`, where `ck` already holds `ee`, `es` and `se`, and the transport keys
come from it. Someone with a quantum computer who learns `ck` from a recording still
lacks `ss`; if ML-KEM were ever broken, `ck` would still be needed. That holds as long
as Noise's HKDF (HMAC-BLAKE2s) stays pseudorandom when `ck` is known and only `ss` is
secret, the same kind of assumption hybrid key exchange in TLS 1.3 makes. `ek` and `ct`
are in the handshake hash, and each is covered by an AEAD tag: `ct` is the encrypted
payload of the second message, under keys from `ee` and `es` with the handshake hash as
associated data, and the tag of that payload covers the hash that holds `ek`. So a
byte changed in either breaks the second message at the client; ML-KEM's implicit
rejection matters only to someone who could already forge that message, and the design
does not rely on ML-KEM's binding properties. The static keys are encrypted before `ss`
is mixed in: someone able to break X25519 one day could learn from a recording which
devices talked, never what they said. Authentication (pairing, the static keys) stays
classical for now: it cannot be broken after the fact, only at the time, and an
attacker who can break X25519 while a connection is made can pose as either side, so
against such an active attacker the hybrid suite gives nothing more than X25519. The
argument in full is under
[Security of the hybrid handshake](#security-of-the-hybrid-handshake).

The implementation uses the Rust crates `snow` 0.10 and `libcrux-ml-kem` 0.0.12 (its
portable code).

**Suites and versions.** The suite is frozen as `Hello` is: it comes before any
message, so a later one can only come as one a host tells apart by the client's first
message. The host MUST read that message whole before it builds its handshake state,
and MUST tell the cases apart in this order (a message of 32 bytes is classic whatever
its first byte):

| First message (inside its length) | What the host does |
|---|---|
| Exactly 32 bytes | The classic suite of 0.1 and of development builds before this one (`Noise_XX_25519_AESGCM_BLAKE2s`, no prologue, empty payloads). The host SHOULD finish that handshake, read the client's first message and answer `Error` and `Incompatible` ("update the headset"), then close; the current host always does (`LegacyLink::refuse`). It MUST NOT send `Welcome`, pair or open a session in it, even for a trusted key. |
| Suite's byte `1`, then the Noise message | This suite, when the message is exactly 1233 bytes. Another length MUST end the handshake; the current host then closes the connection without an answer. |
| Any other suite's byte, or nothing | The host MUST answer a frame of length 0 (two zero bytes) and close. |

A client of this suite MUST NOT speak the classic one. A 0.1 host reads this suite's
first message as a classic one (an ephemeral key, then a payload it never looks at)
and answers with the classic second message, which is always 96 bytes. A client that
gets a second message of exactly 96 bytes, or of length 0, MUST take the host as older
(the current client says "update the PC"; it cannot learn the host's version), and
MUST NOT try again in another suite. A second message of any other length than 1184
MUST end the handshake. Someone on the path can fake either answer, but that only denies the
connection, which they can do anyway. A client cannot be talked down to the classic
suite: if the suite's byte and `ek` are taken out of its first message, the host takes
the classic path, and the client cannot read the host's answer. A changed suite's byte
breaks the handshake too, since the byte is in the prologue.

An empty frame means "this host is older" to a client, and the client never tries
another suite after it. So a future host that no longer speaks suite 1 MUST still
finish that suite's handshake to refuse it (`Error` and `Incompatible`, as it does with
the classic suite), and MUST NOT answer suite 1 with an empty frame: the client would
tell its user to update the newer host.

### Static keys and identity

Each device has one long-term Curve25519 key pair (its *identity*), created on first use.

- Host: `~/.config/prostir/identity` (or `$XDG_CONFIG_HOME/prostir/identity`), one line
  `<private hex> <public hex>`, mode `0600`.
- Headset: a file of the same format inside the app's storage.

A device is identified only by its 32-byte public key, which the handshake reveals to
the other side. The current apps refuse an identity file whose public key is not the
one of its private key (`Identity::from_text`).

### Trust

Each side keeps a *trust store*: one entry per paired peer, its public key in hex and a
label, written atomically with mode `0600`. A side MUST trust a peer if and only if its
static public key from the handshake is in the store.

- Host: the `paired KEY LABEL` lines of `~/.config/prostir/headsets.txt`, which also
  holds each headset's rights, when it was last seen and the find secret it is still
  owed, so that forgetting one is a single atomic write (earlier builds kept the trust
  store as `paired_headsets`, read once and removed). The label is the `name` from
  `PairBegin` (or `headset` if empty). The tray item "Forget paired headsets" clears
  the file.
- Headset: a file inside the app, a line `<public key hex> <label>` for each PC. The label is the name the PC gives itself in its
  session (`PcInfo`), its IP address until then, or "PC (USB)". Settings → PC lists and
  forgets entries; forgetting a PC also drops its find secret and last address.

A host MUST serve only trusted headsets. Before trust it MUST NOT send any message but
`Welcome` (its protocol version and interface language), `PairingRequired`, `PairMsg`,
`PairResult`, `Error` and `Incompatible`, and MUST NOT create monitors. A client MUST
NOT send `Open` to a host it does not trust. A client SHOULD pair with a host it does
not trust only after its user agreed: the current client asks in the menu (the
agreement holds for 10 minutes, for the key the menu showed), and until then closes
the connection after the handshake's second message, before its own key goes (see
[Noise handshake](#noise-handshake)). So such a host hears no `Hello` either, and the
client learns its version only once its user agreed to pair (implementation-defined).

### Pairing with a 6-digit code

Pairing runs inside the encrypted connection, after the handshake. One side shows a
random 6-digit code, the user types it on the other side, and both sides run SPAKE2
with it. The client chooses the direction in `PairBegin`:

| `headset_shows` | Who makes and shows the code | Who asks for it |
|---|---|---|
| `1` | Headset (in its menu) | Host, in a dialog (`kdialog`, `zenity`, `fuzzel`, `wofi` or `rofi`, the first one found) |
| `0` | Host (tray, desktop notification, log) | Headset, in its menu |

**Code.** A code MUST be six decimal digits drawn at random; the current apps take a
random `u32` modulo 1,000,000, zero-padded (`secure::pairing_code`). It is displayed as
`123 456`. Before use, each side MUST remove every character that is not an ASCII
digit; the remaining ASCII digits are the SPAKE2 password. A host MAY use a code it
made for several attempts, across connections, so the code on screen does not change
while the user types it; the current host keeps one for 5 minutes (`CODE_LIFETIME`,
implementation-defined).

**SPAKE2.** Ed25519 group, *symmetric* mode, identity string `prostir pairing v1`. This
is what the Rust crate `spake2` 0.4 does (and `python-spake2`), but the definition
below is the protocol, not the crate, and both sides MUST follow it: a later version of the crate that makes other
bytes (one closer to RFC 9382, say) cannot pair with this one and would need a new
protocol revision. Each side's message is 33 bytes; the derived key is 32 bytes. With
different codes the keys differ, which shows up in the confirmation step.

- The group is Ed25519: base point `B`, order
  `L = 2^252 + 27742317777372353535851937790883648493`. A point is written as 32 bytes
  in the encoding of RFC 8032 (compressed Edwards `y`, with the sign of `x` in the top
  bit).
- `S` is the point `6f00dae87c1be1a73b5922ef431cd8f57879569c222d22b1cd71e8546ab8e6f1`.
- `pw` is the password (the code's ASCII digits), `id` the identity string.
- `w = OS2IP(HKDF-SHA256(salt = empty, IKM = pw, info = "SPAKE2 pw", length = 48)) mod L`:
  the 48 bytes read as a big-endian number.
- Each side picks a random scalar `x` in `[0, L)` and sends `0x53 || X` with
  `X = x·B + w·S`.
- On the other side's message `0x53 || Y` it computes `K = x·(Y − w·S)`. A message that
  is not 33 bytes, does not start with `0x53` or whose point does not decode MUST fail
  the pairing (the current apps end the connection).
- `key = SHA-256(SHA-256(pw) || SHA-256(id) || min(X, Y) || max(X, Y) || K)`, where `X`,
  `Y` and `K` are the 32-byte encodings (the messages without their `0x53`) and
  `min` and `max` compare them bytewise, so both sides put them in the same order.

**Confirmation tags.** Each side proves it holds the same key, bound to this
connection:

```
tag(role) = HMAC-SHA256(key = SPAKE2 key,
                        "prostir confirm v1" || role || handshake_hash || lo || hi)
```

- `role` is the ASCII string `headset` for the client's tag, `pc` for the host's.
- `handshake_hash` is the Noise handshake hash of this connection (32 bytes for BLAKE2s).
- `lo` and `hi` are the two static public keys (32 bytes each), sorted in ascending
  byte order, so both sides compute the same value.
- Tags are 32 bytes and MUST be compared in constant time (`secure::tags_match`).

The host MUST send its tag in `PairResult` only when the client's tag matched, and a
client MUST NOT trust a host whose tag does not match. Because the tag covers the handshake hash and both static keys, a man in the middle
who runs two separate handshakes cannot relay a valid confirmation.

**Test vectors.** One pairing with fixed random scalars, all values in hex. An
implementation that makes other bytes from the same inputs cannot pair with this one.
`crates/prostir-proto/src/secure.rs` (`a_pairing_is_the_same_in_every_build`) checks
them.

```
code (both sides)   123456  (the headset shows "123 456")
w                   3d17a42167cf8525d81ee63183cc75a985a8729dd8be3a5203467b13d4ba9204
PC scalar           7a3c6282f02d37a05023b60d5428e6cc5961d4c31221937adae0b574e4d07205
headset scalar      c96df00be8c42e58f4e1d8f2726694899b090dffc7e136634fc67427b85daf0b
PC PairMsg          53af2dac35655f40f511bc2ac6b4261f8dc9e60ddd4cf3d8aa5e4d4c259b1d0ace
headset PairMsg     531e2cd860ff8408050b8a35dceb14ac1abd0b94f0fe1392126ea4f827f2b473b5
SPAKE2 key          5e5facc988da3b07f4c0a982babde224cdbef25f5a1f6051d87f5ec1c30e7592
handshake_hash      04 repeated 32 times
PC static key       01 repeated 32 times
headset static key  02 repeated 32 times
tag("headset")      5cad7c5cc68bb70c78155b70512a8caf7a7213c701d72a1da48fe718393cafd5
tag("pc")           f0ecbfec058ffa304fb7c76c7b36e2b3b08dcae836e47b6d8a0c25204be3bc55
```

A scalar is written as 32 bytes, little-endian. In the test each one is drawn from 64
fixed bytes (`00 01 .. 3f` for the PC, `40 41 .. 7f` for the headset), read as a
little-endian number and reduced modulo the order of the Ed25519 group, which is how
the `spake2` crate turns its 64 random bytes into a scalar.

**Message sequence** (after `Hello` and `Welcome`, before the session is open; the
client starts it when it does not trust the host, or when the host answered `Open`
with `PairingRequired`):

```
client                                   host
  PairBegin{headset_shows, name}  ->
                                         obtains the code (dialog or its own)
                                  <-     PairMsg{host SPAKE2 message}
  PairMsg{client SPAKE2 message}  ->
  PairConfirm{tag("headset")}     ->
                                         checks the tag
                                  <-     PairResult{tag("pc") if the codes matched, else none}
  checks the host's tag
```

The two `PairMsg` messages are independent, so a side MAY send its own before it read
the other's: the current client sends its own as soon as it has the code, so a client
that shows the code sends it right after its `PairBegin`. The host MUST read the
client's `PairMsg` and then `PairConfirm`, and MUST end the connection on any other
message it knows in their place (one with a tag it does not know is skipped, as
everywhere, see [Packets](#packets)). When the host answers a `PairBegin` with a
`PairResult` and no `PairMsg` of its own (it makes no attempt, see below), and that
`PairBegin` had `headset_shows`, it MUST skip one `PairMsg` that comes next, the
client's half sent before it heard the answer, and MUST handle any other next message
as it would without that `PairBegin`.

On success both sides MUST add the other's static key to their trust store. The
connection stays open, and the client continues with `Open`.

If the host makes no attempt (it takes no `PairBegin` now, or cannot obtain a code: the
dialog was cancelled or timed out, or no dialog program is installed), it MUST send
`PairResult` without a tag and without a `PairMsg`; the current host sends `Error{text}`
before it, and its dialog times out after 120 s (implementation-defined). A client
waiting for `PairMsg` MUST treat that `PairResult` as the end of an attempt that did not
succeed; the current client does not count it as a wrong code. Its `reason` says why,
for the client to act on. A client MUST read a reason it does not know as `0`:

| `reason` | Meaning | What the current client does |
|---:|---|---|
| 0 | None given: the host ran the attempt (the codes did not match), gave no reason (no code was typed on it, wrong codes pause pairing), or is older | Shows the host's `Error` text and asks its user again |
| 1 | Another headset pairs with the host now | Dials again after 10 s while its user stays on the pairing screen, and pairs once the host takes it |
| 2 | Pairing is closed on the host: its user has to open it first (see [Limits and timeouts](#limits-and-timeouts)) | As for 0 |

A host MUST send a reason other than 0 only in a `PairResult` without a tag and without
a `PairMsg` before it. New reasons MAY be added without a new protocol version.

### Limits and timeouts

A host MUST bound how long the setup of a connection may take in all, whatever the
peer sends (so that a byte now and then, each within the read timeout, does not hold
it for hours), MUST bound how many connections it sets up at once, SHOULD bound how
many new ones it starts a second (each costs it an ML-KEM encapsulation and X25519
before the peer has proved anything), and MUST make the
attempts to pair wait longer after wrong codes, counted across all connections, so
that the code cannot be guessed by trying. A client SHOULD bound how long it waits for a host
likewise. The values are implementation-defined.

Host (values from `crates/prostir/src/pairing.rs`, `crates/prostir/src/pairing/limiter.rs`
and `crates/prostir/src/listen.rs`):

| Limit | Value |
|---|---|
| Connections being set up (from the TCP connection to `Open`, pairing included) | At most 16 at once (`MAX_SETUPS`), and at most 3 from one IPv4 address (`MAX_SETUPS_PER_ADDRESS`). A connection over either limit is closed at once, before the handshake |
| New connections a second | At most 10 from one IPv4 address (`SETUPS_PER_SECOND_PER_ADDRESS`) and 50 from all together (`SETUPS_PER_SECOND`): as many at once after a quiet second, then one each 1/10 s and 1/50 s. A connection over either is closed at once, before its thread and the handshake. A headset that dials again after a lost Wi-Fi stays far below |
| Noise handshake, `Hello` and `Open` | Done within 10 s in total from the TCP connection on (`SETUP_TIME`), or the connection is closed; each read waits at most 5 s (`READ_TIME`); each write at most 5 s (`WRITE_LIMIT`) |
| While pairing | The deadline and the read timeout become 300 s (`PAIRING_TIME`), and go back to 10 s and 5 s after the attempt |
| When `PairBegin` is taken | Only while the pairing window is open (3 minutes from "Pair a new headset", until a headset pairs or "Stop pairing"; `PairingDesk`, `crates/prostir/src/pairing/desk.rs`). Outside it, the host answers at once with `Error` ("Pairing is not open on this PC…") and `PairResult` without a tag, reason 2, shows no dialog and counts no failed attempt. Opening the window lifts a pause after wrong codes. While it is open, the person at the PC sees the name of the headset that pairs and can stop its attempt: its connection is closed, the attempt is not counted (the codes were not compared), and its headset (key, and address but loopback) is refused as outside the window until the window is opened again; the window stays open. "Stop pairing" stops the attempt too; a window that runs out lets it finish |
| `PairBegin` per connection | At most 3 (`MAX_ATTEMPTS`); a 4th closes the connection |
| Failed attempts in a row (all connections) | The first 3 are free (`FREE_FAILURES`). After the 4th, the next attempt has to wait 30 s (`FIRST_PAUSE`), then 60 s, 120 s, 240 s, 480 s, and at most 900 s (`LONGEST_PAUSE`). A success resets the count |
| During a wait | `PairBegin` is answered with `Error` ("Too many wrong codes. Try again in N min.") and `PairResult` without a tag, and the connection is closed |

The limit per address keeps one device from holding every place, but not a peer with
many addresses, and six addresses on a LAN are cheap: IPv4 addresses there are not
authenticated, so one device can add address aliases, or answer ARP for addresses no
one uses. It can then still take all 16 places, holding each for up to 10 s and
opening them again as they close, and so keep other headsets, the owner's too, from
connecting or pairing meanwhile. That is a denial of service and no more: it gets no
further than any stranger, and the host's threads and memory stay bounded by the same
16 places. The host listens on IPv4 only; should it ever listen on IPv6, a limit per
address would mean nothing there, as one device has a whole /64 of addresses.

A host MUST count every attempt that does not succeed as a failed one, once: a wrong
code, a cancelled dialog, a headset that hangs up while the host asks for the code,
and an exchange that breaks off. It MAY leave out an attempt that showed nothing; the
current host does not count one when it has no dialog program. When the host makes no
attempt (another headset pairs, or the host has no code), the next `PairBegin` can
follow on the same connection: a `PairMsg` the client sent before it heard that is
skipped (see the message sequence above).

Client (implementation-defined, `crates/prostir-client/src/net/link.rs`): read timeout
10 s, 300 s while pairing; the whole setup up to the host's `Welcome` within 10 s
(`SETUP_WITHIN`), or the connection is closed; each write at most 5 s; at most 3
attempts per connection (`PAIR_ATTEMPTS`), after which it stops and asks the user
again; it waits up to 300 s (`CODE_WITHIN`) for the user to type a code shown by the
host, looking at the connection every half second meanwhile; the whole pairing, from
its first `PairBegin`, within 600 s (`PAIR_WITHIN`), or the connection is closed; at
most 12 messages with a tag it does not know skipped while pairing (`PAIR_SKIPS`), and
the connection ends at the next.

For the timeouts in the session see [End of session](#end-of-session).

### What is encrypted

Everything after the Noise handshake: every protocol message in both directions,
including `Hello`, pairing, video, PC sound and the microphone, under keys from both
X25519 and ML-KEM-768. Not encrypted: the discovery queries and answers, and the Noise
handshake messages themselves. They carry the ephemeral keys in the clear and the static
keys encrypted, as Noise `XX` does. The ML-KEM encapsulation key is encrypted only under
a key anyone can derive from the client's ephemeral key, so it is readable by anyone
(it is a public key). The ciphertext is confidential.

## 3. Framing

### Layers

There are three layers. Each message (sections 4 to 8) travels in a **lane**; over
TCP, it is cut into **packets** when it is big, so that something urgent (sound, a menu
answer) never waits behind a whole video frame, and each packet is one encrypted
**record** of the connection.

- **Messages**: the tags, the payloads and their encoding, the parts of the state,
  requests, commands and replies, capabilities, the generations of streams, and the
  lanes they go in. This layer is the protocol, and it stays the same whatever carries
  it.
- **Packets** and **records**: how messages travel over a transport that loses
  nothing, one TCP connection (below). Another transport later (QUIC with a stream for
  each lane, or datagrams with error correction) would carry the same messages in its
  own way, with a version or a suite of its own; nothing above changes with it.

**What a lane promises.** A transport MUST deliver what arrives of one lane whole,
each message once, in the order it was sent; a message MUST NOT be missing but as its
delivery class lets it be (below).
Messages of **different lanes have no order**: one sent after another in another lane
may arrive first, and a receiver MUST NOT rely on an order between lanes. One TCP
connection keeps every record in order, but no reader relies on that: a transport with a stream for each lane does not
keep it, and the current apps are tested with the lanes delivered in an order of their
own (`prostir_proto::link::shuffle`, in `cargo e2e` and the headset's network tests).
Cause and effect hold whatever the lanes: what a side sends because of a message it
read arrives at the other side after that message was sent (`Snapshot` after `Open`,
`Pong` after `Ping`, `Reply` after `Request`, `UpStart` after `UpWanted`, a keyframe
after `RequestKeyframe`).

Each side relies on the order of one lane only where it puts the things to be
ordered in that lane. A sender MUST send the messages of each row below in the lane
named, in that order; a receiver MAY rely on that order, and on no other:

| In one lane | Order relied on | Where |
|---|---|---|
| Control (`0`), both ways | The parts a request or command changed before its `Reply`; `Displays` before the `Focus` and `SoundFrom` that name a display of it | [Requests, commands and replies](#requests-commands-and-replies), [State](#state) |
| Control, host | `CursorShape` before the first `CursorAt` that names it | [The mouse pointer](#the-mouse-pointer) |
| Control, headset | `MouseTo`, `MouseButton`, `MouseScroll` and `Touch` in the order they happen | [Input from the headset](#input-from-the-headset) |
| Control, both ways | `Goodbye` after the control messages before it; pairing's messages in turn | [End of session](#end-of-session), [Pairing](#pairing-with-a-6-digit-code) |
| A stream's lane (`2`..`31`) | `StreamStart`, then its frames by `seq`, then `StreamEnd`; after a gap, a keyframe next | [Streams and generations](#streams-and-generations), [When frames are late](#when-frames-are-late) |
| Sound (`1`), host | `Audio` slices in order | [Sound](#sound) |
| Sound (`1`), headset | `UpStart`, its `Up` pieces, then `UpEnd` | [Up streams](#up-streams-the-microphone) |

Between lanes a receiver MUST accept either order of the messages of each row below.
The right column says what the current apps do; its numbers are implementation-defined:

| Messages | Either may come first; the receiver |
|---|---|
| `Snapshot` (control) and the `StreamStart`, `Frame`, `StreamEnd` (stream lanes) and `Audio` (sound) sent after it | The headset keeps the starts, ends and frames that come before the snapshot (up to 64 starts and ends, and 1024 frames or 16 MiB, each frame counted with 256 bytes more), drops the sound, and takes them once the snapshot is in. A frame beyond is dropped, and so are the later frames of its stream up to a keyframe; once the session runs, that stream asks for a keyframe. A host whose stream messages come and whose snapshot does not within the time a host has to set up a headset (10 s in the current client) is let go (`crates/prostir-client/src/net/link.rs`, `Early`) |
| `Displays` (control) and a `StreamStart` or `StreamEnd` | The headset sets up a stream of a display not listed yet and shows it once `Displays` lists it. A display that left `Displays` keeps no place, but only its `StreamEnd` ends its stream: a list without it may come after the display came back and a new stream of it started (see [Streams and generations](#streams-and-generations)) |
| A `StreamStart` and a `StreamStart` of the same display of an older generation (a stream's lane may change between generations) | The headset skips a start older than the newest it took in the session, and the frames and end of that generation with it |
| `RequestKeyframe` (control) and `FrameShown` (sound lane), and either and a new `StreamStart` | Each names its generation: the host ignores those of a generation that is not the current one, the headset frames of a generation it did not see start |
| `Goodbye` (control) and sound or video sent before it | The reader closes once it read the goodbye, and what comes after it is not used |
| `UpState`, `UpWanted` (control) and `UpStart`, `Up`, `UpEnd` (sound lane) | The host follows an up stream from its `UpStart` whatever the parts say, and takes its pieces to its end of the microphone only while the control loop gives this session the microphone |
| `CursorShape`, `CursorAt` (control) and a `StreamStart` of a new size | The pointer is placed across the picture (`u`, `v`), so a place comes right in either; a look scaled for the new size may show at the old one's scale until the stream catches up |

A sender MAY keep an order between lanes where TCP shows it (the host sends
`Displays` before a `StreamStart` that needs it), but a receiver MUST NOT need it.

**Delivery classes.** With every message its sender says what it may go through on
the way, for a transport that can treat them differently; nothing on the wire says
it, and TCP takes them all the same. A class says only whether a message arrives,
never when: **no class loosens the order of a lane**, so a message that may be missing
MUST still never come before one sent ahead of it in its lane, nor after one sent
behind it, and the order the table above relies on holds next to such messages too
(`CursorShape` before `CursorAt`, `StreamStart` before frames before `StreamEnd`,
`UpStart` before `Up` before `UpEnd`).

| Class | May be missing | Messages |
|---|---|---|
| `Reliable` | never | control, requests and replies, `StreamStart`, `StreamEnd`, `UpStart`, `UpEnd` |
| `Latest(kind)` | only when a newer one of the same lane and kind arrives after it; the newest one sent always arrives | `CursorAt` (lane `0`, one kind: the pointer), `FrameShown` (lane `1`, a kind for each display: its number) |
| `Droppable` | yes; the receiver sees the gap | `Audio`, `Frame`, `Up` (after a lost frame the headset waits for a keyframe) |

A transport that drops a message MUST drop all of its packets. Keeping a lane's order
where its own channels do not (datagrams) is the job of that transport's mapping, with
numbers of its own: a receiver never sees an older `CursorAt` after a newer one, so
`CursorAt` needs no number of its own. The current apps say the classes in `crates/prostir/src/outbox.rs` and
`crates/prostir-client/src/outbox.rs` (`prostir_proto::link::Class`).

### Records

After the Noise handshake, everything travels in records:

```
+---------------------+---------------------------------------------+
| length u16 BE       | ciphertext = AES-256-GCM(plaintext) + 16-B tag |
+---------------------+---------------------------------------------+
```

- `length` is **big-endian** (unlike everything inside) and counts the ciphertext
  including its 16-byte tag; at most 65535.
- So one record holds at most 65519 bytes of plaintext; a sender MUST NOT put more in
  one.
- Nonces are not sent. Each direction has its own Noise cipher state, and the nonce is
  a counter starting at 0 for the first record in that direction and growing by 1 per
  record (standard Noise nonce encoding). A receiver MUST end the connection on a
  record that does not decrypt (one shorter than its 16-byte tag included).
- Keys change on their own, each direction apart, with no message for it. Record `n`
  of a direction (`n` from 0, its nonce) is encrypted with key `k(floor(n / 2^20))`,
  where `k(0)` is the key the handshake gave that direction and `k(i + 1)` is Noise
  `REKEY(k(i))` (section 4.2 of the Noise specification: the first 32 bytes of
  encrypting 32 zero bytes under `k(i)` with nonce 2^64-1 and no associated data; that
  nonce is encoded as every record's, 32 zero bits and then the 64-bit counter
  big-endian, here `00000000 ffffffffffffffff`). So records 0 to 1048575 use `k(0)`,
  record 1048576 is the first under `k(1)`, and so on.
  Each side MUST change a direction's key right after the record numbered `i * 2^20 - 1` is
  encrypted (sending) or decrypted and authenticated (receiving). The nonce goes on
  counting across the change; it never starts over. Every record counts, empty ones and
  those of the version handshake included; the three Noise handshake messages do not.
- No associated data.
- A receiver MUST take the TCP connection closing between two records as a normal end
  of session, and closing in the middle of a record (of its length too) as an error.

The version handshake comes first, in the stream format of protocol 1 (see
[The version handshake](#the-version-handshake-frozen)); every record after it is a
packet.

### Packets

```
+----------+---------+------------------------------------+
| flags u8 | lane u8 | body: the next bytes of a message  |
+----------+---------+------------------------------------+
```

- `flags`: bit 0 `FIRST` (the message's first packet), bit 1 `LAST` (its last one); a
  message in one packet has both. A sender MUST set the other bits to 0.
- `lane`: where the message is put back together. A lane holds at most one message at
  a time: its packets follow one another in that lane, and a sender MUST NOT start the
  next message in the lane before the last packet of the one before. Packets of other
  lanes MAY come in between. A lane says nothing about what a message is (the tag does).
- `body`: the next bytes of the message, at least one. The first packet's body MUST
  start with the message's 5-byte header (tag and length, see
  [Protocol messages](#protocol-messages)), whole, so the receiver knows the length at
  once. The bodies of a message's packets joined are exactly its bytes.
- Order: the messages of one lane arrive in order. Between lanes there is none a
  reader may rely on (see [Layers](#layers)), although over one TCP connection the
  messages of different lanes complete in the order of their last packets.
- The sender MAY choose the lanes and how big each packet is (the current apps: 16 KiB
  of body, lane `0` for control messages, `1` for PC sound and the headset's up
  streams, and a free lane from `2` to `31` for each video stream). A receiver MUST
  accept any body size from 1 byte to the size of a record and any lane from `0` to
  `255`.
- A receiver MUST put together and skip a message with a tag it does not know. Before
  trust it SHOULD bound how many it skips, or how long: the current headset skips at
  most 4 before the host's answer to its hello (`handshake::MAX_BEFORE_ANSWER`) and
  around a refusal to pair (`REFUSAL_MESSAGES`); while it pairs, nothing bounds them in
  all (its 300 s is a timeout for each read, not for the attempt, see
  [Residual risks](#residual-risks)); the current host bounds them by its setup
  deadline (see [Limits and timeouts](#limits-and-timeouts)).
- Lanes, and what this document promises about order and loss (such as "after a gap
  in a stream, the next frame is a keyframe", see [When frames are late](#when-frames-are-late)),
  are of this connection. A receiver SHOULD drop a stream's non-key frames after a gap
  by itself and wait for a keyframe, wherever the gap came from.

TCP loses nothing and keeps every record in order, so over it a packet out of place is
a bug or an attack, never a loss. A receiver MUST end the connection on each of these:

- flag bits other than `FIRST` and `LAST`, or a record too short for the 2-byte packet
  header;
- a packet with an empty body;
- a packet without `FIRST` in a lane that holds no message;
- `FIRST` in a lane that holds a message;
- a first packet whose body is shorter than the 5-byte message header;
- a message longer than the receiver's limit (below), checked on the first packet,
  before anything is allocated (as are a first packet with more bytes than the
  message, or one marked `LAST` with fewer);
- bytes beyond the length the header says;
- `LAST` before the message's end, or a packet that completes the message without
  `LAST`;
- more lanes holding a message at once than the limit, or more bytes in the messages
  being put together than the limit.

Limits: a sender MUST NOT send a message over the receiver's limit, and a receiver
MUST end the connection on one (above):

| What | Before the session | In the session |
|---|---|---|
| Payload of a message from the host | 64 KiB | 64 MiB |
| Payload of a message from the headset | 64 KiB | 1 MiB |
| Lanes holding a message being put together at once | 1 | 32 |
| Bytes those messages say they hold, together | 64 KiB | 128 MiB from the host, 4 MiB from the headset |

Before the session the host may not be trusted yet, and the headset is not trusted
until it pairs, so what either can make the other allocate stays small. The biggest
headset messages in use, `Open` and a piece of microphone sound, are around 1 KiB
(`Open` up to about 21 KiB with 255 profiles of the longest names, 17 KiB of it the
`Profiles` part); 1 MiB leaves later
versions room, and these limits are frozen with the release: large data (a file, the
clipboard) still goes in pieces. A message complete in one packet takes no lane. A
side MUST NOT apply the session column earlier than this: the headset once it has
sent `Open` (it sends it only to a host it trusts, so `Snapshot` need not fit in
64 KiB), the host once it has sent `Snapshot` (so `Open` MUST fit in 64 KiB).

### Protocol messages

```
+--------+-------------------+---------------------+
| tag u8 | length u32 LE     | payload (length B)  |
+--------+-------------------+---------------------+
```

- `tag`: which message (see [Message reference](#5-message-reference)). Host→client tags
  are 1 to 99, client→host tags 101 to 254, by area (see [Numbers](#numbers)). Tag 100
  from the host and 255 from the headset are kept for a later way to number messages
  past what a `u8` holds ("an extension: a `u16` number follows"); a sender MUST NOT
  use them yet, and a reader MUST skip them as any tag it does not know.
- `length`: payload length in bytes, **little-endian**, at most the limit above.

### Encoding

A payload is the message's fields, one after the other in the order the reference
lists them, with nothing in between (`crates/prostir-proto/src/wire.rs`):

| Type | Bytes |
|---|---|
| `u8`, `u16`, `u32`, `u64` | Little-endian |
| `i32` | Little-endian, two's complement |
| `bool` | One byte, `0` or `1` |
| `opt<T>` | One byte: `0` (none), or `1` followed by a `T` |
| `str(max N)` | A `u16` count of bytes, then that many bytes of UTF-8; at most N bytes |
| `list<T>(max N)` | A `u16` count of items, then the items; at most N items |
| `bytes[N]` | Exactly N bytes, no count |
| `(A, B)` | An `A`, then a `B` |
| struct | Its fields in order |
| `sized T` | A `u16` count of bytes, then a `T` in them; the bytes after `T`'s fields within the count are its tail (see below) |
| enum | A `u8` tag, then the fields of the variant with that tag |
| `str*`, `bytes*` | The rest of the payload, no count (only in the frozen messages and the media messages `Frame`, `Audio`, `Up`, `CursorShape`) |

Enum tags are fixed numbers written next to each variant in the code, so reordering
variants never changes the bytes. A request or command adds an envelope that a reader
can skip whole (see [Requests, commands and replies](#requests-commands-and-replies)).

A reader MUST read the fields it knows strictly, and MUST end the connection on any of
these:

- a payload shorter than its fields;
- a `bool` or `opt` byte other than `0` or `1`;
- an enum tag no variant has (an unknown codec, say), except the soft values listed
  under [Capabilities](#capabilities);
- a string that is not valid UTF-8 (also in the frozen messages);
- a string or list over its limit.

A message with a tag the reader does not know is skipped whole (its length is known),
see [Forward compatibility](#forward-compatibility). A reader MUST NOT skip an unknown
value inside a known message: it is an error, as above.

**The tail.** A reader reads the fields it knows in order; the bytes after the last of
them (one or more) are the message's tail, fields of a newer peer, and it MUST skip
them: the message is read. Where the tail starts:

| What | The tail is after |
|---|---|
| A part on its own (`Displays`, `Prefs`, ...) | its fields, to the end of the payload |
| A part inside `Snapshot` or `Open` | its fields, to the end of its `body` (which has a length) |
| `Snapshot`, `Open` themselves | the list of parts |
| `Request`, `Command` of a known kind | the kind's fields (the envelope runs to the end of the message) |
| `Request`, `Command` of an unknown kind | the kind: everything after it is skipped, and the answer is `UNSUPPORTED` |
| A `sized` value (`Spot`, `ScenePc`), also inside a list | its fields, to the end of its count |
| `Reply` | the fields of its `Outcome` |
| Any other message (`Gaze`, `MouseTo`, `CursorAt`, `Ping`, `VolumeAsk`, `Problem`, the pairing messages, ...) | its fields, to the end of the payload |

There is no tail inside a value without a length: an item of a list (`Display`,
`Placed`, `Decoder`, `Mode`, ...), the fields of an enum's variant, the value of an
`opt`. Bytes put in there make what follows misread, possibly silently (a `0` put
before an `opt` reads as none, and what the `opt` held becomes a tail), so a newer
version MUST NOT add anything there. The code refuses a late field anywhere but at the end of a
message or of a `sized` value. A `sized` value (`Spot`, `ScenePc`) has its own length
in front, so it does take a tail, also as an item of a list: a newer peer MAY add
fields at its end, which an older reader skips. The frozen messages and the
media messages (`Frame`, `Audio`, `Up`, `CursorShape`) end in `str*` or `bytes*`, so
they have no tail: more bytes are more of their text or data (which MUST still be a
valid one: whole samples of sound, a pointer's picture of its size).

The tail counts toward the message's length limit and nothing else. A reader MUST NOT
do anything with it, but MAY log how long it was (the current apps, once a session for
each tag, at `debug`: so a newer peer shows). A writer MUST write its fields and
nothing more.

## 4. Session flow

### Opening

```
client                                         host
  TCP connect                          ->
  Noise handshake (3 messages)         <->
  Hello{version, min, app}             ->
                                               not compatible:
                                       <-        Error{text}, Incompatible{protocol, app}, close
                                               compatible:
                                       <-        Welcome{version, language}
  [pairing, if the client does not trust the host and the user agreed]
  Open{parts}                          ->
                                               client not trusted:
                                       <-        PairingRequired
  [pairing, then Open again]
                                               cannot set up its displays:
                                       <-        Error{text}, close
                                               trusted:
                                       <-        Snapshot{parts}
                                       <-        StreamStart, Frame... in the stream lanes
  Arrange, parts, Request/Reply, Command/Reply, both ways
```

### The version handshake (frozen)

`Hello`, `Welcome`, `Incompatible` and `Error` keep the bytes they have in version 1 in
every version: the fixed fields, then a UTF-8 text running to the end of the payload
(`str*`). A client MUST send `Hello` as its first message, before pairing or anything
else. So any two versions, older or newer, can finish this exchange and tell the user
which side to update. A later version MUST NOT change these four; what it needs goes
into other messages.

| Tag | Message | Bytes |
|---:|---|---|
| 101 | `Hello` | `version:u32, min:u32, app:str*` |
| 1 | `Welcome` | `version:u32, language:str*` |
| 17 | `Incompatible` | `protocol:u32, app:str*` |
| 6 | `Error` | `text:str*` |

For example `Hello{version: 2, min: 2, app: "0.2.0"}` is
`65 0d 00 00 00 02 00 00 00 02 00 00 00 30 2e 32 2e 30`.

**In records.** These four go in the stream format of protocol 1, as every version
wrote them: the records joined into one byte stream, the messages one after the other
in it, across record boundaries (an empty record carries nothing here). What decides
where the stream ends:

- the client MUST put `Hello` in a record of its own, with nothing else in it; once
  the versions fit, the host MUST end the connection on a `Hello` that shares its
  record;
- the host MUST put `Welcome` in a record of its own, and the client MUST end the
  connection on a `Welcome` that shares its record;
- the next record from the client after `Hello`, and from the host after `Welcome`, is
  the first [packet](#packets); everything from then on is packets, pairing included;
- `Error` and `Incompatible` end a connection whose versions do not fit, so they stay
  in the stream format; a client MUST read them across any record boundaries.

Before the host's answer (`Welcome` or `Incompatible`), a client MUST end the
connection on any other message it knows but `Error`. It MAY skip `Error`s and messages
it does not know, and SHOULD bound how many: the current client skips at most 4
together (`handshake::MAX_BEFORE_ANSWER`).

**Hello.** The client MUST send its newest protocol (`version` = `PROTOCOL_VERSION`),
the oldest it still understands (`min` = `MIN_PROTOCOL`) and its app version (for
example `0.2.0`).

**Version check.** The host MUST decide with:

```rust
fn compatible(version: u32, min: u32) -> bool {
    version >= MIN_PROTOCOL && min <= PROTOCOL_VERSION
}
```

where `PROTOCOL_VERSION` and `MIN_PROTOCOL` are the host's own. In this version both are
`2`. There is no negotiated version: if the ranges overlap, both sides speak, and each
skips messages it does not know.

If the check fails, the host MUST send `Incompatible{protocol: host PROTOCOL_VERSION,
app: host app version}` and close the connection, and SHOULD send `Error` with a
human-readable text before it (for clients older than `Incompatible`); the current
host always does (`pairing::incompatible`). It MUST do this before any trust check or
pairing, so an unpaired client also learns this. A client SHOULD compare `protocol`
with its own `PROTOCOL_VERSION` to tell its user which side needs an update. The
current client waits 10 s before trying again (implementation-defined).

**Development builds.** Between releases the messages of version 2 change on the
development branch while the version stays 2. A development build says so in its app
version: `0.2.0-dev+p5` reads messages of revision 5 (`PROTO_REVISION`). A development
host MUST turn away a `Hello` whose app version carries another revision (or none) the
same way as an incompatible one: `Error`, then `Incompatible`; the side with the lower
revision is the one to update. Released builds carry no revision, and a released host
MUST turn away a `Hello` whose app version carries one (`+pN`) the same way: a
development build may read other messages than the release of the same version
(`same_revision`).

Revision 11 makes the host the one that lays the desktop out (see
[Layout](#7-layout)): `Arrange` carries its `seq`, and `Displays` says with `arranged`
which `Arrange` its `desk`s answer. Builds of revision 10 and 11 turn each other away at
`Hello`.

Within revision 6, `Decoder.max_w` and `max_h` changed their meaning (0.2.0 B6): they
were one box, every picture within it decoding in time; now they are the widest and the
tallest picture apart, and how many pixels a picture may have is the budget in
`DecoderPixels`. A host MUST read both: a size fits a decoder only within its sides
and, where it has a budget, within that budget (`HeadsetCaps::fits`). The revision
stayed 6, as no development build of the old meaning is in use. A headset that
measured no budget for a decoder SHOULD say sides no larger than those taken for
granted for its codec (4096x4096 for H.264, 8192x4320 for H.265), and no budget for it.

Revision 7 changes the keys of a connection every 2^20 records (see
[Records](#records)). Builds of revision 6 and 7 turn each other away at `Hello`, long
before the first change.

Revision 8 sets the rules of the wire before the release: the tail (see
[Encoding](#encoding)), `Frame.flags` instead of `keyframe`, `Audio` and `Up` with
their number and time and a length within 100 ms, messages of the headset up to 1 MiB
in the session, longer limits of `PcInfo.language` (35), `Profiles.list` (255) and
`Outcome::Saved.path` (4096), and the camera's and the poses' numbers kept unused.

Revision 10 changes the Noise suite to the hybrid one with ML-KEM-768 (see
[Noise handshake](#noise-handshake)). A build of revision 9 or earlier speaks the
classic suite, and a host of revision 10 only tells it to update. A client of
revision 10 tells its user to update a host of an earlier revision.

Revision 9 moves every number into its area (see [Numbers](#numbers)) and adds
`DisplayState::Paused`. Within it came the editor's messages (the part `Scene`, the
commands `Place`, `Curve` and `Radius`, the codes `BUSY` and `STALE`, headset feature
80; see [The arrangement from the PC](#the-arrangement-from-the-pc)): only additions,
which an earlier build of revision 9 skips or answers `UNSUPPORTED`, so the revision
stayed 9.

A first message other than `Hello` can only come from a version 1 client (Prostir
0.1.x), which may ask to pair before saying hello. The host MUST answer it the same
way (`Error` saying to update the headset, then `Incompatible`) and close the
connection; it skips the message unread.

**Welcome.** The versions fit. `version` is the host's `PROTOCOL_VERSION`; `language`
is the PC's interface language, `uk` or `en`, which the headset follows by default.
Nothing else starts yet.

**Trust.** If the client does not trust the host's key, it MUST pair before it sends
`Open` (see [Trust](#trust): only after its user agreed). Then it MUST send `Open` with
every part of its state (see [State](#state)). The host MUST answer `PairingRequired`
to an `Open` from a client it does not trust; the client MAY then pair and send `Open`
again. Once the host trusts the client, it sets up its displays and encoders (which can
take a few seconds) and MUST answer `Snapshot` with every part of its own state, and
the session starts: from then on both sides ping and count silence. Until then the
host MUST accept only `Open` and `PairBegin` (with the pairing messages that follow a
`PairBegin`), MUST skip a message with a tag it does not know, and MUST end the
connection on any other message (see
[Threats on the local network](#threats-on-the-local-network)). Between its `Open` and
the `Snapshot`, a client MUST accept the messages that other lanes may bring before the
`Snapshot` (see [Layers](#layers)), `PairingRequired` and `Error`; the current client
ends the connection on any other message it knows.

If the host cannot set up its displays at all, it MUST answer `Error{text}` instead of
`Snapshot` and close the connection. A display that does not start is not that: it
stands in `Displays` as `Failed`.

### What a version 1 peer sees

A 0.1.x client speaks the classic Noise suite, which the host finishes only to say
this (see [Suites and versions](#noise-handshake)); what follows is the same whatever
the client's key.

| Peer | What happens |
|---|---|
| 0.1.x client, trusts the host | Sends `Hello{1, 1}`. The host sends `Error` ("Update Prostir in the headset…") and `Incompatible{2, …}`; the client shows its "update the headset" page. |
| 0.1.x client, pairing first, code shown in the headset (its default) | Sends `PairBegin` and its `PairMsg` first. The host sends the same `Error` and `Incompatible` and closes. The client shows the error text, treats `Incompatible` during pairing as unexpected and reconnects, every few hundred milliseconds while the user's approval holds (10 min). |
| 0.1.x client, pairing first, code shown on the PC | Sends `PairBegin`, then waits for the user to type the code the PC would show, up to 300 s; the host shows none, only its "update the headset" notification, and closes. Once a code is typed the client reads the `Error` text, shows it and reconnects as above; after 300 s without one it gives up the attempt and reconnects. |
| 0.1.x host | Answers the client's first handshake message with the classic second message (96 bytes); the client closes the connection there and shows "update the PC" (see [Suites and versions](#noise-handshake)). Nothing reaches the host past the handshake, so it shows no notification. |

### State

Each side keeps a state the other one is told about, cut into **parts**: a part is a
message of its own (`Displays`, `Prefs`, …). A side MUST send a part whole whenever it
changes, never as a difference, and MUST send its whole state at the start of a session
as the parts inside one message: `Open` from the headset, `Snapshot` from the host. A
part inside them is

```
part: tag:u8, body:list<u8>(max 65535)
```

where `tag` and `body` are the tag and the payload the part has as a message of its
own, so a reader parses a part in `Snapshot` with the same code as the same part
arriving later (a tail after its fields included, see [Encoding](#encoding)). A reader
MUST skip a part with a tag it does not know, and MUST end the connection on a part
twice in one `Open` or `Snapshot` (of the same kind, for the parts kept per kind;
`PcState::from_snapshot`, `HeadsetState::from_open`). A part is at most 64 KiB and goes
whole on every change, so a later version MUST put large data (a picture, a profile's
contents, a keyboard's labels) in messages of its own, never in a part.

| Side | Parts | Kept |
|---|---|---|
| Host | `Displays`, `PcInfo`, `HostCaps`, `Access`, `Limits`, `ScaleAuto`, `Encoding`, `Sound`, `UpWanted`, `Focus`, `SoundFrom` | one of each; `UpWanted` one per kind |
| Headset | `HeadsetCaps`, `DecoderPixels`, `Prefs`, `Presence`, `Battery`, `Volume`, `UpState`, `Profiles`, `Scene` | one of each; `UpState` one per kind |

A headset MUST put `HeadsetCaps` in `Open`, and a host MUST end the connection on an
`Open` without it. A host MUST put `HostCaps` in `Snapshot`; the current client takes a
`Snapshot` without it as a host that names no feature. A headset MUST NOT send
`HeadsetCaps` again in a session, and MUST send `DecoderPixels`, when it sends it, in
`Open` only. The current host does not check either: it keeps a later one in the
headset's state (`HeadsetState`), but goes on with the capabilities from `Open`
(`Publisher` in `publish.rs`; see
[#673](https://github.com/prostir-app/prostir/issues/673)). `HostCaps` MAY change: the host sends it again when a right given
or taken changes what it names (feature 42, see [Rights](#rights)). A host MUST send
`Displays` before a part that names a display of it (`Focus`, `SoundFrom`): the current
host sends `Displays` first and `Focus` and `SoundFrom` last, in one pass.

**Checked on arrival.** Each side MUST check, as it reads them: the ids in `Displays`
differ, `primary`, `Focus` and `SoundFrom` are among them or none, every scale is above
0, a `Volume` or `VolumeAsk` is at most 100 %, an up stream is 48 kHz with 1 or 2
channels, a decoder is at least 1×1 (`max_w` and `max_h` above 0), a pixel budget is
above 0, and an `Arrange` lists each display once, and a `Scene` keeps the rules of
[The arrangement from the PC](#the-arrangement-from-the-pc). A state that breaks these is the other side's
bug: the reader MUST end the session, as for a message that does not parse
(`HostMsg::check`, `ClientMsg::check`). Bad arguments of a request are not: they MUST
get a failed reply.

A host SHOULD cut its texts (window titles, names, details) to their limits on a
character boundary when it builds its state, as the current host does, so a long text
never makes a part impossible to send. Limits of texts count bytes, not letters: a name of 64 bytes holds 32 Cyrillic
letters, a window title of 128 bytes 64.

### Requests, commands and replies

The headset changes the host's state with a `Request`, the host asks the headset to do
something with a `Command`. Both are an envelope:

```
Request / Command: req:u32, kind:u8, the kind's fields
Reply:             req:u32, outcome:Outcome
```

Each side counts its own `req` from 1 in every session (the current apps), and MUST
NOT give two requests or commands waiting for their replies the same number. A side
MUST answer each request or command with **exactly one** `Reply` carrying its number.
A reader MUST read a `kind` it does not know with its fields skipped (the envelope runs
to the end of the message) and answer it `Failed{UNSUPPORTED}`, so this holds between
any two versions. A side MUST skip a reply with a `req` it is not waiting for (the
current apps log it).

The bytes after the fields of a known kind, and after the fields of a reply's
`Outcome`, are the message's tail (see [Encoding](#encoding)): a later version MAY add
a field at the end of a kind that an older reader can do without, doing what it did
before the field. A field without which an older reader would do the wrong thing and
still answer `Done` (a curve for `Place`, say, which an older headset would not bend)
MUST come as a new kind instead. A new `Outcome`, or a new meaning of a field, MUST
come only with a new kind or a capability.

**The state before the reply.** The side that answers MUST send the parts the request
or command changed first, then the `Reply`, in the same lane: when the headset reads
`Added{id}`, it has the `Displays` with `id` already. The same the other way: the
headset answers `Command FocusMode` after its `Prefs`, and `Command Profile` once the
profile is in place (after the host's reply to the `SetDisplays` it sent for it).

**Partial success.** A host MUST answer a request that makes displays with all it
made, also those that did not start: they stand in `Displays` as `Failed` and keep
their place. It MUST fail it only when nothing was made (`LIMIT`, `BAD_SIZE`). The host
MAY answer before its desktop made them (implementation-defined): they stand in
`Displays` as `Starting` with the reply, and turn `Running` or `Failed` later. A
request whose answer only the desktop has (`DetachWindow`, `WindowHere`, `Screenshot`,
`FindMouse`) is answered once the desktop did it; as every request, it MUST get its
reply even when the desktop does not do it: the current host answers `DESKTOP` after
20 s (`worker::answer_within`, implementation-defined).

A host MAY give up a command the headset has not answered: the current host closes it
after 30 s as "the headset does not answer" (`COMMAND_ANSWER`, implementation-defined)
and skips a late reply.

### Capabilities

`HostCaps.features` and `HeadsetCaps.features` name what each side can do; a reader
MUST ignore numbers it does not know. The rule: **a sender MUST NOT put a value of an
enum on the wire unless the other side named the capability it needs** (the table
below); otherwise it MUST fall back as the table says. A new value later MUST come with
a capability and a fallback of its own.

Feature numbers go by area, the same for both sides (see [Numbers](#numbers)).

| Host feature | | Headset feature | |
|---:|---|---:|---|
| 1 | commands | 1 | takes commands |
| 20 | displays of the PC itself | 20 | shows displays of the PC itself |
| 21 | monitors with a scale | 21 | wants a stream's rows bottom first (see [Frames](#frames)) |
| 22 | changes a monitor's scale in place; "Auto" (see [Scale in place and Auto](#scale-in-place-and-auto)) | | |
| 23 | "No limits" | | |
| 24 | a screenshot of one display | | |
| 40 | moves the mouse | 40 | says where the user looks (see [Gaze](#gaze)) |
| 41 | takes `Gaze` (see [Gaze](#gaze)) | 41 | draws the PC's mouse pointer itself (see [The mouse pointer](#the-mouse-pointer)) |
| 42 | takes mouse buttons, the wheel and touches (see [Input from the headset](#input-from-the-headset)), named only to a headset with the input right | | |
| 43 | tells the mouse pointer apart from the pictures (see [The mouse pointer](#the-mouse-pointer)) | | |
| 60 | one volume with the headset (see [Volume](#volume)) | 60 | one volume with the PC (see [Volume](#volume)) |
| 61 | which display the sound comes from | 61 | the microphone as an up stream |
| 62 | the microphone as an up stream | 62, 63 | reserved |
| 63, 64 | reserved | | |
| | | 80 | the arrangement from the PC: sends `Scene`, takes the commands `Place`, `Curve`, `Radius` (see [The arrangement from the PC](#the-arrangement-from-the-pc)) |
| 100 | window panels | 100 | shows window panels |
| 101 | notifications | | |

| Enum | Value | Needs | Without it |
|---|---|---|---|
| `Codec` | `H264` | nothing | |
| | `H265`, `Av1` | the codec in the headset's `decoders` | not in `Encoding.choices`, no stream with it; `Encoding.wanted.codec` is none when the saved choice is a codec this headset does not decode |
| `DisplayKind` | `Virtual` | nothing | |
| | `Window` | headset 100 | panels are not in `Displays` and do not stream; `DetachWindow` fails `UNSUPPORTED` |
| | `Physical` | headset 20 | displays of the PC are not in `Displays` and do not stream; `primary` is none when one of them is primary |
| `DisplayState` | `Absent` | headset 20 (only displays of the PC are absent) | displays of the PC are not in `Displays` |
| `UpKind`, `UpFormat` | `Mic` / `Pcm16` | host 62 and headset 61 | no `UpWanted`, no microphone |
| `Primary` | `Display` | headset 20 (it names a display of the PC) | not sent: no display of the PC is listed |
| `Outcome` | all | the request's kind | |
| `VolumeAsk` | | host 60 and headset 60, and only to the main headset | the PC's volume and the headset's are separate |
| `Gaze` | | host 41 | the headset sends none |
| `Frame` rows | bottom first | headset 21, on every headset with a session | top first |
| `Frame.flags` | a bit other than bit 0 that changes how a frame decodes | a capability of its own | not set (a reader skips the bits it does not know) |
| `Command` | | headset 1 | no commands |
| | `Place`, `Curve`, `Radius` | headset 80 | not sent: the PC's editor shows the arrangement as unavailable (an older headset answers them `UNSUPPORTED`) |
| `MouseButton`, `MouseScroll`, `Touch` (and `Button`, `TouchPhase`) | all | host 42 | the headset sends none of them; `MouseTo` alone moves the mouse (host 40) |
| `CursorShape`, `CursorAt` | | host 43, and headset 41 named by every headset with a session | the pointer is in the pictures, as in every older build (see [The mouse pointer](#the-mouse-pointer)) |

A capability's number MUST NOT change its meaning: an extension of a feature is a new
number. Host features 63 and 64, headset features 62 and 63, right bit 17, and the values
1 and 2 of `UpKind` and `UpFormat` are reserved (they were the camera and the poses,
planned without a function): they MUST NOT be given to another feature or value, and
they come back only with such a function, behind a capability. The current code checks every value of every
enum against this table (`every_enum_value_has_a_capability_and_a_fallback`).

Soft values need no capability, and a reader MUST NOT take an unknown one as an
error: it MUST read an unknown `role`, `permission` and `os` as a guest, not known and
another OS; it MUST ignore unknown bits of `perms` and unknown `features`; it MUST read
an unknown `ErrorCode` as `OTHER` and an unknown goodbye reason as `0`; it MUST answer a
`Request` or `Command` of an unknown kind `UNSUPPORTED`, and the headset an unknown
preset `BAD_ARGUMENT`.

### Rights

A host MUST check the rights of each headset, and MUST tell them to it in `Access`, a
part sent again whenever it changes. The rights are what bounds a paired headset (see
[Out of scope](#out-of-scope)). The rights (`perms` bits): `1 << 0` changes, `1 << 1`
private, `1 << 8` input, `1 << 16` the microphone, `1 << 24` the clipboard; `1 << 17`
is reserved (it was the camera). Only the person at the host gives a headset its
rights: a host MUST NOT give a right because of a headset's message alone. Which rights a headset has by default
is implementation-defined. Without a line of its own in the current host's
`settings.txt` a headset is the main one with the microphone, changes and private, not
input nor the clipboard (the current host names these one by one, so a right added
later is off for such a headset until decided otherwise); the current host asks the
person the first time a headset without the input right sends `MouseTo`,
`MouseButton`, `MouseScroll` or `Touch`, or a request that needs it, and writes the
answer into the headset's line. A line of its own with a word that is no role or right
gives it no rights (a guest), never every right. A host MUST answer a request without
its right `Failed{NOT_ALLOWED}`, and MUST drop anything else that needs a right the
headset lacks (the current host logs it). A right given or taken during a session MUST
hold at once: the host MUST send the new `Access` and `HostCaps` (feature 42 named or
not), and MUST let go of what the headset held pressed once it has no input right.

A host MUST NOT make more than one session the main one at a time. Which one is the host's choice
(implementation-defined): of several headsets whose line makes them the main one, the
current host keeps the session that was main already, else takes the first connected;
the others are told `role` guest (with the rights of their line) until it ends, and
then the next is told `role` main. Where several headsets have a session at once (a
host MAY take only one), each gets the displays it can show, and its own state; the current
host's commands go to the main headset, else to the first connected.

A host MUST require the rights below; the rest of the right column says what the
current host does:

| What | Needs |
|---|---|
| `AddDisplay`, `RemoveDisplay`, `SetDisplays`, `SetPrimary`, `ShowPhysical`, `SetScale`, `SetScaleAuto`, `SetEncoding`, `SetSound` | changes |
| `AutoScale` | changes, and the main headset (a guest's gets `NOT_ALLOWED`) |
| `DetachWindow` | changes and private |
| `WindowHere`, `MouseTo`, `MouseButton`, `MouseScroll`, `Touch`, `Prefs.gaze_mouse_ms` | input |
| `Screenshot`, `Prefs.notifications` | private |
| `FindMouse`, `RequestKeyframe` | nothing (keyframes at most every 300 ms for a display, from all sessions together) |
| `Gaze` | nothing, and the headset sends it only to a host that listed feature 41 |
| `UpStart` | the microphone |
| `Arrange`, `Volume` | the main headset: a guest's arrangement does not move the desktop, its volume does not move the PC's |
| `Presence` | anyone: the host sends no frames and no sound to a headset not worn, pauses the desktop once no headset is worn, and ends the session of one taken off (see [End of session](#end-of-session)) |
| `Prefs.no_limits` | changes the host's `Limits` only from the main headset |
| sent by the host | `Notice` and window titles only with private (else the title is empty) |

### Volume

One volume for the PC's slider and the headset's buttons, where both sides name the
capability (the host MUST name it only to the main headset: a guest's volume is its
own). Where both name it, both MUST keep the two counters as the list below says; the
rounding, the echo and the mute below are how the current apps keep the slider and the
headset's steps from fighting, and another implementation SHOULD do the same.
The current host names it (feature 60) when it has a sound device to follow it with; the
current headset names it (feature 60) only where its system lets the app set the media
volume and the level could be read at the start (some headsets fix it). The headset
owns the level (its system volume is the sound); `level` is a percent, `0..=100`, and
`muted` is the mute. Two counters keep the two from fighting: the headset's `seq` counts
only its own changes (its buttons, its system menu), the host's `ask` counts its
requests.

- **The headset changes it**: it MUST count `seq + 1`, and send
  `Volume{level, muted, seq, ask: 0}`. The host sets its sound device to it and
  remembers what it set.
- **The PC's device moves**: its first change after the host set it, to exactly that
  level and within a second, is the write's echo, and nothing happens; so is a change
  to where the device already was. Every other change is the person's, a 1 % one too.
  It asks once it passed the headset's level the way it went (up: above it, down:
  below it; the way from the person's previous move within a second, or from where
  the device stood, whichever is nearer), or changes the mute, or while a request is
  unanswered. To ask, the host MUST count `ask + 1`, and send
  `VolumeAsk{level, muted, seen: the last seq from the headset, ask}`; while a slider
  is dragged, at most every 50 ms, with the newest level. Short of the headset's
  level, nothing is asked, and the device goes back to the headset's level once it
  rests: a slider dragged slowly past a headset's steps does not flip between two.
- **The headset gets `VolumeAsk`**: if `seen` is at least its own last `seq` (the host
  saw every change of the headset's), it MUST take the level, keep `seq`, and answer
  at once `Volume{the level it took, seq, ask}`. Otherwise its own change wins, and it
  MUST answer `Volume{its level, seq, ask}`. A headset whose volume goes in steps takes the
  next step the way the slider moved, so a slider moved by 1 % is not stuck between two
  steps (the rounding below); requests of one drag (less than 100 ms apart) go on from
  the level the last one asked for. The steps are the headset's own: they are not on
  the wire. Should its system then hold another level (a limit of its own), that is a
  change of the headset's own.
- **The host gets `Volume`**: if `ask` is older than its newest request not answered
  yet, it MUST leave the device alone (the slider is still moving, it does not jump
  back). Otherwise it MUST set the device to `level`, so the slider rests on the
  headset's step.
- `Volume` is in `Open`, so the PC takes the headset's level at the start. A host with
  other headsets in a session SHOULD NOT take a new one's level, but ask the new
  headset to take the PC's, so the sound the others hear does not jump.

**Rounding.** A headset whose system volume has `n` steps above silence says the level
of step `i` as `round(100 * i / n)` percent (halves up) and puts a level `p` at the
step `round(p * n / 100)` when it is not a move of the PC's slider. A request of the
PC's slider is rounded with its direction: asked higher than the headset's level, to
the step at or above the asked level (`ceil(asked * n / 100)`) and always at least one
step above where the headset is; asked lower, to the step at or below
(`floor(asked * n / 100)`) and at least one below; asked the same, nowhere. So a slider
moved by 1 % always moves a headset of 15 steps, and one dragged never goes back.
`volume::level_of`, `index_of` and `toward` in `crates/prostir-proto/src/volume.rs` are
these rules.

**Echo.** Writing a level to the PC's sound device makes the device report it. The
host takes the first change of the device after its write, to exactly the level it
wrote and within a second, as the write's echo, and asks nothing; so is a change to
where the device already was. A change that is not an echo (the person's, a 1 % one
too, from the slider, the volume keys or another program) is the person's, asked of
the headset as above. When the PC's own settings window sets the level, the device
goes there unmuted and the headset is asked for it as for a move of the slider, and
that write's echo asks nothing. Before the host has read its device, the level it
last wrote is the device's level, so a new main headset's sound device is not taken
for the person's move.

**Mute.** Muting is a change like any other. A headset whose system says step 0 while
it is muted (as Android does, and mutes when step 0 is set) says a muted volume at the
level last heard unmuted, with `muted: true`, so the PC keeps its slider where it was
and unmuting brings it back. Silence the app was asked for (level 0, not muted) is said
as `level: 0, muted: false`, so an unmute then stays unmuted. A request is put in
place in this order: the level, then the mute. The headset reads its volume every
250 ms while a session is open and every second without one (so `Open` says it as it
is), and not while it is not worn; a change it did not make itself is one of the
headset's own and MUST count (`seq + 1`). The times are implementation-defined.

`crates/prostir-proto/src/volume.rs` has both sides of this as plain functions.

### Gaze

`Gaze{display, u, v}` tells the host which of its displays the user looks at. It is for
a host that can use it, for example to give the display looked at the most bits. The
host says so with feature 41 (`HostCaps`), and the headset sends `Gaze` only to a host
that did: a headset MUST NOT send `Gaze` to a host that did not name 41. The headset
names feature 40 for what it can say, and the host does not need it. No right is needed.

- `display` MUST be a display of this host's `Displays` or none, and `u`, `v` are
  where on its picture the user looks, from `0` to `65535` from the top left.
  `display` none, with `u` and `v` `0`, says the user looks at none of this host's
  displays (at another PC's monitor, or at nothing).
- It is a change, not a stream: a headset SHOULD send it only when the display looked
  at changes. The current headset says it only when the display
  looked at has changed and stayed the one looked at for 150 ms (a gaze that flickers
  over the seam between two monitors says nothing), and at most one message every
  250 ms, four a second. While the user looks at one display nothing is sent, so `u`
  and `v` are where the gaze was as it settled there.
- A headset MUST tell each PC only about its own displays. When the gaze goes from one
  PC's monitor to another's, the first PC hears "none" and the second hears its
  display. A PC that is gone by then is not told, and a message to it does not count
  against the pace of the next one. A new session SHOULD start as if nothing was told,
  so a headset that is looking at a monitor says so soon after it.
- The headset's "where the user looks" is the head's forward ray, the same one its
  menu pointing and the mouse that follows the gaze work from, not eye tracking. It is
  worked out only while the headset app has the focus.
- The current host gives the display looked at every frame and the others fewer (half
  their rate, 5 a second where every headset on the head has `Prefs.focus_mode`); a
  display the gaze left keeps every frame for 2 s. Until a headset that names feature
  40 sends its first `Gaze`, and for a headset that does not name it, every display gets
  every frame. None of this changes a message: only the frames come less often. The
  rate and the 150 ms are the current headset's (implementation-defined); a host MUST
  take `Gaze` at any rate.

### Steady state

Right after `Snapshot` the host MUST start every stream with `StreamStart` and a
keyframe (see [Streams](#6-streams-sound-and-microphone)). The host MUST send a part
again whenever it changes (see [State](#state)): `Focus` whenever the display under the
mouse changes (the current host checks every 150 ms, implementation-defined),
`Displays` when a display comes, goes, moves on the desktop or changes its state, and
when the desktop's layout answers an `Arrange` (see [Layout](#7-layout)).

The client MUST send a part of its state whenever it changes. The current client sends
`Arrange` once the displays are placed and the arrangement has held still for 800 ms
(implementation-defined). Everything else is sent when the user does something.

A side MUST answer every `Ping` at once with a `Pong` carrying its `seq`. It SHOULD
send `Ping{seq}` of its own once the session is open, with `seq` counting up from 0:
the current apps send one every second (`PING_EVERY`), the host from `Snapshot` on, the
client from reading it. A side MAY send its own at another rate or not at all, but
then the other side sees silence (below) when nothing else flows. The current apps
answer from their reading thread, so the round trip measures the network and not a
busy main loop, and log it every 10 s.

In the session, a host MUST ignore known client messages that have no meaning there,
such as `Open` or `PairBegin` (the current host logs them), and a client MUST ignore
host pairing messages, `Welcome` and `Incompatible`.

### End of session

A side that ends a session on purpose SHOULD send `Goodbye{reason}`. The current apps
do, and the host says `3` to the earlier session of a headset that connects again. A
goodbye MUST go in the control lane, after the control messages the side still had to
send and instead of any more sound or video, and the side MUST send nothing after it.
The other side SHOULD close the connection once it read it. The side that said goodbye
SHOULD stop sending (a TCP half close) but still read and drop what arrives, until the
other side closed the connection or for a short while (1 s in the current apps,
`GOODBYE_WAIT`), and then close too: closing with unread data would reset the
connection, which can throw away the goodbye on its way (over `adb reverse` it does).
A reader MUST read a reason it does not know as `0`.

The host's codes go by area: 1..9 the app or the person, 10..19 the headset, 20..29
the desktop.

| Code | From the host | From the headset |
|---:|---|---|
| `0` | Other | Other |
| `1` | The PC app is closing (tray, signal, the PC shutting down) | The headset app is closing |
| `2` | The PC forgot this headset (the tray's "Forget paired headsets"): pair again | The user forgot this PC in the headset |
| `3` | A new connection of this headset replaced this one | The user chose another PC |
| `4` | The person at the PC stopped the app's use of the screen (GNOME's Stop in its top bar); nothing comes back by itself | |
| `10` | The headset was not worn for a while; it may connect again once it is worn | |
| `20` | The displays or encoders stopped; an `Error` with a text came first | |

What the current client shows: "The PC app was closed" for `1`, the pairing offer
for `2` ("The PC no longer knows this headset"), "Screen sharing was stopped on the
PC" for `4`, "The PC ended the connection" for `0` and unknown codes, and nothing for
`3`, `10` and `20` (whose `Error` it showed already). The current host logs the headset's reason; its monitors stay for
`--linger` as after any session.

Without a goodbye, a side SHOULD end a session whose peer has gone quiet, and SHOULD
bound how long a write may block. Implementation-defined details of the current apps:

- Both: no record at all for 5 s ends the session (the other side pings every
  second, so only a dead link or a stopped peer is that quiet). The client then shows
  "No connection to the PC" and looks for the PC again.
- Both: a write blocked for 5 s ends the session.
- Host: TCP keepalive (idle 4 s, interval 2 s, 3 probes) and `TCP_USER_TIMEOUT` 10 s
  also notice a headset that vanished, already while pairing.
- Host: a headset reported as not worn (`Presence{worn: false}`) for 5 s has its
  session ended (with goodbye `10`). A headset that also said `Asleep` (and has not
  said `Presence{worn: true}` since) has it ended after 1 s instead. The host looks
  every 0.5 s, so either may take up to 0.5 s longer. The other sessions go on. When
  it was the last one, the host then removes its virtual monitors until a headset
  connects again.
- Host: after a session it keeps the virtual monitors for 30 s (`--linger`).

### Forward compatibility

- **Unknown tags MUST be skipped.** A reader that gets a tag it does not know MUST
  read and discard `length` bytes and go on, also before the session. The same holds
  for a part with an unknown tag inside `Open` or `Snapshot`.
- A reader MUST NOT skip an unknown value inside a known message (an enum tag, an
  `opt` byte): it is an error, except the soft values of
  [Capabilities](#capabilities). A new value of an enum therefore MUST come with a
  capability, and is sent only to a peer that names it.
- **New fields go at the end.** A later version MUST add a field only at the end of a
  message's fields (of a part, of a request's or command's kind, of an `Outcome`,
  of any message that has a tail, see [Encoding](#encoding)), and only one an older
  reader can safely not know: without it, the older reader does what it did before
  the field existed. Each such field MUST state the default a newer reader takes when
  the field is not there (the payload ends right before it; in the code
  `#[wire(late)]`, and only late fields MAY follow a late field). A payload that ends
  inside a field is an error, as ever. In 0.2.0 there are two: `PairResult.reason`
  (missing: 0, see [Pairing](#pairing-with-a-6-digit-code)), and `Place.preview`
  (missing: false), there
  from the start so that a headset of 0.2.0 already refuses a preview it cannot show
  instead of saving it.
- A field without which an older reader would do the wrong thing (and still say
  `Done`) MUST come as a new kind or a new part, as MUST a new field of an item of a
  list that is not `sized` (say `DisplayHdr{id, …}` next to `Displays`); a `sized` item
  (`Spot`, `ScenePc`) MAY take one at its end. A new meaning of an existing field, or
  a new `Outcome`, MUST come only with a capability or a new kind.
- So new optional things need no new protocol version: older peers skip them.
- A later version MUST raise `MIN_PROTOCOL` (and `PROTOCOL_VERSION` with it) for a
  change an older peer cannot just skip, and only for one: a different layout or
  meaning of an existing message, a message the other side must understand for the
  session to work, or a change to framing, the handshake or pairing. Peers whose
  ranges no longer overlap then get `Incompatible` instead of misreading each other.
- A number MUST NOT be used for something else once a release is out (a tag, a kind,
  a code, a feature, a right), and the
  [frozen messages](#the-version-handshake-frozen) and the
  [Noise suite](#noise-handshake) MUST NOT change. The reserved numbers (tags 100 and
  255, the features, the right and the values of [Capabilities](#capabilities)) MUST
  NOT be given to anything else. A new number SHOULD be the next free one of its area
  (see [Numbers](#numbers)).
- Samples of what a reader of this version MUST refuse, and of what it MUST read
  although it looks wrong (an unknown tag, a tail, a soft value), each with the rule
  of this document it follows, are in `crates/prostir-proto/src/tests/invalid.txt`; their
  readers, bytes and results are frozen with the other samples.

### Numbers

Every kind of number is given out by area, the same areas everywhere, with room left
in each, and a new number MUST come from the area of what it is for (development builds of revision 9 moved every number into these areas; nothing
of protocol 2 was released before). The four frozen messages keep the tags protocol 1
has: `Welcome` 1, `Error` 6, `Incompatible` 17, `Hello` 101.

| Area | Host tags | Headset tags | Request and command kinds | Error codes | Features |
|---|---|---|---|---|---|
| Session and handshake | 1..19 | 101..119 | | 0..99 (common) | 1..19 |
| Displays and video | 20..39 | 120..139 | 1..19 | 100..199 | 20..39 |
| Input and the pointer | 40..49 | 140..149 | 20..39 | 200..299 | 40..59 |
| Sound and the microphone | 50..59 | 150..159 | 40..49 | 300..399 | 60..79 |
| The arrangement and its editor | 60..69 | 160..169 | 50..79 | 400..499 | 80..99 |
| Windows and the desktop | 70..79 | 170..179 | 80..99 | 500..599 | 100..119 |
| Several PCs and the clipboard | 80..94 | 180..194 | 100..129 | 600..699 | 120..139 |
| Diagnostics | 95..99 | 195..199 | 130..149 | 700..799 | 140..159 |
| Free for new areas | | 200..254 | 150..254 | 800.. | 160.. |
| An extension ("a `u16` number follows") | 100 | 255 | | | |

A headset tag is the host tag of its area plus 100. Rights (`perms`) take a byte of
bits for each area: bits 0..7 common (changes, private), 8..15 input, 16..23 sound
(the microphone; 17 reserved), 24..31 several PCs (the clipboard). The `Goodbye`
reasons of the host go 1..9 the app or the person, 10..19 the headset, 20..29 the
desktop. Each enum lies in one area, so its values stay dense from 0.

## 5. Message reference

Payload notation: fields in order, `name:type`, with the types of
[Encoding](#encoding); the types below are defined in [Types](#types). Frozen messages
are marked as such (their bytes never change). "Part" marks a part of the state (see
[State](#state)). Lanes are those of the current apps. The tables restate rules given
elsewhere; where a row says a message goes "only to" a peer with a feature, the sender
MUST NOT send it to a peer that did not name that feature.

### Host → headset

| Tag | Name | Payload | Meaning |
|---:|---|---|---|
| 1 | `Welcome` | `version:u32, language:str*` | Frozen. The versions fit. |
| 2 | `Snapshot` | `parts:list<part>(max 65535)` | The session started: every part of the host's state. |
| 3 | `Ping` | `seq:u32` | Every second in the session; answer with `Pong` at once. |
| 4 | `Pong` | `seq:u32` | The answer to the headset's `Ping`. |
| 5 | `Goodbye` | `reason:u8` | The host ends the session on purpose (see [End of session](#end-of-session)). |
| 6 | `Error` | `text:str*` | Frozen. Something failed before or instead of the session (pairing, opening it, an incompatible version); shown in the headset menu. |
| 7 | `Reply` | `req:u32, outcome:Outcome` | The answer to the headset's `Request` `req`, after the parts it changed. |
| 8 | `Command` | `req:u32, kind:u8, fields` | Something the PC asks the headset to do (see [Commands](#commands)). Only to a headset with feature 1. |
| 9 | `Problem` | `error:ErrorCode, detail:str(512), display:opt<DisplayId>` | Something went wrong that nobody asked for and that does not last (what lasts is in the state: a display or the microphone `Failed`). |
| 10 | `PairingRequired` | (empty) | The host does not know this headset: pair first (the answer to `Open`). |
| 11 | `PairMsg` | `msg:bytes[33]` | The host's SPAKE2 message. |
| 12 | `PairResult` | `tag:opt<bytes[32]>, reason:u8` (late, missing: 0) | Whether the codes matched: the host's confirmation tag if they did; `reason`: why the host made no attempt, when it made none (see [Pairing](#pairing-with-a-6-digit-code)). |
| 13 | `FindSecret` | `secret:[u8; 32]` | Right after `Snapshot` in every session: the PC's find secret, which the headset makes its discovery tags for this PC with (see [Discovery](#discovery)); kept with the PC's key, replacing the one before. |
| 14 | `PcInfo` | `name:str(64), app:str(32), language:str(35), os:u8, desktop:str(32)` | Part. The PC's name, app version, interface language, OS (`1` Linux, `2` Windows) and desktop (`KDE Plasma`, `Hyprland`). |
| 15 | `HostCaps` | `features:list<u16>(max 65535)` | Part, in `Snapshot`, and again when a right given or taken changes it. What the host can do (see [Capabilities](#capabilities)). |
| 16 | `Access` | `role:u8, perms:u32` | Part. This headset's role (`0` main, `1` guest, anything else a guest) and rights (see [Rights](#rights)). |
| 17 | `Incompatible` | `protocol:u32, app:str*` | Frozen. The versions do not fit; the host closes after it. |
| 20 | `Displays` | `displays:list<Display>(max 32), primary:opt<DisplayId>, arranged:u32` | Part. Every display there is (see [Displays](#displays)); `arranged`: this headset's newest `Arrange` the `desk` of these displays answers (see [Layout](#7-layout)). |
| 21 | `Limits` | `virtual_max:u8, windows_max:u8, physical_max:u8, streams_max:u8, min:(u32, u32), max:(u32, u32), sizes:list<Mode>(max 64), scales:list<u16>(max 32)` | Part. What the host allows this headset: how many displays of each kind, how many streams, the smallest and largest monitor, the sizes and scales it offers. |
| 22 | `Encoding` | `wanted:Wanted, using:opt<(Codec, bool)>, choices:list<(Codec, bool)>(max 64)` | Part. How the host encodes: what is wanted, what it encodes with now (`bool`: on the graphics card), what it could encode with. |
| 23 | `ScaleAuto` | `auto:list<DisplayId>(max 32)` | Part, from a host with feature 22 (an older headset skips it). The virtual monitors in "Auto": their scale is the main headset's choice (see [Scale in place and Auto](#scale-in-place-and-auto)). Never a display of the PC or a window panel. |
| 24 | `StreamStart` | `id:DisplayId, generation:u32, w:u32, h:u32, codec:Codec` | The stream of display `id` starts, or starts over: a new generation. In the stream's lane. |
| 25 | `Frame` | `id:DisplayId, generation:u32, seq:u32, flags:u8, pts_us:u64, data:bytes*` | One encoded access unit, number `seq` of its generation from 0; `flags` bit 0: a keyframe (see [Frames](#frames)). In the stream's lane. |
| 26 | `StreamEnd` | `id:DisplayId, generation:u32` | The stream of this generation stopped. Never "the display is gone": only `Displays` says that. |
| 40 | `Focus` | `display:opt<DisplayId>` | Part. The display the mouse is on; none: none of them. |
| 41 | `CursorShape` | `shape:u32, w:u16, h:u16, hot_x:u16, hot_y:u16, rgba:bytes*` | A look of the mouse pointer, numbered `shape` (not 0): `w`x`h` pixels (1 to 256 each way) of 8-bit RGBA in sRGB, not premultiplied, top row first; `hot_x`, `hot_y` (on the picture) is where it points. See [The mouse pointer](#the-mouse-pointer). |
| 42 | `CursorAt` | `display:opt<DisplayId>, u:u16, v:u16, shape:u32` | Where the pointer points: `u`, `v` across the picture of `display` (0 to 65535 from the top left, as in `MouseTo`), looking as `shape`; none: on no display streamed to this headset; `shape` 0: hidden. |
| 50 | `Audio` | `seq:u32, at:u64, pcm:bytes*` | A slice of PC sound, its number and its first sample's (see [Sound](#sound)). Lane 1. |
| 51 | `Sound` | `to_headset:bool, mic:MicDevice` | Part. Whether the PC's sound plays in the headset, and the PC's end of the headset microphone. |
| 52 | `SoundFrom` | `display:opt<DisplayId>` | Part, while `Prefs.sound_from_screen` is on. The display whose window plays the sound; none: not known. |
| 53 | `VolumeAsk` | `level:u8, muted:bool, seen:u32, ask:u32` | The PC's slider moved: take this level (see [Volume](#volume)). |
| 54 | `UpWanted` | `kind:UpKind, on:bool` | Part, one per kind. A program on the PC records from the headset's microphone now: the headset streams it while its own switch is on. |
| 70 | `Notice` | `text:str(8192)` | A desktop notification of the PC, while `Prefs.notifications` is on and the headset has the private right. |

### Headset → host

| Tag | Name | Payload | Meaning |
|---:|---|---|---|
| 101 | `Hello` | `version:u32, min:u32, app:str*` | Frozen. The first message of every connection. |
| 102 | `Open` | `parts:list<part>(max 65535)` | Start the session, with every part of the headset's state (`HeadsetCaps` always). |
| 103 | `Ping` | `seq:u32` | As the host's. |
| 104 | `Pong` | `seq:u32` | The answer to the host's `Ping`. |
| 105 | `Goodbye` | `reason:u8` | The headset ends the session on purpose. |
| 106 | `Request` | `req:u32, kind:u8, fields` | A change of the host's state (see [Requests](#requests)). |
| 107 | `Reply` | `req:u32, outcome:Outcome` | The answer to the host's `Command` `req`, after the parts it changed. |
| 108 | `PairBegin` | `headset_shows:bool, name:str(64)` | Start pairing; `headset_shows`: the headset displays the code and the PC asks for it, otherwise the other way round. |
| 109 | `PairMsg` | `msg:bytes[33]` | The headset's SPAKE2 message. |
| 110 | `PairConfirm` | `tag:bytes[32]` | Proof that the headset derived the same pairing key. |
| 111 | `HeadsetCaps` | `features:list<u16>(max 65535), decoders:list<Decoder>(max 64), streams_max:u8, layers_max:u8, model:str(32)` | Part, in `Open` only. What the headset can do: features, a decoder for each codec with the widest and the tallest picture, streams it decodes at once, compositor layers it shows at once, its model. |
| 112 | `Prefs` | `notifications:bool, sound_from_screen:bool, focus_mode:bool, gaze_mouse_ms:opt<u16>, no_limits:bool` | Part. The headset's settings the PC acts on: pass notifications, say where the sound comes from, fewer frames for displays out of focus, the mouse follows the gaze after resting this long, "No limits". |
| 113 | `Presence` | `worn:bool` | Part. Whether the headset is worn; streaming pauses while it is not. |
| 114 | `Battery` | `percent:u8, charging:bool` | Part. For the PC's tray. |
| 115 | `Asleep` | | Right after `Presence{worn: false}`: the headset went to sleep, or the system put the app away, so it does not come back by itself soon; the next `Presence{worn: true}` undoes it. Not a part. |
| 120 | `RequestKeyframe` | `id:DisplayId, generation:u32` | The decoder lost frames of this generation: a keyframe, please. |
| 121 | `FrameShown` | `id:DisplayId, generation:u32, seq:u32` | The decoder handed frame `seq` of this generation to the compositor. |
| 122 | `DecoderPixels` | `budgets:list<PixelBudget>(max 64)` | Part, in `Open` only (from 0.2.0 B6; an older host skips it and goes by the decoders' sides alone). How many pixels a picture may have for each decoder to decode 60 of them a second: a decoder's limit is pixels per frame and per second, not a box. The host sends a picture of `w`x`h` in a codec only when `w <= max_w`, `h <= max_h` and, where the codec has a budget, `w * h <= max_pixels`. |
| 140 | `Gaze` | `display:opt<DisplayId>, u:u16, v:u16` | The display the user looks at, and where on it (0 to 65535 from the top left); none (with `u` and `v` 0): none of this host's displays. The headset sends it only to a host that listed feature 41, only when the display looked at has changed and rested a moment (not for a move across one display), and at most four times a second (see [Gaze](#gaze)). The current host gives the display looked at more frames. |
| 141 | `MouseTo` | `id:DisplayId, u:u16, v:u16` | Put the mouse on display `id`, at `u`, `v` across its picture (0 to 65535). |
| 142 | `MouseButton` | `id:DisplayId, u:u16, v:u16, button:Button, down:bool` | Mouse button `button` down or up, the mouse at `u`, `v` across display `id` first. Only to a host with feature 42 (see [Input from the headset](#input-from-the-headset)). |
| 143 | `MouseScroll` | `id:DisplayId, dx:i32, dy:i32` | The wheel turned over display `id`, where the mouse is, in 1/120 of a notch: `dy` above 0 scrolls down, `dx` above 0 right. Only to a host with feature 42. |
| 144 | `Touch` | `id:DisplayId, slot:u8, u:u16, v:u16, phase:TouchPhase` | Finger `slot` (from 0, one number for each finger touching at once) at `u`, `v` across display `id`. Only to a host with feature 42. |
| 150 | `Volume` | `level:u8, muted:bool, seq:u32, ask:u32` | Part. The headset's volume (see [Volume](#volume)). |
| 151 | `UpState` | `kind:UpKind, switch:bool, permission:u8` | Part, one per kind. The headset's switch for its microphone, and whether the system lets it record: `0` not known, `1` yes, `2` no, `3` the system is asking the user now. |
| 152 | `UpStart` | `up:u8, kind:UpKind, format:UpFormat` | Up stream `up` starts. Lane 1. |
| 153 | `Up` | `up:u8, seq:u32, at:u64, data:bytes*` | A piece of up stream `up`, its number and its first frame's (see [Up streams](#up-streams-the-microphone)). Lane 1. |
| 154 | `UpEnd` | `up:u8` | Up stream `up` ended. Lane 1. |
| 160 | `Arrange` | `seq:u32, rows:list<Row>(max 32)` | Where the user wants the displays on the PC's desktop, from how they stand around the user (see [Layout](#7-layout)). |
| 161 | `Profiles` | `list:list<ProfileName>(max 255), active:opt<u8>` | Part (from 0.2.0 step 7.10; an older host skips it). The profiles saved in the headset, in the order its menu lists them, each `ProfileName` a `name:str(64)`, empty for one the menu calls by its number ("Profile 2"); `active`: the one in use (switched to or saved last, until something is changed by hand), by its place in `list`. Commands name a profile by its name or by its number from 1 in this order. |
| 162 | `Scene` | `seq:u32, ask:u32, mode:u8, curve:u8, flags:u8, radius:u32, tilt:i32, near:u32, far:u32, width_min:u32, width_max:u32, spots:list<sized Spot>(max 32), pcs:list<sized ScenePc>(max 16), others:list<OtherSpot>(max 128)` | Part, from a headset with feature 80 (an older host skips it). How the monitors stand around the user and the arrangement's settings, for the PC's editor (see [The arrangement from the PC](#the-arrangement-from-the-pc)). |

### Types

| Type | Bytes | Notes |
|---|---|---|
| `DisplayId` | `u32` | A display of the PC. A host MUST NOT give a display a number another display had, in this run or a later one; the current host counts from a counter that never goes back, kept in its `screens.txt`. |
| `Gen` (`generation`) | `u32` | A host MUST give every `StreamStart` a new one within a run of its app; the current host counts one counter for every stream, from 1. |
| `ErrorCode` | `u16` | See [Error codes](#error-codes). |
| `Mode` | `w:u32, h:u32, scale:u16` | Pixels, and the scale in percent (100: one pixel of the picture is one of the desktop; 150: "larger text"). |
| `DeskRect` | `x:i32, y:i32, w:u32, h:u32` | Where a display is on the PC's desktop, in logical pixels. |
| `Display` | `id:DisplayId, kind:DisplayKind, name:str(64), mode:Mode, desk:opt<DeskRect>, state:DisplayState` | `desk` none: nowhere on the desktop now. |
| `DisplayKind` | `0 Virtual`, `1 Window{title:str(128)}`, `2 Physical{builtin:bool, connector:str(32), shown:bool}` | A virtual monitor; a small output for one window, shown as a panel (the title empty without the private right); a display of the PC itself (`builtin`: the laptop's own panel), streamed while `shown`. |
| `DisplayState` | `0 Starting`, `1 Running`, `2 Failed{error:ErrorCode, detail:str(512)}`, `3 Absent`, `4 Paused{error:ErrorCode}` | `Failed`: it could not start, keeps its place and is tried again. `Absent`: a display of the PC known but not connected now (the lid closed, the cable out); it keeps its number and place. `Paused`: there, its stream kept, but no pictures for a while (the PC's lock screen: `LOCKED`; a UAC prompt on a secure desktop: `SECURE_DESKTOP`; else `OTHER`); it comes back to `Running` by itself, with no new `StreamStart`. The current headset shows a line on the monitor saying so (and why), its last picture kept. On GNOME, whose lock screen closes the monitors, they are `Paused{LOCKED}` too and are made again where they were once it is unlocked. |
| `Wanted` | `bitrate:u16, codec:opt<Codec>, software:bool, sharp:bool` | Mbit/s for each monitor; the codec chosen (none: one this headset does not decode); on the CPU; the slower preset for clearer small text. |
| `Codec` | `0 H264`, `1 H265`, `2 Av1` | |
| `Button` | `0 Left`, `1 Right`, `2 Middle`, `3 Back`, `4 Forward` | A mouse button. |
| `TouchPhase` | `0 Down`, `1 Move`, `2 Up`, `3 Cancel` | `Up`: the finger lifted, and what it did counts; `Cancel`: gone without counting (the hand lost, the finger through the display). |
| `MicDevice` | `0 Off`, `1 Ready`, `2 Failed{error:ErrorCode, detail:str(512)}` | The virtual microphone programs on the PC record from. |
| `UpKind` | `0 Mic` | 1 and 2 reserved. |
| `UpFormat` | `0 Pcm16{rate:u32, channels:u8}` | The microphone: 48000 Hz, 1 or 2 channels. 1 and 2 reserved. |
| `Decoder` | `codec:u8, max_w:u32, max_h:u32` | The codec as `Codec`'s number, kept raw so a codec the host does not know simply does not match; the widest and the tallest picture. |
| `PixelBudget` | `codec:u8, max_pixels:u32` | The codec as in `Decoder`; the most pixels of a picture its decoder takes at 60 frames a second. |
| `Row` | `entries:list<Placed>(max 32)` | |
| `Spot` | `id:DisplayId, yaw:i32, pitch:i32, distance:u32, width:u32, height:u32, turn:i32, lean:i32, bend:u32, flags:u8` | Where a monitor stands, in `Scene` (see [The arrangement from the PC](#the-arrangement-from-the-pc)); always `sized`, so it may gain fields. |
| `ScenePc` | `pc:u8, name:str(64)` | Another PC with a session to the same headset: the headset's number for it (not 0) and its name; always `sized`. |
| `OtherSpot` | `pc:u8, spot:sized Spot` | A monitor of another PC, the PC by its `ScenePc.pc`. |
| `Angles` | `yaw:i32, pitch:i32` | Where to put a monitor's centre, as `Spot` says it. |
| `Placed` | `id:DisplayId, center:opt<i32>, middle:opt<i32>` | See [Layout](#7-layout). |
| `Primary` | `0 Index{index:u8}`, `1 Display{id:DisplayId}` | The monitor made for `modes[index]`, or a display of the PC itself. |
| `Outcome` | `0 Done`, `1 Added{id:DisplayId}`, `2 Ids{ids:list<DisplayId>(max 32)}`, `3 Saved{path:str(4096)}`, `4 Pointer{id:DisplayId, u:u16, v:u16}`, `5 Failed{error:ErrorCode, detail:str(512)}` | |
| `part` | `tag:u8, body:list<u8>(max 65535)` | See [State](#state). |

### Displays

`Displays` lists every display there is: first in the order of the rows the headset
arranged (top to bottom, left to right), then those the rows leave out (window panels,
displays of the PC that are hidden or absent). It is the one source of which displays
exist. Within a session, a headset MUST take a display away only when it leaves this
list. A headset SHOULD keep a display's place across a reconnect or a `Snapshot` that
does not list it (numbers are not reused, so an old place is in nobody's way). A
display of the PC that is not connected stays as `Absent`; the current host keeps the
8 of those seen most recently (implementation-defined), and an older one leaves the
list for good. `Displays` MUST NOT hold more than 32: should there be more, a host
SHOULD leave out absent displays of the PC first.

The current host (implementation-defined) keeps the number of a display of the PC by
its EDID (make and model as the desktop says them), else by its connector: another screen in the same connector gets a new number
and a new place. One known by its connector that says its EDID later keeps its number,
and is known by the EDID from then on. Its `name` is what people call it: its maker and
model as it says them (`DELL U2720Q`, from step 7.9; the model alone when it starts
with the maker), else its connector, which `Physical.connector` always holds. A
headset shows the laptop's own panel (`builtin`) by its own words for it.

### Requests

| `kind` | Request | Fields | Success | Right | Typical failures |
|---:|---|---|---|---|---|
| 1 | `AddDisplay` | `mode:Mode` | `Added` | changes | `LIMIT`, `BAD_SIZE` |
| 2 | `RemoveDisplay` | `id:DisplayId` | `Done` | changes | `UNKNOWN_DISPLAY`, `LAST_DISPLAY` |
| 3 | `SetDisplays` | `modes:list<Mode>(max 32), primary:opt<Primary>, shown_physical:list<DisplayId>(max 32)` | `Ids`, in the order of `modes` | changes | `LIMIT`, `BAD_SIZE`, `UNKNOWN_DISPLAY` |
| 4 | `SetPrimary` | `id:DisplayId` | `Done` | changes | `UNKNOWN_DISPLAY` |
| 5 | `ShowPhysical` | `id:DisplayId, shown:bool` | `Done` | changes | `UNKNOWN_DISPLAY`, `LIMIT`, `CAPTURE` |
| 6 | `SetScale` | `id:DisplayId, scale:u16` | `Done`: a host with feature 22 gives the scale in place (the monitor stays `Running`, its stream and windows as they are); an older one makes the monitor anew at `scale` under the same number (`Starting` in the list that comes with the reply, then `Running`). The monitor leaves "Auto". | changes | `BAD_SIZE` (a scale not in `Limits.scales`, or one the desktop does not give that size), `UNKNOWN_DISPLAY` |
| 7 | `AutoScale` | `id:DisplayId, scale:u16` | `Done`: the main headset's choice for a monitor in "Auto", given in place; for one not in Auto nothing changes | changes, main headset | `BAD_SIZE`, `BAD_ARGUMENT` (a display of the PC or a window panel), `UNKNOWN_DISPLAY`, `NOT_ALLOWED` |
| 8 | `SetScaleAuto` | `id:DisplayId, on:bool` | `Done` ("Auto" on or off; `ScaleAuto` comes with the reply) | changes | `BAD_ARGUMENT` (a display of the PC or a window panel), `UNKNOWN_DISPLAY` |
| 9 | `SetEncoding` | `bitrate:opt<u16>, codec:opt<Codec>, software:opt<bool>, sharp:opt<bool>` (none: as it is) | `Done` (what came of it is in `Encoding`: a codec another headset with a session does not decode stays chosen, in `wanted`, while the host encodes H.264, in `using`, until every headset decodes it) | changes | `ENCODER`, `BAD_ARGUMENT`, `BAD_SIZE` (a display streaming now would be larger than the headset decodes in the new codec: nothing changes) |
| 10 | `Screenshot` | `id:DisplayId` | `Saved` | private | `CAPTURE` |
| 20 | `FindMouse` | | `Pointer` | none | `NOT_ON_DISPLAYS` |
| 40 | `SetSound` | `to_headset:bool` | `Done` | changes | `SOUND` |
| 80 | `DetachWindow` | | `Added` | changes, private | `NO_WINDOW`, `LIMIT` |
| 81 | `WindowHere` | `id:DisplayId` | `Done` | input | `NO_WINDOW`, `UNKNOWN_DISPLAY` |

`SetDisplays` sets the monitors of a profile, left to right: monitors of a size that
is there already are kept with their windows; `shown_physical` are the displays of the
PC to show, the others are hidden. `SetScale` is from 0.2.0 step 7.10: a host before it
answers it `UNSUPPORTED`, as any kind it does not know; a headset MUST NOT send it to a
host that does not name capability 21 (monitors with a scale). `AutoScale` and
`SetScaleAuto` are from 0.2.0 too, and a headset MUST NOT send them to a host that does
not name capability 22; an older host answers them `UNSUPPORTED`.

In the current headset (implementation-defined), a display of the host seen for the first time is shown in the headset, while the
person wants the host's displays there, fewer than the host's `physical_max`
without "No limits" are shown, and a headset connected then decodes one more stream:
at first every display of the host shows, standing to the others as on its desktop
(`Display.desk`; side by side where they cover each other, as a cloned desktop's do),
and the person hides those not needed.

### Scale in place and Auto

A host that names feature 22 MUST change a virtual monitor's scale in place: its
output, its stream (no new generation) and its windows stay, and the desktop lays the
outputs out again for the new size in the same step. It MUST keep for each virtual
monitor whether it is in "Auto", and say so in `ScaleAuto`. In the current host, a
monitor made from then on is in Auto until a scale is chosen by hand (`SetScale`, the
PC's window or the desktop's own display settings); monitors kept from a version
before are not. The headset turns Auto on or off with `SetScaleAuto`.

For a monitor in Auto, the main headset chooses (implementation-defined; the current
headset): `k`, headset pixels per logical pixel of the desktop, is the headset pixels a
pixel of the stream takes where the monitor is shown, times the scale. It asks with
`AutoScale` for the smallest of `Limits.scales` (100 % and above) at which `k` is at
least 0.85; where none is, the largest. Monitors glued edge to edge in the headset get
one scale, the smallest at which `k` is enough on each of those in Auto, so a window
keeps its size across the seam; one not in Auto keeps its own, has no say, and joins
those glued to it. It asks only after the arrangement held for 0.8 s with nothing in a
hand, goes up only once `k` fell below 0.82 and down only where `k` stays at 0.88 or
more (on one of a glued row; a row with more than one scale always goes to one), asks a
monitor at most every 3 s and not while a request for it may still be answered (5 s:
one it does not have by then was not given), and does not ask again a scale the host
did not give while the monitor keeps its size: the others of its row then take the one
it keeps, or where they cannot another one that all can have.
A headset whose pixels per degree it does not know asks nothing; a guest asks nothing.
A monitor it adds in Auto it asks for at the scale its place wants already, with the row
it will be glued to (`AddDisplay`'s `mode.scale`), so it needs no second change; one
added at a scale chosen by hand it takes out of Auto (`SetScaleAuto`) once made. A
profile keeps which of its monitors were in Auto: switched to, the headset turns Auto on
for those and gives the others the profile's scale.

A host SHOULD give a scale its desktop does not take for that size as the nearest it
takes among `Limits.scales`, the larger of two as near, as the current host does
(Hyprland takes only scales that make whole logical pixels: 2560x1440 at 150 % is not
one). A scale the desktop refuses leaves the monitor at the one it has, which
`Displays` MUST show, and the layout goes on without it.

### Commands

| `kind` | Command | Fields | What the headset does |
|---:|---|---|---|
| 1 | `FocusMode` | `on:bool` | "Focus" (changes `Prefs`). |
| 2 | `NoLimits` | `on:bool` | "No limits" (changes `Prefs`). |
| 20 | `ShowMouse` | | Shows where the mouse is. |
| 50 | `Recenter` | | Brings everything in front of the user. |
| 51 | `Profile` | `name:str(64)` | Switches to a profile: `name` is a number only, its number from 1 as the headset's `Profiles` lists them; else the name it was given, exactly; else the number after the word the headset's menu calls a profile by ("Profile 2") in a language it has (`NO_SUCH_PROFILE`); answers once it is in place. |
| 52 | `RenameProfile` | `profile:str(64), name:str(64)` | Gives profile `profile` (named as for `Profile`) the name `name`, on one line, without spaces around it or characters that turn text around; an empty one gives it back its number (`NO_SUCH_PROFILE`; `BAD_ARGUMENT` for a number only, which names a profile by its place; `NOT_ALLOWED` from a host the headset's menu does not act on). The headset's `Profiles` part shows it before the answer. From 0.2.0 step 7.10; an older headset answers `UNSUPPORTED`. |
| 53 | `Cinema` | `on:bool` | Cinema mode. |
| 54 | `Preset` | `preset:u8` | A preset arrangement: `0` around the user, `1` a wall, `2` lying down (`BAD_ARGUMENT` for one it does not know). |
| 55 | `LineUp` | | "Line up". |
| 56 | `Follow` | `on:bool` | Follow the head. |
| 57 | `ResetArrangement` | | The monitors as the chosen preset places them, in front of the user, at their standard size (cinema makes its view anew); answered after they moved. |
| 58 | `Lock` | `on:bool` | "Locked" on or off: the monitors stay where they are, and no hand or controller moves a monitor (the menu and the keyboard window still move; a monitor in a hand is let go); a layout, "Line up", "Reset" and the PC's commands still move them. Off until turned on, kept by the headset. From 0.2.0 step 8.5; an older headset answers `UNSUPPORTED`. |
| 59 | `Place` | `pc:u8, id:DisplayId, seen:u32, at:opt<Angles>, distance:opt<u32>, width:opt<u32>, preview:bool` | Puts a monitor where the PC's editor asks (see [The arrangement from the PC](#the-arrangement-from-the-pc)). Only to a headset with feature 80. |
| 60 | `Curve` | `curve:u8` | The curve of the monitors: `0` flat, `1` gentle, `2` strong (`BAD_ARGUMENT` for another; `UNSUPPORTED` from a headset that shows no curved monitors). Only to a headset with feature 80. |
| 61 | `Radius` | `radius:u32` | The distance of the whole arrangement, mm, within the `Scene`'s `near` and `far` (else, and for 0, `BAD_ARGUMENT`; `BUSY` while a monitor is in a hand or cinema mode is on): everything grows or shrinks about the eye and looks the same; the headset keeps every monitor within its limits, cutting the change short where it must, and answers `Done` once its `Scene` shows what came of it. Only to a headset with feature 80. |

A headset with feature 80 MUST send its `Scene` before the reply to any command that
changed the arrangement (`Recenter` does not change it: it moves the arrangement's
frame, not the monitors in it).

A headset MUST NOT let any command set its microphone switch: it is the user's, changed
only in the headset (`the_pc_cannot_turn_the_microphone_on`).

### Error codes

A reader MUST read a code it does not know as `OTHER`, so a new code needs no new
protocol version. The current headset shows its own text for a code it knows, in its language, with the
`detail` (technical, in the PC's language) under it; for `OTHER`, only the detail.

| Code | Name | Meaning |
|---:|---|---|
| 0 | `OTHER` | Something else: only the detail says what. |
| 1 | `UNSUPPORTED` | A request or command this side does not know or cannot do. |
| 2 | `NOT_ALLOWED` | This headset has no right to it. |
| 3 | `BAD_ARGUMENT` | An argument out of range. |
| 4 | `DESKTOP` | The desktop did not do it (an output not made, KScreen stuck). |
| 100 | `UNKNOWN_DISPLAY` | No such display (any more). |
| 101 | `LIMIT` | As many as the host allows. |
| 102 | `BAD_SIZE` | A size or scale the host does not make, or a picture larger than the headset decodes. |
| 103 | `LAST_DISPLAY` | The last monitor cannot be removed. |
| 104 | `ENCODER` | The encoder could not start. |
| 105 | `CAPTURE` | The picture of a display could not be taken. |
| 106 | `LOCKED` | The PC's screen is locked. |
| 107 | `SECURE_DESKTOP` | The PC shows a prompt on a secure desktop (a UAC prompt), which is not streamed. |
| 200 | `NOT_ON_DISPLAYS` | The mouse is on none of the displays. |
| 300 | `SOUND` | Sound could not be routed. |
| 400 | `NO_SUCH_PROFILE` | No profile saved in that slot. |
| 401 | `BUSY` | Not now: the monitor is in a hand (or in a group a hand holds, or being resized with two hands), or cinema mode is on. |
| 402 | `STALE` | The monitor was moved in the headset after the `Scene` the PC went by. |
| 500 | `NO_WINDOW` | No active window on the PC. |

## 6. Streams, sound and microphone

### Streams and generations

Every display in `Displays` that is `Running` streams its picture: a virtual monitor,
a window panel, or a display of the PC itself while it is shown. A stream is named by
its display's id and a **generation**: the host counts generations from 1 over a run
of its app, a new one at every `StreamStart`. A frame, its acknowledgement and a
request for a keyframe carry the generation, so nothing of an earlier start of a
stream is taken for the new one. The host MUST ignore `RequestKeyframe` and
`FrameShown` of a generation that is not the current one; the headset MUST ignore
`Frame` and `StreamEnd` of a generation it did not see start.

The host MUST send `StreamStart` before the first `Frame` of a stream on this
connection, and again (a new generation) when the encoded size or the codec changes,
and for every stream at the start of each session. A client that gets `StreamStart`
for a display it streams already MUST replace that stream (new decoder, new size). The
host MUST send `StreamStart`, `StreamEnd` and the frames of a stream in one lane, so
they never overtake a frame of the old configuration on its way, and SHOULD give each
stream a lane of its own (the current host picks a free one from `2` to `31`). It MUST
NOT send a frame of a generation after that generation's `StreamEnd` or a later
`StreamStart` of the display: the current host discards the frames still waiting when
it queues either.

The first `Frame` the host sends of a generation MUST be a keyframe, and `seq` counts
its frames from 0. A keyframe that a newer one replaced on the host is not sent (see
[When frames are late](#when-frames-are-late)), so the first frame to arrive may have a
higher `seq`; numbers MUST only go up within a generation.

**Lanes are not ordered with each other** (see [Layers](#layers)). `Displays` goes in
the control lane, a stream in its own, so a `StreamStart` may come before the
`Displays` that lists its display. A client MUST accept it: it MAY set up the decoder
and show nothing until `Displays` lists it. The current host holds a `StreamStart`
back (and drops the frames before it) until the `Displays` it sent this session lists
the display, so over TCP the list comes first (implementation-defined); a client MUST
NOT rely on it.

**No stream larger than the headset decodes.** The host MUST NOT send a `StreamStart`
larger than the headset's decoder for its codec (`HeadsetCaps.decoders`; H.264, which
every headset decodes, at any size when the headset names no decoder for it). In the
current host, a display whose picture would be larger (a display of the PC, a monitor
kept from a session in H.265 when the PC now encodes H.264) stands in `Displays` as
`Failed{BAD_SIZE}` with its size in the detail, sends nothing, and is tried again with
the next headset or codec; a window panel that large is closed, with a
`Problem{BAD_SIZE}`. With several headsets this is each headset's own: a display
another headset decodes keeps streaming to that one and stands `Failed{BAD_SIZE}`
only in the `Displays` of the headset that does not; the host MUST encode in a codec
every headset with a session decodes (H.264 when one does not decode the one chosen).
A client that still gets a stream it cannot decode (from an older host) SHOULD show
nothing of that display and go on with the others.

A host MUST NOT stream more than `Limits.streams_max` displays to a headset at once
(30 at most: a lane each), nor more than the headset's `HeadsetCaps.streams_max`, and
MUST fail a request that would make more displays stream (a monitor, a window panel, a
display of the PC shown) with `LIMIT`. Displays that stream beyond what a headset takes
(more made by another headset, or kept from one that takes more) MUST NOT stream to
it; they stand `Failed{LIMIT}` in that headset's `Displays`, in the order of the list,
with no `StreamStart` for it, and stream to it once fewer are ahead of them. A display
whose stream cannot start (its output or encoder fails) stands in `Displays` as
`Failed`, without a `StreamStart`, keeps its place and is tried again; a display
removed leaves `Displays`, and its `StreamEnd` and the `Displays` without it may come
in either order. A client MUST end a stream only on its `StreamEnd` (or the session's
end), never because a `Displays` left its display out: that list may be older than a
`StreamStart` of the same display that came back.

### Frames

- `data` MUST be exactly one access unit as an **Annex B** byte stream (start codes,
  no length prefixes).
- Keyframes MUST carry the parameter sets in-band: SPS and PPS for H.264, VPS, SPS and
  PPS for H.265, in front of the IDR picture.
- `flags` (the byte after `seq`): bit 0 set for frames that can be decoded on their
  own, keyframes. A reader MUST ignore the other bits; a writer of this version MUST
  set none of them (so a frame's bytes are those of the `keyframe:bool` the field was
  before). A bit that changes how a frame is decoded MUST go only to a headset that
  names the capability for it.
- A host MUST NOT send B-frames: decode order is display order.
- A host MUST send frames that are SDR, BT.709, limited range, 8 bit. A stream's header
  MAY omit its colour description; a reader then decodes it as BT.709 limited range.
- Rows MUST go top first unless every headset with a session names capability 21,
  which says its compositor shows
  a stream's rows bottom first (an Android surface without a way to turn a layer
  over, which the current headset finds out from the compositor, not from its model), so
  the host sends the picture upside down, the bottom row first, and it shows the right
  way up there. The picture is a decoded one like any other: the headset does nothing
  else to it, and where the user points at it is the same. One picture goes to every
  headset with a session, so the host MUST turn it over only when all of them name 21;
  when that changes (a headset that does not name it joins or leaves), the current host
  starts the encoders again and the streams begin with a new `StreamStart`. The host turns the picture over
  in its colour conversion (implementation-defined): where an encoder's converter
  cannot do it (a VA-API card whose converter does not keep the direction), that
  encoder is not used for such a headset and the host takes the next way to encode.
- `pts_us` is the presentation timestamp in microseconds from the host's capture clock
  (0 if the encoder gave none). Its starting point is implementation-defined; a reader
  MAY use it to order frames and for latency figures, and MUST NOT take it as
  wall-clock time.
- Keyframes come mostly on request (at session start, after loss, after
  `RequestKeyframe`); otherwise the encoders put at most 600 frames between two
  keyframes (implementation-defined).

### Feedback from the headset

- **`FrameShown{id, generation, seq}`**: a headset MAY send it for a frame it handed to
  the compositor; the current client sends it for a decoded frame at most every 100 ms
  per stream. The host treats every earlier frame of that generation as done too, and
  the current host uses the acknowledgements only for its latency figures in the log.
  They are not flow control: a host MUST NOT wait for them.
- **`RequestKeyframe{id, generation}`**: a client SHOULD send it when it has had to
  drop frames (its queue for that decoder, 32 frames in the current client, was full)
  or its decoder is waiting for a keyframe, and then drop non-key frames of that
  stream until a keyframe arrives. A host MAY take only some requests: the current
  host takes at most one every 300 ms per display, from all sessions together, so a
  client SHOULD ask again while frames come and no keyframe (the current client asks
  at most every 300 ms per stream). For a request it takes, the host asks its encoder
  for a keyframe.

### When frames are late

A host SHOULD keep late video from holding up control messages and sound. How is
implementation-defined: the current host (`crates/prostir/src/outbox.rs`) picks every
packet it sends in strict priority:

1. control messages (everything except `Audio`, `Frame`, `StreamStart`, `StreamEnd`
   and `CursorAt`), in order, in lane `0`; never dropped, but over 4 MiB of them
   waiting means the headset reads nothing, and the session ends;
2. `CursorAt`, once no control message waits, in lane `0` in one packet: only the
   newest waits, a newer one takes its place (so after a slow moment the pointer jumps
   to where it is, never replaying where it was), and a `CursorShape` queued before it
   always arrives first;
3. sound (`Audio`), in lane `1`, at most 8 slices waiting; the oldest is dropped when a
   newer one arrives;
4. video, each stream in a lane of its own, the streams taking turns a packet each.

A message it started is always finished; one of a higher class goes between its
packets. So sound waits behind at most one packet (16 KiB) of a big keyframe, and one
stream's keyframe does not hold up the others.

A non-key video frame that has waited more than 120 ms is not sent. The host then
drops every later frame of that stream until the next keyframe (a decoder cannot use
them without the lost one) and asks its encoder for a keyframe, at most every 300 ms.
Keyframes are never dropped for being late, and a keyframe queued drops the frames of
its stream still waiting before it (it replaces them). If more than 16 MiB of video is
waiting, new non-key frames are refused the same way. Other streams are not affected.

The host also paces the connection (`SO_MAX_PACING_RATE`, `crates/prostir/src/pacing.rs`), so
a keyframe does not land in the Wi-Fi access point's queue all at once with sound
stuck behind it, where nothing can overtake it any more. TCP hides lost packets behind
retransmissions, so the sign of a full link is that queue: the round trip (TCP's, and
the pings') rising clearly over its lowest of the last 10 s (by 10 ms, or half the
lowest if that is more) while the pace held the host back. The host is not paced until
that happens; then it paces 15 % under what the network delivered just then, and holds
that. Every 3 s it tries a pace a tenth higher; once the network delivered that for
200 ms with the round trip low, it holds the new pace and tries the next tenth, and a
rise brings back the pace that was fine. Whatever the link seems to carry, it never
paces under a fifth more than what was queued for the headset over the last 2 s (and
never under 20 Mbit/s): a link slower than the video is for the bitrate to adapt to,
not for pacing to starve. Nothing is paced over USB. It keeps little unsent data in the
kernel (`TCP_NOTSENT_LOWAT` 32 KiB) for the same reason.

These values are implementation-defined; the rule a host MUST keep, and a client can
rely on, is that **after a gap in a stream, the next frame it gets for that stream on
this connection is a keyframe**.

### The mouse pointer

A host that can tell the mouse pointer apart from the pictures (its desktop says how
it looks and where it is) names feature 43. The picture of a display is one for every
headset, so the host MUST leave the pointer out of it only while **every** headset
with a session names feature 41; otherwise the pointer is drawn into the pictures as in
every older build, and the host MUST NOT send `CursorShape` or `CursorAt` to anyone. A
headset without 41 coming in the middle of a session brings the pointer back into the
pictures: the host MUST send the others `CursorAt` with `display` none and `shape` 0
first. With desktops that choose this when a stream is made, the current host starts
the streams over (a new generation) to switch.

While the pointer is apart, the host sends:

- `CursorShape` for a look the headset does not have: the host MUST send it before the
  first `CursorAt` naming it, and again once the headset may have let it go. A headset
  MUST keep the 64 looks that came last for each host (the one that came first goes,
  whatever was used; `CURSOR_SHAPES`), and the host MUST count the same, so the
  headset can trust that a look named in `CursorAt` came. A headset MUST draw a look
  named but not known as nothing, not take it as an error. The same picture SHOULD
  keep its number for the session (current host: a hash of it), so an animated
  pointer sends its pictures once, then only numbers.
- `CursorAt` when the pointer moves, changes its look, hides or shows (the host SHOULD
  NOT send it more often than the display's frames, 60 to 120 times a second): `u`, `v` across the
  display's picture as streamed, the point of the look's `hot_x`, `hot_y` there.
  `display` none when it is on no display streamed to this headset (a display of
  the PC not shown, another output, a window panel: a panel's frames keep the
  pointer); `shape` 0 when the PC hides it (a video full screen, a game, touch).
  Right after `Snapshot` (or once the pointer goes apart) the host MUST send the look
  and place it has now. A host SHOULD send nothing of the pointer to a headset not
  worn, and MUST send it the place it has now once it is worn again.
- A look MUST be in the pixels of the picture as streamed: over a picture the host
  scales down to stream, a look scaled down with it (a look of its own, with its own
  number).

A reader MUST end the session on a `CursorShape` that breaks its row in the
[reference](#5-message-reference) (`check_cursor_shape`).

Which desktops tell the pointer apart is the host's (implementation-defined; the
current host: KDE Plasma, and Sway 1.11+ and other wlroots compositors that offer
ext-image-copy-capture cursor sessions. On Hyprland the pointer stays in the pictures for now: its
pointer sessions do not yet give clear pictures of it, so the host does not name
feature 43 there).

The headset draws the look over the display at that point, the size it has in the
picture (`w` pixels of the picture's width), and hides it with the display. It MAY
draw the pointer where its own `MouseTo` sent it until `CursorAt` catches up
(implementation-defined; the current client: 200 ms after its last `MouseTo`).

### Input from the headset

A host that can make input on its desktop names feature 40 (`MouseTo` moves the mouse)
and, to a headset with the input right, feature 42: then the headset MAY send mouse
buttons (`MouseButton`), the wheel (`MouseScroll`) and fingers on a display (`Touch`),
and MUST send them in the same lane as `MouseTo` and in the order they happen. Points
are pixels of the display's picture as in `MouseTo` and `CursorAt`. `MouseTo` needs the
input right too: a host names feature 40 to every headset, so one without the right
MAY send it; the host MUST drop it, and the current host takes it as asking for the
right (see [Rights](#rights)). A headset
whose `Access` lacks the input right says so to its user where a press on a monitor of
that host goes nowhere, and where it is given (implementation-defined).

- **Buttons.** A host MUST take `MouseButton` as moving the mouse to its point, then
  pressing or letting go. A press of a button already down, or a release of one not
  down, MUST change nothing.
- **The wheel** turns where the mouse is, in 1/120 of a notch, so a smooth scroll
  sends parts of one. A desktop without finer steps takes whole notches and keeps
  what is left for the next (implementation-defined).
- **Fingers.** A headset MUST send each finger as `Down`, any number of `Move`, then
  `Up` or `Cancel`, by its `slot`; a slot is free again after `Up` or `Cancel`. Where the desktop has touch,
  the host makes touches of them, and the programs on the PC tap, scroll and hold by
  themselves; as on a touch screen, the pointer then hides (`CursorAt` with `shape`
  0) from a finger down until the mouse moves again. Where it has none, the host
  makes mouse actions of the first finger (implementation-defined; the current host:
  a tap is a left click, moving at once scrolls with the finger and goes on a little
  after it lifts, holding still for 0.6 s a right click, holding and then moving
  drags with the left button). Other fingers wait for gestures of their own (later).
- **Nothing stays pressed.** A host MUST let go of everything a headset holds
  (buttons, fingers) when its session ends and when it says it is not worn, and SHOULD
  when it says nothing at all for a while it holds something, but MUST NOT for less
  than 2 s (the current host: 2 s, `input::held::QUIET`). A headset holding a button
  or a finger MUST still send where it is (`MouseTo` or `Touch` `Move`) at least once
  a second (the current client: every 500 ms, `HELD_EVERY`).
- **Not worn, nothing pressed:** a host MUST drop input from a headset that says it is
  not worn.
- **The desktop asks first** where it does (implementation-defined; the current host
  on KDE Plasma, through the RemoteDesktop portal; on Hyprland it uses the desktop's virtual pointer and
  keyboard, and where there is none `/dev/uinput`, if it may be written, neither of
  which asks): once, the first time
  input is needed, and it keeps the answer. Until then input goes nowhere. Where the person says no, or later stops the
  desktop's remote control, the host sends the headsets with the input right a
  `Problem` with `NOT_ALLOWED` and does not ask again until it starts again; where the
  desktop's input does not open, a `Problem` with `DESKTOP` (each once, until input
  works again). Meanwhile a new session is not offered feature 42, nor feature 40
  after a no.

### Sound

PC sound (`Audio`, lane 1) is 48 kHz (`AUDIO_RATE`), 2 channels (`AUDIO_CHANNELS`),
interleaved signed 16-bit little-endian: each message MUST be a whole number of sample
frames, from 4 to 19200 bytes (100 ms), to be played in order. A reader MUST end the
session on a slice of another length, as on a message that does not parse
(`check_audio`). Slices are 10 ms in the current host (1920 bytes); a longer piece of
the PC's sound goes in several. A host MUST NOT send sound while `Sound.to_headset` is
off, and SHOULD NOT while the headset is not worn or the PC plays nothing: after 200 ms
of slices that are all zero the current host sends
no more until a slice is not silent, and that one goes at once, after two slices of
silence (20 ms) that fill the player's empty buffer, so the sound does not start with
a click.

Each slice says where it is:

- `seq`: its number, from 0 in the session; the host MUST count one more for each
  slice it made for this headset, also one its own queue dropped. A gap in `seq` is
  sound lost on the way. It wraps round modulo 2^32 (after 4294967295 comes 0): a
  reader MUST compare two numbers by their difference modulo 2^32, a number less than
  2^31 on being ahead.
- `at`: the number of its first sample (one for both channels) at 48 kHz, from 0 in
  the session. It MUST go on while the host sends nothing (the silence above): `seq` in a
  row with a jump in `at` is silence to play, not a fault. The slices that prime the
  player (two, or as many as were held back if fewer) carry the `at` of the silence
  they stand for, right before the sound.
- A receiver MUST NOT end the session for an `at` that goes back, or a `seq` again;
  it SHOULD take it as a new start of its buffer (the current client logs it).

The current client counts lost slices, silence and slices out of step for its log, and
its player plays them as before (the buffer that follows `at` comes later). Clients
from 0.1 on play a gap as silence already: the player waits for the next slice, and its
device plays nothing meanwhile.

### Up streams: the microphone

What goes from the headset to the PC as a stream (the microphone; other kinds later,
each with a capability) is an **up stream**: `UpStart{up, kind, format}`, then
`Up{up, seq, at, data}` pieces, then `UpEnd{up}`. A headset MUST send them all in one
lane (lane 1 in the current client) so that none overtakes another. `up` is the
headset's number for the stream: a headset SHOULD give each recording a new one (the
current client counts up, round after 255), and the host MUST take a new `UpStart` of
a kind as the one stream of that kind, so the `UpEnd` of a recording before it ends
nothing. The microphone MUST be `Pcm16` at 48000 Hz with 1 channel (`MIC_CHANNELS`) or
2, interleaved signed 16-bit little-endian, 10 ms in a piece in the current client. A
piece MUST be 2 to 19200 bytes of whole samples, and a reader MUST end the session on
another length (`check_up`); a headset MUST also send only whole frames of the stream's
channels (the current host drops a stream whose piece is not, and logs it). A reader
MUST end the session on an `UpStart` of another rate or another number of channels
(`UpFormat::check`). The current host feeds its end of the microphone in mono: 2
channels become their mean.

- `seq`: the piece's number, from 0 after its `UpStart`; the headset MUST count one
  more for each piece it made, also one its queue dropped. A gap is pieces lost on the
  way. It wraps round modulo 2^32, and is compared as `Audio.seq` is.
- `at`: the number of the piece's first frame at the stream's rate, from 0 after its
  `UpStart`; it MUST go on while nothing is sent (the current client, while it opens
  its microphone again after the system's sound changed).
- The current host counts the pieces lost and the time missing between pieces, and
  logs them when the stream ends; it puts nothing in their place, since its end of the
  microphone is a live sink where that time has passed already. A host MUST NOT end
  the session for an `at` back in time, or a `seq` again; the current host counts on
  from it and logs it.

- The headset MUST tell its switch and whether the system lets it record in
  `UpState` (a part, in `Open` and on every change). The current host makes its end of the microphone
  (a virtual input programs record from; its state in `Sound.mic`) while the switch of
  a headset with the microphone right is on, and shows in its tray when the system does
  not let the headset record. Of several headsets, at most one MUST be that
  microphone; the current host takes the main headset if it has the right, else the
  first connected with the right. The others MUST be told `Sound.mic` off and never
  `UpWanted{Mic, on: true}`, and what they stream MUST NOT reach the PC.
- While a program on the PC records from it, the host says `UpWanted{Mic, on: true}`.
  A headset MUST stream its microphone only while `UpWanted` is on and its own switch
  is on, and MUST end the stream with `UpEnd` once `UpWanted` is off or the switch
  goes off. The switch is the user's, in the headset: a headset MUST NOT let a
  message of the host change it (see [Commands](#commands)).
- `UpStart` needs the microphone right; the host MUST drop a stream without it.

The current client sends control messages first, then up streams and `FrameShown` in
lane 1; while the network is stuck it drops `Up` pieces and `FrameShown` beyond about
2.5 s waiting, never `UpStart` or `UpEnd`, and never a control message.

### Measuring the latency from the PC to the eye (test mode)

Not part of the protocol: nothing on the wire changes. A host started with
`prostir serve --time-code` (a hidden test switch) draws into every monitor's frames, as it captures them, the time
it captured each, as a code in the top left corner of the picture; a client in a
measuring mode reads it back from what it decoded and compares it with the time it
shows the picture, both on the PC's clock. `prostir_proto::timecode` draws and reads
it, so both sides agree; the format:

- A row of 42 square cells of 16 pixels on the luma plane, from the top left pixel
  (in 4:2:0 a cell covers whole chroma samples): cell 0 white and cell 1 black (where
  the code starts), cells 2 to 33 the value, most significant bit first, cells 34 to
  41 a check, the four bytes of the value added modulo 256, also most significant bit
  first. White (luma 235) is 1, black (16) is 0; a reader looks at the middle of each
  cell (row 8, column 8 of it) and takes luma above 128 as white.
- The value is the PC's `CLOCK_MONOTONIC` in milliseconds when the frame was captured
  (its GStreamer timestamp on the pipeline's clock), its low 32 bits.
- A check that does not match, or no white and black cell at the start, means no
  code (a picture made of two frames, a monitor too small for 672 pixels across).

To turn the PC's time into the headset's, the client needs the offset of the two
clocks. The current client's selftest against a real host (`pc=usb`,
`scripts/selftest-headset.sh --pc`) takes it from a small clock the script serves on
the PC (`CLOCK_MONOTONIC` in microseconds, one line for each line asked, reversed to
the headset's `127.0.0.1:47931` over USB), outside this protocol; it decodes one
stream into a reader instead of the compositor, reads the code of each picture as it
comes out of the decoder, and reports `end_to_end_ms` from the capture on the PC to
there (the compositor's own part, about one display period, is not in it).

## 7. Layout

`Arrange` tells the host how the displays stand around the user, so the PC desktop can
be arranged the same way and the mouse crosses from display to display where the eyes
expect it. A host MUST let only the main headset's `Arrange` move the desktop.

**Who computes what.** `Arrange` is what the user wants; the desktop the host lays out
is the result, and only the host computes it (it alone knows the outputs' sizes on the
desktop, their scales, its own displays and what the desktop refused). Where each
display ended up is `desk` in `Displays`, and `Displays.arranged` says which `Arrange`
that answers. The protocol never relies on both sides running the same algorithm, nor
on the same floating-point results on two machines: a host MAY lay the desktop out
otherwise than the headset planned, by a pixel or entirely, and nothing breaks.

### Encoding

```
Arrange: seq:u32, rows:list<Row>(max 32)
Row:     entries:list<Placed>(max 32)
Placed:  id:DisplayId, center:opt<i32>, middle:opt<i32>
```

Rows go from top to bottom, entries in a row from left to right. An empty list means no
rows. An `Arrange` MUST hold at most 32 displays in all its rows together and list
each once; a reader MUST end the connection on any other (`check_rows`).

- `seq`: the number of this `Arrange` in the session: the headset MUST send 1 for the
  first, one more for each after it, and 1 again after 4294967295, and MUST NOT send 0
  (it means none). The host MUST do nothing with it but send the newest it received
  back (`arranged`, see [The answer](#the-answer)); to it the number is opaque.
- `id`: a virtual monitor, or a display of the PC itself if the headset placed it.
  Window panels are not part of the layout: a headset SHOULD NOT list them, and the
  host drops ids of anything else (below).
- `center`: across, where the user wants the centre of the display's place on the PC
  desktop (see Units); none: not known.
- `middle`: the same **downwards**; none: not known.

### Units

`center` and `middle` are in pixels of the displays' own streams. Only differences
between values matter; the origin is arbitrary. A headset MUST give them as
rectangles' centres in one pixel space, comparable between displays and to the
displays' own pixel sizes: that is all the host relies on.

The current client plans the PC desktop itself, from how it shows the displays (the
code the host lays its desktop out with too, `crates/prostir-layout/src/desk/`), and
sends that plan: each display's place on it, a rectangle of its stream's size, as its
top-left corner plus half its size, rounded down (`x + w / 2`, `y + h / 2` in whole
pixels). A host that plans from these rectangles at the same sizes usually gets that
plan back, which keeps the client's preview (below) close to the result; nothing
depends on it. The rows and the plan follow what the eyes see:

- A row is a chain of displays side by side as seen; a display joins its neighbour
  when their facing edges share at least half of the shorter one, and stays while they
  share a quarter, so a hand's tremor never moves a display from one row to another.
- Displays stand on the desktop as they are seen along the edges they share: offset
  as seen, so the mouse and a dragged window cross where the displays meet, sideways
  and up or down. A step between neighbours in a row within 10 % of the shorter edge
  is a hand's and is lined up (across, between rows, within 3 %); a larger one is kept,
  cut back only so that neighbours share at least 200 px.
- A changed arrangement is sent only when it has held for 0.8 s and nothing is being
  moved, and every time the plan changes: a hand's tremor is for the host to ignore.

This method is implementation-defined.

### The answer

The host MUST answer every `Arrange` of a session, the main headset's and a guest's,
in that session's `Displays`: `arranged` is the `seq` of the newest `Arrange` whose
answer it is, and the `desk` of every display in that `Displays` is where the desktop
put it after that `Arrange` was taken. The desktop may have been laid out anew with
it, or left as it was (a guest's `Arrange`, one that changed nothing or was within a
hand's tremor, one the desktop refused; the current host says `Problem` on the first
of a run of refusals only). The host MAY answer several `Arrange`s at once with the
newest of them; `arranged` MUST NOT name one that is not answered. `0`: none answered
yet in this session (the `Snapshot`'s).

The answer is where the desktop stands then, not for good: later `Displays` with the
same `arranged` MUST keep following the desktop. Outputs the desktop did not list yet
are placed once it lists them, a layout it refused is tried again (the current host:
ever less often down to once every 30 s), and may then go through, a display of the PC
plugged in or out moves things; each comes as a new `Displays`, `desk` as the desktop
has it.

The current client shows the host's `desk`s on its map of the desktop once
`arranged` is the `seq` of the last `Arrange` it sent and the arrangement is still the
one it sent; until then (also while one waits to be sent, held back until it stands),
and while the host has none of the map's displays on its desktop, it shows its own
plan of the arrangement as a preview.

### What the host does with it

(Implementation-defined; `crates/prostir/src/displays/`, `crates/prostir/src/worker/run/place.rs`
and `crates/prostir-layout/src/desk/`.)

1. Clamps every known `center` and `middle` to ±100000.
2. Keeps the rows, drops ids that are neither a current monitor nor a display of the
   PC, keeps the spot of a display of the PC that is not connected now (it is not in
   the headset's rows while absent), and appends monitors missing from the rows to the
   end of the last row, with no positions. The rows are the one source of the order:
   `Displays` lists the displays in it, and the host keeps the rows for the next run.
3. Lays the desktop out, in logical pixels (pixel size divided by the output's scale),
   once however many changes came in at once, and only with outputs the desktop lists
   already. Each display with both values is a rectangle of its stream's size centred
   there; the plan is made of the rows and those rectangles:
   - When the rectangles already are a plan (every display of the rows placed, in
     whole pixels, each the size of its output on the desktop, nothing overlapping,
     rows in order and side by side, every display in reach of the mouse), it is that
     plan.
   - Otherwise the row with the primary display goes side by side from `0,0`, each
     display offset from its left neighbour as its rectangle is (within 10 % lined up,
     sharing at least 200 px); every other row, outwards from it, is cut where another
     row's display stands between two of its displays, and each piece rests on what is
     placed where its rectangles meet it.
   - In the same rows as the layout the desktop has, the new plan replaces it only
     when it fits the rectangles better by more than a hand's tremor (5 % of the
     shortest edge for each pair of displays that meet), so a nudge in the headset
     moves nothing on the desktop.
   - A display of the PC goes under the primary monitor unless the headset placed it;
     window panels go in a column right of everything.
   Nothing overlaps, every output can be reached by the mouse, and the top-left corner
   of everything is at `0,0`. Where each display ended up is in `Displays` (`desk`).

In the current host, `SetDisplays` replaces the layout with one row in the order of its
`modes`, with no positions, until the next `Arrange`.

### The arrangement from the PC

A headset with feature 80 MUST tell each PC how the monitors stand around the user, in
the part `Scene`, and MUST take the PC's editor's commands to change it as below. The
current headset does not name feature 80 yet: it sends no `Scene` and answers `Place`,
`Curve` and `Radius` `UNSUPPORTED`. The fake headset of `prostir-testkit`
(`crates/prostir-testkit/src/headset.rs`) names it and follows these rules for the
host's tests. The headset decides: the PC MUST NOT move a monitor itself, it only shows
what `Scene` says and asks, and the headset SHOULD put a monitor the PC asks for by the
same rules as one a hand moves (its limits, never inside another, sticking to a
neighbour), then says where it ended up. The PC repeats none of those rules; it takes
only the ends of its sliders from `Scene`.

```
Scene:     seq:u32, ask:u32, mode:u8, curve:u8, flags:u8, radius:u32, tilt:i32,
           near:u32, far:u32, width_min:u32, width_max:u32,
           spots:list<sized Spot>(max 32), pcs:list<sized ScenePc>(max 16),
           others:list<OtherSpot>(max 128)
Spot:      id:DisplayId, yaw:i32, pitch:i32, distance:u32, width:u32, height:u32,
           turn:i32, lean:i32, bend:u32, flags:u8
ScenePc:   pc:u8, name:str(64)
OtherSpot: pc:u8, spot:sized Spot
```

`Spot` and `ScenePc` are always `sized` (see [Encoding](#encoding)): a later version
MAY add fields at their end (a monitor's roll, say), which an older reader skips.

Angles are in hundredths of a degree, lengths in millimetres. Everything is in the
frame of the arrangement: the eye and "straight ahead" the arrangement keeps, which
"Recenter" and following the head move with the monitors in it, so neither changes
where a monitor is in a `Scene`.

- `seq`: the number of this `Scene` in the session: the headset MUST send `0` in
  `Open`, and one more for each one after it. `ask`: the PC's command this change
  answers, which the headset MUST send, and 0 for a change of the headset's own (as
  in `Volume`).
- `mode`: `0` around the user, `1` a wall, `2` lying down (the numbers of `Preset`).
  `curve`: `0` flat, `1` gentle, `2` strong (those of `Curve`). Both soft: a PC MUST
  NOT take a value it does not know as an error; it shows it as another and does not
  offer it.
- `flags`: bit 0 following the head, 1 cinema mode, 2 locked, 3 a hand moves a monitor
  now (more `Scene`s are coming), 4 the headset shows curved monitors (`Curve` does
  something). A reader MUST ignore the bits it does not know.
- `radius`: the distance of the arrangement (its circle, or to the wall). `tilt`: how
  far the frame is tilted up from level about its across axis (lying down); every
  angle of a `Spot` is in the tilted frame, and only drawing the room needs `tilt`.
- `near`, `far`, `width_min`, `width_max`: the headset's limits of a monitor's distance
  and width.
- `spots`: the monitors of the PC the `Scene` goes to, its virtual monitors and the
  displays of it the headset shows (no window panels, as in `Arrange`); `flags`: bit 0
  in a hand now, bit 1 not shown (no picture, or it did not fit).
- `pcs` and `others`: the other PCs with a session to the same headset, by the
  headset's number for each (not 0, the same while the headset app runs) and their
  names, and their monitors. Any PC MAY move another PC's monitors too: it is the same
  person. A headset with more monitors of other PCs than `others` holds SHOULD leave
  out the hidden ones first (bit 1), then the farthest.

**Where a monitor is.** Axes of the frame: x to the right, y up, z towards the back
(straight ahead is -z), as in OpenXR. A monitor is a flat rectangle `width` by `height`
(a curved one's chord), and:

- its centre is `distance` from the eye along
  `d = (sin yaw cos pitch, sin pitch, -cos yaw cos pitch)`: right and up above 0,
  `yaw` within ±180°, `pitch` within ±90°;
- it faces as a monitor facing the eye from `h = yaw - turn`, `e = pitch - lean` would,
  and is never rolled: its right axis is `(cos h, 0, sin h)`, its up axis
  `(-sin h sin e, cos e, cos h sin e)`, its face's normal (out of the face)
  `(-sin h cos e, -sin e, cos h cos e)`. So `turn` above 0 takes its right edge further
  from the eye, `lean` above 0 its top edge; one facing the eye has both 0, one on a
  wall straight ahead has `turn = yaw` and `lean = pitch`. The sender MUST wrap
  `turn` and `lean` into ±180°;
- its corners are the centre plus or minus `width / 2` along its right axis and
  `height / 2` along its up axis;
- with `bend` above 0 (at least `width / 2`; 1 mm less is taken, as the radius and the
  width are rounded to millimetres apart, and a reader MUST take the radius as at
  least `width / 2`; the current headset draws it at least `width / sqrt(3)`, so the arc
  spans at most 120°), its picture lies on a cylinder of that
  radius whose axis is along its up axis: the arc through its two upright edges, behind
  the rectangle, its middle `bend - sqrt(bend^2 - (width / 2)^2)` behind the centre
  against the normal.

The current code checks these with a monitor's corners worked out from its `Spot`
alone (`a_spot_gives_its_corners`).

**When.** A headset with feature 80 MUST send `Scene` in `Open` and for a command of
the PC before its reply, and SHOULD send it after every change once it has settled (a
hand let go, a profile in place, a preset laid out) and, with bit 3, while a hand
moves a monitor, at most 5 times a second.

**Checked on arrival** (see [State](#state); a host MUST end the connection on a
`Scene` that breaks these, `Scene::check`): each monitor once (of this PC by its
number, of another by the PC and the number), each other PC named once and not 0, every
monitor of `others` of a PC in `pcs`; `distance`, `width`, `height` and `radius` above
0; `yaw` within ±180°, `pitch` and `tilt` within ±90°, `turn` and `lean` within ±180°;
`bend` 0 or `2 * bend + 2 >= width`; `near < far` and `width_min < width_max`, both above
0. The largest `Scene` is under 8 KiB.

For example a `Scene` with one monitor of this PC (number 2, 15° left, 1.4 m away,
1 m by 0.56 m, curved with a radius of 2.8 m) and one hidden monitor of another PC
("Laptop", number 1 there), with the arrangement around the user, gently curved and
following the head, is (tag, length, payload):

```
a2 83 00 00 00
03 00 00 00  00 00 00 00  00 01 01  78 05 00 00  00 00 00 00
5e 01 00 00  70 17 00 00  c8 00 00 00  40 1f 00 00
01 00  25 00  02 00 00 00  24 fa ff ff  00 00 00 00  78 05 00 00  e8 03 00 00
              30 02 00 00  00 00 00 00  00 00 00 00  f0 0a 00 00  00
01 00  09 00  01  06 00 4c 61 70 74 6f 70
01 00  01  25 00  01 00 00 00  dc 05 00 00  0c fe ff ff  78 05 00 00  58 02 00 00
                  54 01 00 00  00 00 00 00  00 00 00 00  00 00 00 00  02
```

**`Place`.** The PC's editor puts monitor `id` of its own (`pc` 0) or of another PC
(`pc` as its `Scene` numbers it): its centre at `at` (`Angles`, as a `Spot`'s `yaw`
and `pitch`), its `distance` (with no `width`, it keeps the size it looks; it grows
with the distance), its `width` (the distance kept). A headset with feature 80 MUST
answer it as follows, in this order (how it puts the monitor, in step 4, is its own):

1. answers `UNKNOWN_DISPLAY` for a monitor it does not have; `BAD_ARGUMENT` for a value
   out of range (`at` beyond ±180° across or ±90° up or down, the ranges of a `Spot`; a
   distance or width of 0; a `seen` past the newest `Scene` it sent this PC); and `Done`
   with nothing changed when none of the three is there;
2. answers `BUSY` while the monitor is in a hand, in a group a hand holds or being
   resized with two hands, and while cinema mode is on;
3. answers `STALE` when the monitor was moved in the headset after `Scene` number
   `seen` (by a hand, a profile, a preset, another PC); the PC's own commands do not
   count, so several `Place`s in a row do not get in each other's way;
4. puts it the way a hand does (its limits, not inside another, sticking to a
   neighbour, its group as "Drag" says, neighbours making room for a larger one), saves
   it, and sends the `Arrange` of the PC the monitor belongs to as after a hand;
5. sends `Scene` with `ask` its number, then answers `Done`. Where the monitor ended up
   is in the `Scene`.

`preview`: the person still drags it; show it there for now without saving it or
moving the desktop. A PC MUST set it only for a headset that names a capability for it
(none yet), and every other headset MUST answer such a `Place` `UNSUPPORTED` and move
nothing; the current host never sets it. A later field of `Place` that changes where a
monitor goes (a roll, say) MUST come the same way, with a capability, so an older
headset never drops it silently.

**`Radius`.** A headset with feature 80 MUST answer `BAD_ARGUMENT` for a radius outside
`near` and `far` of the `Scene`, and for 0, and `BUSY` while a monitor is in a hand or
cinema mode is on. Everything grows or shrinks about the eye, so it looks the same; the
headset SHOULD cut the change short where a monitor would leave its limits, and the
`Scene` before the `Done` MUST show what came of it.

`Curve`, `Radius`, `Preset`, `LineUp`, `ResetArrangement`, `Cinema`, `Follow` and
`Lock` change the whole arrangement and do not depend on where a monitor was: `seen`
is not theirs. A headset MUST answer the commands of two PCs one after the other, so
the second sees what the first one did.

## 8. What a headset decides for itself

Nothing here is on the wire as a rule: it is what the current headset does with what
the host sends, written down for someone who writes another client. Everything in this
section is implementation-defined, and the host relies on none of it except what
[Capabilities](#capabilities) and [Streams](#6-streams-sound-and-microphone) say.
Nothing in this section is a requirement: another client MAY decide each of these
otherwise, within the rules of the sections before.

**What it says it can do** (`HeadsetCaps`). Nothing comes from a headset's name: the
features and sizes are read from what the system and the compositor offer, and `model`
is only a label (the host shows it in its local API).

- `decoders`: for each codec the headset plays, the widest picture and the tallest one
  at that width, stepped down through standard heights (8K, 5K, 4K, 1600p, 1440p,
  1200p, 1080p, 720p) until the system says it decodes it at 60 frames a second;
  `DecoderPixels` has the pixels a picture may have for that. A decoder that gives no
  size is told as the sizes taken for granted for its codec (see
  [The version handshake](#the-version-handshake-frozen)).
- `layers_max`: the compositor's limit of layers in a frame, at least the 16 every
  OpenXR runtime takes. `streams_max`: the least of what each decoder takes at once
  (16 where it does not say) and `layers_max` less 8, at least 1. The 8 are kept for
  the app's own layers (the background, the menu, its button, the hands with the
  pointer dots, the toast, one host's mouse pointer, and two for what comes and goes:
  the palm menu, "Attach", the window onto the keyboard, the monitor being added, a
  second host's pointer), so pointing, a message or the pointer never pushes a monitor
  out. The host does not use `layers_max`; it counts streams by `streams_max`.
- Features 1 (commands), 61 (microphone), 40 (gaze), 20 (displays of the PC), 100
  (window panels) and 41 (draws the PC's pointer itself) always; 60 (volume) where the
  system lets the app set the media volume; 21 (rows bottom first) where the
  compositor cannot turn a layer over.

**What it shows.** Each stream is a layer of its own, with the room and the menu around
it. When the compositor takes fewer layers than the headset would draw, it leaves out,
in this order: the words over a monitor that still shows its picture, the farthest
monitors, the sign of a monitor being added and the toast, the keyboard window and the
background, and last the pointing dots, the menu and the hands. The user is told once
when monitors are left out. Nothing of this reaches the host.

**Video that breaks.** The headset never tells the host that a stream failed; it asks
for a keyframe (`RequestKeyframe`, at most every 300 ms per stream) and goes on.

- A passing failure (a codec error, a broken frame, a surface gone for a moment) makes
  the decoder again after 0.2, 0.5, 1, 2 and then 5 s at most, asking for a keyframe
  each time; after 3 in a row the compositor's surface is made again with it. It never
  gives up on a stream that has shown a picture in its generation. A picture that does not come for 2 s after a
  failure shows "recovering" over the monitor.
- A lasting failure (no decoder for the codec in `decoders`, a size it refuses, no
  surface for the stream) is not tried again until the host starts the stream anew
  (a new generation). A stream that gave no picture in its generation and fails for
  30 s is given up the same way, with a reason of its own.
- A monitor that cannot be shown keeps its place in the headset's arrangement (and in
  the `Arrange` it sends) and in its menu, with the reason drawn in its place, so a
  display that comes back is where it was.

**How large a monitor looks.** The host knows a monitor only in pixels; how large it is
in the room is the headset's. The current headset makes a new monitor as large as its
own pixels, one pixel of the PC for one of the headset's, from a table of the pixels
per degree of the headsets it knows, and a monitor added beside another is as much
larger or smaller than its own size as that one is; on a headset it does not know the
size is a standard one. It also decides how a monitor's picture is filtered (smoothed
only while shown smaller than the headset's pixels, never sharpened).

**The room.** The background that shows the room is made the first way the
runtime offers: the passthrough extension of its maker, then that of another maker, and
last the compositor's alpha blend (with a black layer to dim it); glasses that add light
always show the room and offer no such background. None of this is known to the host.

## 9. Security considerations

This section collects the security reasoning of sections 1 to 3 in one place: whom the
protocol guards against, what does it, what someone who only listens still learns,
what is left out on purpose, and the risks that remain. The rules are in the sections
linked; each measure names the constant or the code of the current apps that
implements it.

### The threat model

The network between a headset and its PC is a home or office LAN, a VPN, or a USB
cable through `adb reverse`. The protocol assumes that anyone on that network can read,
drop, delay, change, replay and inject packets, can send anything to the PC's ports
(TCP `47830`, UDP `47831`) from any address of the network, and can answer a headset's
queries and connections as if it were a PC. IPv4 addresses on a LAN are not
authenticated, so one device can use many of them. The devices themselves, their key
files, the person at the PC and the user wearing the headset are trusted (see
[Out of scope](#out-of-scope)).

### Threats on the local network

- **Reading or changing a connection.** Everything after the Noise handshake travels in
  records encrypted and authenticated with AES-256-GCM, under keys from both X25519 and
  ML-KEM-768 (see [What is encrypted](#what-is-encrypted)); a record that does not
  decrypt ends the connection. Code: the suite `NOISE` and `Open::open` in
  `crates/prostir-proto/src/link/tcp.rs`.
- **Recording now to decrypt later.** The ML-KEM-768 secret is mixed in as the Noise
  pre-shared key, so breaking X25519 later is not enough to read a recording (see
  [Noise handshake](#noise-handshake)). Code: `crates/prostir-proto/src/link/kem.rs`,
  and `set_psk` in `connect_with` and `accept_with` (`link/tcp.rs`).
- **A man in the middle.** Each side looks the other's static key from the handshake up
  in its trust store, and a key not there gets no session ([Trust](#trust); the host's
  check of `Open` in `pairing::accept`, `crates/prostir/src/pairing.rs`). While pairing,
  the confirmation tags cover the Noise handshake hash and both static keys, so a man
  in the middle who runs two handshakes cannot relay them
  ([Pairing](#pairing-with-a-6-digit-code); `secure::confirmation`,
  `secure::tags_match`).
- **Guessing the pairing code.** SPAKE2 gives an attacker one guess per attempt, and a
  recording gives nothing to test guesses against offline. Guesses online are bounded
  ([Limits and timeouts](#limits-and-timeouts)): only while the person at the PC has
  opened its pairing window, one attempt at a time on a PC
  (`PairingDesk`, `crates/prostir/src/pairing/desk.rs`), 3 per connection
  (`MAX_ATTEMPTS`), and after 3 free wrong codes a pause from 30 s up to 900 s before
  each attempt, across all connections (`FREE_FAILURES`, `FIRST_PAUSE`,
  `LONGEST_PAUSE`, `crates/prostir/src/pairing/limiter.rs`). At one attempt in 900 s,
  96 a day, finding one of 1,000,000 codes takes about 14 years on average.
- **Talking a connection down to a weaker suite.** The suite's byte is in the Noise
  prologue (`prologue` in `link/tcp.rs`), a client never tries another suite after an
  answer of an older host (`OlderPc`), and the classic suite never gets a session,
  even for a trusted key (`LegacyLink::refuse`); see the suites and versions under
  [Noise handshake](#noise-handshake).
- **A malformed ML-KEM key.** The host checks the encapsulation key as FIPS 203
  requires before it uses it (`encapsulate_with` in `link/kem.rs`, which calls
  `validate_public_key`).
- **A stranger who connects to a PC.** Before trust the host sends only the version
  handshake's and pairing's messages and creates no monitors ([Trust](#trust),
  `pairing::accept`). A stranger's messages are at most 64 KiB each, one at a time,
  and checked before anything is allocated ([Packets](#packets); `HostMsg::limits`,
  `ClientMsg::limits` in `crates/prostir-proto/src/lib.rs`, `Assembler::push` in
  `packet.rs`).
- **A PC the headset does not trust.** A headset sends its own key, in the
  handshake's third message, only to a PC it trusts or the one its user agreed to pair
  with, and closes the connection after the second message to any other
  ([Noise handshake](#noise-handshake); `go_on` and `KeyWithheld` in `link/tcp.rs`,
  `until_welcome` in `crates/prostir-client/src/net/link.rs`). It sends `Open`, and
  with it its state, only to a PC it trusts, and pairs with a new one only after its
  user agreed ([Trust](#trust); `pair_if_approved` in the same file). Up
  to the PC's `Welcome` it waits at most 10 s in all (`SETUP_WITHIN`) and skips at
  most 4 messages (`handshake::MAX_BEFORE_ANSWER`). After the `Welcome` pairing has a
  deadline of its own, 600 s in all (`PAIR_WITHIN`), and skips at most 12 messages
  (`PAIR_SKIPS`); see [Limits and timeouts](#limits-and-timeouts).
- **Forged discovery answers.** An answer is only a hint where to connect: it changes
  nothing a headset keeps ([Asking](#asking)). Only answers with the nonce of the
  headset's last query count, at most 8 from PCs that answer everyone (`ANSWERS_MAX`)
  and 4 for each trusted PC (`ANSWERS_OF_ONE_PC`, both in
  `crates/prostir-client/src/net/discovery.rs`). Someone who copies a real answer to
  their own address gets a handshake that shows a key the headset does not trust,
  which is offered to the user as a new PC, never taken for the trusted one, and does
  not get the headset's key.
- **Finding and following devices through discovery.** A paired PC answers only a
  query with a tag made from its find secret, which it gives only to its trusted
  headsets (`discovery::find_tag`, `Responder::consider` in `crates/prostir/src/find.rs`).
  Each query has a new nonce and at least 8 tags in a random order (`MIN_TAGS`,
  `Query::renew`), and the current headset sends each from a new UDP port, so queries
  do not tell headsets apart ([Asking](#asking)).

### Replay

- **Records.** A record's nonce is its number in its direction, counted at both ends
  and never sent ([Records](#records)): a record sent again, left out or moved does not
  decrypt, and the connection ends (`Count` and `Open::open` in `link/tcp.rs`).
- **Handshakes.** Each connection has new ephemeral keys and a new ML-KEM key pair
  (`KeyPair::generate` in `link/kem.rs`). A recorded first message sent again gets a
  new answer, and the third message needs the client's private keys, so a recorded
  handshake leads to no session.
- **Pairing.** The confirmation tags cover the handshake hash, so tags recorded on one
  connection pair no other (`secure::confirmation`).
- **Discovery.** A query is not bound to a time. A host answers each nonce once within
  10 s (`NONCES_KEPT_FOR` in `crates/prostir/src/find.rs`), so a query sent as a
  broadcast and straight to it, or sent again at once, gets one answer. A query sent
  again later gets the same PC's answer (see [Residual risks](#residual-risks)).

### Denial of service on discovery

Anyone can send queries, from any address. The current host drops what is not a whole
query in the kernel (`platform::sockets::filter_queries`, on Linux), allocates nothing
for a datagram, looks at 20 queries a second from one address and 200 in all, and
answers 20 a second (`READ_PER_SOURCE`, `READ_PER_SECOND`, `ANSWERS_PER_SECOND`).
Queries with its own tag have a budget of their own, 100 answers a second
(`OWN_ANSWERS_PER_SECOND`), so a flood without the find secret cannot keep its own
headsets out. Queries with its tag skip the limits per address and in all, so someone
who captured many of a headset's queries can send them again from any address and use
up those 100 answers a second (each nonce gets one answer in 10 s). An answer is always smaller than a query (`MAX_ANSWER` below
`MIN_QUERY`, checked when the code is compiled, `crates/prostir-proto/src/discovery.rs`),
so a PC cannot be used to send more traffic to a forged sender than it got. A
stranger's query that gives a name brings at most one notice on the PC a minute. The
rules are in [Asking](#asking).

### Denial of service on connection setup

How many connections a host sets up at once, in all and from one address, how long a
setup may take and how long each read and write may wait are in
[Limits and timeouts](#limits-and-timeouts) (`MAX_SETUPS`, `MAX_SETUPS_PER_ADDRESS` in
`crates/prostir/src/listen.rs`; `SETUP_TIME`, `READ_TIME`, `PAIRING_TIME` in
`crates/prostir/src/pairing.rs`, enforced by the timer in
`crates/prostir/src/pairing/deadlines.rs`; `WRITE_LIMIT` in `link/tcp.rs`), together
with why the limit per address does not stop a device with many addresses. They keep
the host's threads and memory bounded whatever a peer does. A first message needs no
secret to make, and anyone can send a recorded one again over new connections; the
host answers each with an ML-KEM encapsulation, X25519 and a thread of its own, so it
also bounds how many new connections it starts a second, from one address and in all
(`SETUPS_PER_SECOND_PER_ADDRESS`, `SETUPS_PER_SECOND`), before any of that work. An
ephemeral key of low order is refused before that work as well. What is left is under
[Residual risks](#residual-risks).

### What a passive observer learns

Someone who only listens learns:

- from discovery, which is not encrypted: that a headset asks, from which address, its
  name while it looks for a PC to pair with, and each answering PC's address, port,
  name and whether its pairing window is open (see [Asking](#asking));
- from the handshake: the ephemeral keys and the ML-KEM encapsulation key, all public
  and new for each connection; the static keys travel encrypted;
- from the records: when a session runs, and the size and time of every record.
  Records are not padded, so how much video flows (how much changes on the screen),
  the sound, and the rhythm of the headset's input show, though nothing of what they
  hold.

Someone who takes part learns more. Anyone who connects to a PC gets its public key
(Noise `XX` sends it to the initiator). A headset looks the PC's key up after the
second message and sends its own in the third only to a PC it trusts or the one its
user agreed to pair with. Any other PC it dials (the PC at the end of its USB cable,
the one PC that answers every query while it trusts none, a trusted PC's last address
that another device now holds, the address in `host.txt` or one picked in the menu,
whoever copied a real answer to their own address) learns only that a headset of this
protocol dialed, with the ephemeral and ML-KEM keys, new for each connection. The
long-term keys stay the same for as long as the devices keep them, so they tell
devices apart across networks to whoever has them.

### Security of the hybrid handshake

Why reading a recorded connection takes breaking both X25519 and ML-KEM-768, what each
side knows after each message, and what the handshake does not give. Claims marked
*not verified* rest on assumptions no published proof covers for the exact
construction.

**Notation.** `HASH` is BLAKE2s, and `HKDF(ck, ikm)` is Noise's HKDF over
HMAC-BLAKE2s. `e_c`, `s_c` are the client's ephemeral and static X25519 keys, `e_h`,
`s_h` the host's. `(ek, dk)` is the client's ML-KEM-768 key pair for this connection,
and `(ct, ss) = Encaps(ek)` is made by the host.

**Key schedule.** As Noise `XXpsk3` gives it, with the prologue
`P = "prostir suite" || 0x01`:

```
h  = HASH(protocol_name); ck = h; h = HASH(h || P)
-> e        h = HASH(h || e_c); ck = HKDF(ck, e_c)              (the psk rule for e)
   payload  c1 = AEAD_k(ek, ad = h); h = HASH(h || c1)          (k public: anyone derives it)
<- e        h = HASH(h || e_h); ck = HKDF(ck, e_h)
   ee       ck, k = HKDF(ck, DH(e_c, e_h))
   s        c2 = AEAD_k(s_h, ad = h); h = HASH(h || c2)
   es       ck, k = HKDF(ck, DH(e_c, s_h))
   payload  c3 = AEAD_k(ct, ad = h); h = HASH(h || c3)
-> s        c4 = AEAD_k(s_c, ad = h); h = HASH(h || c4)
   se       ck, k = HKDF(ck, DH(s_c, e_h))
   psk      ck, t, k = HKDF(ck, ss, 3); h = HASH(h || t)
   payload  c5 = AEAD_k("", ad = h); h = HASH(h || c5)
transport  (k_client_to_host, k_host_to_client) = HKDF(ck, "")
```

So the transport keys are `HKDF` of a chaining key that holds `ee`, `es` and `se`, keyed
once more with `ss`. `ek` and `ct` are not inputs of the key derivation: they are in
`h`, and the tags of `c3` and `c5` authenticate them.

**Assumptions.**

1. X25519: the gap computational Diffie-Hellman problem is hard for classical
   adversaries. It is not assumed to hold against a quantum adversary.
2. ML-KEM-768 is IND-CCA2 for honestly made keys, against classical and quantum
   adversaries.
3. AES-256-GCM is a secure AEAD within its per-key limits: here at most 2^32 blocks
   per key (see [Records](#records)).
4. BLAKE2s is collision resistant, HMAC-BLAKE2s is a PRF in its key, and Noise's HKDF
   output stays pseudorandom when `ck` is known and `ikm` is uniformly secret (a
   dual-PRF, or a random oracle). *Not verified* for BLAKE2s: there is a proof for HMAC
   over Merkle-Damgard hashes (Bellare and Lysyanskaya, 2015), none published for
   HMAC-BLAKE2s. TLS 1.3 hybrid key exchange makes the same kind of assumption.
5. The system's random generator is a CSPRNG. The devices, their key files and the
   people pairing are trusted ([The threat model](#the-threat-model)).
6. SPAKE2 (the symmetric variant, over Ed25519) is a secure PAKE under computational
   Diffie-Hellman in the random-oracle model. *Not verified* for the symmetric variant
   of the `spake2` crate: the asymmetric SPAKE2 has proofs, the symmetric one is
   analysed less.

**What each side knows, and when.**

| After | The client knows | The host knows | A passive observer learns |
|---|---|---|---|
| Message 1 | nothing new | someone sent `e_c` and `ek`; nothing is authenticated | `e_c`, `ek` |
| Message 2 | the holder of `s_h` saw exactly `(P, e_c, ek)` and sent `ct` (the tag of `c3`); `s_h`; `ss` once it decapsulates. That the host has the session keys is implicit only | nothing new | `e_h`; `s_h` and `ct` only if X25519 is broken |
| Message 3 | nothing new | the holder of `s_c` has `ss` and the same transcript (the tag of `c5`): explicit key confirmation, mutual authentication done | `s_c` only if X25519 is broken |
| The host's first record | explicit key confirmation | nothing new | sizes and timing |

Key confirmation is explicit for the host at message 3, and implicit for the client
until the host's first record (`Welcome`). The client sends `Hello` before it has that
record; this is safe, as `Hello` is under keys that need `ss` as well as the
Diffie-Hellman secrets. A client that neither trusts `s_h` nor pairs with it stops after
message 2, so that host never learns `s_c`. Any initiator learns `s_h`.

**Why breaking only one of the two is not enough** (a passive attacker who records now
and decrypts later). The session keys are `HKDF(ck_DH, ss)`, where `ck_DH` is the
chaining key after `ee`, `es` and `se`.

- *X25519 broken, ML-KEM not:* the attacker computes `ck_DH` and decrypts `c2`, `c3`
  and `c4`, so it learns `ct`, `s_h` and `s_c`. It still needs `ss`. It has `(ek, ct)`
  from an honest key pair and an honest encapsulation, so finding `ss` breaks the
  IND-CCA2 security of ML-KEM. With `ss` pseudorandom and assumption 4, the keys stay
  pseudorandom.
- *ML-KEM broken, X25519 not:* `ss` may be known, but `ck_DH` depends on `ee`, from new
  ephemeral keys on both sides, so the keys are pseudorandom by gap-CDH and HMAC as a
  PRF keyed by `ck`. The attacker cannot even read `ct`, which is encrypted under keys
  from `ee` and `es`.
- So both have to break, and a break means finding one secret of one connection:
  nothing is reused across connections, as `e_c`, `e_h` and `(ek, dk)` are new each
  time.

**Active attackers.**

- *Classical:* the session is as strong as Noise `XX`: mutual authentication of `s_c`
  and `s_h`, resistance to key-compromise impersonation (`es` and `se` both need the
  ephemeral keys), and forward secrecy through `ee`. A man in the middle without a
  static private key finishes neither side. A swapped `ek` breaks the tag of `c3` at
  the client, a changed `ct` breaks `c3` itself, a stripped suite's byte leads only to
  the classic suite's refusal, and a changed suite's byte changes the prologue. A key
  of low order, ephemeral or static, is refused (see [Noise handshake](#noise-handshake)).
- *Quantum, at the time of the connection:* such an attacker can find `s_h` or `s_c`
  from the public keys and run the handshake itself, doing the KEM itself, so ML-KEM
  does not help here. Authentication, pairing (SPAKE2 over Ed25519) and the hiding of
  the static keys are classical only.
- *Binding of the KEM to the transcript:* `ek` and `ct` are authenticated by the AEAD
  tags over `h`, and `ss` comes only from `Decaps(dk, ct)` with an honest `dk`, so the
  argument does not need ML-KEM's binding properties.

**Downgrade.** The protocol name and the suite's byte are in `h` from the start, so a
changed byte breaks the handshake. A client never tries another suite, and the classic
suite never opens a session, so an active attacker can deny the connection (and make
the client report an older PC), but cannot lower the suite.

**Pairing.** The confirmation tags bind the SPAKE2 key to `h` and to both static keys,
with the role, so a pairing that succeeds means "the person typed the code shown by the
device whose static key is in this Noise session". Each attempt allows one online guess
(one in 10^6), under the limits of [Limits and timeouts](#limits-and-timeouts).

**Rekey.** Each direction's key changes every 2^20 records (`k(i + 1) = REKEY(k(i))`),
on the implicit record count, with no message: an attacker can neither cause nor hold
back a key change. It bounds how much each key encrypts, but gives no post-compromise
security: whoever has `k(i)` has every later key of that direction, and a long session
has no new handshake.

### Out of scope

- Code running on the PC or in the headset, and anyone who can read their key files
  (the identity, the trust stores, the find secrets: see
  [Static keys and identity](#static-keys-and-identity)) or run `adb` on them.
- The person at the PC and the user of the headset: pairing needs both, and each of
  them decides.
- A paired headset: it is trusted within its rights (see [Rights](#rights)).
- Programs on the PC that use the local API ([LOCAL-API.md](LOCAL-API.md)).
- Jamming the radio or flooding the network: the protocol bounds only the host's own
  threads, memory and work.
- Traffic analysis beyond what is listed above: sizes and timing are not hidden.
- An attacker able to break X25519 at the time of a connection: authentication (the
  static keys, pairing) is classical.
- Side channels in the libraries (`snow`, `libcrux-ml-kem`, `spake2`).

### Residual risks

- **Many addresses defeat the limit per address.** One device with enough addresses on
  the LAN can hold all 16 places of connection setup, and so keep other headsets, the
  owner's too, from connecting or pairing while it does; see
  [Limits and timeouts](#limits-and-timeouts). That is a denial of service and no more.
- **The one pairing attempt can be held while pairing is open.** Outside the pairing
  window the host refuses `PairBegin` at once. While it is open, a stranger that asks
  first holds the one attempt a PC runs at a time (`PairingDesk`) for up to 300 s
  (`PAIRING_TIME`): when the PC shows its code, the host waits that long for the
  stranger's `PairMsg`; when the headset is to show the code, it waits that long for
  the code typed in the settings window, or up to 120 s for a dialog. The settings
  window names the headset that pairs, and the person at the PC can stop its attempt
  or cancel the dialog; a headset told that another headset is pairing tries again by
  itself. A stopped headset is refused at once, by its key and by its address (but
  loopback, so USB and the PC itself), until the window is opened again, and its stop
  is no wrong code, so it pauses no one. A stranger with many keys and addresses can
  still win the attempt again after each stop while the window is open.
- **Wrong codes slow pairing down for everyone, while pairing is open.** The pause
  after wrong codes is the PC's, not the peer's (`Limiter`,
  `crates/prostir/src/pairing/limiter.rs`). Attempts are taken only while the pairing
  window is open, and opening it lifts the pause (the next wrong code pauses 30 s
  again, not longer), so a stranger can pause pairing only within a window the person
  opened, until they open it again. Paired headsets connect as before; only pairing a new one waits.
- **The PC the user agreed to pair with learns the headset's key**, whether the codes
  then match or not: a stranger the user agreed to pair with can tell the headset
  apart later. Every other PC that is not trusted learns nothing of it (see
  [What a passive observer learns](#what-a-passive-observer-learns)).
- **Discovery for a new headset.** A flood of queries without the PC's tag, from many
  addresses, uses up the 200 looked at and 20 answers a second, so a new headset may
  get no answer. The PC's own headsets keep their budget, and typing the address or a
  USB cable still work.
- **Queries sent again.** A query captured and sent again after 10 s gets the same
  PC's answer, which tells that this PC is still there with the same find secret, and
  its name and port. Many captured queries with the PC's tag, sent again from any
  address, skip the limits per address and in all and can use up the 100 answers a
  second the PC's own headsets have (see
  [Denial of service on discovery](#denial-of-service-on-discovery)). A headset the PC forgot can get answers the same way while an
  older secret it holds stays valid (`STALE_KEPT`, `crates/prostir/src/find.rs`),
  though the PC no longer lets it connect.
- **A future quantum attacker.** Someone who records connections today and can later
  break X25519 learns which devices talked, and so which ones paired (the static keys
  are encrypted under X25519 alone), but not what they said (ML-KEM-768). Authentication
  stays classical: such an attacker active at the time of a connection could pose as a
  device.
- **IPv6.** The host listens on IPv4 only; should it listen on IPv6, a limit per
  address would mean nothing there (see [Limits and timeouts](#limits-and-timeouts)).
- **Many addresses use up the rate of new connections.** The limit of new connections
  a second in all is shared by everyone: a peer with enough addresses can use it up,
  and the owner's headsets then wait like anyone else's. A denial of service, as above;
  the host's work stays bounded.
- **Secrets left in memory.** The current apps wipe the long-term private key, the
  pairing key, the text of the key file once read, and the ML-KEM decapsulation key,
  shared secret and their randomness. The libraries keep copies they never wipe:
  `snow` holds the ephemeral and static private keys, the chaining key, the handshake
  hash and the pre-shared key (`ss`) in its handshake state, and the transport keys and
  each record's AES key schedule in its cipher state; `spake2` keeps its random scalar;
  `libcrux-ml-kem` leaves copies on the stack. A crash dump, swap, a hibernation image
  or a later bug that reads the process's memory could expose them, and with them past
  sessions. The current host turns core dumps off for itself
  (`platform::no_core_dumps`, Linux only); nothing in this protocol claims secrets are
  wiped.
- **Implicit key confirmation for the client.** The client knows the host has the
  session keys only from the host's first record (see
  [Security of the hybrid handshake](#security-of-the-hybrid-handshake)).
- **Constant time.** Tags are compared in constant time (`subtle`), and so are the
  find tags of a query, but nothing in the language guarantees what the compiler makes
  of it.
