//! The map of the monitors in the menu, with any arrangement of them.

use super::*;

/// The Monitors tab for `monitors` (id, width, height, desktop centre in pixels)
/// and the laptop screen (centre), standing on a flat wall as on the desktop and
/// mapped the way the headset maps them, drawn with each monitor picked in turn.
fn pick_each(
    panel: &mut Panel,
    monitors: &[(u32, u32, u32, f32, f32)],
    mirror: Option<(f32, f32)>,
    primary: u32,
) {
    use crate::layout::{Desktop, Placement};
    use glam::{Quat, Vec3};
    /// The laptop screen's number in these tests.
    const MIRROR_ID: u32 = 100;
    const METRES_PER_PX: f32 = 0.0003;
    let mirror = mirror.map(|(x, y)| (MIRROR_ID, 1920, 1080, x, y));
    let all: Vec<_> = monitors.iter().copied().chain(mirror).collect();
    let placements: BTreeMap<u32, Placement> = all
        .iter()
        .map(|&(id, w, _, x, y)| {
            let place = Placement {
                position: Vec3::new(x * METRES_PER_PX, -y * METRES_PER_PX, -2.0),
                rotation: Quat::IDENTITY,
                width: w as f32 * METRES_PER_PX,
            };
            (id, place)
        })
        .collect();
    let sizes: Vec<(u32, u32, u32)> = all.iter().map(|&(id, w, h, ..)| (id, w, h)).collect();
    let center = (Vec3::ZERO, 0.0);
    let spots = Desktop::of(&placements, &sizes, center, 0.0, Some(primary), &[]).spots();
    let mut st = sample_state();
    st.tab = Tab::Monitors;
    st.primary = Some(k(primary));
    st.physical_seen = spots
        .get(&MIRROR_ID)
        .map(|seen| (*seen, "eDP-1".to_owned()))
        .into_iter()
        .collect();
    st.monitors = monitors
        .iter()
        .map(|&(id, width, height, ..)| MonitorEntry {
            id: k(id),
            label: (id + 1).to_string(),
            width,
            height,
            place: Place::Center,
            seen: spots.get(&id).copied(),
            scale: 100,
            picture: Picture::Shows,
        })
        .collect();
    for selected in std::iter::once(None).chain(monitors.iter().map(|m| Some(k(m.0)))) {
        st.selected = selected;
        panel.set_state(&st);
        // Every shape is still made, only next to no pixels are filled: fast.
        panel.pixmap = Pixmap::new(1, 1).expect("1x1 is a valid size");
        panel.render_if_dirty();
    }
}

/// Six monitors that overlapped and then spread out, the primary a narrow
/// portrait one: picking another one on the map closed the app.
#[test]
fn picking_on_a_spread_out_map() {
    // As in monitors.txt: top-left corners, the third one primary.
    let corners = [
        (3440, 1440, 7600, 5600),
        (3440, 1440, -1720, 1280),
        (1440, 2560, 720, 1280),
        (2560, 1440, 2720, 1280),
        (3440, 1440, 4024, 2720),
        (2560, 1440, 5120, 4160),
    ];
    let monitors: Vec<_> = corners
        .iter()
        .enumerate()
        .map(|(id, &(w, h, x, y))| {
            let centre = |at: i32, size: u32| (at + size as i32 / 2) as f32;
            (id as u32, w, h, centre(x, w), centre(y, h))
        })
        .collect();
    let laptop = Some((192.0 + 960.0, 3840.0 + 540.0));
    pick_each(&mut Panel::new(), &monitors, laptop, 2);
}

/// Random arrangements of 1 to 6 monitors of the sizes the menu adds, close
/// together, overlapping or far apart, with and without the laptop screen: the
/// map draws whichever monitor is picked.
#[test]
fn picking_on_any_map() {
    const SIZES: [(u32, u32); 5] = [
        (1920, 1080),
        (2560, 1440),
        (3840, 2160),
        (3440, 1440),
        (1440, 2560),
    ];
    // xorshift64*, so every run tries the same arrangements.
    struct Rng(u64);
    impl Rng {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 32) % n
        }
        fn within(&mut self, spread: u64) -> f32 {
            self.below(2 * spread) as f32 - spread as f32
        }
    }
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut panel = Panel::new();
    for _ in 0..500 {
        // Centres (pixels) all within a few pixels, near each other, or far apart.
        let spread = [1, 2_000, 20_000, 2_000_000][rng.below(4) as usize];
        let count = 1 + rng.below(6) as u32;
        let monitors: Vec<_> = (0..count)
            .map(|id| {
                let (w, h) = SIZES[rng.below(5) as usize];
                (id, w, h, rng.within(spread), rng.within(spread))
            })
            .collect();
        let laptop = (rng.below(2) == 0).then(|| (rng.within(spread), rng.within(spread)));
        let primary = rng.below(u64::from(count)) as u32;
        pick_each(&mut panel, &monitors, laptop, primary);
    }
}
