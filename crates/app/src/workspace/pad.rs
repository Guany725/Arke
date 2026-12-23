use super::Workspace;
use crate::{commands, settings::SettingsStore};
use gpui::{Context, Focusable, Keystroke, Window};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

pub(super) const KEYS: [(&str, &str); 32] = [
    ("A", "@open"),
    ("B", "go_up"),
    ("X", "@menu"),
    ("Y", "quick_look"),
    ("LB", "prev_tab"),
    ("RB", "next_tab"),
    ("LT", "@pgup"),
    ("RT", "@pgdn"),
    ("View", "@back"),
    ("Menu", "open_settings"),
    ("LS", "@sidebar"),
    ("RS", ""),
    ("LT+A", ""),
    ("LT+B", ""),
    ("LT+X", ""),
    ("LT+Y", ""),
    ("LT+LB", "focus_prev_region"),
    ("LT+RB", "focus_next_region"),
    ("RT+A", ""),
    ("RT+B", ""),
    ("RT+X", ""),
    ("RT+Y", ""),
    ("RT+LB", ""),
    ("RT+RB", ""),
    ("◉↑", "copy"),
    ("◉↗", "paste"),
    ("◉→", "quick_look"),
    ("◉↘", "add_to_shelf"),
    ("◉↓", "@menu"),
    ("◉↙", "@pin"),
    ("◉←", "rename"),
    ("◉↖", "cut"),
];
pub(super) fn mapping(s: &crate::settings::Settings, k: &str) -> String {
    s.pad_keys.get(k).cloned().unwrap_or_else(|| {
        KEYS.iter()
            .find(|x| x.0 == k)
            .map_or("", |x| x.1)
            .to_owned()
    })
}
#[derive(Default)]
pub(super) struct Pad {
    slot: Option<u32>,
    deadzone: i32,
    repeat: u64,
    stick: (i32, i32),
    right: (i32, i32),
    trigger: Option<&'static str>,
    open: Option<Instant>,
    held: u32,
    armed: bool,
    next: Option<Instant>,
}
impl Pad {
    pub(super) fn poll(&mut self) -> Option<&'static str> {
        let mut state = XINPUT_STATE::default();
        let slot = if let Some(i) = self.slot {
            i
        } else {
            (0..4).find(|i| unsafe { XInputGetState(*i, &mut state) } == 0)?
        };
        if unsafe { XInputGetState(slot, &mut state) } != 0 {
            *self = Self::default();
            return None;
        }
        self.slot = Some(slot);
        let g = state.Gamepad;
        let mut bits = g.wButtons.0 as u32;
        for (v, b) in [(g.bLeftTrigger, 65536), (g.bRightTrigger, 131072)] {
            if v > if self.held & b != 0 { 32 } else { 55 } {
                bits |= b;
            }
        }
        let (x, y) = (i32::from(g.sThumbLX), i32::from(g.sThumbLY));
        self.stick = (x, y);
        self.right = (g.sThumbRX.into(), g.sThumbRY.into());
        if x.abs().max(y.abs())
            > if self.deadzone == 0 {
                12000
            } else {
                self.deadzone
            }
        {
            bits |= if x.abs() > y.abs() {
                if x > 0 { 8 } else { 4 }
            } else if y > 0 {
                1
            } else {
                2
            };
        }
        let edge = self.decode(bits, Instant::now());
        self.chord(edge)
    }
    fn chord(&mut self, edge: Option<&'static str>) -> Option<&'static str> {
        if let Some(k @ ("LT" | "RT")) = edge {
            self.trigger = Some(k);
            return None;
        }
        if let Some(t) = self.trigger {
            let lt = t == "LT";
            if let Some(k) = edge {
                self.trigger = None;
                if let Some(i) = KEYS[..6].iter().position(|p| p.0 == k) {
                    return Some(KEYS[if lt { 12 + i } else { 18 + i }].0);
                }
            } else if self.held & (if lt { 65536 } else { 131072 }) == 0 {
                self.trigger = None;
                return Some(t);
            }
        }
        edge
    }
    pub(super) fn capture(&mut self) -> Option<&'static str> {
        let k = self.poll()?;
        if k == "RS"
            && let Some(i) = sector(self.stick)
        {
            return Some(KEYS[24 + i].0);
        }
        Some(k)
    }
    fn decode(&mut self, bits: u32, now: Instant) -> Option<&'static str> {
        let old = std::mem::replace(&mut self.held, bits);
        if bits == 0 {
            self.armed = true;
            self.next = None;
            return None;
        }
        if !self.armed {
            return None;
        }
        for (i, b) in [
            4096, 8192, 16384, 32768, 256, 512, 65536, 131072, 32, 16, 64, 128,
        ]
        .into_iter()
        .enumerate()
        {
            if bits & !old & b != 0 {
                return Some(KEYS[i].0);
            }
        }
        if bits & 15 == 0 {
            return None;
        }
        let fresh = old & 15 != bits & 15;
        if !fresh && self.next.is_none_or(|t| now < t) {
            return None;
        }
        self.next =
            Some(now + Duration::from_millis(if fresh { 320 } else { self.repeat.max(65) }));
        Some(["up", "down", "left", "right"][(bits & 15).trailing_zeros() as usize])
    }
}
pub(super) fn start(window: &mut Window, cx: &mut Context<Workspace>) {
    let store = SettingsStore::global(cx);
    let s = &store.read(cx).settings;
    if s.handheld && s.pad_fullscreen && !window.is_fullscreen() {
        window.toggle_fullscreen();
    }
    cx.spawn_in(window, async move |this, cx| {
        let mut pad = Pad::default();
        let mut wait = 200;
        let mut prior = None;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(wait))
                .await;
            if this
                .update_in(cx, |ws, w, cx| {
                    let store = SettingsStore::global(cx);
                    let s = &store.read(cx).settings;
                    if !w.is_window_active() || !s.handheld || ws.settings_open() {
                        if ws.wheel.take().is_some() {
                            cx.notify();
                        }
                        pad = Pad::default();
                        wait = 300;
                        return;
                    }
                    let view = ws.active_view().clone();
                    let list = view.read(cx).focus_handle(cx).is_focused(w);
                    let side = ws.sidebar.read(cx).focus.is_focused(w);
                    let region = (list, side, view.entity_id());
                    if prior.replace(region) != Some(region) {
                        pad = Pad::default();
                    }
                    pad.deadzone = (s.pad_deadzone.clamp(10, 60) * 327) as i32;
                    pad.repeat = s.pad_repeat.clamp(50, 250).into();
                    let mut key = pad.poll();
                    if pad.open.is_none() && ws.wheel.take().is_some() {
                        cx.notify();
                    }
                    let s = &store.read(cx).settings;
                    if list && pad.armed {
                        if let Some(start) = pad.open {
                            if pad.held & 8192 != 0
                                || key
                                    .is_some_and(|k| !["up", "down", "left", "right"].contains(&k))
                            {
                                pad = Pad::default();
                                ws.wheel = None;
                                cx.notify();
                                return;
                            }
                            if pad.held & 4096 != 0 {
                                if start.elapsed()
                                    >= Duration::from_millis(s.pad_delay.clamp(300, 1000).into())
                                {
                                    let choice = Some(sector(pad.stick));
                                    if ws.wheel != choice {
                                        ws.wheel = choice;
                                        cx.notify();
                                    }
                                }
                                return;
                            }
                            pad.open = None;
                            if let Some(selection) = ws.wheel.take() {
                                cx.notify();
                                let confirmed = selection.filter(|&i| sector(pad.stick) == Some(i));
                                pad = Pad::default();
                                let Some(i) = confirmed else { return };
                                key = Some(KEYS[24 + i].0);
                            } else {
                                key = Some("A");
                            }
                        } else if s.pad_wheel && key == Some("A") && mapping(s, "A") == "@open" {
                            pad.open = Some(Instant::now());
                            return;
                        } else if pad.right.0.abs().max(pad.right.1.abs()) > pad.deadzone {
                            let speed = s.pad_speed.clamp(25, 200) as i32;
                            let dz = pad.deadzone;
                            view.update(cx, |v, cx| {
                                v.stick_scroll(pad.right.0, pad.right.1, speed, dz, cx)
                            });
                        }
                    }
                    wait = if pad.slot.is_some() { 20 } else { 450 };
                    let Some(k) = key else { return };
                    let s = &store.read(cx).settings;
                    let id = if ["up", "down", "left", "right"].contains(&k) {
                        if list && pad.held & 131072 != 0 {
                            format!("shift-{k}")
                        } else {
                            k.to_owned()
                        }
                    } else if matches!(k, "LT+LB" | "LT+RB")
                        && matches!(
                            mapping(s, k).as_str(),
                            "focus_next_region" | "focus_prev_region"
                        )
                    {
                        mapping(s, k)
                    } else if side {
                        sidebar_key(k, &mapping(s, k)).to_owned()
                    } else if ws.home_focus(cx).is_some_and(|f| f.is_focused(w))
                        && mapping(s, k) == "@sidebar"
                    {
                        "@sidebar".to_owned()
                    } else if list {
                        mapping(s, k)
                    } else {
                        match k {
                            "A" => "@open",
                            "B" => "@cancel",
                            _ => "",
                        }
                        .to_owned()
                    };
                    if k.starts_with('◉') && matches!(id.as_str(), "delete_permanently" | "delete")
                    {
                        return;
                    }
                    if id == "@sidebar" {
                        ws.pad_sidebar(w, cx);
                        return;
                    }
                    let sidebar = ws.sidebar.clone();
                    w.defer(cx, move |w, cx| {
                        if sidebar.read(cx).focus.is_focused(w) != side {
                            return;
                        }
                        if !w.is_window_active()
                            || view.read(cx).focus_handle(cx).is_focused(w) != list
                        {
                            return;
                        }
                        let key = match id.as_str() {
                            "@open" => "enter",
                            "@cancel" => "escape",
                            "@menu" => "shift-f10",
                            "@pgup" => "pageup",
                            "@pgdn" => "pagedown",
                            "@back" => "alt-left",
                            "shift-up" => "shift-up",
                            "shift-down" => "shift-down",
                            "shift-left" => "shift-left",
                            "shift-right" => "shift-right",
                            "up" => "up",
                            "down" => "down",
                            "left" => "left",
                            "right" => "right",
                            "@pin" | "@remove" => {
                                view.update(cx, |v, cx| v.pad_selection(id == "@pin", cx));
                                return;
                            }
                            _ => {
                                if let Some(c) = commands::find(&id) {
                                    w.dispatch_action(c.action(), cx)
                                }
                                return;
                            }
                        };
                        if let Ok(k) = Keystroke::parse(key) {
                            w.dispatch_keystroke(k, cx);
                        }
                    });
                })
                .is_err()
            {
                break;
            }
        }
    })
    .detach();
}
fn sidebar_key(key: &str, assigned: &str) -> &'static str {
    match key {
        "A" => "@open",
        "B" => "@cancel",
        _ if assigned == "@sidebar" => "@cancel",
        "X" => "@menu",
        _ => "",
    }
}
#[test]
fn handheld_sidebar() {
    assert_eq!(sidebar_key("LS", "@sidebar"), "@cancel");
    assert_eq!(sidebar_key("A", "delete"), "@open");
    assert_eq!(sidebar_key("B", "paste"), "@cancel");
    assert_eq!(sidebar_key("Y", "delete"), "");
    assert_eq!(sidebar_key("X", "cut"), "@menu");
}
#[test]
fn handheld_edges() {
    let mut p = Pad::default();
    let t = Instant::now();
    assert_eq!(p.decode(4096, t), None);
    p.decode(0, t);
    assert_eq!(p.decode(4096, t), Some("A"));
    assert_eq!(p.decode(4096, t + Duration::from_secs(2)), None);
    assert_eq!(p.decode(1, t), Some("up"));
    assert_eq!(p.decode(1, t + Duration::from_millis(400)), Some("up"));
}

pub(super) fn hints(ws: &Workspace, w: &Window, cx: &gpui::App) -> Option<gpui::AnyElement> {
    use crate::theme;
    use gpui::{div, prelude::*};
    let store = SettingsStore::try_global(cx)?;
    let s = &store.read(cx).settings;
    let side = ws.sidebar.read(cx).focus.is_focused(w);
    if !s.handheld
        || !s.pad_hints
        || (!side && (ws.page_shown() || !ws.active_view().read(cx).focus_handle(cx).is_focused(w)))
    {
        return None;
    }
    let cn = rust_i18n::locale().starts_with("zh");
    let chips = KEYS[..12]
        .iter()
        .filter_map(|(key, _)| {
            let assigned = mapping(s, key);
            if !side && !["A", "B", "X", "Y"].contains(key) && assigned != "@sidebar" {
                return None;
            }
            let id = if side {
                sidebar_key(key, &assigned).to_owned()
            } else {
                assigned
            };
            if side && id == "@cancel" && *key != "B" {
                return None;
            }
            let label = match id.as_str() {
                "@sidebar" => ("侧栏", "Sidebar"),
                "@cancel" => ("回到文件", "Files"),
                "@open" => ("打开", "Open"),
                "@menu" => ("菜单", "Menu"),
                "@pin" => ("固定", "Pin"),
                "@remove" => ("移出暂存架", "Remove from shelf"),
                "@back" => ("返回", "Back"),
                "@pgup" => ("上翻页", "Page up"),
                "@pgdn" => ("下翻页", "Page down"),
                _ => ("", ""),
            };
            let text = if let Some(c) = commands::find(&id) {
                c.label()
            } else if label.0.is_empty() {
                return None;
            } else if cn {
                label.0.to_owned()
            } else {
                label.1.to_owned()
            };
            Some(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(theme::s_8())
                    .child(
                        div()
                            .flex_none()
                            .rounded_full()
                            .bg(theme::signal_wash())
                            .text_color(theme::signal())
                            .when(matches!(*key, "A" | "B" | "X" | "Y"), |d| {
                                d.bg(gpui::rgb(match *key {
                                    "A" => 0x187743,
                                    "B" => 0xb73343,
                                    "X" => 0x2262b9,
                                    _ => 0xffc542,
                                }))
                                .text_color(gpui::rgb(
                                    if *key == "Y" { 0x352400 } else { 0xffffff },
                                ))
                            })
                            .px(theme::s_8())
                            .child(*key),
                    )
                    .child(div().truncate().child(text)),
            )
        })
        .collect::<Vec<_>>();
    if chips.is_empty() {
        return None;
    }
    Some(
        div()
            .flex()
            .flex_none()
            .justify_center()
            .items_center()
            .gap(theme::s_16())
            .bg(theme::wash())
            .border_t_1()
            .border_color(theme::line())
            .py(theme::s_8())
            .px(theme::s_12())
            .text_size(theme::fs_12())
            .children(chips)
            .into_any_element(),
    )
}

pub(super) fn show_keyboard(w: &Window) {
    use windows::{
        UI::ViewManagement::InputPane,
        Win32::{Foundation::HWND, System::WinRT::IInputPaneInterop},
    };
    let Some(owner) = crate::explorer::Explorer::owner_from(w) else {
        return;
    };
    if let Ok(factory) = windows::core::factory::<InputPane, IInputPaneInterop>() {
        // The owner is the live window on the UI thread.
        if let Ok(pane) = unsafe { factory.GetForWindow::<InputPane>(HWND(owner.raw() as *mut _)) }
        {
            let _ = pane.TryShow();
        }
    }
}

fn sector((x, y): (i32, i32)) -> Option<usize> {
    if x.abs().max(y.abs()) < 14000 {
        return None;
    }
    Some(
        (((x as f32).atan2(y as f32) / std::f32::consts::FRAC_PI_4).round() as i32).rem_euclid(8)
            as usize,
    )
}
pub(super) fn wheel(ws: &Workspace, w: &Window, cx: &gpui::App) -> Option<gpui::AnyElement> {
    use crate::theme;
    use gpui::{div, prelude::*, px};
    let choice = ws.wheel?;
    let store = SettingsStore::try_global(cx)?;
    let s = &store.read(cx).settings;
    let cn = rust_i18n::locale().starts_with("zh");
    let radius = (f32::from(w.viewport_size().height) * 0.32).min(166.);
    let width = radius * 0.74;
    let mut ring = div()
        .relative()
        .size(px(2. * radius + width))
        .rounded_full()
        .bg(theme::surface())
        .border_1()
        .border_color(theme::line())
        .shadow_lg()
        .flex()
        .justify_center()
        .items_center();
    for i in 0..8 {
        let (sin, cos) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let id = mapping(s, KEYS[24 + i].0);
        let pair = match id.as_str() {
            "@pin" => ("固定", "Pin"),
            "@menu" => ("右键菜单", "Menu"),
            "@open" => ("打开", "Open"),
            "@back" => ("返回", "Back"),
            "@sidebar" => ("侧栏", "Sidebar"),
            "@remove" => ("移出暂存架", "Remove"),
            "@pgup" => ("上翻", "PgUp"),
            "@pgdn" => ("下翻", "PgDn"),
            _ => ("—", "—"),
        };
        let label = commands::find(&id)
            .map(|c| c.label())
            .unwrap_or_else(|| if cn { pair.0 } else { pair.1 }.to_owned());
        ring = ring.child(
            div()
                .absolute()
                .left(px(radius * (1. + sin)))
                .top(px(radius * (1. - cos) + width * 0.24))
                .w(px(width))
                .h(px(width * 0.52))
                .rounded_lg()
                .flex()
                .justify_center()
                .items_center()
                .bg(theme::wash())
                .when(choice == Some(i), |d| {
                    d.bg(theme::signal()).text_color(theme::on_signal())
                })
                .child(div().truncate().text_size(theme::fs_12()).child(label)),
        );
    }
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x00000066))
            .occlude()
            .child(
                ring.child(div().text_color(theme::text_muted()).child(if cn {
                    "B 取消"
                } else {
                    "B Cancel"
                })),
            )
            .into_any_element(),
    )
}
#[test]
fn handheld_wheel_and_chords() {
    assert_eq!(sector((0, 0)), None);
    for (i, v) in [
        (0, 20000),
        (20000, 20000),
        (20000, 0),
        (20000, -20000),
        (0, -20000),
        (-20000, -20000),
        (-20000, 0),
        (-20000, 20000),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(sector(v), Some(i));
    }
    let mut pad = Pad::default();
    assert_eq!(pad.chord(Some("LT")), None);
    assert_eq!(pad.chord(Some("A")), Some("LT+A"));
    assert_eq!(pad.chord(None), None);
    assert_eq!(pad.chord(Some("RT")), None);
    assert_eq!(pad.chord(None), Some("RT"));
}
