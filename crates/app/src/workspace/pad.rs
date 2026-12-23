use super::Workspace;
use crate::{commands, settings::SettingsStore};
use gpui::{Context, Focusable, Keystroke, Window};
use std::time::{Duration, Instant};
use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};

pub(super) const KEYS: [(&str, &str); 12] = [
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
        if x.abs().max(y.abs()) > 12000 {
            bits |= if x.abs() > y.abs() {
                if x > 0 { 8 } else { 4 }
            } else if y > 0 {
                1
            } else {
                2
            };
        }
        self.decode(bits, Instant::now())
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
        self.next = Some(now + Duration::from_millis(if fresh { 320 } else { 95 }));
        Some(["up", "down", "left", "right"][(bits & 15).trailing_zeros() as usize])
    }
}
pub(super) fn start(window: &mut Window, cx: &mut Context<Workspace>) {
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
                        pad = Pad::default();
                        wait = 300;
                        return;
                    }
                    let view = ws.active_view().clone();
                    let list = view.read(cx).focus_handle(cx).is_focused(w);
                    let side = ws.sidebar.read(cx).focus.is_focused(w);
                    let region = (list, side);
                    if prior.replace(region) != Some(region) {
                        pad = Pad::default();
                    }
                    let key = pad.poll();
                    wait = if pad.slot.is_some() { 20 } else { 450 };
                    let Some(k) = key else { return };
                    let id = if ["up", "down", "left", "right"].contains(&k) {
                        k.to_owned()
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
        || (!side && (ws.page_shown() || !ws.active_view().read(cx).focus_handle(cx).is_focused(w)))
    {
        return None;
    }
    let cn = rust_i18n::locale().starts_with("zh");
    let chips = KEYS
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
