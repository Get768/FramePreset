# FramePreset Rust · Emberline

A native utility borrowing Discord Phoenix’s sense of speed and restrained hierarchy, not its identity or information architecture. Discord identifies Phoenix as its official Rust rebuild in [its help article](https://support.discord.com/hc/en-us/articles/45653406599575-How-to-Try-Discord-Phoenix-with-Nitro-Early-Access) and [release notes](https://discord.com/blog/discord-patch-notes-december-14-2026). The charcoal/copper palette, artwork, layout and motion below are original. No Discord asset, client code, theme, typeface or logos required.

## Layout

- Native caption/buttons, resizing, Snap and system keyboard behavior; no custom draggable dead areas. Logical px are 96 DPI, adapt coordinates once per DPI change. Start at ~1048×670 client; target min 760×560. Screen labels are Russian first; avoid mixing translations in a single sentence.
- Left rail: FramePreset mark + wordmark. Only **Обзор** and **HUD** are active in this slice. No fake tabs. Selected row has 3 px copper edge plus title weight and a warm dark surfaced background. At <828 dp collapse to 64 dp icon rail, retaining full labels via accessible name/tooltip. At 828–979 dp stack the status card below; ≥980 dp put it on the right. Keep persistent panel order and keyboard focus order when resizing.
- Header: breadcrumb/area label, then page title. No account avatar, servers, banners, bottom task bar, or marketing panel. Hover/focus indicate real actions only.
- Dashboard: one hero with an honest HUD state and clear **Включить HUD** or **Выключить HUD** button. Telemetry card shows real CPU and RAM, and FPS only if the collector can actually report FPS for the current target. If unavailable, optional value **—** plus **Нет данных о кадрах**; never numeric zero as missing. Compact status card shows **Активное приложение** or the configured executable basename only. No raw window title or path, no change to collector privacy.
- HUD: optional explicit executable name with **Авто** (default) and descriptive help. White-space or invalid input carries a short inline error. Keep a working toggle, relevant live state and system-only fallback visible. No invented ETW availability, unit labels, game recognition, or simulation.
- Preserve real dialog dependencies: standard keyboard traversal, Enter/Space activate, Esc cancels an open dialog, no keyboard traps. Give keyboard focus an outside 2 dp ring with 2 dp separation and do not render it permanently on mouse interactions. Tooltip never the sole label for an important state. For high contrast, honor system contrast colors where practical and use geometry/status words, never only tint.

## Primitives

- Rust authority: `src/design.rs`; SVG is a design reference with example numbers, not a program screenshot. Use Segoe UI 14/400 for body, 14/600 for buttons and navigation, page title 27/600, hero 24/600, numeric value 27/600 with tabular digits where available (Consolas can be used only for metrics). Body and button text never less than 13 dp, secondary 12 only for metadata. 8/12/16/24 grid; 12 dp card and 8 dp control corner radii; 40 dp actions, 44 dp sidebar row.
- Canvas #15161B, rail #101116, panel #1E2027, inset #181A20, divider #31343E (decoration only). Hover #2A2C35, interactive boundary #7A8093. Content #F1F2F7, secondary #B6BAC8, hint #989DB0. Copper #EFA77F with #201411 label; hover #F7B998, pressed #DD936C, selected background #352624. Focus #FACAAA; good #9CD9B4, attention #EDC77E, error #F99FA3. Static RGB/WCAG checks: primary ≥12.44:1, hint ≥5.16:1, accent label ≥7.24:1, interactive boundary ≥3.53:1 and focus ≥9.33:1 across declared surfaces. This is a token test, not a full accessibility certification.
- Mark: 24×24 local, snapped 2 dp strokes, two open angular corners `(6,11) (6,5) (15,5)` and `(18,13) (18,19) (9,19)`, center copper pulse `(5,15) (9,15) (12,9) (15,13) (19,13)`. Corners muted; pulse copper. Use normal vector strokes, not an external image. Skip glow, blur, translucency and full-window gradients.

## Startup and repaint budget

The first paint is the final shell, not a splash screen. Focus and click handlers never wait for animation. Start the optional clock after first paint; use elapsed monotonic time not frame count. Only the small decorative brand area animates. Baseline mark is always visible; the pulse tint brightens toward #FACAAA and settles, with a 1 dp sweep across up to 48 dp (do not draw a loading bar across the window). Draw sweep from `sweep * span_dp`; blend toward the focus tone by up to `0.6 * pulse`. Optionally use a 4 dp terminal spark but no opacity shift on controls or text.

| elapsed | appearance |
|---:|---|
| 0 ms | Shell already usable; mark at normal tint, no visible sweep. |
| 120 ms | Pulse at maximum; sweep moves through fixed brand strip. |
| 280 ms | Single restrained tail, no layout change or fake completion. |
| 400 ms | Static mark. Kill startup timer; no lingering hover loops. |

- Read [Win32 client-area animation preference](https://learn.microsoft.com/en-us/windows/win32/winauto/client-area-animation) via `SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut BOOL, 0)`. Off, API unavailable, contrast preference, or explicit local Reduce Motion means static frame from t=0. Changes in preference, button/key action, minimize or lost activation cancel the intro for this process instance. Restoring/repainting must not replay it.
- Schedule only while active at 16 ms interval (at most ~25 timed invalidation requests, not a frame-rate promise). Invalidate only brand rect and draw into the same active backbuffer where possible. If GDI backend cannot efficiently clip to the mark or first paint was already slow, cap at ~30 Hz or disable motion rather than invalidate whole window persistently. No per-frame brush/font allocations; no effect in a game or inside the HUD overlay. Repaint stable interface only on input/state changes, and telemetry by its own limited sampling, never because startup already ended.

## Acceptance

1. Run the release executable on Windows 10/11: first frame immediately accepts mouse and keyboard while default/compact UI stays stable. Verify tab focus, action/target, off/active/system-only text, no false FPS. Native telemetry availability depends on collector integration.
2. Check 96/120/144/192 DPI, 760/828/980/1048 dp client widths. Confirm resize and stacked/tall mode preserve access to all controls; use body scroll or drop redundant dashboard status decoration rather than clip the only action.
3. Disable Windows animations before launch: no timer/brand pulse. Enable and relaunch: animation stops by 400 ms from first paint, click/keyboard ends it immediately, restore never replays it. Test GDI object counts and no CPU activity attributable to motion after intro.
4. Portable checks: `rustc --edition 2021 --test src/design.rs` exercises palette, motion, layout and DPI. Windows keyboard, real first-paint timing and machine/iGPU performance are not implied by these tests.

