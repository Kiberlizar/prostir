#!/usr/bin/env python3
"""Records Mutter's GetCurrentState replies for the PC app's unit tests: each as the
body of a D-Bus message (little endian, NAME.bin) and as text (NAME.txt), into DIR.

    mutter_record.py DIR            plain, one-virtual, two-virtual, placed-scaled
    mutter_record.py DIR sizes      monitors of common sizes, with Mutter's scales
    mutter_record.py DIR omit       a configuration without a monitor of
                                    RecordVirtual (Mutter 49.8 crashes on it)

Monitors are made as the PC app makes them: RecordVirtual, then a reader of the
stream at the size wanted (Mutter makes the monitor at the size its reader takes)."""
import os
import subprocess
import sys
import time

from gi.repository import Gio, GLib

SC = "org.gnome.Mutter.ScreenCast"
DC = "org.gnome.Mutter.DisplayConfig"
DC_PATH = "/org/gnome/Mutter/DisplayConfig"
STATE = "(ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv})"

out = sys.argv[1]
what = sys.argv[2] if len(sys.argv) > 2 else "states"
os.makedirs(out, exist_ok=True)
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
ctx = GLib.MainContext.default()


def pump(sec):
    end = time.time() + sec
    while time.time() < end:
        ctx.iteration(False)
        time.sleep(0.01)


def call(dest, path, iface, method, args=None, reply=None):
    return bus.call_sync(dest, path, iface, method, args,
                         GLib.VariantType(reply) if reply else None,
                         Gio.DBusCallFlags.NONE, 5000, None)


def state():
    return call(DC, DC_PATH, DC, "GetCurrentState", None, STATE).unpack()


def body_of(message):
    """The body of a message in the D-Bus wire format: after the fixed header, the
    header fields and their padding to 8."""
    blob = message.to_blob(Gio.DBusCapabilityFlags.NONE)
    assert blob[0:1] == b"l", "a little endian message"
    fields = int.from_bytes(blob[12:16], "little")
    return blob[(16 + fields + 7) & ~7:]


def record(name):
    m = Gio.DBusMessage.new_method_call(DC, DC_PATH, DC, "GetCurrentState")
    m.set_byte_order(Gio.DBusMessageByteOrder.LITTLE_ENDIAN)
    r, _ = bus.send_message_with_reply_sync(m, Gio.DBusSendMessageFlags.NONE, 5000, None)
    if r.get_message_type() == Gio.DBusMessageType.ERROR:
        r.to_gerror()
    with open(os.path.join(out, name + ".bin"), "wb") as f:
        f.write(body_of(r))
    with open(os.path.join(out, name + ".txt"), "w") as f:
        f.write(r.get_body().print_(True) + "\n")
    print("recorded=%s" % name)


def ours(s):
    return [m for m in s[1] if m[0][2] == "Virtual remote monitor"]


def virtual(w, h):
    """A monitor of RecordVirtual at w x h: its session, once Mutter lists it."""
    session = call(SC, "/org/gnome/Mutter/ScreenCast", SC, "CreateSession",
                   GLib.Variant("(a{sv})", ({},)), "(o)")[0]
    stream = call(SC, session, SC + ".Session", "RecordVirtual",
                  GLib.Variant("(a{sv})", ({"cursor-mode": GLib.Variant("u", 1)},)), "(o)")[0]
    nodes = []
    bus.signal_subscribe(SC, SC + ".Stream", "PipeWireStreamAdded", stream, None,
                         Gio.DBusSignalFlags.NONE, lambda *a: nodes.append(a[5][0]))
    call(SC, session, SC + ".Session", "Start")
    end = time.time() + 5
    while not nodes and time.time() < end:
        pump(0.05)
    if not nodes:
        sys.exit("no PipeWire node for %dx%d" % (w, h))
    before = len(ours(state()))
    reader = subprocess.Popen(
        ["gst-launch-1.0", "-q", "pipewiresrc", "path=%d" % nodes[0], "!",
         "video/x-raw,format=BGRx,width=%d,height=%d" % (w, h), "!", "fakesink"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    end = time.time() + 10
    while len(ours(state())) == before and time.time() < end:
        pump(0.1)
    reader.terminate()
    reader.wait()
    return session


def apply(s, change, leave_out=()):
    """ApplyMonitorsConfig (temporary) of state s with change(connector, x, y, scale,
    primary) for each logical monitor; those of leave_out are left out."""
    serial, monitors, logical, props = s
    config = []
    for x, y, scale, transform, primary, specs, _ in logical:
        if specs[0][0] in leave_out:
            continue
        mons = []
        for spec in specs:
            mon = [m for m in monitors if m[0] == spec][0]
            mode = [md for md in mon[1] if md[6].get("is-current")][0]
            mons.append((spec[0], mode[0], {}))
        x, y, scale, primary = change(specs[0][0], x, y, scale, primary)
        config.append((x, y, scale, transform, primary, mons))
    if not any(c[4] for c in config):
        config[0] = config[0][:4] + (True,) + config[0][5:]
    p = {}
    if props.get("supports-changing-layout-mode"):
        p["layout-mode"] = GLib.Variant("u", props["layout-mode"])
    call(DC, DC_PATH, DC, "ApplyMonitorsConfig",
         GLib.Variant("(uua(iiduba(ssa{sv}))a{sv})", (serial, 1, config, p)))
    pump(1)


if what == "sizes":
    for w, h in [(3840, 2160), (1440, 2560), (3440, 1440), (5120, 1440), (1280, 720),
                 (2880, 1800)]:
        virtual(w, h)
    record("sizes")
elif what == "omit":
    virtual(1920, 1080)
    s = state()
    mine = ours(s)[-1][0][0]
    try:
        apply(s, lambda c, x, y, scale, primary: (0, 0, scale, True), leave_out=(mine,))
        print("omitted=applied")
    except GLib.Error as e:
        print("omitted=refused %s" % e.message)
else:
    record("plain")
    first = state()[2][0]
    first_w = [m for m in state()[1] if m[0] == first[5][0]][0]
    first_w = [md for md in first_w[1] if md[6].get("is-current")][0][1]
    virtual(2560, 1440)
    record("one-virtual")
    virtual(1920, 1080)
    s = state()
    record("two-virtual")
    a, b = [m[0][0] for m in ours(s)][-2:]
    # The 2560x1440 one at the left at 125 % (whole scales only in the physical
    # layout mode: 100 %) and primary, the first display after it, the other one
    # after that, 300 lower.
    physical = s[3].get("layout-mode") == 2
    wide = 2560 if physical else 2048

    def change(c, x, y, scale, primary):
        if c == a:
            return 0, 0, 1.0 if physical else 1.25, True
        if c == b:
            return wide + first_w, 300, scale, False
        return wide, 0, scale, False
    try:
        apply(s, change)
        record("placed-scaled")
    except GLib.Error as e:
        print("placed=refused %s" % e.message)
