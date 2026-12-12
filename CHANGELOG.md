# Changelog

## 0.2.0 (not released yet)

### Languages

- A new language is one file, `lang/<code>.ftl`, and no code: the programs list their
  built-in languages from the files there are, so it appears in the language lists of the
  PC app, the settings window and the headset. `TRANSLATING.md` is the guide for
  translators (start, plurals, tone, glossary, trying a file without building, sending it,
  credit).
- `cargo lang` prints where each language stands: how many messages are translated, which
  are missing, which changed in English since they were translated, and whether the
  language is ready (it has the menus a person sees first). `cargo test -p prostir-lang`
  runs the same checks on every language file and says what to change: a line that does
  not parse, a missing `language-name`, a message English does not have, a changed
  placeholder, a plural form the language needs (Polish: one, few, many), a character the
  headset's font cannot draw (a script other than Latin, Cyrillic and Greek is refused with
  a clear message), a long dash. A file with some messages missing passes: the rest is in
  English. The headset's menu tests and the PC's text tests run in every built-in language.
- Translators are named in a `# Translators: ...` comment at the top of the language file;
  the headset's Help page and the Look page of the settings window show them.
- Spanish, Italian, French and Polish join English and Ukrainian, in the headset, the
  settings window and the PC. They are machine translations that no native speaker has
  read yet: the first line of each file says so, and the apps show no translator names
  for them. Corrections are welcome (`TRANSLATING.md`). Some English texts are clearer
  with them: the question about counting this PC says what is sent and when, the message
  about the monitor limit states the limit, and Wi-Fi has one hyphen everywhere. The
  switches Follow my head and Stick together in the headset's menu say Off and On like
  every other switch (in Ukrainian they said No and Yes).

### Clearer text

- Sharper text is on by default for every monitor, 2560×1440 and larger too (with
  VA-API): at the same bitrate small text is much clearer, and the keyframe of a 1080p
  monitor even smaller. It held 60 frames a second at 2560×1440 on one monitor and on
  three in a test on an Intel PC. If a monitor's encoder keeps dropping frames with it
  for about 10 s, that monitor goes to the faster setting at once, which the log and the
  Quality page of the settings window say; a Sharper text you turned on yourself is never
  taken back. Turning Sharper text on or off applies to every monitor; settings of
  earlier versions keep it only where it was turned on. After a big change of the
  picture, the early sharpening of a still screen now applies to large monitors too.
- After a big change of the picture (another file, another tab) the first frame is
  coarse: with Sharper text, once the screen is still, it is sharpened after about
  0.7 s instead of about 4 s, once per pause (the faster setting cannot make a still
  picture sharper than that first frame, so it keeps the keyframe after 3 s). Typing
  and scrolling make no extra keyframes. On KDE a still screen now sends its picture
  again every 0.75 s instead of 2 s (a frame of a few KB), so the sharp picture comes
  then.
- On KDE Plasma, Prostir reads the monitors' pictures from PipeWire itself (no longer
  through GStreamer's `pipewiresrc`), with nothing copied, in the same formats as
  before. The sharpened picture after a big change now comes at once when it is due,
  not with the next repeat. Building Prostir now needs the PipeWire headers
  (`libpipewire-0.3-dev`, `pipewire-devel`) and libclang.
- Over USB, monitors of 2560×1440 and larger stream at 60 Mbit/s instead of 30 while
  you have not chosen a quality yourself: the first frame after a big change is then
  nearly as sharp as a still one. A quality you choose holds for every monitor. The
  tray and the settings window say when this applies.

### Sound, menu and video while the picture changes a lot

- Sound, the microphone, focus and the menu's answers no longer wait while the PC sends
  a big frame. Frames go out in pieces of 16 KiB, and whatever is more urgent goes
  between them; the monitors take turns, so one monitor's keyframe no longer holds up
  the others. The PC also spreads what it sends over time, a little under what the
  network carries, instead of pushing a whole keyframe into the Wi-Fi router's queue at
  once: it watches the round trip, which grows as that queue fills, and never sends
  slower than the monitors need. A fast link is not slowed down. On a 100 Mbit/s link with
  keyframes on three monitors together, sound now arrives within about 10 ms (95 % of
  it) and at most about 20 ms late (before: 26 to 32 ms, and up to 90 ms), without the clicks
  of pauses over 30 ms (13 to 23 in 15 s before).
- A frame that waits too long is still dropped, and a new keyframe now also drops the
  older frames of its monitor still waiting, so a slow moment costs less.

### Monitors and the desktop

- Sway is supported (1.10 and newer; 1.9 should work too): virtual monitors (headless
  outputs Sway makes, placed and scaled over its IPC), the PC's own displays, window
  panels, the mouse and keyboard from the headset (Sway's virtual pointer and keyboard),
  and on Sway 1.11 and newer the pointer drawn by the headset. A config reload keeps the
  monitors where they were; monitors left by a crash go at the next start, other
  programs' headless outputs stay; when Sway quits, Prostir quits too. To start with the
  session, the user's systemd needs Sway's variables (the `50-systemd-user.conf` most
  distributions ship); otherwise Prostir says which line to add to the Sway config
  (`exec prostir serve`). Where the mouse is cannot be found on Sway yet. Wayfire and
  labwc are named as not supported yet instead of being tried as KDE Plasma.
- GNOME is supported (Mutter 46 and newer, on Wayland): virtual monitors made through
  GNOME's own screen cast, without a dialog or an extension (GNOME shows the screen
  sharing in its top bar), placed, scaled in place (the steps of 25 % GNOME gives each
  size) and made primary through GNOME's display configuration; the PC's own displays;
  the pointer drawn by the headset; and the mouse, keyboard and touch from the headset,
  without a dialog. Without a GNOME Shell extension there are no window panels and no
  focus on GNOME; the headset is not offered them. The lock screen closes the monitors:
  the headset shows them paused (the PC's screen is locked), and they come back where
  they were once the PC is unlocked (their windows stay on the PC's displays). Stop in
  GNOME's top bar ends the headset's session, saying so; logging out ends Prostir, as
  on Sway.
- A monitor's scale now changes in place on KDE Plasma and Hyprland: the monitor stays,
  its windows stay where they are and its picture goes on, instead of the monitor being
  made anew. The PC offers 100, 125, 150, 175 and 200 %; on Hyprland only the scales
  that make whole logical pixels (2560×1440 gets 125 % or 200 %, not 150 %).
- Scale "Auto", on for every new Prostir monitor (never for the PC's own displays):
  the headset picks the smallest scale at which a pixel of the desktop takes at least
  0.85 of the headset's pixels where the monitor stands, so text stays clear without
  making the monitor bigger. It changes only after a monitor is let go and the
  arrangement held for a moment, with a margin either way; monitors glued edge to
  edge, 4K beside 1440p too, get one scale (the smallest clear enough for all of them),
  so a window keeps its size across the seam; one whose scale you chose keeps it.
  Choosing a number in the headset, in the settings window or in the desktop's display
  settings turns Auto off for that monitor. Monitors kept from before are not in Auto until you choose it. A monitor
  added in Auto starts at the scale it needs, and profiles keep which monitors are in
  Auto.
- KDE Plasma 6.0 to 6.7: KWin hides its screencast interface from a program that no
  application shortcut names, so Prostir found no way to add monitors. The shortcut
  now lists the interface and names the program by its real path in every package
  (the Nix package adds a hidden entry for the unwrapped program). When KWin still
  refuses, the settings window, the tray and the headset say what to do (install from
  the package, update to Plasma 6.8, or for a build from the source folder run
  `scripts/install-kde-shortcut.sh`) instead of failing without a reason.
- Monitors in the headset no longer overlap, however many there are. When a row would
  reach behind your back (past 210 degrees), the circle grows a little; past 1.5 m the
  monitors make a second row above the main one, then a third. Three 2560×1440
  monitors stay as they were; six big ones (three ultrawide) make two rows at about
  1.35 m.
- Your arrangement stays yours. A layout is applied only when you pick it (and on the
  very first start). A new monitor takes a free place at the end of a row, beside the
  others: of the longest row with room, at the end nearer to where you look; over or
  under the rows only when no row has room, and the next one then joins it there.
  Nothing else moves; a removed one leaves the others where they are. Two rows stay two rows after a restart
  of the PC or of the headset app, a reconnect, taking the headset off, Line up and a
  profile switch.
- Line up (the A button) takes the crookedness out of each row and nothing more: a
  monitor turned or hanging crooked, gaps and small steps between neighbours. Every row
  stays where it was and keeps how it stands: tilted back for a reclined pose,
  overhead for lying down (Line up now works there too), or turned a little as a
  whole. Two monitors placed as mirror images stay mirror images. Rows never merge, and
  a gap you left between two rows stays. A monitor the magnet glued over or under
  another stays glued: Line up closes the middle of the seam as you see it instead of
  lifting the monitor clear and leaving a gap (a wide flat monitor over a curved row
  overlaps the row a little at its ends, the nearer monitor in front, never by more
  than 12 % of a monitor's height; where it would, the monitor is lifted clear). Where
  the two overlap, the picture no longer flickers between them as you move your head.
  Line up no longer puts monitors into each other: a row leaned back stands with the
  edges nearer you meeting, and a row is never closed onto the row before it through
  one of its monitors.
- Resizing a monitor (with both hands, or with the controller's stick) no longer puts
  it into the others. The ones beside it move along the row, edge to edge with it, and
  the ones over or under it, the PC's own displays too, move just out of its way; as it
  gets smaller again, before you let go, they come back. Where there is no room left
  around you, it stops growing.
- A monitor stays in its row while you move it about. A portrait monitor between two
  others no longer jumps into a row of its own when one of them is nudged; a monitor
  leaves its row only when you clearly move it out.
- A profile keeps where its monitors stood, so switching to it and back brings your
  rows back. Profiles saved before keep working and are laid out by their layout.
- A profile also keeps where you sat and which way you faced when you saved it, the
  circle its monitors stand on and which of them share a row. It comes back around you
  the way it stood, in front of where your monitors were last brought. So Line up and
  In front after switching to a profile do what they did before you saved it: monitors
  stacked one over another no longer fly apart (monitors side by side held together),
  and the PC desktop is the one the profile had. A profile saved by an earlier 0.2.0
  build has its monitors where they were in the room, as before, and its rows start
  afresh instead of following the profile before: save it again once it stands as you
  like.
- A profile also keeps where the PC's own displays it shows (the mirror of a monitor
  or the laptop's panel) stood, so switching to it brings them back with the monitors
  instead of leaving them behind. A display the PC no longer has is skipped, and one
  shown only later takes its place when it appears. A profile saved before leaves them
  where they are.
- The PC desktop matches the headset in every direction: the mouse, and a window you
  drag across, go from one monitor to the next where the two meet in the headset,
  sideways and up or down. A monitor you hung higher on purpose is just as much higher
  on the desktop; a step the hand leaves between neighbours in a row, up to a tenth of
  the monitor's height (7 cm on a 1440-pixel one), is lined up. Neighbours always
  share enough of an edge for the mouse to cross, and the desktop no longer spreads out
  into a staircase. The map in the menu shows the desktop as the PC made it: the PC
  alone lays it out and tells the headset where each monitor went, so the map is right
  also where the PC lays it out otherwise (another scale on the desktop, say). Right
  after you move a monitor the map shows the headset's own plan until the PC's answer
  comes. A nudge by hand moves nothing on the desktop, which the PC alone decides, so a
  PC and a headset of different versions still agree.
- A monitor whose picture cannot start on the PC keeps its place and is tried again at
  the next connection; the headset says why. Before, it was dropped from the saved set.
- A display larger than the headset can show (a 5120-pixel-wide monitor of the PC
  where the headset decodes H.264 up to 4096) is shown as failed, saying why, instead
  of ending the connection again and again; the others stay. Switching to a codec in
  which a monitor would be too large is refused, and nothing changes.
- Each display of the PC itself (the laptop's panel, a monitor on a cable) is now one
  of its own: it is recognised by its make and model, keeps its own place in the
  headset, and comes back there after the lid was closed or the cable pulled out.
  Another monitor plugged into the same connector gets a place of its own instead of
  taking the old one's. The eight seen last are remembered while not connected; older
  ones are forgotten, so a laptop that met many projectors does not gather them. A profile can show or hide each of them, and make one of them
  the primary display.
- A display keeps its number for good: a removed monitor's number is never given to
  another one, so after a restart or a change of monitors nothing lands in another
  monitor's place.
- A monitor the PC removes leaves nothing of its own behind in the headset. A monitor
  removed while a hand holds it is let go like one you let go yourself, with the
  monitors that came along with it. How far it could be seen into one of the PC's own
  displays no longer stays in the saved arrangement (`layout.txt`) once it is gone, also
  in Cinema. A monitor whose picture starts again shows at full brightness and eases to
  its Focus level, instead of keeping the brightness it had.
- The sizes to add a monitor come from the PC, with 5120×1440 when the headset decodes
  HEVC.
- "No limits" in the PC tray allows up to ten monitors and four of the PC's own
  displays, for when the headset copes with more than the safe six.
- Switching to a profile puts its monitors in their places as soon as the PC has made
  them, instead of watching for up to 8 s.
- A monitor you add shows at once where it will appear, as a frame saying it is being
  added, and its picture takes that place; a monitor you remove leaves the view at
  once, and comes back if the PC cannot remove it.
- A monitor added from the PC (the tray, the settings window, `prostir ctl monitor add`)
  while the main headset is on your head no longer shows on the desktop at a place the
  PC chose and then jumps to the one the headset gives it. The PC waits for the headset
  to place it, up to 4 s, also before the headset's first arrangement of the connection
  (it sends that one only once every monitor streams and the arrangement held still).
  Meanwhile the settings window says the monitor is being placed, and the local API
  gives it no place on the desktop (`placing`). A headset that never places it costs
  the new monitor those 4 s; with no headset connected the PC's place counts at once.
- When something the headset asked for does not happen, the menu says why right under
  the button that asked, in the headset's language (for example "The limit is reached" or
  "No active window on the PC"), with the PC's own detail under it. A request the PC
  does not answer within 30 s says so instead of waiting for ever.
- Every button of the open menu answers right under itself, for a few seconds: a
  profile saved, a monitor added or removed (or why not), a new layout, where the
  microphone goes and whether the headset may use it, the menu's language, a PC paired
  or forgotten, a screenshot saved. A wait for the PC shows on the menu's bottom line
  instead. Pressing the note (or its ×) or another button takes it away, and so does
  another page. A separate message in front of you is left for news that comes while
  the menu is closed and for the palm menu and the PC's commands, which before also
  showed behind an open menu.
- A desktop that thinks or hangs (KScreen, KWin, a graphics driver starting or
  stopping an encoder) no longer holds anything else up: the headset's requests are
  answered at once, sound, the microphone, the menu and the tray go on, and the
  monitors follow as soon as the desktop is ready. The same for a sound system that
  is slow to make the headset's sound device or microphone. Switching the codec no longer
  freezes the PC for seconds; a monitor that cannot encode with the new codec goes on
  with the one it had. A desktop that does not respond for 15 s is said in the
  headset, in the tray and by `prostir ctl status`; after 2 min Prostir quits with an
  error instead of hanging, so that whatever started it can start it again.
- When the part of Prostir that works with the desktop (it makes the monitors and their
  encoders) stops because of a bug, its monitors go with it and nothing can put the
  desktop back. Prostir now tells every headset ("Prostir's work with the desktop
  stopped on the PC: the monitors are gone until Prostir starts again") and quits, as
  it does for a desktop that does not respond for 2 min, so that whatever started it
  can start it again. Before, it stayed up without monitors and only the log said why.
- Larger monitors for sharper text: on a Quest 3, Quest 3S, Quest 2 or Quest Pro a new layout makes each
  monitor as large as the headset's own pixels, one pixel of the desktop on one of the
  headset's (a 1920×1080 monitor was shown 30 % smaller than that). The monitors stay
  at the same distance and get larger. Where a layout does not fit around you that
  way, or a row over the main one would be out of view, all of them get the largest
  size that fits. A monitor added later is as large, for its pixels, as the one beside
  it. What you placed or resized yourself stays as it is. On other headsets the size
  is as before.
- Each monitor's picture is smoothed by the headset only while it is shown smaller than
  the headset's pixels, and never sharpened by the headset (its sharpening drew halos
  and a light disc where you look); before, it was smoothed always, which blurs a
  picture shown at full size.
- The magnet (stick together) no longer folds one monitor over another, hangs one in
  front of or behind another as you see them, or lays two monitors that stand almost in
  one plane over each other. A monitor dropped over the seam between two glued ones is
  turned there the way Line up would turn it, and hides at most a sliver of them. A
  monitor a layout or Line up pushes into a row no longer hides the ones over or under
  it, and a monitor that arrives never hides another.
- A layout, Line up and a new monitor keep every row in view: a row of ordinary monitors
  is no longer stacked out of view (past 40 degrees up or down), and a monitor far wider
  than the circle goes into the row in view. Whether one monitor covers another is now
  worked out exactly, wherever they stand around you, so fewer monitors are left out of
  view.
- Every display of the PC itself has a switch in the Monitors page of the headset menu,
  named by its maker and model (the laptop screen as such), with a page to turn when
  there are many. Displays that cover each other on the PC's desktop (a cloned desktop)
  stand side by side in the headset, and one that you start showing is placed beside the
  ones already shown.
- Profiles have a page of their own in the headset menu, ten to a page and up to
  twenty: switch to one, save the setup over one (press twice), delete one (press
  twice) or save a new one. The first three stay on the Quick page. Name a profile in
  the Prostir window on the PC, or with `prostir ctl profile rename 2 Work`.
- Where the PC makes monitors at a scale, the menu offers it for a monitor you pick and
  for one you add (100 %, 125 %, 150 %, larger text).
- A display the headset cannot decode in time (by its width, its height, or the pixels
  per second at 60 frames) is shown as failed with the reason, and the PC makes no
  monitor the headset cannot take.
- Hyprland: Prostir finds out once which form of commands this Hyprland takes (older and
  newer versions differ), instead of trying two forms for each command.
- The mouse can follow your gaze on KDE Plasma too, and the PC is ready for clicks,
  the wheel and touches from the headset (the headset's hands do not send them yet; all
  of it needs your yes, see "The mouse and keyboard only with your yes"). Where the
  desktop has no touch, a tap is a click, moving a finger scrolls and holding it is a
  right click. Where it has touch (KDE Plasma), the pointer hides while a finger
  touches, as on a touch screen, and shows again once the mouse moves. Nothing stays
  pressed when the headset leaves or is taken off.
- A monitor whose encoder breaks, loses its picture from the desktop or does not open is
  put right as soon as the encoder says so, instead of up to half a second later. A
  monitor too large for every headset connected shows as failed at once, and a still
  monitor a headset waits for a fresh picture of starts over exactly 3 s after, not up
  to half a second later.

### Picture and video in the headset

- On KDE Plasma the headset draws the PC's mouse pointer itself, as a layer over the
  monitor, so it follows the mouse without waiting for the next picture. The PC's
  pointer is no longer in the pictures then. It is hidden where the PC hides it (a
  full-screen video, a game, a touch). When a headset without this is connected, and on Hyprland for now,
  the pointer stays in the pictures as before.
- A monitor whose picture breaks starts again by itself: the headset makes its video
  decoder again after a short pause (0.2 s, growing to 5 s), asks the PC for a fresh
  picture, and after a few failures in a row makes its picture surface for the monitor again.
  If no picture comes for 2 s, the monitor says "No picture, recovering".
- A monitor that cannot be shown for good (the headset has no decoder for its codec, or
  refuses its size) keeps its place in your arrangement and in the menu, and says why
  where it stands ("Not shown: this headset has no H.265 decoder"). It comes back when
  the PC starts its picture anew.
- Pictures show the right way up on headsets whose display system cannot turn a layer
  over: the PC then sends the picture upside down on purpose, and turns it over where it
  converts the colours, on the graphics card where it can. Where a graphics card cannot,
  Prostir uses another way to encode.
- Colours of very large and very small monitors should no longer shift in the headset:
  the encoders are told to convert the pictures as BT.709 (with NVIDIA's encoder from
  the desktop's RGB pictures this is not checked yet), and the headset decodes a stream
  that does not name its colours (VA-API's encoders name none) as BT.709 too. Android
  would guess BT.2020 from 3840 pixels across or high, or 3840x1634 in area (5120x1440
  too), and BT.601 up to 720x576.
- The room behind the monitors works on any headset that can show it: Prostir uses
  whichever way the headset offers, so the "Room" backgrounds are not limited to one
  maker's headsets.
- When there is more to show than the headset's display system takes at once, the
  farthest monitors are hidden first and Prostir says "Too much to show at once: the
  farthest monitor is hidden for now" once. Room is kept for the background, the menu,
  its button, the hands, the dots of the pointing rays and that message, so pointing or a
  message never pushes a monitor out, and the menu and your hands are the last to go.
- The headset tells the PC which of its monitors you look at. The monitor you look at,
  and the PC's active monitor (with the mouse or the focused window), get every frame
  (at the monitor's refresh rate);
  the others get half as many, and 5 a second with Focus on. A monitor you look at
  speeds up with its next frame; one you look away from slows down 2 s later, so moving
  your head across the monitors changes nothing. The last change of a slowed monitor
  always comes, a little later, and no extra keyframes are sent. With several headsets
  a monitor gets what the headset that needs most of it needs; a headset that does not
  say where it looks sees every monitor at full rate. The PC's log says, every 10 s,
  how many frames each monitor's rate held back, and warns when an encoder drops frames
  it is too slow for.
- On KDE Plasma, a picture KWin says nothing changed on is not encoded again (the repeat of a still screen and a fresh picture asked by the headset
  still go).

### Hands in the headset

- A hand that carries a monitor, the menu or the keyboard window no longer presses a
  button of the menu when its fingertip passes in front of it: a hand does one thing at
  a time.
- A monitor taken by a hand or a controller moves on a sphere around your eye, facing
  you: turning the hand or the controller turns it around you at the same distance;
  only reaching in or out takes it nearer or further. It stops softly between 0.35 m
  and 6 m from the eye, and a hand keeps it no wider than 140° as seen and no lower than
  70° below eye level, never pushing it into another monitor. A monitor the layout put
  further than 6 m or larger than 140° stays where it is when taken and goes no further
  out. For now the bounds apply only to what a hand or a controller does: the layouts,
  "Line up", profiles and the saved arrangement are not checked against them, monitors
  carried with "All together" move without them, the floor is not read from the headset
  yet (the 70° rule stands for it), and on the "Wall" layout a monitor moves on the
  sphere too, staying parallel to the wall.
- Holding a pinch on something shows a ring under it and one closing in until it is
  taken; taking it shows a short wave, and a small ring marks where the hand holds it.
- Controllers show as the system's own models of them, where the system gives them
  (on Quest, and on headsets with `XR_MSFT_controller_model`), in place of the small
  dot; the buttons do not move yet, and a model's texture in KTX2 is drawn in one grey.
  Hands show as the system's model of a hand, see-through, where the system gives one
  (`XR_FB_hand_tracking_mesh`); with the "Room" background only the fingertips, since
  your own hands are in view. Without these, hands and controllers look as before.
- The keyboard window settles over your own keyboard by itself where the headset
  tracks one (`XR_FB_keyboard_tracking`, on Quest): the camera view sits on the
  keyboard with a margin of 3 cm so the hands show, and stays there for two seconds
  when the keyboard leaves your view; after that, the window placed by hand is back and
  can be moved again. The menu says whether the window follows the keyboard. Where the
  headset does not track it, or will not for the app (said once), the window is placed
  by hand as before.
- "Reset" beside "Layout" on the Monitors page (press twice) and `prostir ctl reset`
  put the monitors back as the layout places them, in front of you, at their standard
  size.
- With "Stick together" on and Drag set to Row, monitors that stick together are a
  group. Taking the group's main monitor (the PC's main display, else the one nearest
  the middle) carries the whole group around you as you see it, its seams kept; taking
  another monitor of it takes that one alone, and the other hand can take one out of a
  group the first hand carries. A group let go next to another monitor sticks to it as
  one piece, never into or over a monitor.
- A monitor you carry to one of nearly its size (less than 15 % apart) takes its
  height, or above or below it its width; while you carry it, its outline at that size
  shows where it goes. A monitor you resized, took and let go where it stands, or moved
  along those it was glued to keeps its size, and so do the PC's own displays.
- Drag on the Monitors page has four choices: One monitor takes only the monitor you
  grab, even when it is the main one of a row (before, the main monitor took the whole
  row with it); Row does what One monitor did before; All together; and Locked. One
  monitor is the default. Settings of earlier versions keep their meaning (Locked and
  All together stay), and the rest become One monitor. Nothing ever cuts into another
  monitor, whichever you choose.
- "Drag: Locked" on the Monitors page, `prostir ctl lock on|off` (the D-Bus `Lock` and
  the MCP `lock`) keep the monitors where they are: no hand or controller moves one, a
  monitor in a hand is let go, and the headset says so. The menu and the keyboard window
  still move, and a layout, "Line up" and "Reset" still move the monitors. Off by
  default.

### Settings

- The PC keeps its settings in `~/.config/prostir/settings.txt` and the monitors with
  their rows in `screens.txt`, plain text. The first start moves them over from
  `monitors.txt`, which stays for an older version to read.
- Options on the command line (`--monitor`, `--bitrate`, `--codec`, `--software`) hold
  for that run only and no longer replace what was saved. What you change while it
  runs is saved, also in the tray while no headset is connected.
- Monitors keep their numbers between runs, so after a restart each one comes back
  where you put it in the headset.
- The codec you choose in the headset stays chosen when the graphics card has to use
  another one.
- The PC, its window and the headset take their texts from one file per language, and
  a language can be added with a file of your own (see the README); it then shows in the
  language choice.
- The tray shows Prostir's own icon also when the icon is installed outside `/usr/share`
  and `~/.local/share` (the Nix package), or not at all: Prostir looks for it in every
  XDG data directory and sends the picture itself with the tray item, where it used to
  show a stock monitor icon.
- The PC's tray, its notices and what it tells the headset follow the language chosen in
  the settings window at once, with no restart, and a language added with a file works
  there too. `prostir ctl`, its help and `prostir --help` speak the language of the
  terminal. Messages are whole sentences, so a language can put the numbers and names
  where it needs them.

### Counting users only with your yes

- Official builds count this PC among Prostir's users only if you agree. The first
  time the settings window opens, it asks "Count this PC among Prostir's users?", says
  what would be sent (once a day one request with only the date in it, no ID, PC name
  or settings), links to the privacy policy and offers Yes and No, neither chosen.
  Nothing is sent unless you answer Yes, so a PC where nobody answered (one that only
  runs `prostir serve`, a server, CI) never counts. The rest of the window works meanwhile.
- 0.1 counted until turned off and said so in a notification on the first start; that
  notification is gone. After an update from 0.1 the window asks once too, and nothing
  is sent until you answer; counting turned off in 0.1 stays off and is not asked
  about.
- Change the answer at any time in the settings window, the tray ("Count this PC among
  users") or with `prostir ctl count yes|no` (`prostir ctl count status` shows it). An
  AI agent over MCP can say no but never yes. `PROSTIR_NO_COUNT=1` still turns it
  off.
- As every build asks first, every release build may count, also one built from
  source: the key is in the source (`crates/prostir/count.key`), and
  `PROSTIR_COUNT_TOKEN` at build time still takes its place. Debug builds and the tests
  never count. A distribution that does not want counting builds without the `count`
  feature (`--no-default-features --features desktop`), and the window never asks. The answer is kept in `settings.txt`
  (`count unasked`, `yes` or `no`) and is in the local API's state (`counting`).

### The mouse and keyboard only with your yes

- A headset no longer controls the PC's mouse and keyboard until you allow it on the
  PC: its clicks, the wheel, touches, the mouse following your gaze and moving a window
  to a monitor. The first time a headset tries, the PC asks once, in a notification
  ("Quest 3 wants to control the mouse and keyboard on this PC. Allow?", Allow or Not
  now), in the tray and on the Headsets page of the settings window. Allow keeps the
  answer in `settings.txt` for that headset; Not now is not asked again until Prostir
  starts again. The switch "Mouse and keyboard control" for each headset on the
  Headsets page, and `prostir ctl input on|off HEADSET`, change it at any time, and the
  headset follows at once. An AI agent over MCP can turn it off but never on.
- In the headset, a press on a monitor of a PC that has not allowed it says once where
  to turn it on.
- On KDE Plasma the desktop asks once more, the first time input is needed, whether
  Prostir may control the mouse and keyboard, and remembers the answer; on Hyprland no
  such question is asked. Where the person says no, the headset is told.
- **Existing pairings lose the mouse and keyboard after this update until you allow
  them**: a headset without an `access` line in `settings.txt` now has every right but
  `input` and `clipboard`. A headset with an `access` line keeps exactly the rights its
  line names.

### Nothing runs while the headset is off

- Prostir starts with the system by default: its first start turns that on, and
  from then on it is kept as you choose it. Turn it off in the tray ("Start with the
  system"), the settings window or with `prostir ctl autostart off`; it stays off,
  also after updates. An update from 0.1 keeps what 0.1 did: on with its autostart
  entry (or systemd's socket), off without.
- On KDE Plasma (and other desktops with systemd) nothing of Prostir runs until a
  headset comes: systemd waits for it (`prostir.socket`) and starts Prostir when the
  headset connects, asks for the PC or is plugged in by USB. Turning it on enables
  the socket and removes the autostart entry of 0.1. Packages install the units and a
  preset that enables the socket for new users.
- Without systemd, and on Hyprland (`exec-once = prostir serve`), `prostir serve` sleeps in a
  small watcher that wakes for nothing (about 1 MB of its own memory) and starts the
  rest when a headset comes. A Quest plugged in by USB is noticed without waking for
  other devices. When another program holds Prostir's port, a notification and
  `prostir ctl status` say so. A crash of the rest no longer loses the port: the next headset
  starts it again.
- Once no headset needs it (none connected, no monitors waiting, no settings window,
  no pairing), Prostir leaves after 10 s, and the headset's next visit starts it
  again. `prostir serve --stay` keeps it running, as before.
- A headset can find its PC by asking, and the PC answers every headset only until it
  is paired, then only its own, so others nearby do not see it. A headset the PC
  forgot can no longer find it. A headset can also ask
  a PC it knows straight at its address, through a VPN such as Tailscale or WireGuard
  too, with no port opened on the router. The PC no longer announces itself, and the
  headset no longer scans the local network for it: it asks, and a PC answers only the
  headsets it should.
- "Pair a new headset" in the tray, the settings window or `prostir ctl pair` lets a
  new headset find the PC for 3 minutes, until it pairs or "Stop pairing". When a new
  headset asks for a paired PC, the PC shows "New headset nearby. Pair it?" with a
  button that does the same.
- A headset that shows its pairing code while the settings window is open has the
  code typed in the window, not in a separate dialog.

### Control from the PC

- `prostir ctl` asks the running Prostir from a terminal, a script or a hot key:
  `prostir ctl recenter`, `prostir ctl profile Work`, `prostir ctl monitor add
  2560x1440@125%`, `prostir ctl status`, `prostir ctl watch` (the headset connecting,
  taken off, put on, leaving), each with `--json` and exit codes for scripts.
- The same on D-Bus for other programs and hot keys (`io.github.prostir_app.Prostir`
  on the session bus, see `LOCAL-API.md`).
- `prostir mcp` offers the same to an AI agent over the Model Context Protocol
  (`claude mcp add prostir -- prostir mcp` for Claude Code): the state, monitors and
  their arrangement, headset commands, a picture of a monitor, and waiting for the state
  to show a change. `prostir ctl screenshot ID` saves a picture of a monitor. Pairing
  stays with the person: the state an agent reads never has the pairing code the PC
  shows (`pairing.pc_code` is `null`, `pairing.pc_code_shown` says whether there is
  one), it cannot type the code a headset shows, it takes no screenshot while a pairing
  code is good (for 5 minutes after the PC made it, though nothing may show it now),
  and it can open the pairing window only if the person started the server with
  `prostir mcp --allow-pairing`.
- One program, `prostir`, with one menu entry: `prostir` opens the settings window and
  starts Prostir in the background if it is not running; the tray has "Settings…" too.
  `prostir serve` runs it in the background, as autostart and systemd start it: on
  Hyprland, change `exec-once = prostir` to `exec-once = prostir serve`. The window is
  a process of its own, so the background part never loads its graphics libraries (EGL, X11)
  and a window that crashes takes nothing else down. 0.1's options without a command
  (`prostir -m 2560x1440`) still run it in the background, with a warning in the log.
  A bare `prostir` that the session starts (0.1's autostart entry, or Hyprland's
  `exec-once` right after login) also runs in the background, not the window; the
  autostart entry is changed to `prostir serve`, and on Hyprland a notification says to
  change the line. `install.sh` changes the entry too and points out such lines.
- Starting the settings window while one is open brings the open one forward and quits,
  also when the first has only just opened: the open window answers from the moment it
  has its name on the session bus, so the second start, or Prostir quitting and asking
  the window to close, no longer waits for an answer that was lost.
- The log tells where a thread broke: a panic in the PC app or the headset app is written
  to the log as an error, with the thread's name, the place in the code and the first
  frames of its backtrace (for the first few panics; `RUST_BACKTRACE=0` turns it off),
  besides being printed as before. On the headset it was lost (`adb logcat -s prostir`
  now has it); on the PC it was outside the log's format.
- A thread of the PC app that stops because of a bug no longer leaves its part dead
  with only that line in the log: it tells whatever depends on it. The thread that
  accepts connections, the one that makes the headset's sound device and microphone,
  the one that follows the sound system, the one that follows adb for a Quest plugged in
  by USB, and the local API's own threads are each started again once, and the log
  says so; a second stop in a row is one error line. Where starting again would only
  meet the same fault, the part closes what it served: the timer that ends a
  connection whose setup takes too long closes every connection it watched and every
  new one at once, so no setup can hang, and Prostir refuses new connections, trusted
  headsets too, until it is started again (an error line says so, as it does when the
  accepting thread has stopped twice). On KDE, a stop of the thread that reads KWin's
  events closes every stream, so the monitors are made again on a new connection and
  no picture stays frozen; on Sway and Hyprland, a stopped capture thread has its
  output and stream made again, and a stopped pointer thread puts the pointer back into
  the pictures. The "New headset nearby" notice no longer counts as shown after its
  thread stops, so Prostir can still leave when idle. A stopped encoder bus thread
  makes that monitor's stream again, as after an encoder error, and a search for
  encoders that crashed leaves an empty list of encoders instead of a hang.
- When the system starts the PC app (the headset connecting, a Quest plugged in), each
  line of its log in the journal has its own priority, so `journalctl -p warning` shows
  the warnings and errors and nothing else.

### Sound

- The PC tray says when the headset's microphone has no permission to record, so a
  silent microphone is no longer a mystery.
- The PC no longer keeps a microphone setting of its own: its microphone follows the
  switch in the headset.
- The PC no longer asks the sound system twice a second whether a program records
  from the headset microphone: the sound system tells it, so the headset microphone
  starts within a few hundredths of a second of a program starting to record (before:
  up to half a second), and nothing on the PC wakes while the sound is idle.
- The headset microphone starts as soon as it is allowed ("Ask again" in the menu, or
  the system's settings) while a PC program records; before, it stayed off until the
  program started recording again. A refusal in the system's prompt shows at once, not
  after a minute.
- The PC's sound no longer stays silent for the rest of a session when the headset's
  sound output does not open for a moment: it is tried again until it plays.
- The logs say how much sound the network lost: the PC's for the headset microphone,
  the headset's for the PC's sound, apart from the silence the PC does not send.
- One volume for the headset and the PC, where the headset lets apps set its volume: the
  headset's volume buttons move the PC's volume for the headset, and the PC's
  volume slider, volume keys or the settings window's slider move the headset's volume.
  The headset goes to the nearest step of its own in the direction you moved, so a
  change of 1 % still changes it, and a slow drag no longer jumps between two steps.
  Mute and unmute on either side apply on both. Only the main headset's volume is
  shared.
- Sound from the screen picks the right window of an app that has several (full screen
  first, then the top one), and of two apps playing, the one that started last.

### Connection

- While no PC answers, the headset says what to do: with no paired PC, after 5 s, how to
  open pairing on the PC, to type its address (the settings window shows it where you
  pair) or to use a USB cable; with a paired PC, after 30 s, that the PC does not
  answer and that Prostir must run on it, on the same network. The headset asks nobody
  while you do not wear it or while a PC is in use.
- A USB cable now works with the other ways of reaching a PC. The headset tries the
  cable first, but takes only the PC you want: after "Change PC" it does not go back to
  the PC you just left, and a PC you picked is the only one it connects to by itself.
  A USB setup left behind after Prostir quit no longer stops the headset from finding
  the PC on Wi-Fi, and Prostir takes its USB setup away when it quits. The PC notices a
  headset plugged in at once, with no check every few seconds.
- When the PC runs another version of Prostir, the headset's page that says which side
  to update also offers "Change PC" and lists the other PCs found, with "Type IP", so
  another PC can be picked meanwhile. After "Change PC" the headset does not dial that
  PC again over the USB cable until you pick one.
- A PC picked in the menu, or paired with over USB, no longer holds the headset to
  that address: once its session is open, the headset finds the PC again over Wi-Fi
  when the cable is pulled, or at its new address when it gets one.
- When the PC cannot pair (no window for the code, another headset pairing, too many
  wrong codes), the headset shows what the PC said and asks again ("Pairing did not
  start on the PC", with "the other way round"), instead of counting wrong codes and
  trying again and again.
- A PC that forgot the headset is offered as such ("The PC no longer knows this
  headset"), not as a new PC, and pairing with it again says "Paired with".
- Forgetting a PC while the headset is connecting to it opens no session with it; a
  Forget that cannot be saved changes nothing.
- A PC you forget can no longer stay connected or come back as paired when the headset
  was just reaching it, or had just paired with it: it is offered as a new PC.
- "Blocked by the firewall" is said only after the PC refused the connection twice in a
  row, and goes away once a connection opens.
- Leaving a PC, or a dropped connection, no longer leaves monitors with a frozen
  picture; a video decoder that fails is started again, and a background picture too
  big for the headset no longer stops the app.
- A dropped connection, a PC gone to sleep or a headset switched off is noticed within
  5 s on both sides (it took about 10 s).
- A headset put to sleep (its power button) gives the desktop back to the laptop
  within about a second; one taken off while awake after 5 s (it was 10 s). Taken
  off, the headset tells the PC within a second where it has a presence sensor
  (`XR_EXT_user_presence`), instead of when the system put it to sleep 15 s later.
- The headset says why a session ended: "The PC app was closed", "The PC ended the
  connection", or "No connection to the PC" when it fell silent. It looks for the PC
  again as before.
- "Forget paired headsets" in the PC tray ends the session of the forgotten headset at
  once; the headset then offers to pair again.
- Leaving a PC in the headset (another PC, forgetting it, closing the app) tells the
  PC why, and the PC writes it in its log. Both sides log the round trip of the
  connection every 10 s.
- What the tray asks of the headset (bring the monitors in front, No limits) waits for
  the headset's answer; a headset that does not answer within 30 s is written in the
  log instead of being waited for.
- A headset can be given more or fewer rights with a line in `headsets.txt` (see the
  README). A mistyped line gives that headset no rights rather than all of them.
- The PC keeps everything of a paired headset in one file, `~/.config/prostir/headsets.txt`:
  its key and name, its rights, when it was last seen and the find secret it is still
  owed. Forgetting a headset is one write of it, so a crash or a full disk leaves the
  headset paired or forgotten, never trusted without its rights or with rights left
  over for the next pairing. `prostir ctl forget` says done only once that is on disk,
  and otherwise that it is not saved yet (as does a notification for the tray's "Forget
  paired headsets"); Prostir keeps trying until it is. Every other write is made off the
  control loop.
  The first start moves `paired_headsets`, `find_secret_owed` and the `access` lines of
  `settings.txt` of earlier builds into it, and removes the old files.
- Turning a headset's mouse and keyboard off (`prostir ctl input off`, the settings
  window) and `prostir ctl forget --all` are said done only once `headsets.txt` is on
  disk, as forgetting one headset is. Quitting while a forget or such a change is still
  being written (a slow disk) waits up to 10 s for it, while the desktop puts the
  monitors back, and shows a notification when it is still not saved. systemd gives
  `prostir.service` 15 s to stop (it was 8 s).
- The connection is also protected against quantum computers of the future: its keys
  come from both X25519 and ML-KEM-768 (FIPS 203), so a connection recorded today stays
  unreadable even if one of them is broken later. A headset with Prostir 0.1 is told to
  update, as before; a new headset that reaches a PC with Prostir 0.1 says to update
  Prostir on the PC.
- The encryption keys of a connection change every 1048576 records in each direction,
  well within what AES-GCM allows one key, so a session that streams for a whole day
  stays safe. Both sides change them by the count alone, with nothing sent for it.
- The PC no longer goes through a full pass of its control loop for each position of the
  headset's pointer (up to once a frame, 72 to 120 a second): it built every part of its
  state and compared it with the last one for nothing, so a pass that came late made the
  mouse late. Clicks, the wheel, touches and everything else are handled as before.
- The mouse, clicks, the wheel and touches from the headset now go straight to the PC's
  input, no longer through the control loop that handles everything else, so they no
  longer wait while it is busy (a request, the desktop's news). Whether the headset may
  use the mouse and keyboard is still decided there and holds from the next movement:
  a right taken away, the headset taken off or the session ended stops the very next
  one, and whatever was held is let go.
- A headset can no longer make the PC's memory grow by sending messages or input faster
  than the PC handles them: at most 32 of its messages and 64 of its clicks, wheel turns
  and touches wait at once, and then the PC reads no more from it until it caught up,
  so the network holds the headset back instead. Where the headset looks and its
  battery take no room there (only the newest counts), so looking around while the PC
  is busy never holds up the mouse.

### Security

- Wrong pairing codes are no longer forgotten when Prostir leaves while idle (started by
  systemd or the sockets' watcher): it stays until the longest pause after the last
  wrong code is over (15 minutes). Before, someone on the network could type four
  wrong codes, wait the 10 seconds until Prostir left, and start over with a fresh
  count, trying a few codes every half minute instead of one every 15 minutes.
- One device on the network can no longer keep every other headset from connecting or
  pairing. The PC sets up at most 3 connections at a time from one address (16 in all)
  and closes the next one at once, with a line in its log once a minute. Headsets on USB
  come from one address and share those 3. A device with several addresses can still
  fill all 16 places.
- What the PC and the headset read from the network before pairing is checked in every
  place, so a message with a number at the edge of its range (an angle, a sound
  timestamp) can no longer make either panic. The headset gives up on a PC that has not
  finished the handshake within 10 s, whatever it sends meanwhile. While it waits for
  the PC's answer or for the pairing code it accepts only a few extra messages, so a PC
  it has not paired with cannot fill its memory, and the page of another version shows
  at most 24 plain characters of the PC's version.
- The PC takes a pairing attempt only while "Pair a new headset" is open, over a typed
  address and USB too, and one headset each time it is opened. A headset that asks
  outside it is told at once that pairing is not open, with no dialog on the PC and no
  wrong code counted, so someone on the network can no longer hold pairing or pause it
  for 15 minutes while nobody pairs. Opening it lifts the pause after wrong codes, and
  the settings window shows which headset pairs, with "Stop this attempt" for one that
  is not yours. A headset told that another headset is pairing tries again by itself.
- After a pairing attempt that did not start, the PC no longer drops the headset's
  next message when it is not the pairing message of that attempt.
- The headset gives up a pairing that takes more than 10 minutes in all, and one in
  which the PC sends more than a few messages it does not know, so a PC it pairs with
  can no longer hold it in pairing by sending something every few minutes.
- The headset no longer shows its key to a PC it does not trust and was not asked to
  pair with (one at the end of its USB cable, at a trusted PC's old address, in
  `host.txt`, picked in the menu or copying a real PC's answer): it closes the connection in the middle of the
  handshake, before its key goes, and still offers that PC for pairing. Before, every
  PC it dialed learned the key, which tells the headset apart on any network. Such a
  PC's version is now said only once you agree to pair with it.
- Hardening of the handshake, with no change on the wire:
  - The PC and the headset refuse an X25519 key of low order, ephemeral or long-term,
    which gives an all-zero shared secret; such a key is never paired, and one in a
    file of trusted devices is not trusted.
  - The PC starts at most 10 new connections a second from one address and 50 in all,
    and closes the next one at once, before the handshake's work, so a first message
    sent again and again cannot keep its cores busy. A headset that reconnects after
    a lost Wi-Fi stays far below.
  - The private key, the pairing key and the key file's text are wiped from memory once
    used, and the PC writes no core dump on Linux. What the libraries keep is listed
    in `PROTOCOL.md`.
  - A key file whose public key does not match its private key is refused; tags are
    compared in constant time, in discovery too; test-only pinning of the handshake's
    randomness is no longer built into the apps.
  - `PROTOCOL.md` has the security argument of the hybrid handshake: assumptions,
    what each side knows after each message, why both X25519 and ML-KEM-768 have to
    break, and the limits (key confirmation, classical authentication).

### For contributors

- A claim on an issue (`/take 2w`, see `CONTRIBUTING.md`) lasts until the date of its
  plan; the fixed rule of 10 and 14 days, which ignored the plan, is gone. On that day
  the bot asks how it is going, and the issue is free 3 days later; a comment from the
  holder moves that to 3 days after the comment, and `/take` with a new time moves the
  plan. An open pull request (a draft too), the label `long claim` and write access keep
  a claim as before. An issue a maintainer assigned by hand has a plan of 2 weeks from
  the assignment, and one left by a pull request closed without a merge is asked about
  at the next daily pass. The reply to `/take` names both dates, and the issue forms say
  how to take an issue.
- On a pull request of 300 changed lines or more that links no issue, by someone without
  write access, the bot leaves one friendly comment asking to link the issue it fixes.
  Nothing is blocked or labelled, and edits and pushes do not repeat it.
- A test of `prostir-proto` fails on any changed byte of what is frozen: the samples of
  the files the apps write (`crates/*/tests/samples/`), the pairing's test vectors, the
  example messages of `PROTOCOL.md` and the pinned handshake values. It names the file
  and both hashes and says that a change needs a new protocol version;
  `PROSTIR_BLESS=1 cargo test -p prostir-proto --lib tests::frozen` writes the new
  list. CI runs it whenever a sample or `PROTOCOL.md` changes.
- Code moved or tidied with no change in what the programs do: the PC's router only
  delivers, while the control loop decides what each headset decodes, when a stream
  starts over, what the log reports and the route table, and each encoder, the sound
  and the mouse pointer go through a sender with its own lock; the long files of the
  settings window, the testkit and the API types are split by topic; the layout's
  `place_piece` and `line_up_rows` read as named steps, and a monitor wider than its
  circle gets the least radius instead of a NaN (only the test generator made one). Two
  tests that failed on a slow disk (Windows) or raced the PC taking the headset's
  arrangement now wait for it.

## 0.1.3 (2026-11-20)

Fixes for the PC part. The headset app is the same as in 0.1.2.

### Monitors and windows

- On KDE, sharing one of Prostir's monitors in another app (Discord, OBS) no longer
  leaves it shrunk: Prostir puts its size back within a second.

### Sound

- The headset microphone could record only silence on the PC: the sound system kept
  a mute or a near-zero volume on Prostir's internal sound device from an earlier
  run. It now always stays at full volume.
- A recording no longer starts with old sound or loses its first moments, and sound
  held up by a Wi-Fi hiccup is dropped instead of coming out late: what you say comes
  out about 20 ms later.

### Packages

- The AUR has a source package, `prostir`, next to the prebuilt `prostir-bin`; either
  one replaces the other.

## 0.1.2 (2026-11-19)

A fix for the headset app. The PC part is the same as in 0.1.1.

### Monitors and windows

- Tapping a monitor on the map no longer closes the app when monitors overlap or
  stand far apart.

## 0.1.1 (2026-11-19)

Fixes for things that came up in the first days of use. Update both the PC part and
the headset app.

### Monitors and windows

- Take the headset off and put it on again, or let it reconnect after a short drop,
  and the monitors show their picture straight away. On KDE the picture used to stay
  frozen, or the monitors did not come back until the headset app was restarted.
- Windows that cross from one monitor to the next continue where they do in the
  headset. The desktop is now arranged from where the monitors' edges meet in space,
  so it no longer depends on where your head was when the arrangement was centred.
- Line up (the A button) stands every monitor upright again and joins the laptop
  screen after the monitors, so a monitor never ends up hanging off the laptop screen
  instead of beside the main one.
- Moving all monitors together keeps the arrangement in one piece while it moves.
- The map in the Monitors tab shows the monitors as the desktop has them, each at its
  own size.
- Cinema mode no longer loses your arrangement: opening the Meta menu, resizing with
  both hands, follow mode or a profile switch while in cinema used to save the cinema
  screen over it. Started in cinema mode, the app shows the cinema screen.
- After the PC part restarts, the desktop is arranged the way the monitors stood in
  the headset straight away, above and below included.
- A monitor that comes back with another resolution (a profile, a rotated monitor)
  keeps the same size of text as its neighbours, instead of the width the old
  resolution had. After a restart, "left", "middle" and "right" in the menu match
  where the monitors stand.

### In the headset

- Monitors stay visible under the Meta system menu instead of going dark.
- The app no longer closes when you come back to the headset, and it connects again
  after Horizon OS restarts it.
- With hands: a quick pinch on a menu button presses it when you let go; pinch and
  hold takes the menu, on a button too. Something taken within reach follows your
  hand, so you can pull it closer.

### PC

- A codec or encoder switch that fails leaves every monitor working with the previous
  settings, instead of a broken set that could later crash the PC part.
- Reconnecting starts each monitor's picture over once, not twice.
- Monitors given with `-m` no longer reset the sound and microphone choices, and
  quality changes in the tray are kept when no headset is connected.
- A hung `kscreen-doctor`, `qdbus`, `pactl` or screenshot tool can no longer hang
  Prostir.
- The PC part is split into a shared core and a Linux layer, the groundwork for
  GNOME and other systems. Nothing changes in use.
- The AUR package is published automatically, and release builds retry downloading
  the OpenXR loader.

## 0.1.0 (2026-11-18)

First public version.

### Monitors

- Virtual monitors that are real outputs of the desktop: KWin virtual outputs on KDE
  Plasma 6, headless outputs captured with wlr-screencopy straight into GPU buffers on
  Hyprland. Windows, panels and the mouse treat them like plugged-in screens.
- Up to six, at 1920×1080, 2560×1440, 3840×2160, 3440×1440 or 1440×2560, added,
  removed and made primary from the headset, on a map of the monitors as seen from
  where you sit.
- Shown as OpenXR compositor layers, flat or curved, so text stays sharp.
- Layouts: Around me, Wall and Lying down. Move, turn, bring nearer and resize any
  monitor with a controller or your hands, one at a time or all together.
- Line up (the A button, the Monitors tab or the palm menu) closes the seams in your
  own arrangement: neighbours join edge to edge, curving around you at the sides and
  tilting towards you above or below. Monitors put clearly apart stay.
- Stick together: a monitor let go almost against another joins it edge to edge; the
  edge lights up while you drag.
- The desktop is arranged the way you see it, so the mouse crosses where the monitors
  meet in the headset, sideways and up or down.
- The laptop screen in the headset, as part of the arrangement; it hides when the lid
  is closed.
- Profiles Work, Cinema and Lying down, each of which can be overwritten with your own
  setup. Monitors of the same size stay when you switch, so their windows do not move.
- Cinema mode (one big screen, and you pick which), focus mode (other monitors dim) and
  follow my head.
- Detach up to three PC windows into floating panels and attach them back; move the
  active window to the monitor in front of you; save a screenshot of that monitor to a
  Prostir folder in your Pictures folder (on KDE taken from that monitor's own stream).
- Monitor brightness for all monitors at once (100, 80, 60 or 40 %).

### In the headset

- A menu with Quick, Monitors and Settings tabs, which you can touch with a finger when
  your hands are in view.
- A round palm menu: hold an open palm to your face for In front, Focus, Cinema,
  Mouse?, Screenshot, Line up and Menu, with the time, the date and the headset's
  battery in the middle. Left or right hand; 24- or 12-hour clock, the date in
  Ukrainian, English or numbers. The round menu button by the monitor can be hidden.
- Hands shown, and if you like used for pointing: pinch to click, pinch and hold to
  drag.
- Backgrounds: black, your room through the passthrough cameras (plain or dimmed),
  four built-in panoramas or a picture of your own. A keyboard window shows the real
  desk.
- The "Mouse?" button shows where the pointer is, with rings; on Hyprland the mouse can
  follow your gaze.
- Optional PC notifications in the headset and rest reminders; a 72 Hz display rate to
  save battery.
- First-run tips, and a start screen that explains where to get the PC part.
- Ukrainian and English, in the headset and on the PC.

### Sound

- PC sound plays in the headset, and the headset microphone becomes the PC's
  microphone. The headset records only while a PC app listens and the microphone switch
  in the headset is on.
- Optional sound from the screen: the sound comes from the side of the monitor whose
  window is playing it.

### PC

- Encoding on the GPU through VA-API (tested on Intel; AMD should work but is
  untested) or NVENC on NVIDIA (experimental and untested), and on the CPU with x264
  everywhere else. HEVC or H.264, video quality and sharper text, set from the headset
  or the tray.
- Tray icon: connection status, headset battery with a warning at 15 %, monitors in
  front of you, video quality, autostart (KDE), the usage counter, forgetting paired headsets.
- Taking the headset off pauses streaming; after 10 s the virtual monitors go away and
  windows, the panel, sound and microphone return to the laptop until you put it on
  again.
- When the headset and the PC run versions that cannot talk, both say which one to
  update.
- Packages: `prostir-bin` on the AUR, a `.deb` and an `.rpm` (Fedora), a tarball with
  `install.sh` (with `--autostart` and `--uninstall --purge`), and a Nix flake
  (`nix run github:prostir-app/prostir`, NixOS and `nix develop`). Every release
  ships `THIRD-PARTY-LICENSES.txt`.
- Official builds count how many PCs use Prostir: one anonymous request a day with only
  the date in it, announced on the first start; off in the tray or with
  `PROSTIR_NO_COUNT=1`. Builds from source never count.

### Connection and security

- The headset finds the PC over Wi-Fi by itself, or you pick it from a list or type its
  IP address. In developer mode a USB cable works too (`adb reverse`).
- Encrypted connections (Noise XX) and one-time pairing with a 6-digit code (SPAKE2),
  confirmed in the headset first and typed on either side. The PC slows down repeated
  failed attempts.
- The headset lists the paired PCs, and you can forget any of them.
- The protocol between the headset and the PC is documented in `PROTOCOL.md`.
- Website with downloads and the privacy policy: prostir.ishawyha.dev.
