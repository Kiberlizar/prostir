use super::*;
use crate::request::{Angles, Request};
use crate::state::{
    Decoder, DeskRect, Display, DisplayKind, DisplayState, Feature, HeadsetState, MicDevice, Mode,
    OtherSpot, PcState, Placed, ProfileName, ScenePc, Spot, Wanted, scene,
};

/// A message as it goes on the wire: tag, length, payload.
fn framed(tag: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn host_bytes(msg: &HostMsg) -> Vec<u8> {
    let mut out = Vec::new();
    msg.write(&mut out).unwrap();
    out
}

fn client_bytes(msg: &ClientMsg) -> Vec<u8> {
    let mut out = Vec::new();
    msg.write(&mut out).unwrap();
    out
}

/// The generic encoding the macro gives a message, for comparing the hand-written
/// media path with it.
fn generic_host(msg: &HostMsg) -> Vec<u8> {
    let mut payload = Vec::new();
    msg.put_fields(&mut payload).unwrap();
    framed(msg.wire_tag(), &payload)
}

/// Any message from the PC read as one stream (in the session's limits).
fn host_read(r: &mut impl Read) -> io::Result<HostMsg> {
    HostMsg::read_within(r, MAX_HOST_PAYLOAD)
}

/// Any message from a headset read as one stream.
fn client_read(r: &mut impl Read) -> io::Result<ClientMsg> {
    ClientMsg::read_within(r, MAX_CLIENT_PAYLOAD)
}

fn read_host(bytes: &[u8]) -> io::Result<HostMsg> {
    let mut r = bytes;
    let msg = host_read(&mut r)?;
    assert!(r.is_empty(), "the reader took the whole message");
    Ok(msg)
}

fn read_client(bytes: &[u8]) -> io::Result<ClientMsg> {
    let mut r = bytes;
    let msg = client_read(&mut r)?;
    assert!(r.is_empty(), "the reader took the whole message");
    Ok(msg)
}

/// The decoding error inside an io::Error, if it is one.
fn wire_error(e: &io::Error) -> Option<&WireError> {
    e.get_ref()?.downcast_ref()
}

/// Reading failed with exactly `expected`.
#[track_caller]
#[expect(
    clippy::needless_pass_by_value,
    reason = "called with a fresh error each time"
)]
fn assert_wire<T: std::fmt::Debug>(read: io::Result<T>, expected: WireError) {
    let err = read.unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    assert_eq!(wire_error(&err), Some(&expected));
}

fn too_long(len: usize, max: usize) -> WireError {
    WireError::TooLong { len, max }
}

fn display(id: u32, kind: DisplayKind) -> Display {
    Display {
        id: DisplayId(id),
        kind,
        name: format!("Prostir-{id}"),
        mode: Mode::new(2560, 1440),
        desk: Some(DeskRect {
            x: 0,
            y: -1440,
            w: 2560,
            h: 1440,
        }),
        state: DisplayState::Running,
    }
}

/// The PC's state with something in every part.
pub(crate) fn pc_state() -> PcState {
    PcState {
        displays: Some(Displays {
            displays: vec![
                display(3, DisplayKind::Virtual),
                display(
                    100,
                    DisplayKind::Physical {
                        builtin: true,
                        connector: "eDP-1".into(),
                        shown: true,
                    },
                ),
                Display {
                    state: DisplayState::Failed {
                        error: ErrorCode::DESKTOP,
                        detail: "KScreen".into(),
                    },
                    desk: None,
                    ..display(
                        101,
                        DisplayKind::Window {
                            title: "Firefox".into(),
                        },
                    )
                },
                Display {
                    state: DisplayState::Paused {
                        error: ErrorCode::LOCKED,
                    },
                    ..display(4, DisplayKind::Virtual)
                },
            ],
            primary: Some(DisplayId(3)),
            arranged: 2,
        }),
        info: Some(PcInfo {
            name: "desk".into(),
            app: "0.2.0".into(),
            language: "uk".into(),
            os: state::os::LINUX,
            desktop: "KDE Plasma".into(),
        }),
        caps: Some(HostCaps {
            features: vec![state::caps::pc::MOVE_MOUSE, Feature(900)],
        }),
        access: Some(Access::MAIN),
        limits: Some(state::Limits {
            virtual_max: 6,
            windows_max: 3,
            physical_max: 1,
            streams_max: 10,
            min: (320, 240),
            max: (7680, 4320),
            sizes: vec![Mode::new(1920, 1080), Mode::new(5120, 1440)],
            scales: vec![100, 125, 150],
        }),
        encoding: Some(Encoding {
            wanted: Wanted {
                bitrate: 30,
                codec: Some(Codec::H265),
                software: false,
                sharp: true,
            },
            using: Some((Codec::H264, true)),
            choices: vec![(Codec::H264, true), (Codec::H264, false)],
        }),
        sound: Some(Sound {
            to_headset: true,
            mic: MicDevice::Failed {
                error: ErrorCode::SOUND,
                detail: "pw-loopback".into(),
            },
        }),
        up_wanted: std::iter::once(UpWanted {
            kind: UpKind::Mic,
            on: true,
        })
        .map(|u| (u.kind, u))
        .collect(),
        focus: Some(Focus {
            display: Some(DisplayId(100)),
        }),
        sound_from: Some(SoundFrom { display: None }),
        scale_auto: Some(state::ScaleAuto {
            auto: vec![DisplayId(3)],
        }),
    }
}

/// Where monitor `id` stands, a little different for each.
fn spot(id: u32) -> Spot {
    let i = id as i32;
    Spot {
        id: DisplayId(id),
        yaw: -9_000 + (i * 500) % 18_000,
        pitch: i * 37 - 600,
        distance: 1_200 + id * 10,
        width: 900,
        height: 500,
        turn: 0,
        lean: i - 16,
        bend: if id.is_multiple_of(2) { 0 } else { 2_400 },
        flags: (id % 4) as u8,
    }
}

/// An arrangement of `own` monitors of the PC it goes to and `other` of two other PCs
/// (whose numbers are those of the PC's own monitors again: another PC's are its own).
pub(crate) fn scene_of(own: usize, other: usize) -> Scene {
    Scene {
        seq: 12,
        ask: 0,
        mode: scene::mode::WALL,
        curve: scene::curve::GENTLE,
        flags: scene::flags::FOLLOW | scene::flags::CURVES,
        radius: 1_400,
        tilt: 0,
        near: 350,
        far: 6_000,
        width_min: 200,
        width_max: 8_000,
        spots: (0..own as u32).map(spot).collect(),
        pcs: vec![
            ScenePc {
                pc: 1,
                name: "Ноутбук".into(),
            },
            ScenePc {
                pc: 4,
                name: "desk".into(),
            },
        ],
        others: (0..other as u32)
            .map(|i| OtherSpot {
                pc: if i % 2 == 0 { 1 } else { 4 },
                spot: spot(i / 2 + 1),
            })
            .collect(),
    }
}

/// The headset's state with something in every part.
pub(crate) fn headset_state() -> HeadsetState {
    HeadsetState {
        caps: Some(HeadsetCaps {
            features: vec![state::caps::headset::PHYSICAL, Feature(77)],
            decoders: vec![Decoder {
                codec: 1,
                max_w: 8192,
                max_h: 4320,
            }],
            streams_max: 12,
            layers_max: 16,
            model: "Quest 3".into(),
            // In a part of its own (see `the_pixel_budget_is_a_part_of_its_own`).
            pixels: Vec::new(),
        }),
        prefs: Some(Prefs {
            notifications: true,
            sound_from_screen: false,
            focus_mode: false,
            gaze_mouse_ms: Some(600),
            no_limits: true,
        }),
        presence: Some(Presence { worn: true }),
        battery: Some(Battery {
            percent: 72,
            charging: true,
        }),
        volume: Some(Volume {
            level: 40,
            muted: false,
            seq: 3,
            ask: 0,
        }),
        up: std::collections::BTreeMap::from([(
            UpKind::Mic,
            UpState {
                kind: UpKind::Mic,
                switch: true,
                permission: state::permission::DENIED,
            },
        )]),
        profiles: Some(Profiles {
            list: vec![
                ProfileName::default(),
                ProfileName {
                    name: "Робота".into(),
                },
            ],
            active: Some(1),
        }),
        // 32 monitors of this PC, 32 of others.
        scene: Some(Box::new(scene_of(MAX_DISPLAYS, 32))),
    }
}

pub(crate) fn host_samples() -> Vec<HostMsg> {
    let mut samples = vec![
        HostMsg::Welcome {
            version: 2,
            language: "uk".into(),
        },
        pc_state().snapshot().unwrap(),
        HostMsg::Focus {
            part: Focus { display: None },
        },
        HostMsg::Reply {
            req: ReqId(1),
            outcome: Outcome::Added { id: DisplayId(9) },
        },
        HostMsg::Reply {
            req: ReqId(u32::MAX),
            outcome: Outcome::failed(ErrorCode::LIMIT, "6"),
        },
        HostMsg::Problem {
            error: ErrorCode::ENCODER,
            detail: "vah265enc".into(),
            display: Some(DisplayId(3)),
        },
        HostMsg::StreamStart {
            id: DisplayId(2),
            generation: Gen(7),
            w: 2560,
            h: 1440,
            codec: Codec::H265,
        },
        HostMsg::Frame {
            id: DisplayId(2),
            generation: Gen(7),
            seq: 41,
            keyframe: true,
            pts_us: 123_456_789,
            data: vec![0, 0, 0, 1, 0x40],
        },
        HostMsg::StreamEnd {
            id: DisplayId(2),
            generation: Gen(7),
        },
        HostMsg::Error {
            text: "Не вдалося".into(),
        },
        HostMsg::Audio {
            seq: 3,
            at: 1_440,
            pcm: vec![0, 1, 2, 3],
        },
        HostMsg::VolumeAsk {
            asked: VolumeAsk {
                level: 55,
                muted: true,
                seen: 3,
                ask: 9,
            },
        },
        HostMsg::Incompatible {
            protocol: 10,
            app: "0.3.0".into(),
        },
        HostMsg::command(ReqId(5), Command::Recenter),
        HostMsg::command(
            ReqId(7),
            Command::Place {
                pc: 4,
                id: DisplayId(2),
                seen: 12,
                at: Some(Angles {
                    yaw: -1_500,
                    pitch: 250,
                }),
                distance: Some(1_300),
                width: Some(1_100),
                preview: false,
            },
        ),
        HostMsg::command(ReqId(8), Command::Curve { curve: 2 }),
        HostMsg::command(ReqId(9), Command::Radius { radius: 1_800 }),
        HostMsg::command(
            ReqId(6),
            Command::Profile {
                name: "Робота".into(),
            },
        ),
        HostMsg::Notice {
            text: "Нове повідомлення".into(),
        },
        HostMsg::FindSecret { secret: [7; 32] },
        HostMsg::PairingRequired,
        HostMsg::PairMsg { msg: [4; 33] },
        HostMsg::PairResult {
            tag: Some([1; 32]),
            reason: 0,
        },
        HostMsg::PairResult {
            tag: None,
            reason: 2,
        },
        HostMsg::Ping { seq: 7 },
        HostMsg::Pong { seq: u32::MAX },
        HostMsg::Goodbye { reason: 3 },
        HostMsg::CursorShape {
            shape: 0x9e37_79b9,
            w: 2,
            h: 3,
            hot_x: 1,
            hot_y: 2,
            rgba: (0..24).collect(),
        },
        HostMsg::CursorAt {
            display: Some(DisplayId(3)),
            u: 0,
            v: 65535,
            shape: 0x9e37_79b9,
        },
        HostMsg::CursorAt {
            display: None,
            u: 0,
            v: 0,
            shape: 0,
        },
    ];
    samples.extend(pc_state().parts());
    samples
}

pub(crate) fn client_samples() -> Vec<ClientMsg> {
    let mut samples = vec![
        ClientMsg::Hello {
            version: 2,
            min: 2,
            app: "0.2.0".into(),
        },
        headset_state().open().unwrap(),
        ClientMsg::RequestKeyframe {
            id: DisplayId(7),
            generation: Gen(1),
        },
        ClientMsg::FrameShown {
            id: DisplayId(1),
            generation: Gen(3),
            seq: 3_600,
        },
        ClientMsg::request(
            ReqId(1),
            Request::AddDisplay {
                mode: Mode::new(3440, 1440),
            },
        ),
        ClientMsg::request(
            ReqId(4),
            Request::SetScale {
                id: DisplayId(3),
                scale: 150,
            },
        ),
        ClientMsg::request(
            ReqId(7),
            Request::AutoScale {
                id: DisplayId(3),
                scale: 175,
            },
        ),
        ClientMsg::request(
            ReqId(8),
            Request::SetScaleAuto {
                id: DisplayId(3),
                on: true,
            },
        ),
        ClientMsg::request(
            ReqId(2),
            Request::SetEncoding {
                bitrate: Some(50),
                codec: None,
                software: Some(false),
                sharp: None,
            },
        ),
        ClientMsg::Request {
            req: ReqId(3),
            asked: Asked::Unknown { kind: 200 },
        },
        ClientMsg::UpStart {
            up: 0,
            kind: UpKind::Mic,
            format: UpFormat::Pcm16 {
                rate: 48_000,
                channels: 1,
            },
        },
        ClientMsg::Up {
            up: 0,
            seq: 2,
            at: 960,
            data: vec![1, 0, 2, 0],
        },
        ClientMsg::UpEnd { up: 0 },
        ClientMsg::Arrange {
            seq: 7,
            rows: vec![
                Row {
                    entries: vec![Placed {
                        id: DisplayId(3),
                        center: Some(-1280),
                        middle: Some(-1500),
                    }],
                },
                Row {
                    entries: vec![
                        Placed {
                            id: DisplayId(0),
                            center: Some(-2560),
                            middle: Some(0),
                        },
                        Placed {
                            id: DisplayId(100_000),
                            center: None,
                            middle: None,
                        },
                    ],
                },
            ],
        },
        ClientMsg::Reply {
            req: ReqId(5),
            outcome: Outcome::failed(ErrorCode::NO_SUCH_PROFILE, ""),
        },
        ClientMsg::Gaze {
            display: Some(DisplayId(3)),
            u: 100,
            v: 65535,
        },
        ClientMsg::MouseTo {
            id: DisplayId(2),
            u: 1,
            v: 65535,
        },
        ClientMsg::MouseButton {
            id: DisplayId(2),
            u: 7,
            v: 65535,
            button: Button::Right,
            down: true,
        },
        ClientMsg::MouseScroll {
            id: DisplayId(2),
            dx: -30,
            dy: 240,
        },
        ClientMsg::Touch {
            id: DisplayId(3),
            slot: 1,
            u: 0,
            v: 32768,
            phase: TouchPhase::Cancel,
        },
        ClientMsg::PairBegin {
            headset_shows: true,
            name: "Meta Quest 3".into(),
        },
        ClientMsg::PairMsg { msg: [1; 33] },
        ClientMsg::PairConfirm { tag: [9; 32] },
        ClientMsg::Ping { seq: 0 },
        ClientMsg::Pong { seq: 3 },
        ClientMsg::Goodbye { reason: 1 },
        ClientMsg::Asleep,
        ClientMsg::DecoderPixels {
            part: DecoderPixels {
                budgets: vec![state::PixelBudget {
                    codec: 0,
                    max_pixels: 3840 * 2160,
                }],
            },
        },
    ];
    samples.extend(headset_state().parts());
    samples
}

/// Every message reads back as it was written, and the samples cover every tag.
#[test]
fn every_message_round_trips() {
    let hosts = host_samples();
    let mut tags: Vec<u8> = hosts.iter().map(HostMsg::wire_tag).collect();
    tags.sort_unstable();
    tags.dedup();
    let mut all = HostMsg::TAGS.to_vec();
    all.sort_unstable();
    assert_eq!(tags, all, "a sample for every PC message");
    let mut stream = Vec::new();
    for m in &hosts {
        assert_eq!(&read_host(&host_bytes(m)).unwrap(), m);
        // What this build writes is all that it reads: no tail of its own.
        let mut payload = Vec::new();
        m.put_fields(&mut payload).unwrap();
        assert_eq!(&HostMsg::decode_exact(m.wire_tag(), &payload).unwrap(), m);
        m.write(&mut stream).unwrap();
    }
    let mut r = stream.as_slice();
    for m in &hosts {
        assert_eq!(&host_read(&mut r).unwrap(), m);
    }

    let clients = client_samples();
    let mut tags: Vec<u8> = clients.iter().map(ClientMsg::wire_tag).collect();
    tags.sort_unstable();
    tags.dedup();
    let mut all = ClientMsg::TAGS.to_vec();
    all.sort_unstable();
    assert_eq!(tags, all, "a sample for every headset message");
    for m in &clients {
        assert_eq!(&read_client(&client_bytes(m)).unwrap(), m);
        let mut payload = Vec::new();
        m.put_fields(&mut payload).unwrap();
        assert_eq!(&ClientMsg::decode_exact(m.wire_tag(), &payload).unwrap(), m);
    }
}

/// The media messages are read and written by hand: the bytes are those the
/// declared fields give.
#[test]
fn media_by_hand_matches_the_declared_fields() {
    let frame = HostMsg::Frame {
        id: DisplayId(4),
        generation: Gen(2),
        seq: 9,
        keyframe: false,
        pts_us: 77,
        data: vec![9; 1000],
    };
    let audio = HostMsg::Audio {
        seq: 7,
        at: 6_720,
        pcm: vec![5; 1920],
    };
    for m in [&frame, &audio] {
        assert_eq!(host_bytes(m), generic_host(m));
        let mut payload = Vec::new();
        m.put_fields(&mut payload).unwrap();
        assert_eq!(&HostMsg::decode(m.wire_tag(), &payload).unwrap(), m);
    }
    assert_eq!(frame.wire_tag(), tag::FRAME);
    assert_eq!(audio.wire_tag(), tag::AUDIO);
    let mic = ClientMsg::Up {
        up: 2,
        seq: 1,
        at: 480,
        data: vec![3; 960],
    };
    assert_eq!(mic.wire_tag(), tag::UP);
    let mut payload = Vec::new();
    mic.put_fields(&mut payload).unwrap();
    assert_eq!(client_bytes(&mic), framed(tag::UP, &payload));
    assert_eq!(read_client(&client_bytes(&mic)).unwrap(), mic);
    // Shorter than its header.
    assert_wire(
        read_host(&framed(tag::FRAME, &[4, 0])),
        WireError::Truncated,
    );
    assert_wire(
        read_host(&framed(tag::AUDIO, &[0; AUDIO_HEAD - 1])),
        WireError::Truncated,
    );
    assert_wire(
        read_client(&framed(tag::UP, &[0; UP_HEAD - 1])),
        WireError::Truncated,
    );
}

/// A keyframe of three bytes (`a_frames_flags_skip_unknown_bits`).
#[rustfmt::skip]
const KEYFRAME: [u8; 29] = [
    25, 24, 0, 0, 0, // tag, length
    1, 0, 0, 0,      // id
    2, 0, 0, 0,      // generation
    3, 0, 0, 0,      // seq
    1,               // flags: a keyframe
    4, 0, 0, 0, 0, 0, 0, 0, // pts_us
    0, 0, 1,         // data
];

/// A frame's byte after its number is a byte of flags: bit 0 makes it a keyframe, the
/// others a reader skips. A keyframe's bytes are those it had as a boolean.
#[test]
fn a_frames_flags_skip_unknown_bits() {
    let frame = |keyframe| HostMsg::Frame {
        id: DisplayId(1),
        generation: Gen(2),
        seq: 3,
        keyframe,
        pts_us: 4,
        data: vec![0, 0, 1],
    };
    assert_eq!(host_bytes(&frame(true)), KEYFRAME);
    let mut other = KEYFRAME;
    other[17] = 0;
    assert_eq!(host_bytes(&frame(false)), other);
    for (flags, keyframe) in [(0b11, true), (0b10, false), (0xff, true), (0xfe, false)] {
        let mut bytes = KEYFRAME;
        bytes[17] = flags;
        assert_eq!(read_host(&bytes).unwrap(), frame(keyframe), "{flags:#b}");
    }
}

/// A slice of sound and a piece of an up stream have a length within the protocol's:
/// whole samples, from one to 100 ms.
#[test]
fn sound_pieces_are_of_whole_samples_within_100_ms() {
    assert_eq!(MAX_SOUND_PIECE, 19_200);
    let audio = |len| HostMsg::Audio {
        seq: 0,
        at: 0,
        pcm: vec![1; len],
    };
    for len in [4, 1920, MAX_SOUND_PIECE] {
        assert_eq!(read_host(&host_bytes(&audio(len))).unwrap(), audio(len));
    }
    for len in [0, 2, 6, 1921, MAX_SOUND_PIECE + 4] {
        assert!(
            matches!(
                wire_error(&read_host(&host_bytes(&audio(len))).unwrap_err()),
                Some(WireError::Invalid(_))
            ),
            "{len} bytes of sound"
        );
    }
    let up = |len| ClientMsg::Up {
        up: 1,
        seq: 0,
        at: 0,
        data: vec![1; len],
    };
    for len in [2, 960, MAX_SOUND_PIECE] {
        assert_eq!(read_client(&client_bytes(&up(len))).unwrap(), up(len));
    }
    for len in [0, 1, 961, MAX_SOUND_PIECE + 2] {
        assert!(
            matches!(
                wire_error(&read_client(&client_bytes(&up(len))).unwrap_err()),
                Some(WireError::Invalid(_))
            ),
            "{len} bytes of an up stream"
        );
    }
    // The fields' path checks the same.
    let mut payload = Vec::new();
    audio(6).put_fields(&mut payload).unwrap();
    assert!(HostMsg::decode(tag::AUDIO, &payload).is_err());
    let mut payload = Vec::new();
    up(3).put_fields(&mut payload).unwrap();
    assert!(ClientMsg::decode(tag::UP, &payload).is_err());
}

// The messages of `the_version_handshake_is_frozen`, in the bytes of protocol 1.
#[rustfmt::skip]
const HELLO_1: [u8; 18] = [
    101, 13, 0, 0, 0,
    1, 0, 0, 0,
    1, 0, 0, 0,
    b'0', b'.', b'1', b'.', b'1',
];
/// A request to pair as protocol 1 wrote it (whether it shows the code, then its name).
#[rustfmt::skip]
const PAIR_BEGIN_1: [u8; 16] = [
    109, 11, 0, 0, 0, 1,
    b'M', b'e', b't', b'a', b' ', b'Q', b'u', b'e', b's', b't',
];
const WELCOME: [u8; 11] = [1, 6, 0, 0, 0, 2, 0, 0, 0, b'u', b'k'];
#[rustfmt::skip]
const INCOMPATIBLE: [u8; 14] = [
    17, 9, 0, 0, 0,
    2, 0, 0, 0,
    b'0', b'.', b'2', b'.', b'0',
];
const ERROR: [u8; 11] = [6, 6, 0, 0, 0, b'U', b'p', b'd', b'a', b't', b'e'];

/// The version handshake keeps the bytes of protocol 1 forever, so every version can
/// tell the user which side to update.
#[test]
fn the_version_handshake_is_frozen() {
    assert_eq!(
        ClientMsg::Hello {
            version: 0,
            min: 0,
            app: String::new()
        }
        .wire_tag(),
        tag::HELLO
    );
    let hello = ClientMsg::Hello {
        version: 1,
        min: 1,
        app: "0.1.1".into(),
    };
    assert_eq!(client_bytes(&hello), HELLO_1);
    assert_eq!(read_client(&HELLO_1).unwrap(), hello);
    assert_eq!(
        ClientMsg::read_first(&mut HELLO_1.as_slice()).unwrap(),
        Some(hello)
    );
    // What a headset from before protocol 2 may send first: a request to pair.
    let mut r = PAIR_BEGIN_1.as_slice();
    assert_eq!(ClientMsg::read_first(&mut r).unwrap(), None);
    assert!(r.is_empty(), "skipped whole");

    let welcome = HostMsg::Welcome {
        version: 2,
        language: "uk".into(),
    };
    assert_eq!(host_bytes(&welcome), WELCOME);
    assert_eq!(read_host(&WELCOME).unwrap(), welcome);

    let incompatible = HostMsg::Incompatible {
        protocol: 2,
        app: "0.2.0".into(),
    };
    assert_eq!(host_bytes(&incompatible), INCOMPATIBLE);
    assert_eq!(read_host(&INCOMPATIBLE).unwrap(), incompatible);

    let error = HostMsg::Error {
        text: "Update".into(),
    };
    assert_eq!(host_bytes(&error), ERROR);
    assert_eq!(read_host(&ERROR).unwrap(), error);
}

/// The fields a reader knows are read strictly; only what follows the last of them is
/// a tail it skips (see `messages_with_a_tail_read_the_same`).
#[test]
fn messages_are_read_strictly() {
    // A codec this build does not know, in a stream's start: after the id, the
    // generation and the size.
    let mut payload = Vec::new();
    HostMsg::StreamStart {
        id: DisplayId(1),
        generation: Gen(1),
        w: 640,
        h: 360,
        codec: Codec::H264,
    }
    .put_fields(&mut payload)
    .unwrap();
    payload[16] = 9;
    assert_wire(
        read_host(&framed(24, &payload)),
        WireError::UnknownTag {
            what: "Codec",
            tag: 9,
        },
    );
    // A boolean that is neither 0 nor 1.
    assert_wire(read_client(&framed(113, &[2])), WireError::BadBool(2));
    // `Option` with a tag other than 0 or 1.
    assert_wire(
        read_host(&framed(40, &[2, 0])),
        WireError::UnknownTag {
            what: "Option",
            tag: 2,
        },
    );
    // A text that is not UTF-8.
    assert_wire(
        read_host(&framed(70, &[2, 0, 0xff, 0xfe])),
        WireError::BadUtf8,
    );
    // Frozen text is UTF-8 too.
    assert_wire(read_host(&framed(6, &[0xc3])), WireError::BadUtf8);
    // An arrangement cut off in the middle of an entry: one row, one entry, half its id.
    assert_wire(
        read_client(&framed(160, &[1, 0, 1, 0, 7, 0])),
        WireError::Truncated,
    );
    // A known kind of request cut off in its fields: `SetScale` without its scale.
    let mut payload = Vec::new();
    ClientMsg::request(
        ReqId(1),
        Request::SetScale {
            id: DisplayId(3),
            scale: 150,
        },
    )
    .put_fields(&mut payload)
    .unwrap();
    payload.truncate(payload.len() - 1);
    assert_wire(read_client(&framed(106, &payload)), WireError::Truncated);
}

/// `bytes` (a whole message: tag, length, payload) with `tail` added after its fields,
/// the length counting it.
fn with_tail(bytes: &[u8], tail: &[u8]) -> Vec<u8> {
    let mut out = bytes.to_vec();
    let len = u32::from_le_bytes(out[1..5].try_into().unwrap()) + tail.len() as u32;
    out[1..5].copy_from_slice(&len.to_le_bytes());
    out.extend_from_slice(tail);
    out
}

/// A tail of `n` bytes, letters (so a frozen text that takes them is still UTF-8).
fn tail(n: usize) -> Vec<u8> {
    (0..n).map(|i| b'a' + (i % 26) as u8).collect()
}

/// Tags whose last field runs to the end of the payload: the frozen messages and the
/// media. They have no tail: bytes added are more of their data.
const HOST_TO_THE_END: [u8; 6] = [1, 6, 17, tag::FRAME, tag::AUDIO, 41];
const CLIENT_TO_THE_END: [u8; 2] = [tag::HELLO, tag::UP];

/// Every message but the frozen and the media ones, with bytes after its fields (a
/// newer peer's), reads as the same message: parts, requests and commands of a known
/// kind, replies, events.
#[test]
fn messages_with_a_tail_read_the_same() {
    for n in [1, 7, 300] {
        for m in host_samples() {
            if HOST_TO_THE_END.contains(&m.wire_tag()) {
                continue;
            }
            let bytes = with_tail(&host_bytes(&m), &tail(n));
            assert_eq!(read_host(&bytes).unwrap(), m, "{n} bytes after {m:?}");
        }
        for m in client_samples() {
            if CLIENT_TO_THE_END.contains(&m.wire_tag()) {
                continue;
            }
            let bytes = with_tail(&client_bytes(&m), &tail(n));
            assert_eq!(read_client(&bytes).unwrap(), m, "{n} bytes after {m:?}");
        }
    }
    // As this build's tests read them, they are not exact.
    let ping = HostMsg::Ping { seq: 1 };
    assert_eq!(
        HostMsg::decode_exact(3, &[1, 0, 0, 0, 9]),
        Err(WireError::Trailing(1))
    );
    assert_eq!(HostMsg::decode(3, &[1, 0, 0, 0, 9]), Ok(ping));
}

/// `PairResult`'s reason is late: an older PC's, which ends after the tag, reads as
/// none given, and an older headset skips it as a tail. A reason this build does not
/// know reads as `Other`.
#[test]
fn a_pair_result_without_its_reason_reads_as_none_given() {
    assert_eq!(
        HostMsg::decode_exact(12, &[0]),
        Ok(HostMsg::PairResult {
            tag: None,
            reason: 0
        })
    );
    let closed = HostMsg::PairResult {
        tag: None,
        reason: PairRefusal::Closed.code(),
    };
    assert_eq!(HostMsg::decode_exact(12, &[0, 2]), Ok(closed));
    for (code, refusal) in [
        (0, PairRefusal::Other),
        (1, PairRefusal::Busy),
        (2, PairRefusal::Closed),
        (9, PairRefusal::Other),
    ] {
        assert_eq!(PairRefusal::from_code(code), refusal, "{code}");
    }
}

/// The frozen and the media messages with bytes added: their data is longer by exactly
/// those bytes, where that is still data of the right kind (whole samples of sound, a
/// pointer's picture of its size); otherwise the message is refused.
#[test]
fn messages_to_the_end_take_more_bytes_as_data() {
    for n in [1, 7, 300] {
        let more = tail(n);
        for m in host_samples() {
            if !HOST_TO_THE_END.contains(&m.wire_tag()) {
                continue;
            }
            let read = read_host(&with_tail(&host_bytes(&m), &more));
            let longer = |data: &[u8]| [data, &more].concat();
            match m {
                HostMsg::Welcome { version, language } => assert_eq!(
                    read.unwrap(),
                    HostMsg::Welcome {
                        version,
                        language: language + std::str::from_utf8(&more).unwrap(),
                    }
                ),
                HostMsg::Error { text } => assert_eq!(
                    read.unwrap(),
                    HostMsg::Error {
                        text: text + std::str::from_utf8(&more).unwrap(),
                    }
                ),
                HostMsg::Incompatible { protocol, app } => assert_eq!(
                    read.unwrap(),
                    HostMsg::Incompatible {
                        protocol,
                        app: app + std::str::from_utf8(&more).unwrap(),
                    }
                ),
                HostMsg::Frame {
                    id,
                    generation,
                    seq,
                    keyframe,
                    pts_us,
                    data,
                } => assert_eq!(
                    read.unwrap(),
                    HostMsg::Frame {
                        id,
                        generation,
                        seq,
                        keyframe,
                        pts_us,
                        data: longer(&data),
                    }
                ),
                HostMsg::Audio { seq, at, pcm } if (pcm.len() + n).is_multiple_of(4) => {
                    assert_eq!(
                        read.unwrap(),
                        HostMsg::Audio {
                            seq,
                            at,
                            pcm: longer(&pcm),
                        }
                    );
                }
                HostMsg::Audio { .. } | HostMsg::CursorShape { .. } => assert!(
                    matches!(wire_error(&read.unwrap_err()), Some(WireError::Invalid(_))),
                    "{n} bytes more"
                ),
                other => panic!("{other:?} does not run to the end"),
            }
        }
        for m in client_samples() {
            let read = read_client(&with_tail(&client_bytes(&m), &more));
            match m {
                ClientMsg::Hello { version, min, app } => assert_eq!(
                    read.unwrap(),
                    ClientMsg::Hello {
                        version,
                        min,
                        app: app + std::str::from_utf8(&more).unwrap(),
                    }
                ),
                ClientMsg::Up { up, seq, at, data } if (data.len() + n).is_multiple_of(2) => {
                    assert_eq!(
                        read.unwrap(),
                        ClientMsg::Up {
                            up,
                            seq,
                            at,
                            data: [data.as_slice(), &more].concat(),
                        }
                    );
                }
                ClientMsg::Up { .. } => assert!(matches!(
                    wire_error(&read.unwrap_err()),
                    Some(WireError::Invalid(_))
                )),
                _ => {}
            }
        }
    }
}

/// A part with a tail inside `Snapshot` or `Open` (after its body's fields, within the
/// body's length) gives the same state; so does a tail after the list of parts.
#[test]
fn parts_with_a_tail_give_the_same_state() {
    let state = pc_state();
    let HostMsg::Snapshot { mut parts } = state.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    for part in &mut parts {
        part.body.extend_from_slice(&tail(5));
    }
    let snapshot = host_bytes(&HostMsg::Snapshot { parts });
    let HostMsg::Snapshot { parts: back } = read_host(&with_tail(&snapshot, &tail(9))).unwrap()
    else {
        panic!("not a snapshot")
    };
    assert_eq!(PcState::from_snapshot(&back).unwrap(), state);

    let headset = headset_state();
    let ClientMsg::Open { mut parts } = headset.open().unwrap() else {
        panic!("not Open")
    };
    parts[0].body.extend_from_slice(&tail(300));
    let open = client_bytes(&ClientMsg::Open { parts });
    let ClientMsg::Open { parts: back } = read_client(&with_tail(&open, &tail(1))).unwrap() else {
        panic!("not Open")
    };
    assert_eq!(HeadsetState::from_open(&back).unwrap(), headset);
}

/// A request or command of a known kind with a tail is that request; one of an unknown
/// kind is still unknown, its number kept; a failed reply with a tail is the same reply.
#[test]
fn requests_commands_and_replies_with_a_tail() {
    let request = ClientMsg::request(
        ReqId(4),
        Request::SetScale {
            id: DisplayId(3),
            scale: 150,
        },
    );
    let bytes = with_tail(&client_bytes(&request), &[1, 2, 3]);
    assert_eq!(read_client(&bytes).unwrap(), request);
    let unknown = ClientMsg::Request {
        req: ReqId(5),
        asked: Asked::Unknown { kind: 250 },
    };
    let bytes = with_tail(&client_bytes(&unknown), &[1, 2, 3]);
    assert_eq!(read_client(&bytes).unwrap(), unknown);
    let command = HostMsg::command(ReqId(6), Command::Recenter);
    let bytes = with_tail(&host_bytes(&command), &tail(7));
    assert_eq!(read_host(&bytes).unwrap(), command);
    let reply = ClientMsg::Reply {
        req: ReqId(6),
        outcome: Outcome::failed(ErrorCode::BAD_ARGUMENT, "no"),
    };
    let bytes = with_tail(&client_bytes(&reply), &tail(7));
    assert_eq!(read_client(&bytes).unwrap(), reply);
}

/// Inside a value without a length nothing may be added: a byte between the list of
/// displays and the primary one makes what follows misread, possibly silently.
#[test]
fn bytes_inside_a_message_are_not_a_tail() {
    let displays = pc_state().displays.unwrap();
    assert!(displays.primary.is_some());
    let inserted = |byte: u8| {
        let mut payload = Vec::new();
        wire::Limited::put(&displays.displays, &mut payload, MAX_DISPLAYS).unwrap();
        payload.push(byte);
        displays.primary.put(&mut payload).unwrap();
        displays.arranged.put(&mut payload).unwrap();
        read_host(&framed(20, &payload))
    };
    assert!(inserted(7).is_err());
    // Worse: a 0 reads as no primary display, the primary one (`1`, then 3 as a `u32`)
    // as `arranged`, and the rest becomes a tail. So nothing is ever put inside a
    // message, only after its fields.
    let misread = HostMsg::Displays {
        part: Displays {
            primary: None,
            arranged: u32::from_le_bytes([1, 3, 0, 0]),
            ..displays.clone()
        },
    };
    assert_eq!(inserted(0).unwrap(), misread);
}

/// A request of a kind this build does not know reads with its number, so it can be
/// answered: its fields are skipped.
#[test]
fn a_request_of_an_unknown_kind_keeps_its_number() {
    let mut payload = 77u32.to_le_bytes().to_vec();
    payload.extend_from_slice(&[250, 1, 2, 3, 4]);
    assert_eq!(
        read_client(&framed(106, &payload)).unwrap(),
        ClientMsg::Request {
            req: ReqId(77),
            asked: Asked::Unknown { kind: 250 },
        }
    );
}

#[test]
fn lists_cannot_hold_more_than_there_can_be() {
    let max = MAX_DISPLAYS;
    // One display more than a list may hold.
    let many = Displays {
        displays: (0..=max as u32)
            .map(|i| display(i, DisplayKind::Virtual))
            .collect(),
        primary: None,
        arranged: 0,
    };
    let mut payload = Vec::new();
    wire::Limited::put(&many.displays, &mut payload, usize::MAX).unwrap();
    payload.push(0);
    assert_wire(read_host(&framed(20, &payload)), too_long(max + 1, max));
    // 100 empty rows: small on the wire, but not an arrangement (after its `seq`).
    let mut payload = vec![1, 0, 0, 0, 100, 0];
    payload.extend(std::iter::repeat_n(0, 200));
    assert_wire(read_client(&framed(160, &payload)), too_long(100, max));
    // Each row within its limit, but 34 displays in all.
    let entry = |id| Placed {
        id: DisplayId(id),
        center: None,
        middle: None,
    };
    let row = |from: u32| Row {
        entries: (from..from + 17).map(entry).collect(),
    };
    let mut payload = vec![1, 0, 0, 0];
    wire::Limited::put(&vec![row(0), row(17)], &mut payload, max).unwrap();
    assert_wire(read_client(&framed(160, &payload)), too_long(34, max));
    // A display in two places.
    let twice = ClientMsg::Arrange {
        seq: 1,
        rows: vec![
            Row {
                entries: vec![entry(0), entry(1)],
            },
            Row {
                entries: vec![entry(1)],
            },
        ],
    };
    let err = read_client(&client_bytes(&twice)).unwrap_err();
    assert_eq!(wire_error(&err), Some(&WireError::Repeated(1)));
    // A name longer than a name may be.
    let mut payload = vec![1, 65, 0];
    payload.extend(std::iter::repeat_n(b'a', 65));
    assert_wire(read_client(&framed(108, &payload)), too_long(65, 64));
}

/// A message over its limits is not sent: an error for this connection, not a crash.
#[test]
fn a_message_over_its_limits_is_not_sent() {
    let too_many = HostMsg::Displays {
        part: Displays {
            displays: (0..=MAX_DISPLAYS as u32)
                .map(|i| display(i, DisplayKind::Virtual))
                .collect(),
            primary: None,
            arranged: 0,
        },
    };
    let mut out = Vec::new();
    let err = too_many.write(&mut out).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(
        wire_error(&err),
        Some(&WireError::TooLong {
            len: MAX_DISPLAYS + 1,
            max: MAX_DISPLAYS
        })
    );
    assert!(out.is_empty(), "nothing half written");
    let name = ClientMsg::PairBegin {
        headset_shows: true,
        name: "x".repeat(65),
    };
    let err = name.write(&mut out).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
}

/// A desktop notification of up to 8 KiB goes through whole; a longer one is not
/// sent, and not read.
#[test]
fn a_long_notice_goes_through() {
    assert_eq!(MAX_TEXT, 8 * 1024);
    for len in [4 * 1024, MAX_TEXT] {
        let notice = HostMsg::Notice {
            text: "n".repeat(len),
        };
        assert_eq!(
            read_host(&host_bytes(&notice)).unwrap(),
            notice,
            "{len} bytes"
        );
    }
    let too_long_notice = HostMsg::Notice {
        text: "n".repeat(MAX_TEXT + 1),
    };
    let err = too_long_notice.write(&mut Vec::new()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidInput);
    let mut payload = Vec::new();
    wire::Limited::put(&"n".repeat(MAX_TEXT + 1), &mut payload, usize::MAX).unwrap();
    assert_wire(
        read_host(&framed(70, &payload)),
        too_long(MAX_TEXT + 1, MAX_TEXT),
    );
}

/// What the PC sets aside for a headset: one message of 64 KiB before the session;
/// in it messages of up to 1 MiB on 32 lanes, 4 MiB of them at once.
#[test]
fn what_a_pc_accepts_from_a_headset() {
    assert_eq!(
        ClientMsg::limits(false),
        Limits {
            message: 64 * 1024,
            lanes: 1,
            in_flight: 64 * 1024,
        }
    );
    assert_eq!(
        ClientMsg::limits(true),
        Limits {
            message: 1024 * 1024,
            lanes: 32,
            in_flight: 4 * 1024 * 1024,
        }
    );
    // The first packet of a message of `len` bytes in `lane`, the rest to come.
    let first = |lane: u8, len: u32| {
        let mut record = vec![1, lane, 133];
        record.extend_from_slice(&len.to_le_bytes());
        record.push(0);
        record
    };
    let too_large = |asm: &mut Assembler, len: u32| {
        matches!(
            asm.push(&first(2, len)),
            Err(packet::PacketError::TooLarge { .. })
        )
    };
    let mut before = ClientMsg::assembler();
    assert!(too_large(&mut before, 64 * 1024 + 1));
    assert_eq!(before.push(&first(2, 64 * 1024)), Ok(None));
    let mut session = ClientMsg::assembler();
    session.set_limits(ClientMsg::limits(true));
    assert!(too_large(&mut session, 1024 * 1024 + 1));
    for lane in 2..6 {
        assert_eq!(session.push(&first(lane, 1024 * 1024)), Ok(None));
    }
    assert!(matches!(
        session.push(&first(6, 2)),
        Err(packet::PacketError::TooMuchAtOnce { .. })
    ));
}

/// The limits of 0.2.0 that later versions may need more of: a language tag of 35
/// bytes, 255 profiles, a path of 4096 bytes. One more is refused.
#[test]
fn limits_with_room_to_grow() {
    use crate::state::{MAX_LANGUAGE, MAX_PROFILES};
    assert_eq!(
        (MAX_LANGUAGE, MAX_PROFILES, request::MAX_PATH),
        (35, 255, 4096)
    );
    let info = |language: String| HostMsg::PcInfo {
        part: PcInfo {
            language,
            ..pc_state().info.unwrap()
        },
    };
    let ok = info("x".repeat(35));
    assert_eq!(read_host(&host_bytes(&ok)).unwrap(), ok);
    assert!(info("x".repeat(36)).write(&mut Vec::new()).is_err());
    let profiles = |n: usize| ClientMsg::Profiles {
        part: Profiles {
            list: vec![ProfileName::default(); n],
            active: Some(254),
        },
    };
    let ok = profiles(255);
    assert_eq!(read_client(&client_bytes(&ok)).unwrap(), ok);
    assert!(profiles(256).write(&mut Vec::new()).is_err());
    let saved = HostMsg::Reply {
        req: ReqId(1),
        outcome: Outcome::Saved {
            path: "/".repeat(4096),
        },
    };
    assert_eq!(read_host(&host_bytes(&saved)).unwrap(), saved);
    let longer = HostMsg::Reply {
        req: ReqId(1),
        outcome: Outcome::Saved {
            path: "/".repeat(4097),
        },
    };
    assert!(longer.write(&mut Vec::new()).is_err());
}

/// Before the session is open the PC is not trusted yet: its messages are kept small.
#[test]
fn a_pc_message_before_the_session_cannot_be_huge() {
    let big = host_bytes(&HostMsg::Error {
        text: "x".repeat(100 * 1024),
    });
    assert!(host_read(&mut big.as_slice()).is_ok());
    let err = HostMsg::read_setup(&mut big.as_slice()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    let required = host_bytes(&HostMsg::PairingRequired);
    assert_eq!(
        HostMsg::read_setup(&mut required.as_slice()).unwrap(),
        HostMsg::PairingRequired
    );
}

#[test]
fn a_headset_message_cannot_be_huge() {
    let mut big = vec![133];
    big.extend_from_slice(&((1u32 << 16) + 1).to_le_bytes());
    big.extend(std::iter::repeat_n(0u8, (1 << 16) + 1));
    let too_large = |big: &[u8]| {
        let err = client_read(&mut &big[..]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert_eq!(err.to_string(), "message too large");
    };
    too_large(&big);
    // Not even one this build would skip.
    big[0] = 250;
    too_large(&big);
}

/// A message from a newer peer is skipped and the next one still reads.
#[test]
fn skips_unknown_messages() {
    let focus = HostMsg::Focus {
        part: Focus {
            display: Some(DisplayId(1)),
        },
    };
    let mut buf = framed(250, &[1, 2, 3]);
    focus.write(&mut buf).unwrap();
    let mut r = buf.as_slice();
    assert_eq!(host_read(&mut r).unwrap(), focus);
    assert!(r.is_empty());

    let mut buf = framed(251, &[7; 10]);
    let end = ClientMsg::UpEnd { up: 1 };
    end.write(&mut buf).unwrap();
    let mut r = buf.as_slice();
    assert_eq!(client_read(&mut r).unwrap(), end);
    // An unknown message cut off is an error, not a skip past the end.
    let err = host_read(&mut framed(250, &[1, 2, 3])[..6].as_ref()).unwrap_err();
    assert_eq!(err.kind(), io::ErrorKind::UnexpectedEof);
}

/// A goodbye with a reason this build does not know reads as "other": new reasons
/// need no new protocol version.
#[test]
fn goodbye_reasons_round_trip_and_unknown_ones_read_as_other() {
    for r in [
        PcGoodbye::Other,
        PcGoodbye::Quit,
        PcGoodbye::TakenOff,
        PcGoodbye::Forgotten,
        PcGoodbye::Replaced,
        PcGoodbye::StoppedOnPc,
        PcGoodbye::Failed,
    ] {
        assert_eq!(PcGoodbye::from_code(r.code()), r);
    }
    for r in [
        HeadsetGoodbye::Other,
        HeadsetGoodbye::Quit,
        HeadsetGoodbye::OtherPc,
        HeadsetGoodbye::Forgotten,
    ] {
        assert_eq!(HeadsetGoodbye::from_code(r.code()), r);
    }
    let unknown = read_host(&framed(5, &[200])).unwrap();
    assert_eq!(unknown, HostMsg::Goodbye { reason: 200 });
    assert_eq!(PcGoodbye::from_code(200), PcGoodbye::Other);
    assert_eq!(HeadsetGoodbye::from_code(9), HeadsetGoodbye::Other);
    assert_eq!((PcGoodbye::Quit.code(), PcGoodbye::Failed.code()), (1, 20));
    assert_eq!(PcGoodbye::TakenOff.code(), 10);
    assert_eq!(HeadsetGoodbye::Forgotten.code(), 2);
}

#[test]
fn version_ranges() {
    assert!(compatible(PROTOCOL_VERSION, MIN_PROTOCOL));
    // A newer peer that still understands us.
    assert!(compatible(PROTOCOL_VERSION + 3, PROTOCOL_VERSION));
    // A newer peer that dropped what we speak.
    assert!(!compatible(PROTOCOL_VERSION + 3, PROTOCOL_VERSION + 1));
    // An older peer than we still support: 0.1.x speaks protocol 1.
    assert!(!compatible(MIN_PROTOCOL - 1, 0));
    assert!(!compatible(1, 1));
}

/// Development builds carry the revision of their messages in their app version, and
/// only the same revision reads them; which side is newer goes by it too.
#[test]
fn development_revisions() {
    let ours = app_version("0.2.0");
    assert_eq!(revision_of(&ours), PROTO_REVISION);
    assert!(same_revision(&ours));
    assert_eq!(revision_of("0.2.0-dev+p7"), Some(7));
    assert_eq!(revision_of("0.2.0"), None);
    assert_eq!(revision_of("0.2.0-dev+px"), None);
    assert_eq!(revision_of("0.2.0-dev+p7r64"), Some(7));
    if let Some(n) = PROTO_REVISION {
        let often = cfg!(feature = "rekey-often");
        let mark = if often { "r64" } else { "" };
        assert_eq!(ours, format!("0.2.0-dev+p{n}{mark}"));
        assert!(!same_revision(&format!("0.2.0-dev+p{}{mark}", n + 1)));
        // Keys that change every 64 records (the end-to-end build) and every 2^20 do
        // not meet: each turns the other away.
        let other = if often { "" } else { "r64" };
        assert!(!same_revision(&format!("0.2.0-dev+p{n}{other}")));
        assert!(!same_revision(&format!("0.2.0-dev+p{n}r65536")));
        assert!(!peer_is_newer(
            PROTOCOL_VERSION,
            &format!("0.2.0-dev+p{n}{other}")
        ));
        assert!(
            !same_revision("0.2.0"),
            "a released build reads other messages"
        );
        assert!(peer_is_newer(
            PROTOCOL_VERSION,
            &format!("0.2.0-dev+p{}", n + 1)
        ));
        assert!(!peer_is_newer(
            PROTOCOL_VERSION,
            &format!("0.2.0-dev+p{}", n - 1)
        ));
    }
    assert!(peer_is_newer(PROTOCOL_VERSION + 1, "9.0.0"));
    assert!(!peer_is_newer(PROTOCOL_VERSION - 1, "0.1.3"));
    // A released build turns every development build away (whose messages may differ
    // from the released ones), and takes released ones.
    assert!(same_revision_as(None, "0.2.0"));
    assert!(same_revision_as(None, "0.2.1"));
    assert!(!same_revision_as(None, "0.2.0-dev+p8"));
    assert!(!same_revision_as(None, "0.3.0-dev+p1r64"));
    // A development build takes only its own revision.
    let mark = if cfg!(feature = "rekey-often") {
        "r64"
    } else {
        ""
    };
    assert!(same_revision_as(Some(8), &format!("0.2.0-dev+p8{mark}")));
    assert!(!same_revision_as(Some(8), &format!("0.2.0-dev+p7{mark}")));
    assert!(!same_revision_as(Some(8), "0.2.0"));
}

/// Every tag lies in its area (the headset's the PC's area plus 100), the frozen
/// handshake keeps the tags protocol 1 has, and the tags kept for a longer number are
/// no message's; a reader skips those as any tag it does not know.
#[test]
fn tags_lie_in_their_areas() {
    let areas = [
        area::SESSION,
        area::DISPLAYS,
        area::INPUT,
        area::SOUND,
        area::LAYOUT,
        area::WINDOWS,
        area::MULTI_PC,
        area::DIAGNOSTICS,
    ];
    for tag in HostMsg::TAGS {
        assert!(areas.iter().any(|a| a.contains(tag)), "PC tag {tag}");
    }
    for tag in ClientMsg::TAGS {
        let pc = tag - area::HEADSET;
        assert!(areas.iter().any(|a| a.contains(&pc)), "headset tag {tag}");
    }
    let tag_of = |m: &HostMsg| m.wire_tag();
    for (msg, area) in [
        (HostMsg::Ping { seq: 0 }, area::SESSION),
        (
            HostMsg::Focus {
                part: Focus { display: None },
            },
            area::INPUT,
        ),
        (
            HostMsg::Notice {
                text: String::new(),
            },
            area::WINDOWS,
        ),
        (
            HostMsg::StreamEnd {
                id: DisplayId(1),
                generation: Gen(1),
            },
            area::DISPLAYS,
        ),
    ] {
        assert!(area.contains(&tag_of(&msg)), "{msg:?}");
    }
    assert!(area::SOUND.contains(&tag::AUDIO));
    assert!(area::DISPLAYS.contains(&tag::FRAME));
    // What protocol 1 knows, so any version says which side to update.
    assert_eq!(tag::HELLO, 101);
    assert_eq!(
        (
            tag_of(&HostMsg::Welcome {
                version: 2,
                language: String::new()
            }),
            tag_of(&HostMsg::Error {
                text: String::new()
            }),
            tag_of(&HostMsg::Incompatible {
                protocol: 2,
                app: String::new()
            }),
        ),
        (1, 6, 17)
    );
    assert_eq!(
        (RESERVED_HOST_TAGS, RESERVED_CLIENT_TAGS),
        (&[100][..], &[255][..])
    );
    for tag in RESERVED_HOST_TAGS {
        assert!(!HostMsg::TAGS.contains(tag), "PC tag {tag} is reserved");
    }
    for tag in RESERVED_CLIENT_TAGS {
        assert!(
            !ClientMsg::TAGS.contains(tag),
            "headset tag {tag} is reserved"
        );
    }
    let mut buf = framed(100, &[1, 0, 2]);
    HostMsg::Ping { seq: 1 }.write(&mut buf).unwrap();
    assert_eq!(
        host_read(&mut buf.as_slice()).unwrap(),
        HostMsg::Ping { seq: 1 }
    );
}

/// A snapshot holds every part, read by the same code as the part on its own: the
/// state from it is the state the parts make one by one. A part this build does not
/// know is skipped; one twice is an error.
#[test]
fn a_snapshot_is_the_parts_together() {
    let state = pc_state();
    let HostMsg::Snapshot { parts } = state.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    assert_eq!(parts[0].tag, 20, "the displays first");
    assert_eq!(PcState::from_snapshot(&parts).unwrap(), state);
    let mut one_by_one = PcState::default();
    for msg in state.parts() {
        let bytes = host_bytes(&msg);
        assert_eq!(one_by_one.apply(&read_host(&bytes).unwrap()), Ok(true));
    }
    assert_eq!(one_by_one, state);
    // Read back through the wire, whole.
    let HostMsg::Snapshot { parts: back } =
        read_host(&host_bytes(&state.snapshot().unwrap())).unwrap()
    else {
        panic!("not a snapshot")
    };
    assert_eq!(PcState::from_snapshot(&back).unwrap(), state);
    // A newer PC's part, and a message that is not a part, are skipped.
    let mut more = parts.clone();
    more.insert(
        1,
        Part {
            tag: 250,
            body: vec![1, 2, 3],
        },
    );
    more.push(Part {
        tag: 25,
        body: vec![0; 4],
    });
    assert_eq!(PcState::from_snapshot(&more).unwrap(), state);
    let mut twice = parts.clone();
    twice.push(parts[0].clone());
    assert!(PcState::from_snapshot(&twice).is_err());
    // Only what changed goes, the displays first.
    let mut moved = state.clone();
    moved.focus = Some(Focus {
        display: Some(DisplayId(3)),
    });
    moved.displays.as_mut().unwrap().primary = None;
    let changed: Vec<u8> = moved
        .changed(&state)
        .iter()
        .map(HostMsg::wire_tag)
        .collect();
    assert_eq!(changed, [20, 40]);
    assert!(state.changed(&state).is_empty());
}

/// The headset's state comes the same way in `Open`, which must name what it can do.
#[test]
fn open_is_the_headsets_parts_together() {
    let state = headset_state();
    let ClientMsg::Open { parts } = read_client(&client_bytes(&state.open().unwrap())).unwrap()
    else {
        panic!("not Open")
    };
    assert_eq!(HeadsetState::from_open(&parts).unwrap(), state);
    let no_caps = HeadsetState {
        caps: None,
        ..state
    };
    let ClientMsg::Open { parts } = no_caps.open().unwrap() else {
        panic!("not Open")
    };
    assert!(HeadsetState::from_open(&parts).is_err());
}

/// A part is checked and kept by reference, the message left to its reader; a
/// message that is not a part is left whole, and a part the state refuses changes
/// nothing.
#[test]
fn a_part_is_kept_from_a_reference() {
    let full = pc_state();
    let mut state = PcState::default();
    for msg in full.parts() {
        assert_eq!(state.apply(&msg), Ok(true));
    }
    assert_eq!(state, full);
    let ping = HostMsg::Ping { seq: 7 };
    assert_eq!(state.apply(&ping), Ok(false));
    assert_eq!(state.take(ping.clone()), Ok(Some(ping)));
    let stray = HostMsg::Focus {
        part: Focus {
            display: Some(DisplayId(55)),
        },
    };
    assert!(state.apply(&stray).is_err());
    assert!(state.take(stray).is_err());
    assert_eq!(state, full);
}

/// `Focus` and `SoundFrom` are among the ids of `Displays` or none, and the host sends
/// `Displays` first: a display named before any list is a state that cannot be true,
/// refused the same as one the list lacks.
#[test]
fn a_display_is_named_only_after_the_displays() {
    let named = |id| {
        [
            HostMsg::Focus {
                part: Focus { display: Some(id) },
            },
            HostMsg::SoundFrom {
                part: SoundFrom { display: Some(id) },
            },
        ]
    };
    let nothing = |display| {
        [
            HostMsg::Focus {
                part: Focus { display },
            },
            HostMsg::SoundFrom {
                part: SoundFrom { display },
            },
        ]
    };
    // Before any `Displays`, a display is refused and nothing changes, and none is fine.
    let mut state = PcState::default();
    for msg in named(DisplayId(100)) {
        assert!(state.apply(&msg).is_err());
        assert!(state.take(msg).is_err());
        assert_eq!(state, PcState::default());
    }
    for msg in nothing(None) {
        assert_eq!(state.apply(&msg), Ok(true));
    }
    // After them, the normal order: the ones they list are taken, the others not.
    let full = pc_state();
    let displays = HostMsg::Displays {
        part: full.displays.clone().unwrap(),
    };
    assert_eq!(state.apply(&displays), Ok(true));
    for msg in named(DisplayId(100)) {
        assert_eq!(state.apply(&msg), Ok(true));
    }
    for msg in named(DisplayId(55)) {
        assert!(state.apply(&msg).is_err());
    }

    // The same in a `Snapshot`: without `Displays`, and with them after the part.
    let HostMsg::Snapshot { parts } = full.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    assert_eq!(PcState::from_snapshot(&parts).unwrap(), full);
    let (displays, rest): (Vec<Part>, Vec<Part>) = parts.iter().cloned().partition(|p| p.tag == 20);
    assert_eq!(displays.len(), 1);
    assert!(PcState::from_snapshot(&rest).is_err());
    let mut late = rest.clone();
    late.extend(displays);
    assert!(rest.iter().any(|p| p.tag == 40));
    assert!(PcState::from_snapshot(&late).is_err());
    // A host that names no display has nothing to list.
    let mut none = full;
    none.displays = None;
    none.focus = Some(Focus { display: None });
    none.sound_from = Some(SoundFrom { display: None });
    let HostMsg::Snapshot { parts } = none.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    assert_eq!(PcState::from_snapshot(&parts).unwrap(), none);
}

/// What the other side says is checked: breaking the protocol's rules ends the
/// session like a message that does not parse.
#[test]
fn values_breaking_the_rules_are_refused() {
    let mut state = pc_state();
    // A primary display that is not listed.
    state.displays.as_mut().unwrap().primary = Some(DisplayId(55));
    let msg = HostMsg::Displays {
        part: state.displays.clone().unwrap(),
    };
    assert!(matches!(
        wire_error(&read_host(&host_bytes(&msg)).unwrap_err()),
        Some(WireError::Invalid(_))
    ));
    // The mouse on a display that is not listed.
    let mut state = pc_state();
    state.focus = Some(Focus {
        display: Some(DisplayId(55)),
    });
    let HostMsg::Snapshot { parts } = state.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    assert!(PcState::from_snapshot(&parts).is_err());
    // A volume over 100 %, a microphone the PC does not take.
    let loud = ClientMsg::Volume {
        part: Volume {
            level: 101,
            muted: false,
            seq: 0,
            ask: 0,
        },
    };
    assert!(read_client(&client_bytes(&loud)).is_err());
    let odd = ClientMsg::UpStart {
        up: 0,
        kind: UpKind::Mic,
        format: UpFormat::Pcm16 {
            rate: 44_100,
            channels: 1,
        },
    };
    assert!(read_client(&client_bytes(&odd)).is_err());
    // A decoder of no size.
    let mut caps = headset_state().caps.unwrap();
    caps.decoders[0].max_h = 0;
    let msg = ClientMsg::HeadsetCaps { part: caps };
    assert!(read_client(&client_bytes(&msg)).is_err());
}

/// A look of the pointer must be numbered, of a size within 256 pixels each way, with
/// its point on the picture and four bytes for each pixel: anything else ends the
/// session like a message that does not parse. The largest one goes through.
#[test]
fn a_pointer_look_is_checked() {
    let shape = |shape, w: u16, h: u16, hot: (u16, u16), bytes: usize| HostMsg::CursorShape {
        shape,
        w,
        h,
        hot_x: hot.0,
        hot_y: hot.1,
        rgba: vec![0xff; bytes],
    };
    let largest = shape(7, 256, 256, (255, 255), 256 * 256 * 4);
    assert_eq!(read_host(&host_bytes(&largest)).unwrap(), largest);
    for bad in [
        shape(0, 32, 32, (0, 0), 32 * 32 * 4),
        shape(7, 0, 32, (0, 0), 0),
        shape(7, 257, 1, (0, 0), 257 * 4),
        shape(7, 32, 32, (32, 0), 32 * 32 * 4),
        shape(7, 32, 32, (0, 32), 32 * 32 * 4),
        shape(7, 32, 32, (0, 0), 32 * 32 * 4 - 1),
    ] {
        assert!(
            matches!(
                wire_error(&read_host(&host_bytes(&bad)).unwrap_err()),
                Some(WireError::Invalid(_))
            ),
            "{bad:?}"
        );
    }
    // An older headset skips both, and reads on.
    let at = HostMsg::CursorAt {
        display: Some(DisplayId(1)),
        u: 1,
        v: 2,
        shape: 7,
    };
    for (tag, msg) in [(41, &largest), (42, &at)] {
        assert_eq!(msg.wire_tag(), tag);
    }
    let focus = HostMsg::Focus {
        part: Focus { display: None },
    };
    let mut payload = Vec::new();
    at.put_fields(&mut payload).unwrap();
    let mut buf = framed(250, &payload);
    focus.write(&mut buf).unwrap();
    assert_eq!(host_read(&mut buf.as_slice()).unwrap(), focus);
}

/// The largest snapshot (32 displays with the longest texts) is far below a frame:
/// a check that nothing in it grows out of proportion.
#[test]
fn the_largest_snapshot_is_small() {
    let mut state = pc_state();
    let window = Display {
        kind: DisplayKind::Window {
            title: "t".repeat(state::MAX_TITLE),
        },
        name: "n".repeat(state::MAX_DISPLAY_NAME),
        state: DisplayState::Failed {
            error: ErrorCode::OTHER,
            detail: "d".repeat(MAX_DETAIL),
        },
        ..display(0, DisplayKind::Virtual)
    };
    state.displays = Some(Displays {
        displays: (0..MAX_DISPLAYS as u32)
            .map(|i| Display {
                id: DisplayId(i),
                ..window.clone()
            })
            .collect(),
        primary: None,
        arranged: u32::MAX,
    });
    state.focus = None;
    let bytes = host_bytes(&state.snapshot().unwrap());
    assert!(bytes.len() < 32 * 1024, "{} bytes", bytes.len());
}

/// The parts and requests of "Auto" (feature 17) are additions: an older headset
/// skips the part, and an older PC reads the requests as kinds it does not know.
#[test]
fn auto_scale_is_additive() {
    use crate::request::Asked;
    use crate::wire::{decode, encode};
    let part = HostMsg::ScaleAuto {
        part: state::ScaleAuto {
            auto: vec![DisplayId(3), DisplayId(9)],
        },
    };
    let bytes = host_bytes(&part);
    assert_eq!(bytes[0], 23);
    assert_eq!(read_host(&bytes).unwrap(), part);
    let mut state = PcState::default();
    assert_eq!(state.take(part).unwrap(), None);
    assert!(state.scale_auto.as_ref().unwrap().has(DisplayId(9)));
    assert!(!state.scale_auto.unwrap().has(DisplayId(4)));
    for (asked, kind) in [
        (
            Request::AutoScale {
                id: DisplayId(3),
                scale: 125,
            },
            7,
        ),
        (
            Request::SetScaleAuto {
                id: DisplayId(3),
                on: false,
            },
            8,
        ),
    ] {
        let bytes = encode(&Asked::Known(asked.clone())).unwrap();
        assert_eq!(bytes[0], kind);
        assert_eq!(
            decode::<Asked<Request>>(&bytes).unwrap(),
            Asked::Known(asked)
        );
    }
    assert_eq!(state::caps::pc::SCALE_IN_PLACE, Feature(22));
}

/// Input from the headset (feature 15) is an addition: new tags from 145, never retired
/// ones, which an older PC skips, reading on; a button or a phase this build does not
/// know is refused (a newer one comes with a capability of its own).
#[test]
fn input_from_the_headset_is_additive() {
    use input::{Button, TouchPhase};
    assert_eq!(state::caps::pc::INPUT, Feature(42));
    let button = ClientMsg::MouseButton {
        id: DisplayId(1),
        u: 2,
        v: 3,
        button: Button::Left,
        down: false,
    };
    let scroll = ClientMsg::MouseScroll {
        id: DisplayId(1),
        dx: 0,
        dy: -input::SCROLL_NOTCH,
    };
    let touch = ClientMsg::Touch {
        id: DisplayId(1),
        slot: 0,
        u: 4,
        v: 5,
        phase: TouchPhase::Down,
    };
    for (tag, msg) in [(142, &button), (143, &scroll), (144, &touch)] {
        assert_eq!(msg.wire_tag(), tag);
        assert_eq!(read_client(&client_bytes(msg)).unwrap(), *msg);
    }
    let to = ClientMsg::MouseTo {
        id: DisplayId(1),
        u: 2,
        v: 3,
    };
    let tags = [&to, &button, &scroll, &touch].map(ClientMsg::wire_tag);
    assert_eq!(tags, ClientMsg::INPUT_TAGS);
    // id, u, v, then a button numbered 9.
    let mut bytes = client_bytes(&button);
    let at = bytes.len() - 2;
    bytes[at] = 9;
    assert!(read_client(&bytes).is_err());
    let mut bytes = client_bytes(&touch);
    *bytes.last_mut().unwrap() = 4;
    assert!(read_client(&bytes).is_err());
}

/// A message encoded into the body of one sent before is the same message, in that
/// body's memory.
#[test]
fn encoding_into_a_used_body_is_the_same() {
    let touch = ClientMsg::Touch {
        id: DisplayId(7),
        slot: 1,
        u: 40_000,
        v: 9,
        phase: TouchPhase::Move,
    };
    let fresh = touch.clone().encode().unwrap();
    let mut used = Vec::with_capacity(64);
    used.extend_from_slice(b"what an earlier message was");
    let at = used.as_ptr();
    let again = touch.encode_into(used).unwrap();
    assert_eq!(again, fresh);
    let body = again.into_body();
    assert_eq!(body.as_ptr(), at, "the same memory");
}

/// The numbers of the camera and the poses (features, a right, kinds and formats of
/// up streams) are kept: nothing of this build has them.
#[test]
fn reserved_numbers_stay_unused() {
    use crate::state::caps::{self, RESERVED_HEADSET_FEATURES, RESERVED_PC_FEATURES};
    use crate::state::{RESERVED_PERMS, RESERVED_UP_FORMATS, RESERVED_UP_KINDS, perms};
    assert_eq!(
        (RESERVED_PC_FEATURES, RESERVED_HEADSET_FEATURES),
        ([63, 64], [62, 63])
    );
    assert_eq!(RESERVED_PERMS, 1 << 17);
    assert_eq!((RESERVED_UP_KINDS, RESERVED_UP_FORMATS), ([1, 2], [1, 2]));
    let pc = [
        caps::pc::MOVE_MOUSE,
        caps::pc::SCREENSHOT_ONE,
        caps::pc::WINDOWS,
        caps::pc::PHYSICAL,
        caps::pc::VOLUME,
        caps::pc::NOTIFICATIONS,
        caps::pc::SOUND_FROM,
        caps::pc::COMMANDS,
        caps::pc::NO_LIMITS,
        caps::pc::SCALE,
        caps::pc::MIC,
        caps::pc::GAZE,
        caps::pc::INPUT,
        caps::pc::CURSOR,
        caps::pc::SCALE_IN_PLACE,
    ];
    let headset = [
        caps::headset::COMMANDS,
        caps::headset::VOLUME,
        caps::headset::MIC,
        caps::headset::GAZE,
        caps::headset::PHYSICAL,
        caps::headset::WINDOWS,
        caps::headset::ROWS_UP,
        caps::headset::CURSOR,
        caps::headset::SCENE,
    ];
    for f in pc {
        assert!(!RESERVED_PC_FEATURES.contains(&f.0), "PC feature {}", f.0);
    }
    for f in headset {
        assert!(
            !RESERVED_HEADSET_FEATURES.contains(&f.0),
            "headset feature {}",
            f.0
        );
    }
    assert_eq!(perms::ALL & RESERVED_PERMS, 0);
    for v in RESERVED_UP_KINDS {
        assert!(!UpKind::TAGS.contains(&v));
        assert!(wire::decode::<UpKind>(&[v]).is_err());
    }
    for v in RESERVED_UP_FORMATS {
        assert!(!UpFormat::TAGS.contains(&v));
    }
}

/// What lets a value of an enum go on the wire (see `PROTOCOL.md`, "Capabilities").
#[derive(Debug, Clone, Copy)]
enum Gate {
    /// Every peer of protocol 2 reads it.
    Always,
    /// Only to a PC that names the feature.
    Pc(Feature),
    /// Only to a headset that names the feature.
    Headset(Feature),
    /// Only to a PC and a headset that both name theirs.
    Both(Feature, Feature),
    /// Only to a headset whose decoders name the codec.
    Decoder,
    /// Only in the reply to the kind of request or command that gives it.
    Kind,
}

/// Every value of every enum of the messages has a row: what lets it go on the wire,
/// and what the sender does instead. A value added without a row fails here, so a new
/// one cannot slip onto the wire to a peer that refuses it (an unknown value of an
/// enum ends the session).
#[test]
fn every_enum_value_has_a_capability_and_a_fallback() {
    use crate::request::Primary;
    use crate::state::caps::{headset as h, pc};
    use crate::state::{DisplayKind, DisplayState, MicDevice};
    use input::{Button, TouchPhase};
    let none = "";
    #[rustfmt::skip]
    let table: &[(&str, &[u8], u8, Gate, &str)] = &[
        ("Codec", Codec::TAGS, 0, Gate::Always, none),
        ("Codec", Codec::TAGS, 1, Gate::Decoder, "not offered, no stream in it"),
        ("Codec", Codec::TAGS, 2, Gate::Decoder, "not offered, no stream in it"),
        ("DisplayKind", DisplayKind::TAGS, 0, Gate::Always, none),
        ("DisplayKind", DisplayKind::TAGS, 1, Gate::Headset(h::WINDOWS), "not listed, UNSUPPORTED"),
        ("DisplayKind", DisplayKind::TAGS, 2, Gate::Headset(h::PHYSICAL), "not listed"),
        ("DisplayState", DisplayState::TAGS, 0, Gate::Always, none),
        ("DisplayState", DisplayState::TAGS, 1, Gate::Always, none),
        ("DisplayState", DisplayState::TAGS, 2, Gate::Always, none),
        ("DisplayState", DisplayState::TAGS, 3, Gate::Headset(h::PHYSICAL), "displays of the PC not listed"),
        ("DisplayState", DisplayState::TAGS, 4, Gate::Always, none),
        ("MicDevice", MicDevice::TAGS, 0, Gate::Always, none),
        ("MicDevice", MicDevice::TAGS, 1, Gate::Always, none),
        ("MicDevice", MicDevice::TAGS, 2, Gate::Always, none),
        ("UpKind", UpKind::TAGS, 0, Gate::Both(pc::MIC, h::MIC), "no UpWanted, no microphone"),
        ("UpFormat", UpFormat::TAGS, 0, Gate::Both(pc::MIC, h::MIC), "no microphone"),
        ("Button", Button::TAGS, 0, Gate::Pc(pc::INPUT), "only the mouse moved"),
        ("Button", Button::TAGS, 1, Gate::Pc(pc::INPUT), "only the mouse moved"),
        ("Button", Button::TAGS, 2, Gate::Pc(pc::INPUT), "only the mouse moved"),
        ("Button", Button::TAGS, 3, Gate::Pc(pc::INPUT), "only the mouse moved"),
        ("Button", Button::TAGS, 4, Gate::Pc(pc::INPUT), "only the mouse moved"),
        ("TouchPhase", TouchPhase::TAGS, 0, Gate::Pc(pc::INPUT), "no touch sent"),
        ("TouchPhase", TouchPhase::TAGS, 1, Gate::Pc(pc::INPUT), "no touch sent"),
        ("TouchPhase", TouchPhase::TAGS, 2, Gate::Pc(pc::INPUT), "no touch sent"),
        ("TouchPhase", TouchPhase::TAGS, 3, Gate::Pc(pc::INPUT), "no touch sent"),
        ("Primary", Primary::TAGS, 0, Gate::Always, none),
        ("Primary", Primary::TAGS, 1, Gate::Headset(h::PHYSICAL), "not sent: no display of the PC listed"),
        ("Outcome", Outcome::TAGS, 0, Gate::Kind, none),
        ("Outcome", Outcome::TAGS, 1, Gate::Kind, none),
        ("Outcome", Outcome::TAGS, 2, Gate::Kind, none),
        ("Outcome", Outcome::TAGS, 3, Gate::Kind, none),
        ("Outcome", Outcome::TAGS, 4, Gate::Kind, none),
        ("Outcome", Outcome::TAGS, 5, Gate::Always, none),
    ];
    let mut enums: Vec<(&str, &[u8])> = table
        .iter()
        .map(|(name, tags, ..)| (*name, *tags))
        .collect();
    enums.dedup_by_key(|(name, _)| *name);
    for (name, tags) in enums {
        let mut rows: Vec<u8> = table
            .iter()
            .filter(|(n, ..)| *n == name)
            .map(|(_, _, value, ..)| *value)
            .collect();
        rows.sort_unstable();
        let mut all = tags.to_vec();
        all.sort_unstable();
        assert_eq!(rows, all, "a row for every value of {name}");
    }
    // A gated value says what happens without the capability, and its capability is
    // one there is.
    for (name, _, value, gate, fallback) in table {
        let gated = match *gate {
            Gate::Pc(f) | Gate::Headset(f) => (1..=159).contains(&f.0),
            Gate::Both(pc, headset) => pc.0 > 0 && headset.0 > 0,
            Gate::Decoder => true,
            Gate::Always | Gate::Kind => false,
        };
        assert_eq!(gated, !fallback.is_empty(), "{name} {value}: {gate:?}");
    }
}

/// A small random number generator, the same numbers on every run.
pub(crate) struct Seeded(pub(crate) u64);

impl Seeded {
    pub(crate) fn next(&mut self) -> u64 {
        // xorshift64
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// `bytes` changed a little: bytes overwritten, flipped, cut off or added.
pub(crate) fn mutate(rng: &mut Seeded, bytes: &[u8]) -> Vec<u8> {
    let mut b = bytes.to_vec();
    for _ in 0..1 + rng.below(3) {
        match rng.below(5) {
            0 if !b.is_empty() => {
                let i = rng.below(b.len());
                b[i] = rng.next() as u8;
            }
            1 if !b.is_empty() => {
                let i = rng.below(b.len());
                b[i] ^= 1 << rng.below(8);
            }
            2 => b.truncate(rng.below(b.len() + 1)),
            3 => {
                let i = rng.below(b.len() + 1);
                b.insert(i, rng.next() as u8);
            }
            // The length field, where most of the framing is decided.
            _ if b.len() >= 5 => {
                let i = 1 + rng.below(4);
                b[i] = rng.next() as u8;
            }
            _ => {}
        }
    }
    b
}

/// Damaged messages never crash a reader, and whatever still reads is written back
/// to exactly the bytes it was read from: there is one encoding for each message.
#[test]
fn damaged_messages_never_panic_and_read_back_exactly() {
    let mut rng = Seeded(0x5eed_1234_abcd_0001);
    let hosts: Vec<Vec<u8>> = host_samples().iter().map(host_bytes).collect();
    let clients: Vec<Vec<u8>> = client_samples().iter().map(client_bytes).collect();
    let (mut read, mut refused) = (0, 0);
    for _ in 0..20_000 {
        let pick = rng.below(hosts.len());
        let bytes = mutate(&mut rng, &hosts[pick]);
        let mut r = bytes.as_slice();
        match host_read(&mut r) {
            Ok(msg) => {
                read += 1;
                let taken = &bytes[..bytes.len() - r.len()];
                // An unknown message skipped before it is not written back, and an
                // unknown part of a snapshot is not either: what was read is.
                let again = host_bytes(&msg);
                assert!(
                    taken.ends_with(&again) || read_host(&again).unwrap() == msg,
                    "{msg:?} from {bytes:?}"
                );
            }
            Err(_) => refused += 1,
        }
        let _ = HostMsg::read_setup(&mut bytes.as_slice());

        let pick = rng.below(clients.len());
        let bytes = mutate(&mut rng, &clients[pick]);
        let mut r = bytes.as_slice();
        match client_read(&mut r) {
            Ok(msg) => {
                read += 1;
                let taken = &bytes[..bytes.len() - r.len()];
                // A request of an unknown kind keeps only its kind.
                let again = client_bytes(&msg);
                assert!(
                    taken.ends_with(&again) || read_client(&again).unwrap() == msg,
                    "{msg:?} from {bytes:?}"
                );
            }
            Err(_) => refused += 1,
        }
        let mut r = bytes.as_slice();
        if let Ok(Some(msg)) = ClientMsg::read_first(&mut r) {
            assert_eq!(&bytes[..bytes.len() - r.len()], client_bytes(&msg));
        }
    }
    // Both happen, or the mutations test nothing.
    assert!(
        read > 1000 && refused > 1000,
        "{read} read, {refused} refused"
    );

    // A tail of up to 512 random bytes, sometimes damaged too: never a crash, and
    // undamaged, a message that may have a tail reads as it does without one.
    let samples: Vec<(Vec<u8>, bool)> = host_samples()
        .iter()
        .map(|m| (host_bytes(m), true))
        .chain(client_samples().iter().map(|m| (client_bytes(m), false)))
        .collect();
    let (mut same, mut damaged) = (0, 0);
    for _ in 0..10_000 {
        let (bytes, host) = &samples[rng.below(samples.len())];
        let tail: Vec<u8> = (0..rng.below(513)).map(|_| rng.next() as u8).collect();
        let mut longer = with_tail(bytes, &tail);
        let mutated = rng.below(4) == 0;
        if mutated {
            longer = mutate(&mut rng, &longer);
            damaged += 1;
        }
        let to_the_end = if *host {
            HOST_TO_THE_END.contains(&bytes[0])
        } else {
            CLIENT_TO_THE_END.contains(&bytes[0])
        };
        if *host {
            let read = host_read(&mut longer.as_slice());
            let _ = HostMsg::read_setup(&mut longer.as_slice());
            if !mutated && !to_the_end {
                assert_eq!(read.unwrap(), read_host(bytes).unwrap());
                same += 1;
            }
        } else {
            let read = client_read(&mut longer.as_slice());
            let _ = ClientMsg::read_first(&mut longer.as_slice());
            if !mutated && !to_the_end {
                assert_eq!(read.unwrap(), read_client(bytes).unwrap());
                same += 1;
            }
        }
    }
    assert!(
        same > 5000 && damaged > 1000,
        "{same} same, {damaged} damaged"
    );

    // Tails inside the parts of `Snapshot` and `Open` (each part's body longer by up to
    // 512 random bytes), and after the list: the state is the same.
    let pc = pc_state();
    let headset = headset_state();
    let HostMsg::Snapshot { parts: pc_parts } = pc.snapshot().unwrap() else {
        panic!("not a snapshot")
    };
    let ClientMsg::Open {
        parts: headset_parts,
    } = headset.open().unwrap()
    else {
        panic!("not Open")
    };
    let random_tail =
        |rng: &mut Seeded| -> Vec<u8> { (0..rng.below(513)).map(|_| rng.next() as u8).collect() };
    for _ in 0..2_000 {
        let mut parts = pc_parts.clone();
        for part in &mut parts {
            if rng.below(2) == 0 {
                part.body.extend(random_tail(&mut rng));
            }
        }
        let after = random_tail(&mut rng);
        let bytes = with_tail(&host_bytes(&HostMsg::Snapshot { parts }), &after);
        let HostMsg::Snapshot { parts } = read_host(&bytes).unwrap() else {
            panic!("not a snapshot")
        };
        assert_eq!(PcState::from_snapshot(&parts).unwrap(), pc);

        let mut parts = headset_parts.clone();
        for part in &mut parts {
            if rng.below(2) == 0 {
                part.body.extend(random_tail(&mut rng));
            }
        }
        let after = random_tail(&mut rng);
        let bytes = with_tail(&client_bytes(&ClientMsg::Open { parts }), &after);
        let ClientMsg::Open { parts } = read_client(&bytes).unwrap() else {
            panic!("not Open")
        };
        assert_eq!(HeadsetState::from_open(&parts).unwrap(), headset);
    }
}

/// A stream fits a headset within its decoder for the codec; H.264 without a decoder
/// named fits at any size, another codec without one never.
#[test]
fn a_stream_fits_the_decoder_of_its_codec() {
    use crate::state::HeadsetCaps;
    let caps = HeadsetCaps {
        decoders: vec![Decoder {
            codec: 1,
            max_w: 8192,
            max_h: 4320,
        }],
        ..HeadsetCaps::default()
    };
    assert!(caps.fits(Codec::H265, 5120, 1440));
    assert!(!caps.fits(Codec::H265, 8193, 1440));
    assert!(caps.fits(Codec::H264, 5120, 1440), "nothing said of H.264");
    assert!(!caps.fits(Codec::Av1, 640, 360));
    assert!(
        caps.fits(Codec::H265, 8192, 4320),
        "no budget: the sides alone"
    );
    let h264 = HeadsetCaps {
        decoders: vec![Decoder {
            codec: 0,
            max_w: 4096,
            max_h: 4096,
        }],
        ..HeadsetCaps::default()
    };
    // Quest 3: 8192 by 4320, but at 60 frames a second only 8192x1600 worth of
    // pixels for H.265, 8192x2880 for H.264.
    let quest = HeadsetCaps {
        decoders: vec![
            Decoder {
                codec: 0,
                max_w: 8192,
                max_h: 4320,
            },
            Decoder {
                codec: 1,
                max_w: 8192,
                max_h: 4320,
            },
        ],
        pixels: vec![
            state::PixelBudget {
                codec: 0,
                max_pixels: 8192 * 2880,
            },
            state::PixelBudget {
                codec: 1,
                max_pixels: 8192 * 1600,
            },
        ],
        ..HeadsetCaps::default()
    };
    for codec in [Codec::H264, Codec::H265] {
        for (w, h) in [
            (3840, 2160),
            (1440, 2560),
            (2560, 1440),
            (5120, 1440),
            (8192, 1600),
        ] {
            assert!(quest.fits(codec, w, h), "{codec:?} {w}x{h}");
        }
        assert!(!quest.fits(codec, 7680, 4320), "{codec:?} 8K");
    }
    // A decoder that cannot do 4K at 60.
    let weak = HeadsetCaps {
        pixels: vec![state::PixelBudget {
            codec: 0,
            max_pixels: 2560 * 1600,
        }],
        ..h264.clone()
    };
    assert!(!weak.fits(Codec::H264, 3840, 2160));
    assert!(weak.fits(Codec::H264, 2560, 1440));
    assert!(!h264.fits(Codec::H264, 5120, 1440));
    assert!(h264.fits(Codec::H264, 4096, 2160));
}

/// The pixel budget travels in a part of its own: `HeadsetCaps` keeps its bytes (an
/// older PC reads it as before and skips the new part), and the budget comes back
/// into the caps whichever of the two comes first.
#[test]
fn the_pixel_budget_is_a_part_of_its_own() {
    let mut state = headset_state();
    if let Some(caps) = &mut state.caps {
        caps.pixels = vec![state::PixelBudget {
            codec: 1,
            max_pixels: 8192 * 1600,
        }];
    }
    let caps = state.caps.clone().unwrap();
    let bare = HeadsetCaps {
        pixels: Vec::new(),
        ..caps.clone()
    };
    let bytes = |c: &HeadsetCaps| client_bytes(&ClientMsg::HeadsetCaps { part: c.clone() });
    assert_eq!(bytes(&caps), bytes(&bare), "the caps' bytes as before");
    let ClientMsg::Open { mut parts } = state.open().unwrap() else {
        panic!("not Open")
    };
    assert_eq!(parts[1].tag, 122);
    parts.swap(0, 1);
    assert_eq!(HeadsetState::from_open(&parts).unwrap(), state);
    // Without it: the caps as an older headset says them.
    parts.remove(0);
    let older = HeadsetState::from_open(&parts).unwrap();
    assert_eq!(older.caps, Some(bare));
    // A budget of nothing is the headset's bug.
    let zero = ClientMsg::DecoderPixels {
        part: DecoderPixels {
            budgets: vec![state::PixelBudget {
                codec: 1,
                max_pixels: 0,
            }],
        },
    };
    assert!(read_client(&client_bytes(&zero)).is_err());
}

/// Hex of `bytes`, as `PROTOCOL.md` writes them.
fn hex(bytes: &[u8]) -> String {
    let all: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    all.join(" ")
}

/// The arrangement of the example in `PROTOCOL.md` ("The arrangement from the PC").
fn scene_example() -> Scene {
    Scene {
        seq: 3,
        ask: 0,
        mode: scene::mode::AROUND,
        curve: scene::curve::GENTLE,
        flags: scene::flags::FOLLOW,
        radius: 1_400,
        tilt: 0,
        near: 350,
        far: 6_000,
        width_min: 200,
        width_max: 8_000,
        spots: vec![Spot {
            id: DisplayId(2),
            yaw: -1_500,
            pitch: 0,
            distance: 1_400,
            width: 1_000,
            height: 560,
            turn: 0,
            lean: 0,
            bend: 2_800,
            flags: 0,
        }],
        pcs: vec![ScenePc {
            pc: 1,
            name: "Laptop".into(),
        }],
        others: vec![OtherSpot {
            pc: 1,
            spot: Spot {
                id: DisplayId(1),
                yaw: 1_500,
                pitch: -500,
                distance: 1_400,
                width: 600,
                height: 340,
                turn: 0,
                lean: 0,
                bend: 0,
                flags: scene::spot::HIDDEN,
            },
        }],
    }
}

/// The bytes `PROTOCOL.md` shows for its example of `Scene`.
const SCENE_EXAMPLE: &str = concat!(
    "a2 83 00 00 00 ",
    "03 00 00 00 00 00 00 00 00 01 01 78 05 00 00 00 00 00 00 ",
    "5e 01 00 00 70 17 00 00 c8 00 00 00 40 1f 00 00 ",
    "01 00 25 00 02 00 00 00 24 fa ff ff 00 00 00 00 78 05 00 00 e8 03 00 00 30 02 00 00 ",
    "00 00 00 00 00 00 00 00 f0 0a 00 00 00 ",
    "01 00 09 00 01 06 00 4c 61 70 74 6f 70 ",
    "01 00 01 25 00 01 00 00 00 dc 05 00 00 0c fe ff ff 78 05 00 00 58 02 00 00 54 01 00 00 ",
    "00 00 00 00 00 00 00 00 00 00 00 00 02",
);

/// `Scene` reads back as it was written: with no monitors, with 32 of this PC and 32 of
/// others, with as many as there may be, and as `PROTOCOL.md` shows it, byte for byte.
#[test]
fn a_scene_round_trips() {
    for part in [
        scene_of(0, 0),
        Scene {
            pcs: Vec::new(),
            ..scene_of(1, 0)
        },
        scene_of(MAX_DISPLAYS, 32),
        scene_of(MAX_DISPLAYS, state::MAX_OTHER_SPOTS),
        scene_example(),
    ] {
        part.check().unwrap();
        let msg = ClientMsg::Scene { part };
        assert_eq!(read_client(&client_bytes(&msg)).unwrap(), msg);
    }
    let example = client_bytes(&ClientMsg::Scene {
        part: scene_example(),
    });
    assert_eq!(hex(&example), SCENE_EXAMPLE);
    assert_eq!(example[0], 162);
}

/// A `Scene` that breaks the rules ends the session, like a message that does not
/// parse: a monitor twice, one too many, one of no size or at no distance, an angle
/// out of range, another PC not named or numbered 0, limits that are no range.
#[test]
fn a_scene_is_checked() {
    let good = scene_of(4, 4);
    let refused = |part: Scene| {
        let msg = ClientMsg::Scene { part };
        let mut payload = Vec::new();
        msg.put_fields(&mut payload).unwrap();
        ClientMsg::decode(162, &payload).unwrap_err()
    };
    let mut twice = good.clone();
    twice.spots[1].id = twice.spots[0].id;
    assert_eq!(refused(twice), WireError::Repeated(0));
    let mut twice = good.clone();
    twice.others[2] = twice.others[0];
    assert_eq!(refused(twice), WireError::Repeated(1));
    // The same number at two PCs is two monitors.
    let mut two_pcs = good.clone();
    two_pcs.others[1].spot.id = two_pcs.others[0].spot.id;
    assert_eq!(two_pcs.check(), Ok(()));
    let mut odd = Vec::new();
    let changes: [fn(&mut Scene); 25] = [
        |s| s.spots[0].width = 0,
        |s| s.spots[0].height = 0,
        |s| s.spots[0].distance = 0,
        |s| s.others[0].spot.width = 0,
        |s| s.spots[0].pitch = 9_001,
        |s| s.spots[0].pitch = -9_001,
        |s| s.spots[0].yaw = 18_001,
        |s| s.spots[0].turn = -18_001,
        |s| s.others[0].spot.lean = 18_001,
        |s| s.spots[0].bend = 448,
        |s| s.radius = 0,
        |s| s.tilt = 9_001,
        |s| s.near = 0,
        |s| s.far = s.near,
        |s| s.width_min = 0,
        |s| s.width_max = s.width_min,
        |s| s.others[0].pc = 2,
        |s| s.pcs[0].pc = 0,
        |s| s.pcs[1].pc = s.pcs[0].pc,
        // The most negative angle, whose `abs()` overflows: refused, never a panic.
        |s| s.spots[0].yaw = i32::MIN,
        |s| s.spots[0].pitch = i32::MIN,
        |s| s.spots[0].turn = i32::MIN,
        |s| s.spots[0].lean = i32::MIN,
        |s| s.others[0].spot.yaw = i32::MIN,
        |s| s.tilt = i32::MIN,
    ];
    for change in changes {
        let mut bad = good.clone();
        change(&mut bad);
        odd.push(refused(bad));
    }
    assert!(
        odd.iter().all(|e| matches!(e, WireError::Invalid(_))),
        "{odd:?}"
    );
    // At the edges: still in range.
    let mut edge = good;
    edge.spots[0].pitch = 9_000;
    edge.spots[0].yaw = -18_000;
    edge.spots[0].turn = 18_000;
    edge.tilt = -9_000;
    edge.spots[0].bend = 450;
    assert_eq!(edge.check(), Ok(()));
    // Rounded to millimetres apart: a radius 1 mm short of half the width is taken.
    edge.spots[0].bend = 449;
    edge.spots[0].width = 899;
    assert_eq!(edge.check(), Ok(()));
    edge.spots[0].width = 900;
    assert_eq!(edge.check(), Ok(()));
    // One monitor too many cannot be written, and is refused when read.
    let mut many = scene_of(MAX_DISPLAYS, 0);
    many.spots.push(spot(MAX_DISPLAYS as u32));
    let msg = ClientMsg::Scene { part: many };
    assert!(msg.write(&mut Vec::new()).is_err());
    let mut others = scene_of(0, state::MAX_OTHER_SPOTS);
    others.others.push(OtherSpot {
        pc: 1,
        spot: spot(99),
    });
    assert!(
        ClientMsg::Scene { part: others }
            .write(&mut Vec::new())
            .is_err()
    );
    // Written by hand: 33 monitors of this PC.
    let mut bytes = Vec::new();
    let head = scene_of(0, 0);
    for v in [head.seq, head.ask] {
        v.put(&mut bytes).unwrap();
    }
    bytes.extend_from_slice(&[head.mode, head.curve, head.flags]);
    head.radius.put(&mut bytes).unwrap();
    head.tilt.put(&mut bytes).unwrap();
    for v in [head.near, head.far, head.width_min, head.width_max] {
        v.put(&mut bytes).unwrap();
    }
    33u16.put(&mut bytes).unwrap();
    for i in 0..33 {
        spot(i).put(&mut bytes).unwrap();
    }
    bytes.extend_from_slice(&[0, 0, 0, 0]);
    assert_eq!(
        ClientMsg::decode(162, &bytes).unwrap_err(),
        too_long(33, MAX_DISPLAYS)
    );
}

/// Values and bits of a `Scene` this build does not know are read as they came: a newer
/// headset's mode, curve or flag never ends the session.
#[test]
fn a_scene_reads_values_it_does_not_know() {
    let mut part = scene_of(2, 2);
    part.mode = 9;
    part.curve = 200;
    part.flags = 0xff;
    part.spots[0].flags = 0xfc;
    let msg = ClientMsg::Scene { part };
    assert_eq!(read_client(&client_bytes(&msg)).unwrap(), msg);
}

/// The largest `Scene` (every list full, every name the longest) fits in a part, and
/// `Open` with it and the largest `Profiles` still fits in what a PC takes from a
/// headset before the session (64 KiB).
#[test]
fn the_largest_scene_fits() {
    let mut part = scene_of(MAX_DISPLAYS, state::MAX_OTHER_SPOTS);
    part.pcs = (1..=state::MAX_OTHER_PCS as u8)
        .map(|pc| ScenePc {
            pc,
            name: "n".repeat(state::MAX_DISPLAY_NAME),
        })
        .collect();
    part.check().unwrap();
    let msg = ClientMsg::Scene { part: part.clone() };
    let mut body = Vec::new();
    msg.put_fields(&mut body).unwrap();
    assert!(body.len() < 8 * 1024, "{} bytes", body.len());
    assert_eq!(read_client(&client_bytes(&msg)).unwrap(), msg);
    let mut headset = headset_state();
    headset.profiles = Some(Profiles {
        list: vec![
            ProfileName {
                name: "n".repeat(state::MAX_DISPLAY_NAME),
            };
            state::MAX_PROFILES
        ],
        active: Some(0),
    });
    headset.scene = Some(Box::new(part));
    let open = headset.open().unwrap();
    let bytes = client_bytes(&open);
    assert!(bytes.len() < 32 * 1024, "{} bytes", bytes.len());
    let ClientMsg::Open { parts } = read_client(&bytes).unwrap() else {
        panic!("not Open")
    };
    assert_eq!(HeadsetState::from_open(&parts).unwrap(), headset);
}

/// `Scene` and the editor's commands take a tail, as every part and kind does: a newer
/// peer's fields at their end (a monitor's roll, say) are skipped. `Place` read without
/// its last field, `preview`, is no preview.
#[test]
fn the_editors_messages_take_a_tail() {
    let msg = ClientMsg::Scene {
        part: scene_example(),
    };
    for n in [1, 4, 300] {
        let bytes = with_tail(&client_bytes(&msg), &tail(n));
        assert_eq!(read_client(&bytes).unwrap(), msg);
    }
    let mut headset = headset_state();
    headset.scene = Some(Box::new(scene_example()));
    let ClientMsg::Open { mut parts } = headset.open().unwrap() else {
        panic!("not Open")
    };
    let at = parts.iter().position(|p| p.tag == 162).unwrap();
    assert_eq!(at, parts.len() - 1, "after Profiles");
    parts[at].body.extend_from_slice(&tail(9));
    assert_eq!(HeadsetState::from_open(&parts).unwrap(), headset);

    let place = |preview| Command::Place {
        pc: 0,
        id: DisplayId(3),
        seen: 7,
        at: None,
        distance: Some(1_000),
        width: None,
        preview,
    };
    for preview in [false, true] {
        let command = HostMsg::command(ReqId(2), place(preview));
        let bytes = with_tail(&host_bytes(&command), &tail(5));
        assert_eq!(read_host(&bytes).unwrap(), command);
    }
    // Without `preview` (the payload ends right before it): false.
    let full = host_bytes(&HostMsg::command(ReqId(2), place(true)));
    let mut cut = full[..full.len() - 1].to_vec();
    let len = u32::from_le_bytes(cut[1..5].try_into().unwrap()) - 1;
    cut[1..5].copy_from_slice(&len.to_le_bytes());
    assert_eq!(
        read_host(&cut).unwrap(),
        HostMsg::command(ReqId(2), place(false))
    );
    for command in [Command::Curve { curve: 1 }, Command::Radius { radius: 900 }] {
        let command = HostMsg::command(ReqId(3), command);
        let bytes = with_tail(&host_bytes(&command), &tail(3));
        assert_eq!(read_host(&bytes).unwrap(), command);
    }
}

/// The editor's numbers: the part, its commands in the arrangement's area, its error
/// codes, the headset's feature; an older reader knows none of them and goes on.
#[test]
fn the_editors_numbers() {
    use crate::state::caps;
    assert_eq!(
        ClientMsg::Scene {
            part: scene_example()
        }
        .wire_tag(),
        162
    );
    let place = Command::Place {
        pc: 0,
        id: DisplayId(1),
        seen: 0,
        at: None,
        distance: None,
        width: None,
        preview: false,
    };
    let kinds = [
        place.wire_tag(),
        Command::Curve { curve: 0 }.wire_tag(),
        Command::Radius { radius: 1 }.wire_tag(),
    ];
    assert_eq!(kinds, [59, 60, 61]);
    assert!(kinds.iter().all(|k| request::area::LAYOUT.contains(k)));
    assert_eq!(
        (ErrorCode::BUSY.code(), ErrorCode::STALE.code()),
        (401, 402)
    );
    assert_eq!(ErrorCode::from_code(401), ErrorCode::BUSY);
    assert_eq!(ErrorCode::from_code(402), ErrorCode::STALE);
    assert_eq!(ErrorCode::from_code(403), ErrorCode::OTHER);
    assert_eq!(caps::headset::SCENE, Feature(80));
    // A reader that does not know the part skips it, and reads on.
    let mut buf = with_tail(
        &framed(250, &[]),
        &client_bytes(&ClientMsg::Scene {
            part: scene_example(),
        })[5..],
    );
    ClientMsg::Ping { seq: 1 }.write(&mut buf).unwrap();
    assert_eq!(
        client_read(&mut buf.as_slice()).unwrap(),
        ClientMsg::Ping { seq: 1 }
    );
}

/// A monitor of a `Scene` takes a tail (a newer headset's fields at the end of a
/// `Spot`, say a roll), and so does another PC's entry: the `Scene` reads the same.
#[test]
fn a_spot_takes_a_tail() {
    let msg = ClientMsg::Scene {
        part: scene_example(),
    };
    let mut payload = Vec::new();
    msg.put_fields(&mut payload).unwrap();
    // The header (35 bytes), the count of `spots`, then the first spot's count.
    let at = 35 + 2;
    assert_eq!(&payload[at..at + 2], &[37, 0]);
    let longer = |payload: &[u8], at: usize, extra: &[u8]| {
        let mut out = payload.to_vec();
        let len = u16::from_le_bytes([out[at], out[at + 1]]) + extra.len() as u16;
        out[at..at + 2].copy_from_slice(&len.to_le_bytes());
        let end = at + 2 + usize::from(len) - extra.len();
        out.splice(end..end, extra.iter().copied());
        out
    };
    let grown = longer(&payload, at, &[0x10, 0x27, 0, 0]);
    assert_eq!(read_client(&framed(162, &grown)).unwrap(), msg);
    // The other PC's entry, after the spot (39 bytes) and the count of `pcs`.
    let pc = at + 39 + 2;
    assert_eq!(&payload[pc..pc + 3], &[9, 0, 1]);
    let grown = longer(&grown, pc + 4, &tail(3));
    assert_eq!(read_client(&framed(162, &grown)).unwrap(), msg);
    // A count past the spot's own bytes: cut short.
    let mut short = payload.clone();
    short[at] = 200;
    assert!(read_client(&framed(162, &short)).is_err());
}

/// A monitor's frame from its `Spot` alone, as a PC that knows only `PROTOCOL.md` works
/// it out: its centre, its right, up and normal (out of its face) axes; x right, y up,
/// z towards the back (straight ahead is -z), metres, in the frame of the arrangement.
fn axes(s: &Spot) -> [[f64; 3]; 4] {
    let rad = |a: i32| f64::from(a) / 100.0 * std::f64::consts::PI / 180.0;
    let (yaw, pitch) = (rad(s.yaw), rad(s.pitch));
    let d = f64::from(s.distance) / 1000.0;
    let centre = [
        d * yaw.sin() * pitch.cos(),
        d * pitch.sin(),
        -d * yaw.cos() * pitch.cos(),
    ];
    // It faces as a monitor facing the eye from `yaw - turn`, `pitch - lean` would.
    let (h, e) = (rad(s.yaw - s.turn), rad(s.pitch - s.lean));
    let right = [h.cos(), 0.0, h.sin()];
    let up = [-h.sin() * e.sin(), e.cos(), h.cos() * e.sin()];
    let normal = [-h.sin() * e.cos(), -e.sin(), h.cos() * e.cos()];
    [centre, right, up, normal]
}

/// Its corners: top left, top right, bottom right, bottom left as the eye sees its face.
fn corners(s: &Spot) -> [[f64; 3]; 4] {
    let [c, r, u, _] = axes(s);
    let (w, h) = (f64::from(s.width) / 2000.0, f64::from(s.height) / 2000.0);
    [(-w, h), (w, h), (w, -h), (-w, -h)].map(|(x, y)| [0, 1, 2].map(|i| c[i] + x * r[i] + y * u[i]))
}

/// The middle of a curved monitor's arc: behind its centre, away from the eye, by the
/// arc's sagitta.
fn arc_middle(s: &Spot) -> [f64; 3] {
    let [c, _, _, n] = axes(s);
    let (r, half) = (f64::from(s.bend) / 1000.0, f64::from(s.width) / 2000.0);
    let sagitta = r - (r * r - half * half).sqrt();
    [0, 1, 2].map(|i| c[i] - n[i] * sagitta)
}

fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

/// The geometry of `Spot` as `PROTOCOL.md` gives it: where the corners of a monitor
/// straight ahead, to the right, on a wall and above on a wall are, and where a curved
/// one's arc lies.
#[test]
fn a_spot_gives_its_corners() {
    let facing = Spot {
        id: DisplayId(1),
        yaw: 0,
        pitch: 0,
        distance: 2_000,
        width: 1_000,
        height: 500,
        turn: 0,
        lean: 0,
        bend: 0,
        flags: 0,
    };
    assert!(
        corners(&facing)
            .iter()
            .zip([
                [-0.5, 0.25, -2.0],
                [0.5, 0.25, -2.0],
                [0.5, -0.25, -2.0],
                [-0.5, -0.25, -2.0]
            ])
            .all(|(a, b)| near(*a, b)),
        "{:?}",
        corners(&facing)
    );
    // 90° to the right, facing the eye: its right edge towards the back.
    let right = Spot {
        yaw: 9_000,
        ..facing
    };
    let c = corners(&right);
    assert!(
        near(c[0], [2.0, 0.25, -0.5]) && near(c[1], [2.0, 0.25, 0.5]),
        "{c:?}"
    );
    // Straight up, facing the eye: its face down, its top edge towards the back.
    let up = Spot {
        pitch: 9_000,
        ..facing
    };
    let c = corners(&up);
    assert!(
        near(c[0], [-0.5, 2.0, 0.25]) && near(c[3], [-0.5, 2.0, -0.25]),
        "{c:?}"
    );
    assert!(near(axes(&up)[3], [0.0, -1.0, 0.0]));
    // On a wall: turned and leaned as far as it is to the side and up, its face is the
    // wall's, every corner as far ahead.
    for (yaw, pitch) in [(3_000, 0), (-4_500, 0), (0, 2_000), (2_500, -1_500)] {
        let rad = |a: i32| f64::from(a) / 100.0 * std::f64::consts::PI / 180.0;
        let on_wall = Spot {
            yaw,
            pitch,
            turn: yaw,
            lean: pitch,
            // As far as it takes to the wall 2 m ahead.
            distance: (2_000.0 / (rad(yaw).cos() * rad(pitch).cos())).round() as u32,
            ..facing
        };
        let c = corners(&on_wall);
        assert!(
            c.iter().all(|p| (p[2] + 2.0).abs() < 1e-3),
            "{yaw} {pitch}: {c:?}"
        );
        // Level and upright, as the wall: never rolled.
        assert!((c[0][1] - c[1][1]).abs() < 1e-9 && (c[0][0] - c[3][0]).abs() < 1e-9);
    }
    // A turn above 0 takes the right edge away from the eye, a lean above 0 the top.
    let dist = |p: [f64; 3]| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    let turned = corners(&Spot {
        turn: 1_000,
        ..facing
    });
    assert!(dist(turned[1]) > dist(turned[0]));
    let leaned = corners(&Spot {
        lean: 1_000,
        ..facing
    });
    assert!(dist(leaned[0]) > dist(leaned[3]));
    // Curved with a radius of 1 m: the middle of its arc 0.134 m behind the centre.
    let curved = Spot {
        bend: 1_000,
        ..facing
    };
    let m = arc_middle(&curved);
    assert!(near(m, [0.0, 0.0, -2.0 - (1.0 - 0.75f64.sqrt())]), "{m:?}");
}

/// A curved monitor at the least radius a reader takes (half its width, times 1.001 as
/// headsets before 0.2.0 drew it; the current one draws at least `width / sqrt(3)`), in
/// metres as `f32`, rounded to millimetres: every such `Spot` is taken, also where the
/// rounding makes twice the radius a millimetre short of the width.
#[test]
fn a_curve_rounded_to_millimetres_is_taken() {
    let mut short = 0;
    for tenths in 2_000..=20_000u32 {
        let width = tenths as f32 / 10_000.0;
        let half = width / 2.0;
        let radius = half * 1.001;
        let spot = Spot {
            width: (width * 1000.0).round() as u32,
            bend: (radius * 1000.0).round() as u32,
            ..spot(1)
        };
        if spot.bend * 2 < spot.width {
            short += 1;
        }
        let part = Scene {
            spots: vec![spot],
            ..scene_of(0, 0)
        };
        assert_eq!(part.check(), Ok(()), "{spot:?}");
    }
    assert!(short > 0, "no width rounded short: the case is not tested");
}

mod frozen;
mod invalid;
mod seeds;
mod total;
