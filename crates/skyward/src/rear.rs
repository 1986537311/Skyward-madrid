//! The rear-panel status screen of the Xiaomi 18 Pro Max (madrid).
//!
//! The rear panel is a 596 × 976 DSI display. Its content is drawn in
//! landscape (976 × 596) and turned a quarter clockwise for scan-out, as
//! Android's SurfaceFlinger does for it. It shows the time and the battery
//! while the pages are lit on the front panel.

use anyhow::{anyhow, Result};
use skyward_ui::surface::kms::KmsSurface;
use skyward_ui::{Canvas, Fonts, Rgba, Surface};

/// The landscape canvas handed to the renderer.
const PAGE_W: u32 = 976;
const PAGE_H: u32 = 596;
/// The rear panel's preferred mode, and the size of the frame it scans out.
const SCAN_W: u32 = 596;
const SCAN_H: u32 = 976;

const BACKGROUND: Rgba = Rgba::rgb(2, 6, 7);
const INK: Rgba = Rgba::rgb(239, 246, 247);
const MUTED: Rgba = Rgba::rgb(116, 142, 148);
const MINT: Rgba = Rgba::rgb(112, 235, 204);
const WARM: Rgba = Rgba::rgb(255, 163, 122);
const TRACK: Rgba = Rgba::rgb(29, 43, 45);
/// The rear camera overlaps a little of the panel. The page is turned a
/// quarter clockwise into the panel's scan-out frame, so the viewer's left
/// is the page's +x; keep the whole status layout this far past centre.
const CAMERA_CLEARANCE: f32 = 44.0;

/// What the rear panel currently shows, so it is only redrawn when it
/// changes: the clock once a minute, the battery when a reading arrives.
#[derive(Clone, PartialEq, Eq)]
struct Shown {
    clock: String,
    level: Option<u8>,
    charging: bool,
}

/// The rear panel of a madrid, opened beside the front screen.
pub struct Rear {
    panel: KmsSurface,
    shown: Option<Shown>,
}

impl Rear {
    /// Open the second built-in panel from the card the front screen already
    /// holds. It must be the 596 × 976 rear panel; anything else is refused.
    pub fn open(front: &KmsSurface) -> Result<Self> {
        let panel = front.open_secondary(1)?;
        let (w, h) = panel.size();
        if (w, h) != (SCAN_W, SCAN_H) {
            return Err(anyhow!("the second panel is {w}x{h}, expected the {SCAN_W}x{SCAN_H} madrid rear display"));
        }
        Ok(Self { panel, shown: None })
    }

    /// Bring the rear status page up to date. When the front panel is not lit
    /// the rear panel is turned off, and it comes back with its last content
    /// replaced by the current clock and battery.
    pub fn update(&mut self, front: &mut KmsSurface, awake: bool, clock: &str, battery: Option<(u8, bool)>, fonts: &Fonts) -> Result<()> {
        if !awake {
            if !self.panel.is_off() {
                self.panel.turn_off()?;
                self.shown = None;
            }
            return Ok(());
        }
        if clock.is_empty() {
            // The first tick has not set the clock yet; leave the panel dark.
            return Ok(());
        }
        let level = battery.map(|(level, _)| level.min(100));
        let charging = battery.is_some_and(|(_, charging)| charging);
        let now = Shown { clock: clock.to_owned(), level, charging };
        if self.shown.as_ref() == Some(&now) {
            return Ok(());
        }

        // Both panels share one DRM file. The front's page flip travels on the
        // same event queue, so wait for it before the silent rear commit.
        front.settle()?;
        let page = draw(fonts, clock, level, charging);
        let mut scan = Canvas::new(SCAN_W, SCAN_H);
        rotate_clockwise(&page.data, &mut scan.data, PAGE_W, PAGE_H);
        self.panel.present(&scan)?;
        self.shown = Some(now);
        Ok(())
    }
}

impl Drop for Rear {
    fn drop(&mut self) {
        if let Err(e) = self.panel.turn_off() {
            eprintln!("rear display: power down failed: {e:#}");
        }
    }
}

/// Draw the rear status page in landscape. Only text and rounded rectangles
/// are needed here; the palette follows the recovery's mint accent.
fn draw(fonts: &Fonts, clock: &str, level: Option<u8>, charging: bool) -> Canvas {
    let mut page = Canvas::new(PAGE_W, PAGE_H);
    page.clear(BACKGROUND);
    let cx = PAGE_W as f32 / 2.0 + CAMERA_CLEARANCE;

    page.text_center(&fonts.heading, "Skyward", cx, 88.0, 34.0, MUTED);
    page.fill_round_rect(cx - 42.0, 122.0, 84.0, 4.0, 2.0, MINT);
    page.text_center(&fonts.display, clock, cx, 272.0, 198.0, INK);

    let bar_w = 300.0;
    let bar_x = cx - bar_w / 2.0;
    let bar_y = 492.0;
    let bar_h = 12.0;
    if let Some(level) = level {
        let low = level < 15 && !charging;
        let tone = if low {
            WARM
        } else if charging {
            MINT
        } else {
            INK
        };
        let label = if charging { format!("+ {level}%") } else { format!("{level}%") };
        page.text_center(&fonts.strong, &label, cx, 432.0, 54.0, tone);
        page.fill_round_rect(bar_x, bar_y, bar_w, bar_h, 6.0, TRACK);
        let filled = (bar_w * level as f32 / 100.0).clamp(0.0, bar_w);
        if filled > 0.0 {
            page.fill_round_rect(bar_x, bar_y, filled, bar_h, 6.0f32.min(filled / 2.0), tone);
        }
    } else {
        page.text_center(&fonts.strong, "--%", cx, 432.0, 54.0, MUTED);
        page.fill_round_rect(bar_x, bar_y, bar_w, bar_h, 6.0, TRACK);
    }
    page
}

/// Turn `src` (a `width × height` RGBA page) a quarter clockwise into the
/// `height × width` scan-out frame the rear panel expects.
fn rotate_clockwise(src: &[u8], dst: &mut [u8], width: u32, height: u32) {
    let (w, h) = (width as usize, height as usize);
    for y in 0..h {
        for x in 0..w {
            let from = (y * w + x) * 4;
            let (to_x, to_y) = (h - 1 - y, x);
            let to = (to_y * h + to_x) * 4;
            dst[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clockwise_turns_a_page_into_a_tall_frame() {
        // A 3 × 2 page becomes a 2 × 3 frame: top-left goes to the top-right.
        let src: Vec<u8> = (0..6u8).map(|i| i + 10).collect();
        let mut dst = vec![0u8; 6];
        rotate_clockwise(&src, &mut dst, 3, 2);
        assert_eq!(dst, vec![13, 10, 14, 11, 15, 12]);
    }
}
