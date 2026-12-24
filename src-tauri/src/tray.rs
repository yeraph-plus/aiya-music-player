//! 托盘图标与右键菜单。
//!
//! 菜单项：播放/暂停、上一首、下一首、后台播放（可勾选）、显示主窗口、退出。
//! 播放项的文案与图标跟随播放状态（[`sync_playback`]），后台播放项与设置行
//! 双向一致（[`commit_background`]），标签按界面语言取（[`set_language`]）。
//!
//! 图标在进程内绘制为 RGBA 位图：纯字形、无底色，边缘按子采样抗锯齿。muda 在
//! Windows 上把菜单位图固定画进 16×16 的 DIB（`to_hbitmap` 的目标矩形写死
//! 16），所以"看起来更大"只能靠字形吃满画布，提高像素尺寸无效。墨色随系统
//! 主题取（浅色菜单压深、深色菜单提亮），纯字形才不会糊进底色。

use std::sync::atomic::Ordering;

use aiya_player::PlayerState;
use tauri::image::Image;
use tauri::menu::{CheckMenuItem, IconMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::state::AppState;

/// 菜单项 id。`show` / `quit` 是既有 id，保持不变。
pub const ID_SHOW: &str = "show";
pub const ID_QUIT: &str = "quit";
pub const ID_PLAY_PAUSE: &str = "play-pause";
pub const ID_PREV: &str = "prev";
pub const ID_NEXT: &str = "next";
pub const ID_BACKGROUND: &str = "background-playback";

/// 后台播放开关的存储键。
///
/// 与 `app_settings` 分键：该键由托盘独占写入，而 UI 侧保存设置时提交的是
/// 整个 `app_settings` 对象快照，两个写入方共用一键会互相覆盖。
pub const KEY_BACKGROUND: &str = "tray_background_playback";

/// 后台播放的默认值：关闭窗口后继续播放。
pub const BACKGROUND_DEFAULT: bool = true;

/* 菜单标签 */

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Zh,
    En,
}

impl Lang {
    fn parse(raw: &str) -> Self {
        if raw.eq_ignore_ascii_case("en") {
            Lang::En
        } else {
            Lang::Zh
        }
    }

    fn play(self) -> &'static str {
        match self {
            Lang::Zh => "播放",
            Lang::En => "Play",
        }
    }

    fn pause(self) -> &'static str {
        match self {
            Lang::Zh => "暂停",
            Lang::En => "Pause",
        }
    }

    fn prev(self) -> &'static str {
        match self {
            Lang::Zh => "上一首",
            Lang::En => "Previous track",
        }
    }

    fn next(self) -> &'static str {
        match self {
            Lang::Zh => "下一首",
            Lang::En => "Next track",
        }
    }

    fn background(self) -> &'static str {
        match self {
            Lang::Zh => "后台播放（最小化到托盘）",
            Lang::En => "Background playback (minimize to tray)",
        }
    }

    fn show(self) -> &'static str {
        match self {
            Lang::Zh => "显示主窗口",
            Lang::En => "Show main window",
        }
    }

    fn quit(self) -> &'static str {
        match self {
            Lang::Zh => "退出",
            Lang::En => "Quit",
        }
    }
}

/* 播放状态 → 播放项形态 */

/// 播放项的三种形态。文案是**动作**（点了会发生什么），不是当前状态。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cue {
    /// 正在出声：文案「暂停」
    Playing,
    /// 有当前曲但未出声：文案「播放」
    Paused,
    /// 没有当前曲：文案「播放」且不可点
    Idle,
}

impl Cue {
    fn of(snapshot: &PlayerState) -> Self {
        if snapshot.status == aiya_player::PlaybackStatus::Playing {
            Cue::Playing
        } else if snapshot.current.is_some() {
            Cue::Paused
        } else {
            Cue::Idle
        }
    }

    fn label(self, lang: Lang) -> &'static str {
        match self {
            Cue::Playing => lang.pause(),
            Cue::Paused | Cue::Idle => lang.play(),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Cue::Playing => Glyph::Pause,
            Cue::Paused | Cue::Idle => Glyph::Play,
        }
    }
}

/* 菜单句柄 */

/// 已建好的托盘菜单。`Menu` 由 Tauri 侧持有，这里只留各项句柄用于改文案、
/// 改图标、翻转可用态与勾选态。
pub struct TrayMenu {
    lang: Lang,
    cue: Option<Cue>,
    palette: Palette,
    play_pause: IconMenuItem<Wry>,
    prev: IconMenuItem<Wry>,
    next: IconMenuItem<Wry>,
    background: CheckMenuItem<Wry>,
    show: MenuItem<Wry>,
    quit: MenuItem<Wry>,
}

/// 建立托盘图标与菜单。失败由调用方记入后台错误台账，应用照常运行。
pub fn build(app: &AppHandle, lang: &str, background: bool) -> tauri::Result<()> {
    let lang = Lang::parse(lang);
    let palette = current_palette(app);
    let menu = TrayMenu {
        lang,
        cue: None,
        palette,
        play_pause: IconMenuItem::with_id(
            app,
            ID_PLAY_PAUSE,
            lang.play(),
            false,
            Some(icon(Glyph::Play, palette)),
            None::<&str>,
        )?,
        prev: IconMenuItem::with_id(
            app,
            ID_PREV,
            lang.prev(),
            false,
            Some(icon(Glyph::Prev, palette)),
            None::<&str>,
        )?,
        next: IconMenuItem::with_id(
            app,
            ID_NEXT,
            lang.next(),
            false,
            Some(icon(Glyph::Next, palette)),
            None::<&str>,
        )?,
        background: CheckMenuItem::with_id(
            app,
            ID_BACKGROUND,
            lang.background(),
            true,
            background,
            None::<&str>,
        )?,
        show: MenuItem::with_id(app, ID_SHOW, lang.show(), true, None::<&str>)?,
        quit: MenuItem::with_id(app, ID_QUIT, lang.quit(), true, None::<&str>)?,
    };
    let divider_top = PredefinedMenuItem::separator(app)?;
    let divider_bottom = PredefinedMenuItem::separator(app)?;
    let native_menu = Menu::with_items(
        app,
        &[
            &menu.play_pause,
            &menu.prev,
            &menu.next,
            &divider_top,
            &menu.background,
            &divider_bottom,
            &menu.show,
            &menu.quit,
        ],
    )?;

    let mut tray = TrayIconBuilder::with_id("aiya-tray")
        .menu(&native_menu)
        .show_menu_on_left_click(false)
        .tooltip("AIYA Music")
        .on_menu_event(|app, event| match event.id().as_ref() {
            ID_PLAY_PAUSE => crate::smtc::commands::toggle(app),
            ID_PREV => crate::smtc::commands::prev(app),
            ID_NEXT => crate::smtc::commands::next(app),
            ID_BACKGROUND => toggle_background(app),
            ID_SHOW => crate::commands::player::show_main_window(app),
            ID_QUIT => crate::commands::player::quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::commands::player::show_main_window(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;

    if let Some(state) = app.try_state::<AppState>() {
        *state
            .tray
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(menu);
    }
    Ok(())
}

/// 按播放状态刷新播放项。高频路径（每次状态广播），无变化时零操作。
///
/// 菜单句柄先取出再调用：改菜单要回主线程，持锁期间等待主线程时若主线程
/// 正在等这把锁（例如刚点了菜单项）即互等。
pub fn sync_playback(app: &AppHandle, snapshot: &PlayerState) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (play_pause, prev, next, cue, lang, palette) = {
        let mut guard = state
            .tray
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(menu) = guard.as_mut() else {
            return;
        };
        let cue = Cue::of(snapshot);
        if menu.cue == Some(cue) {
            return;
        }
        menu.cue = Some(cue);
        (
            menu.play_pause.clone(),
            menu.prev.clone(),
            menu.next.clone(),
            cue,
            menu.lang,
            menu.palette,
        )
    };
    let ready = cue != Cue::Idle;
    let _ = play_pause.set_text(cue.label(lang));
    let _ = play_pause.set_icon(Some(icon(cue.glyph(), palette)));
    let _ = play_pause.set_enabled(ready);
    let _ = prev.set_enabled(ready);
    let _ = next.set_enabled(ready);
}

/// 让勾选态与设置值一致（启动、落库失败回滚、外部改动共用）。
pub fn sync_background(app: &AppHandle, enabled: bool) {
    let Some(menu) = app.try_state::<AppState>().and_then(|state| {
        state
            .tray
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|menu| menu.background.clone())
    }) else {
        return;
    };
    if let Err(e) = menu.set_checked(enabled) {
        tracing::warn!(error = %e, "后台播放勾选态更新失败");
    }
}

/// 界面语言变更后就地重写全部标签（无需重启）。
pub fn set_language(app: &AppHandle, raw: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let lang = Lang::parse(raw);
    let (play_pause, prev, next, background, show, quit, cue) = {
        let mut guard = state
            .tray
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(menu) = guard.as_mut() else {
            return;
        };
        if menu.lang == lang {
            return;
        }
        menu.lang = lang;
        (
            menu.play_pause.clone(),
            menu.prev.clone(),
            menu.next.clone(),
            menu.background.clone(),
            menu.show.clone(),
            menu.quit.clone(),
            menu.cue.unwrap_or(Cue::Idle),
        )
    };
    let _ = play_pause.set_text(cue.label(lang));
    let _ = prev.set_text(lang.prev());
    let _ = next.set_text(lang.next());
    let _ = background.set_text(lang.background());
    let _ = show.set_text(lang.show());
    let _ = quit.set_text(lang.quit());
}

/// 系统主题切换后重绘字形：纯字形没有底色垫着，墨色不跟着反过来，浅色菜单
/// 上是白底压浅墨、深色菜单上是黑底压深墨，两头都糊。
pub fn set_theme(app: &AppHandle, theme: tauri::Theme) {
    let palette = Palette::of(theme);
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (play_pause, prev, next, cue) = {
        let mut guard = state
            .tray
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(menu) = guard.as_mut() else {
            return;
        };
        if menu.palette == palette {
            return;
        }
        menu.palette = palette;
        (
            menu.play_pause.clone(),
            menu.prev.clone(),
            menu.next.clone(),
            menu.cue.unwrap_or(Cue::Idle),
        )
    };
    let _ = play_pause.set_icon(Some(icon(cue.glyph(), palette)));
    let _ = prev.set_icon(Some(icon(Glyph::Prev, palette)));
    let _ = next.set_icon(Some(icon(Glyph::Next, palette)));
}

/// 当前主题对应的墨色。窗口主题跟随系统（未显式指定），取不到按浅色处理。
fn current_palette(app: &AppHandle) -> Palette {
    app.get_webview_window("main")
        .and_then(|window| window.theme().ok())
        .map(Palette::of)
        .unwrap_or(Palette::Light)
}

/// 托盘侧是否允许后台播放（关窗后继续出声）。
pub fn background_enabled(app: &AppHandle) -> bool {
    app.try_state::<AppState>()
        .map(|state| state.tray_background.load(Ordering::Relaxed))
        .unwrap_or(BACKGROUND_DEFAULT)
}

/// 勾选态翻转 → 落库 → 立即生效。
///
/// 以菜单实际勾选态为准：平台在点击时已翻转原生勾选标记，读回来即用户意图。
fn toggle_background(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let Some(menu) = state
        .tray
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|menu| menu.background.clone())
    else {
        return;
    };
    let enabled = menu.is_checked().unwrap_or_else(|e| {
        tracing::warn!(error = %e, "后台播放勾选态读取失败");
        background_enabled(app)
    });
    if let Err(e) = commit_background(app, enabled) {
        tracing::warn!(error = %e, "后台播放开关写入失败");
        sync_background(app, !enabled);
    }
}

fn commit_background(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| "app state 不可用".to_string())?;
    let stored = serde_json::Value::Bool(enabled);
    state
        .db()
        .send(move |conn| {
            crate::setting::setting_set(conn, KEY_BACKGROUND, &stored)
                .map_err(aiya_data::DbError::Sql)
        })
        .map_err(|e| e.to_string())?;
    state.tray_background.store(enabled, Ordering::Relaxed);

    // 关闭开关时窗口已经隐藏：立即停声，否则"关掉开关却在后台继续放"。
    if !enabled && !window_visible(app) {
        crate::smtc::commands::pause(app);
    }
    Ok(())
}

fn window_visible(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(true)
}

/* 图标绘制 */

/// 位图边长。muda 的 Windows 实现会把菜单位图画进固定 16×16 的 DIB，
/// 更大的位图会被缩回去，调大这个数不会让图标变大。
const ICON_SIZE: u32 = 16;
/// 每像素边的子采样数：抗锯齿靠它，边缘覆盖率按子采样计。
const ICON_SUPERSAMPLE: u32 = 8;

/// 菜单图标墨色。原生菜单跟着系统主题走，纯字形没有底色衬托，两种主题下
/// 需要相反的明度才看得清。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Palette {
    Light,
    Dark,
}

impl Palette {
    fn of(theme: tauri::Theme) -> Self {
        match theme {
            tauri::Theme::Dark => Palette::Dark,
            _ => Palette::Light,
        }
    }

    /// 强调蓝的两种明度：浅色菜单上压深（对白底约 4.3:1），深色菜单上提亮
    /// （对 #2C2C2C 约 6:1）。
    fn ink(self) -> [f32; 3] {
        match self {
            Palette::Light => [0.298, 0.431, 0.961],
            Palette::Dark => [0.561, 0.659, 1.0],
        }
    }
}

#[derive(Clone, Copy)]
enum Glyph {
    Play,
    Pause,
    Prev,
    Next,
}

fn icon(glyph: Glyph, palette: Palette) -> Image<'static> {
    let side = ICON_SIZE as f32;
    let per_pixel = (ICON_SUPERSAMPLE * ICON_SUPERSAMPLE) as f32;
    let ink = palette.ink();
    let mut rgba = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for py in 0..ICON_SIZE {
        for px in 0..ICON_SIZE {
            let mut acc = [0f32; 4];
            for sy in 0..ICON_SUPERSAMPLE {
                for sx in 0..ICON_SUPERSAMPLE {
                    let x = (px as f32 + (sx as f32 + 0.5) / ICON_SUPERSAMPLE as f32) / side;
                    let y = (py as f32 + (sy as f32 + 0.5) / ICON_SUPERSAMPLE as f32) / side;
                    if in_glyph(glyph, x, y) {
                        for (dst, src) in acc.iter_mut().zip([ink[0], ink[1], ink[2], 1.0]) {
                            *dst += src;
                        }
                    }
                }
            }
            let alpha = acc[3] / per_pixel;
            if alpha <= f32::EPSILON {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            // 采样值按 alpha 预乘：先除回覆盖率再取整，半透明边缘不会发暗。
            let channel = |i: usize| ((acc[i] / per_pixel / alpha).clamp(0.0, 1.0) * 255.0) as u8;
            rgba.extend_from_slice(&[channel(0), channel(1), channel(2), (alpha * 255.0) as u8]);
        }
    }
    Image::new_owned(rgba, ICON_SIZE, ICON_SIZE)
}

/// 字形铺满画布（离边约一个像素），没有圆底与留白：16px 下多一寸可见面积
/// 就多一分辨识度。
fn in_glyph(glyph: Glyph, x: f32, y: f32) -> bool {
    match glyph {
        Glyph::Play => in_triangle(x, y, (0.10, 0.08), (0.10, 0.92), (0.90, 0.50)),
        Glyph::Pause => {
            in_rect(x, y, 0.14, 0.08, 0.36, 0.92) || in_rect(x, y, 0.64, 0.08, 0.86, 0.92)
        }
        Glyph::Prev => {
            in_triangle(x, y, (0.92, 0.08), (0.92, 0.92), (0.28, 0.50))
                || in_rect(x, y, 0.06, 0.08, 0.21, 0.92)
        }
        Glyph::Next => {
            in_triangle(x, y, (0.08, 0.08), (0.08, 0.92), (0.72, 0.50))
                || in_rect(x, y, 0.79, 0.08, 0.94, 0.92)
        }
    }
}

fn in_rect(x: f32, y: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
    x >= x0 && x <= x1 && y >= y0 && y <= y1
}

fn in_triangle(x: f32, y: f32, a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let edge = |p: (f32, f32), q: (f32, f32)| (q.0 - p.0) * (y - p.1) - (q.1 - p.1) * (x - p.0);
    let (d1, d2, d3) = (edge(a, b), edge(b, c), edge(c, a));
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_fills_canvas_without_backdrop() {
        for (name, glyph) in [
            ("play", Glyph::Play),
            ("pause", Glyph::Pause),
            ("prev", Glyph::Prev),
            ("next", Glyph::Next),
        ] {
            let img = icon(glyph, Palette::Light);
            assert_eq!(
                (img.width(), img.height()),
                (ICON_SIZE, ICON_SIZE),
                "{name}"
            );
            let data = img.rgba();
            assert_eq!(data[3], 0, "{name}：四角必须透明（无底色）");
            // 字形高度贴近画布：去掉圆底后每一寸可见面积都算数
            let rows = (0..ICON_SIZE)
                .filter(|py| {
                    (0..ICON_SIZE).any(|px| data[((py * ICON_SIZE + px) * 4 + 3) as usize] > 32)
                })
                .count();
            assert!(
                rows >= ICON_SIZE as usize - 2,
                "{name}：字形应铺满画布高度，实际 {rows}/{ICON_SIZE}"
            );
        }
    }

    #[test]
    fn glyph_uses_theme_ink() {
        let light = icon(Glyph::Play, Palette::Light);
        let dark = icon(Glyph::Play, Palette::Dark);
        let solid = |img: &Image<'static>| -> [u8; 4] {
            let data = img.rgba();
            let px = data
                .as_chunks::<4>()
                .0
                .iter()
                .find(|px| px[3] == 255)
                .expect("存在完全不透明的字形像素");
            [px[0], px[1], px[2], px[3]]
        };
        let (l, d) = (solid(&light), solid(&dark));
        assert!(l[2] > l[0], "浅色主题用蓝色墨");
        assert!(d[0] > l[0] && d[2] == 255, "深色主题提亮同一色相");
    }

    #[test]
    fn palette_follows_theme() {
        assert!(matches!(Palette::of(tauri::Theme::Dark), Palette::Dark));
        assert!(matches!(Palette::of(tauri::Theme::Light), Palette::Light));
    }

    #[test]
    fn pause_glyph_keeps_gap_between_bars() {
        let img = icon(Glyph::Pause, Palette::Light);
        let data = img.rgba();
        let mid = ((ICON_SIZE / 2) * ICON_SIZE + ICON_SIZE / 2) as usize * 4;
        assert_eq!(data[mid + 3], 0, "两根竖条之间必须留空");
    }

    #[test]
    fn cue_maps_status_to_action_label() {
        assert_eq!(Cue::Playing.label(Lang::Zh), "暂停");
        assert_eq!(Cue::Paused.label(Lang::Zh), "播放");
        assert_eq!(Cue::Idle.label(Lang::En), "Play");
        assert!(matches!(Cue::Playing.glyph(), Glyph::Pause));
    }

    #[test]
    fn language_parse_defaults_to_chinese() {
        assert!(matches!(Lang::parse("en"), Lang::En));
        assert!(matches!(Lang::parse("EN"), Lang::En));
        assert!(matches!(Lang::parse("zh"), Lang::Zh));
        assert!(matches!(Lang::parse(""), Lang::Zh));
    }
}
