# The headset as the PC's webcams

Status: the "as in the headset" view is in 0.2.0 (#236, #305); the design is not written. Poses go upward on the numbers already reserved (`protocol.md`). The headset camera is after 0.2.0.

## Design
Two separate devices on the PC:
1. A view "as in the headset" as a webcam or an OBS source. Drawn by the PC, not by the headset: frames of the monitors at full quality, the arrangement, head and hand poses from the headset 30-60 times a second in a separate lane (head poses and 26 joints of each hand, a few KB per second, the lane may be dropped), first-person or from the side. The PC draws the same hand model as the headset (from the theme). Several PCs in one headset: own monitors in full, foreign ones as outlines, or a switch "the view shows PC A / PC B".
2. The headset camera (a room view; Passthrough Camera API on Quest 3 and 3S): a separate webcam with a permission and a visible "camera on" indicator.

On the PC: Linux a PipeWire camera node (Camera portal) or `v4l2loopback`; Windows a Media Foundation virtual camera (Windows 11); macOS a CoreMediaIO camera extension.

## Protocol
- Poses upward: the numbers `UpKind::Poses` are reserved (rule C8), do not add messages without a ready function.
- Camera video upward: a new kind of `Up` with a codec; capabilities in `caps`.
- Hands from the theme need theme and file transfer headset → PC (new messages: offer, chunks, acknowledgement; the lowest queue class), together with skins.

## Decided
- The first step is the "as in the headset" view without the camera.
- The headset camera comes after 0.2.0 and only after the view, with a separate permission and a visible indicator (#289): a camera makes the store review stricter, touches privacy and loads the upward channel.
- Hands from the theme for the webcam view come with theme and file transfer after 0.2.0.
