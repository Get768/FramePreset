//! Emberline: platform-independent FramePreset design tokens/layout/motion.
//! All layout values are 96-DPI logical pixels. Win32 adapters own input and paint.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn colorref(self) -> u32 {
        self.0 as u32 | ((self.1 as u32) << 8) | ((self.2 as u32) << 16)
    }

    /// Opaque paint interpolation, not a composited overlay.
    pub fn mix(self, toward: Self, amount: f32) -> Self {
        let p = if amount.is_finite() { amount.clamp(0.0, 1.0) } else { 0.0 };
        let mix_channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * p).round() as u8;
        Self(mix_channel(self.0, toward.0), mix_channel(self.1, toward.1), mix_channel(self.2, toward.2))
    }
}

pub mod palette {
    use super::Rgb;
    pub const CANVAS: Rgb = Rgb(21, 22, 27);
    pub const SIDEBAR: Rgb = Rgb(16, 17, 22);
    pub const PANEL: Rgb = Rgb(30, 32, 39);
    pub const PANEL_INSET: Rgb = Rgb(24, 26, 32);
    pub const HOVER: Rgb = Rgb(42, 44, 53);
    pub const BORDER: Rgb = Rgb(49, 52, 62); // decorative only
    pub const CONTROL_BORDER: Rgb = Rgb(122, 128, 147);
    pub const TEXT: Rgb = Rgb(241, 242, 247);
    pub const MUTED: Rgb = Rgb(182, 186, 200);
    pub const SUBTLE: Rgb = Rgb(152, 157, 176);
    pub const ACCENT: Rgb = Rgb(239, 167, 127);
    pub const ACCENT_HOVER: Rgb = Rgb(247, 185, 152);
    pub const ACCENT_PRESSED: Rgb = Rgb(221, 147, 108);
    pub const ON_ACCENT: Rgb = Rgb(32, 20, 17);
    pub const ACCENT_WASH: Rgb = Rgb(53, 38, 36);
    pub const FOCUS: Rgb = Rgb(250, 202, 170);
    pub const GOOD: Rgb = Rgb(156, 217, 180);
    pub const WARN: Rgb = Rgb(237, 199, 126);
    pub const ERROR: Rgb = Rgb(249, 159, 163);
}

pub const STARTUP_MS: u64 = 400;
pub const FRAME_TIMER_MS: u32 = 16;
pub const NAV_WIDE: i32 = 208;
pub const NAV_COMPACT: i32 = 64;
pub const HEADER_H: i32 = 66;
pub const CARD_RADIUS: i32 = 12;
pub const CONTROL_RADIUS: i32 = 8;
pub const CONTROL_H: i32 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartupFrame {
    pub progress: f32,
    pub pulse: f32,
    pub sweep: f32,
    pub active: bool,
}

/// Feed monotonic elapsed milliseconds *after the first window paint*.
/// Only decorative header paint consumes the returned values. All text,
/// controls, keyboard handlers and hit rects are live independent of motion.
pub fn startup_frame(elapsed_ms: u64, allow_motion: bool, interrupted: bool) -> StartupFrame {
    if !allow_motion || interrupted || elapsed_ms >= STARTUP_MS {
        return StartupFrame { progress: 1.0, pulse: 0.0, sweep: 1.0, active: false };
    }
    let t = elapsed_ms as f32 / STARTUP_MS as f32;
    let rise = (t / 0.30).min(1.0);
    let fade = ((t - 0.30) / 0.70).clamp(0.0, 1.0);
    let sweep = t * t * (3.0 - 2.0 * t); // smoothstep: quiet endpoints
    StartupFrame {
        progress: t,
        pulse: rise * (1.0 - fade) * (1.0 - fade),
        sweep,
        active: true,
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub const fn right(self) -> i32 { self.x.saturating_add(self.w) }
    pub const fn bottom(self) -> i32 { self.y.saturating_add(self.h) }
    pub const fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShellLayout {
    pub sidebar: Rect,
    pub header: Rect,
    pub main: Rect,
    pub hero: Rect,
    pub telemetry: Rect,
    pub details: Rect,
    pub wide: bool,
    pub compact: bool,
}

/// Cards are content-space rects, not clipped to the client height. On compact
/// windows the renderer has a scrollable dashboard body below the fixed header.
pub fn shell_layout(width_dp: i32, height_dp: i32) -> ShellLayout {
    let width = width_dp.max(0);
    let height = height_dp.max(0);
    let compact = width < 828;
    let wide = width >= 980;
    let sidebar_w = if compact { NAV_COMPACT } else { NAV_WIDE }.min(width);
    let header_h = HEADER_H.min(height);
    let available = (width - sidebar_w).max(0);
    let pad = (if compact { 16 } else { 26 }).min(available / 2);
    let gap = 16;
    let x = sidebar_w + pad;
    let y = header_h + 24;
    let content_w = (available - 2 * pad).max(0);
    let details_w = if wide { 224 + (content_w / 14).min(50) } else { content_w };
    let column_w = if wide { (content_w - details_w - gap).max(0) } else { content_w };
    let hero = Rect::new(x, y, column_w, 174);
    let telemetry = Rect::new(x, hero.bottom() + gap, column_w, 184);
    let details = if wide {
        Rect::new(hero.right() + gap, y, details_w, 374)
    } else {
        Rect::new(x, telemetry.bottom() + gap, details_w, 136)
    };
    ShellLayout {
        sidebar: Rect::new(0, 0, sidebar_w, height),
        header: Rect::new(sidebar_w, 0, available, header_h),
        main: Rect::new(sidebar_w, header_h, available, height - header_h),
        hero, telemetry, details, wide, compact,
    }
}

/// Signed 96-DPI -> physical pixel conversion with nearest rounding.
pub fn px(dp: i32, dpi: u32) -> i32 {
    let product = i64::from(dp) * i64::from(if dpi == 0 { 96 } else { dpi });
    let rounded = (product + if product < 0 { -48 } else { 48 }) / 96;
    rounded.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::palette::*;

    fn luminance(c: Rgb) -> f64 {
        fn unpack(n: u8) -> f64 {
            let s = f64::from(n) / 255.0;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        }
        0.2126 * unpack(c.0) + 0.7152 * unpack(c.1) + 0.0722 * unpack(c.2)
    }
    fn contrast(a: Rgb, b: Rgb) -> f64 {
        let a = luminance(a);
        let b = luminance(b);
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_colors_clear_4_5_on_surfaces() {
        for surface in [CANVAS, SIDEBAR, PANEL, PANEL_INSET, HOVER, ACCENT_WASH] {
            for text in [TEXT, MUTED, SUBTLE, ACCENT, GOOD, WARN, ERROR] {
                assert!(contrast(text, surface) >= 4.5, "{text:?} on {surface:?}");
            }
            assert!(contrast(FOCUS, surface) >= 3.0);
            assert!(contrast(CONTROL_BORDER, surface) >= 3.0);
        }
        for accent in [ACCENT, ACCENT_HOVER, ACCENT_PRESSED] {
            assert!(contrast(ON_ACCENT, accent) >= 4.5);
        }
        assert_eq!(ACCENT.colorref(), 0x7f_a7_ef);
        assert_eq!(CANVAS.mix(ACCENT, 0.0), CANVAS);
        assert_eq!(CANVAS.mix(ACCENT, 1.0), ACCENT);
    }

    #[test]
    fn startup_is_finite_and_interruptible() {
        let end = startup_frame(STARTUP_MS, true, false);
        assert_eq!(end, startup_frame(0, false, false));
        assert_eq!(end, startup_frame(80, true, true));
        assert_eq!(end, startup_frame(u64::MAX, true, false));
        assert_eq!(end.pulse, 0.0);
        assert!(!end.active);
        let mut previous = 0.0;
        for ms in 0..STARTUP_MS {
            let frame = startup_frame(ms, true, false);
            assert!(frame.active && (0.0..=1.0).contains(&frame.pulse));
            assert!((previous..=1.0).contains(&frame.sweep));
            previous = frame.sweep;
        }
    }

    #[test]
    fn width_breakpoints_never_overlap() {
        for width in [0, 64, 640, 760, 827, 828, 979, 980, 1024, 1280, i32::MAX] {
            let layout = shell_layout(width, 660);
            assert_eq!(layout.compact, width < 828);
            assert_eq!(layout.wide, width >= 980);
            assert!(layout.sidebar.right() <= layout.header.x);
            assert!(layout.hero.x >= layout.sidebar.right());
            assert!(layout.hero.right() <= width && layout.details.right() <= width);
            assert!(layout.hero.bottom() < layout.telemetry.y);
            if layout.wide {
                assert!(layout.hero.right() < layout.details.x);
            } else {
                assert!(layout.telemetry.bottom() < layout.details.y);
            }
        }
    }

    #[test]
    fn dpi_and_hit_test_use_consistent_half_open_bounds() {
        assert_eq!(px(40, 96), 40);
        assert_eq!(px(40, 120), 50);
        assert_eq!(px(40, 144), 60);
        assert_eq!(px(40, 192), 80);
        assert_eq!(px(1, 144), 2);
        assert_eq!(px(-1, 144), -2);
        assert_eq!(px(4, 0), 4);
        assert_eq!(px(i32::MAX, u32::MAX), i32::MAX);
        assert_eq!(px(i32::MIN, u32::MAX), i32::MIN);
        let r = Rect::new(5, 6, 8, 10);
        assert!(r.contains(5, 6) && r.contains(12, 15));
        assert!(!r.contains(13, 15) && !r.contains(12, 16));
    }
}

