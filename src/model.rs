//! Small, deterministic calculations shared by the Windows application and tests.
use crate::design::{px, Rect};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counters {
    pub idle: u64,
    pub kernel: u64, // Win32 kernel time includes idle time.
    pub user: u64,
}

pub fn cpu_percent(before: Counters, now: Counters) -> Option<u8> {
    let idle = now.idle.checked_sub(before.idle)?;
    let total = now.kernel.checked_sub(before.kernel)?
        .checked_add(now.user.checked_sub(before.user)?)?;
    percentage(total.checked_sub(idle)?, total)
}

pub fn ram_percent(total: u64, available: u64) -> Option<u8> {
    percentage(total.checked_sub(available)?, total)
}

fn percentage(used: u64, total: u64) -> Option<u8> {
    if total == 0 || used > total {
        return None;
    }
    Some(((u128::from(used) * 100 + u128::from(total) / 2) / u128::from(total)) as u8)
}

pub fn hud_rect(area: Rect, dpi: u32) -> Rect {
    let w = px(320, dpi).clamp(1, area.w.max(1));
    let h = px(118, dpi).clamp(1, area.h.max(1));
    let x_pad = px(16, dpi).clamp(0, (area.w - w).max(0));
    let y_pad = px(16, dpi).clamp(0, (area.h - h).max(0));
    Rect { x: area.x + area.w - w - x_pad, y: area.y + y_pad, w, h }
}

pub fn self_test() -> bool {
    let base = Counters { idle: 20, kernel: 50, user: 30 };
    let next = Counters { idle: 100, kernel: 130, user: 50 };
    let area = Rect { x: -1600, y: 40, w: 1600, h: 960 };
    let layout = crate::design::shell_layout(1024, 660);
    let frame = crate::design::startup_frame(30, true, false);
    cpu_percent(base, next) == Some(20)
        && cpu_percent(next, next).is_none()
        && ram_percent(16, 5) == Some(69)
        && hud_rect(area, 96).x == -336
        && layout.main.w > 0 && frame.active && crate::design::palette::ACCENT.colorref() != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn portable_entry_math() { assert!(self_test()); }
    #[test] fn refuses_decreasing_or_malformed_counters() {
        let a = Counters { idle: 10, kernel: 10, user: 10 };
        assert_eq!(cpu_percent(a, Counters { idle: 11, kernel: 11, user: 9 }), None);
        assert_eq!(cpu_percent(a, Counters { idle: 22, kernel: 12, user: 10 }), None);
        assert_eq!(ram_percent(4, 5), None);
        assert_eq!(ram_percent(0, 0), None);
        assert_eq!(ram_percent(u64::MAX, 0), Some(100));
    }
    #[test] fn position_is_contained_in_negative_or_small_monitor() {
        let a = Rect { x: -740, y: -440, w: 340, h: 160 };
        let r = hud_rect(a, 192);
        assert_eq!((r.x,r.y,r.w,r.h), (-740,-440,340,160));
        let b = hud_rect(Rect { x: 40,y: 60,w: 1400,h: 900 }, 120);
        assert_eq!((b.x,b.y,b.w,b.h), (1020,80,400,148));
    }
}
