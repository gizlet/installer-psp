//! Controller-first Gizlet OS Store Installer UI rendered with `rayui::paint::Painter`.
//!
//! Logical coordinate space: short side is 720 units, long side at least 960 units
//! (exact 960×720 on 4:3 displays like 640×480 handhelds and 1024×768 Store captures).

use crate::app::{App, BannerKind, FilterTab, GameRow, Playability, RowState, ToastKind, TABS};
use crate::input::{Button, Controls};
use crate::text::Lang;
use raylib_sys::Color;
use rayui::geom::Rect;
use rayui::paint::Painter;
use rayui::platform::fonts::Weight;

const M: f32 = 30.0;
const ROW_H: f32 = 74.0;
const ROW_GAP: f32 = 10.0;
const ROW_STRIDE: f32 = ROW_H + ROW_GAP;

const fn rgb(hex: u32) -> Color {
    Color { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8, a: 255 }
}

fn alpha(c: Color, a: f32) -> Color {
    Color { a: (c.a as f32 * a.clamp(0.0, 1.0)) as u8, ..c }
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: (a.r as f32 + (b.r as f32 - a.r as f32) * t).round() as u8,
        g: (a.g as f32 + (b.g as f32 - a.g as f32) * t).round() as u8,
        b: (a.b as f32 + (b.b as f32 - a.b as f32) * t).round() as u8,
        a: 255,
    }
}

fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

#[derive(Clone, Copy)]
struct Palette {
    bg_top: Color,
    bg_bot: Color,
    panel: Color,
    panel_hi: Color,
    panel_dim: Color,
    line: Color,
    line_hi: Color,
    text: Color,
    muted: Color,
    faint: Color,
    ink: Color,
    white: Color,
    emerald: Color,
    emerald_fg: Color,
    emerald_soft: Color,
    royal: Color,
    royal_fg: Color,
    royal_soft: Color,
    amber: Color,
    amber_fg: Color,
    amber_soft: Color,
    coral: Color,
    coral_fg: Color,
    coral_soft: Color,
    slate: Color,
    slate_soft: Color,
}

impl Palette {
    fn dark() -> Self {
        Self {
            bg_top: rgb(0x111923),
            bg_bot: rgb(0x0a0f16),
            panel: rgb(0x141d28),
            panel_hi: rgb(0x1c293a),
            panel_dim: rgb(0x101720),
            line: rgb(0x253447),
            line_hi: rgb(0x3a4f6b),
            text: rgb(0xeef3f9),
            muted: rgb(0x9cb0c7),
            faint: rgb(0x63758c),
            ink: rgb(0x071018),
            white: rgb(0xffffff),
            emerald: rgb(0x10b981),
            emerald_fg: rgb(0x34d399),
            emerald_soft: rgb(0x0c2e25),
            royal: rgb(0x2563eb),
            royal_fg: rgb(0x60a5fa),
            royal_soft: rgb(0x12274a),
            amber: rgb(0xf59e0b),
            amber_fg: rgb(0xfbbf24),
            amber_soft: rgb(0x33240d),
            coral: rgb(0xf43f5e),
            coral_fg: rgb(0xfb7185),
            coral_soft: rgb(0x35141d),
            slate: rgb(0x64748b),
            slate_soft: rgb(0x1a222e),
        }
    }

    fn light() -> Self {
        Self {
            bg_top: rgb(0xf4f7fb),
            bg_bot: rgb(0xe9eef6),
            panel: rgb(0xffffff),
            panel_hi: rgb(0xf1f5fc),
            panel_dim: rgb(0xf6f8fb),
            line: rgb(0xd4dde9),
            line_hi: rgb(0x94a3b8),
            text: rgb(0x0f172a),
            muted: rgb(0x475569),
            faint: rgb(0x94a3b8),
            ink: rgb(0x0f172a),
            white: rgb(0xffffff),
            emerald: rgb(0x059669),
            emerald_fg: rgb(0x047857),
            emerald_soft: rgb(0xd1fae5),
            royal: rgb(0x2563eb),
            royal_fg: rgb(0x1d4ed8),
            royal_soft: rgb(0xdbeafe),
            amber: rgb(0xd97706),
            amber_fg: rgb(0xb45309),
            amber_soft: rgb(0xfef3c7),
            coral: rgb(0xe11d48),
            coral_fg: rgb(0xbe123c),
            coral_soft: rgb(0xffe4e6),
            slate: rgb(0x64748b),
            slate_soft: rgb(0xe2e8f0),
        }
    }
}

pub fn clear_color(light: bool) -> Color {
    if light {
        Palette::light().bg_bot
    } else {
        Palette::dark().bg_bot
    }
}

pub fn draw(app: &mut App, p: &mut Painter, c: &Controls) {
    let pal = if app.light_theme { Palette::light() } else { Palette::dark() };
    let accent = app.catalog.accent;
    let (w, h) = (p.w, p.h);
    let lang = app.lang;

    // Background gradient + subtle technical grid + faint brand glow.
    p.gradient_v(0.0, 0.0, w, h, pal.bg_top, pal.bg_bot);
    p.gradient_v(0.0, 0.0, w, 150.0, alpha(accent, if app.light_theme { 0.10 } else { 0.16 }), alpha(accent, 0.0));
    let grid = alpha(pal.line, if app.light_theme { 0.35 } else { 0.22 });
    let mut gx = 0.0;
    while gx < w {
        p.rect(gx, 0.0, 1.0, h, 0.0, grid);
        gx += 64.0;
    }
    let mut gy = 0.0;
    while gy < h {
        p.rect(0.0, gy, w, 1.0, 0.0, grid);
        gy += 64.0;
    }

    // --- 1. TOP HEADER BAR ---
    draw_header(app, p, c, &pal, accent);

    // --- 2. FILTER PILL BAR (L1 / R1) ---
    let filter_y = 98.0;
    draw_filter_bar(app, p, c, &pal, accent, filter_y);

    // --- 3. OPTIONAL INLINE BANNER ---
    let mut list_top = filter_y + 52.0;
    if let Some(banner) = app.active_banner() {
        draw_banner(p, &pal, &banner, list_top, app.now);
        list_top += 48.0;
    }

    // --- 4. SCROLLABLE GAME LIST ---
    let list_bottom = h - 64.0;
    let view_h = (list_bottom - list_top).max(ROW_H);

    // Keep selected row smoothly inside viewport.
    let tab_idx = app.tab.index();
    let visible_count = app.count_for_tab(app.tab);
    let total_h = if visible_count == 0 { 0.0 } else { visible_count as f32 * ROW_STRIDE - ROW_GAP + 6.0 };
    let max_scroll = (total_h - view_h).max(0.0);
    if visible_count > 0 {
        let sel = app.selected[tab_idx].min(visible_count - 1);
        let sel_top = sel as f32 * ROW_STRIDE;
        let sel_bot = sel_top + ROW_H + 4.0;
        let mut target = app.target_scroll[tab_idx].clamp(0.0, max_scroll);
        if sel_top < target + 6.0 {
            target = (sel_top - 6.0).max(0.0);
        } else if sel_bot > target + view_h - 6.0 {
            target = (sel_bot - view_h + 6.0).min(max_scroll);
        }
        app.target_scroll[tab_idx] = target;
        app.scroll[tab_idx] = app.scroll[tab_idx].clamp(0.0, max_scroll);
    }

    let scroll_y = app.scroll[tab_idx];
    let selected_idx = app.selected[tab_idx];
    let fade = ease_out(((app.now - app.tab_since) / 0.16) as f32);
    p.opacity = fade;

    let visible_rows: Vec<GameRow> = app.visible_rows().into_iter().cloned().collect();
    if visible_rows.is_empty() {
        draw_empty_state(app, p, &pal, list_top, list_bottom);
    } else {
        let has_scrollbar = total_h > view_h + 1.0;
        let row_w = w - 2.0 * M - if has_scrollbar { 14.0 } else { 0.0 };
        p.push_clip(Rect { x: 0.0, y: list_top - 4.0, w, h: view_h + 8.0 });
        for (i, row) in visible_rows.iter().enumerate() {
            let y = list_top + 2.0 + i as f32 * ROW_STRIDE - scroll_y;
            if y + ROW_H < list_top - 12.0 || y > list_bottom + 12.0 {
                continue;
            }
            let focused = i == selected_idx;
            draw_game_row(p, c, &pal, accent, lang, row, M, y, row_w, focused, app.now);
        }
        p.pop_clip();

        if has_scrollbar {
            let track_x = w - M - 4.0;
            let track_h = view_h - 4.0;
            let thumb_h = (track_h * view_h / total_h).max(36.0);
            let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
            let thumb_y = list_top + 2.0 + frac * (track_h - thumb_h);
            p.rect(track_x, list_top + 2.0, 4.0, track_h, 2.0, alpha(pal.line, 0.8));
            p.rect(track_x, thumb_y, 4.0, thumb_h, 2.0, accent);
        }
    }
    p.opacity = 1.0;

    // --- 5. FLOATING TOAST ---
    if let Some(toast) = &app.toast {
        let (bg, fg) = match toast.kind {
            ToastKind::Success => (pal.emerald, pal.white),
            ToastKind::Info => (pal.royal, pal.white),
            ToastKind::Warn => (pal.amber, pal.ink),
            ToastKind::Error => (pal.coral, pal.white),
        };
        let txt = p.fit(&toast.text, w - 4.0 * M, 17.0, Weight::Bold);
        let tw = p.measure(&txt, 17.0, Weight::Bold) + 38.0;
        let (tx, ty) = ((w - tw) / 2.0, h - 120.0);
        p.shadow(tx, ty, tw, 40.0, 20.0, 12.0, 0.55);
        p.rect(tx, ty, tw, 40.0, 20.0, bg);
        p.text_center(&txt, w / 2.0, ty + 20.0, 17.0, Weight::Bold, fg);
    }

    // --- 6. FOOTER LEGEND ---
    draw_footer(p, c, &pal, lang);
}

fn draw_header(app: &App, p: &mut Painter, c: &Controls, pal: &Palette, accent: Color) {
    let w = p.w;
    let lang = app.lang;

    // Left brand bar + title + subtitle.
    p.rect(M, 22.0, 7.0, 52.0, 3.5, accent);
    let title = app.catalog.localized_title(lang);
    let title_fit = p.fit(title, w * 0.44, 30.0, Weight::Display);
    let tw = p.text(&title_fit, M + 18.0, 18.0, 30.0, Weight::Display, pal.text);

    if app.is_demo && !app.hide_demo_badge {
        let tag = lang.pick("演示", "DEMO");
        let tag_w = p.measure(tag, 12.0, Weight::Bold) + 14.0;
        let tx = M + 28.0 + tw;
        p.rect(tx, 25.0, tag_w, 20.0, 10.0, alpha(accent, 0.22));
        p.outline(tx, 25.0, tag_w, 20.0, 10.0, 1.0, alpha(accent, 0.7));
        p.text_center(tag, tx + tag_w / 2.0, 35.0, 12.0, Weight::Bold, accent);
    }

    let sub = if app.catalog.subtitle.is_empty() {
        match lang {
            Lang::Zh => format!("共 {} 款收录游戏", app.catalog.games.len()),
            Lang::En => format!("{} catalog games", app.catalog.games.len()),
        }
    } else {
        app.catalog.subtitle.clone()
    };
    let sub_fit = p.fit(&sub, w * 0.44, 15.0, Weight::Regular);
    p.text(&sub_fit, M + 18.0, 56.0, 15.0, Weight::Regular, pal.muted);

    // Top-right row 1: Batch install CTA badge (X 批量安装 (N)).
    let installable_n = app.installable_repos().len();
    let right_edge = w - M;
    if installable_n > 0 {
        let key = c.label(Button::X);
        let label = match lang {
            Lang::Zh => format!("批量安装 ({installable_n})"),
            Lang::En => format!("Install All ({installable_n})"),
        };
        let key_w = (p.measure(key, 13.0, Weight::Bold) + 12.0).max(24.0);
        let lbl_w = p.measure(&label, 15.0, Weight::Bold);
        let pill_w = key_w + lbl_w + 30.0;
        let px = right_edge - pill_w;
        let py = 18.0;
        p.rect(px, py, pill_w, 32.0, 16.0, pal.royal);
        p.rect(px + 6.0, py + 5.0, key_w, 22.0, 6.0, alpha(pal.white, 0.22));
        p.text_center(key, px + 6.0 + key_w / 2.0, py + 16.0, 13.0, Weight::Bold, pal.white);
        p.text_mid(&label, px + 14.0 + key_w, py + 16.0, 15.0, Weight::Bold, pal.white);
    } else {
        let summary = match lang {
            Lang::Zh => format!("共 {} 款游戏", app.catalog.games.len()),
            Lang::En => format!("{} games", app.catalog.games.len()),
        };
        let sw = p.measure(&summary, 14.0, Weight::Bold) + 26.0;
        let px = right_edge - sw;
        p.rect(px, 20.0, sw, 28.0, 14.0, pal.panel);
        p.outline(px, 20.0, sw, 28.0, 14.0, 1.2, pal.line);
        p.text_center(&summary, px + sw / 2.0, 34.0, 14.0, Weight::Bold, pal.muted);
    }

    // Top-right row 2: Mounted volume L1 index pills (green = indexed with count, amber = unindexed prompting Y).
    let py = 56.0;
    let ph = 26.0;
    let mut cursor_x = right_edge;
    if app.volumes.is_empty() {
        let label = lang.pick("未挂载存储卷", "No volumes");
        let pw = p.measure(label, 13.0, Weight::Regular) + 22.0;
        cursor_x -= pw;
        p.rect(cursor_x, py, pw, ph, 13.0, pal.panel);
        p.outline(cursor_x, py, pw, ph, 13.0, 1.0, pal.line);
        p.text_center(label, cursor_x + pw / 2.0, py + ph / 2.0, 13.0, Weight::Regular, pal.faint);
    } else {
        let max_shown = 2;
        if app.volumes.len() > max_shown {
            let extra = format!("+{}", app.volumes.len() - max_shown);
            let ew = p.measure(&extra, 13.0, Weight::Bold) + 16.0;
            cursor_x -= ew;
            p.rect(cursor_x, py, ew, ph, 13.0, pal.panel);
            p.outline(cursor_x, py, ew, ph, 13.0, 1.0, pal.line);
            p.text_center(&extra, cursor_x + ew / 2.0, py + ph / 2.0, 13.0, Weight::Bold, pal.muted);
            cursor_x -= 8.0;
        }
        for vol in app.volumes.iter().take(max_shown).rev() {
            let (dot, bg, border, fg, text) = if vol.indexed {
                let count = format_count(vol.indexed_files);
                let txt = match lang {
                    Lang::Zh => format!("{} · {} 文件", vol.label, count),
                    Lang::En => format!("{} · {} files", vol.label, count),
                };
                (pal.emerald, pal.emerald_soft, alpha(pal.emerald, 0.55), pal.emerald_fg, txt)
            } else {
                let y_key = c.label(Button::Y);
                let txt = match lang {
                    Lang::Zh => format!("{} · 未索引 ({} 刷新)", vol.label, y_key),
                    Lang::En => format!("{} · Unindexed ({} refresh)", vol.label, y_key),
                };
                (pal.amber, pal.amber_soft, alpha(pal.amber, 0.65), pal.amber_fg, txt)
            };
            let fit_txt = p.fit(&text, 230.0, 13.0, Weight::Bold);
            let pw = p.measure(&fit_txt, 13.0, Weight::Bold) + 28.0;
            cursor_x -= pw;
            p.rect(cursor_x, py, pw, ph, 13.0, bg);
            p.outline(cursor_x, py, pw, ph, 13.0, 1.2, border);
            p.circle(cursor_x + 12.0, py + ph / 2.0, 3.8, dot);
            p.text_mid(&fit_txt, cursor_x + 21.0, py + ph / 2.0, 13.0, Weight::Bold, fg);
            cursor_x -= 8.0;
        }
    }
}

fn draw_filter_bar(app: &App, p: &mut Painter, c: &Controls, pal: &Palette, accent: Color, y: f32) {
    let w = p.w;
    let lang = app.lang;
    let h = 38.0;

    let l1_w = keycap(p, pal, M, y + h / 2.0, c.label(Button::L1));
    let r1_lbl = c.label(Button::R1);
    let r1_w = (p.measure(r1_lbl, 14.0, Weight::Bold) + 16.0).max(32.0);
    keycap(p, pal, w - M - r1_w, y + h / 2.0, r1_lbl);

    let x0 = M + l1_w + 12.0;
    let x1 = w - M - r1_w - 12.0;
    let gap = 8.0;
    let tab_w = (x1 - x0 - gap * (TABS as f32 - 1.0)) / TABS as f32;

    for t in 0..TABS {
        let tab = FilterTab::from_index(t);
        let x = x0 + t as f32 * (tab_w + gap);
        let active = app.tab == tab;
        let count = app.count_for_tab(tab);
        let label = format!("{} ({count})", tab.label(lang));

        let dot_color = match tab {
            FilterTab::All => accent,
            FilterTab::Installable => pal.royal,
            FilterTab::Installed => pal.emerald,
            FilterTab::NotFound => pal.slate,
        };

        if active {
            p.rect(x, y, tab_w, h, 19.0, accent);
            let fit = p.fit(&label, tab_w - 20.0, 16.0, Weight::Bold);
            p.text_center(&fit, x + tab_w / 2.0, y + h / 2.0, 16.0, Weight::Bold, pal.white);
        } else {
            p.rect(x, y, tab_w, h, 19.0, pal.panel);
            p.outline(x, y, tab_w, h, 19.0, 1.2, pal.line);
            let fit = p.fit(&label, tab_w - 30.0, 16.0, Weight::Bold);
            let tw = p.measure(&fit, 16.0, Weight::Bold);
            let start_x = x + (tab_w - tw - 12.0) / 2.0;
            p.circle(start_x + 4.0, y + h / 2.0, 4.0, dot_color);
            p.text_mid(&fit, start_x + 13.0, y + h / 2.0, 16.0, Weight::Bold, pal.muted);
        }
    }
}

fn draw_banner(p: &mut Painter, pal: &Palette, banner: &crate::app::Banner, y: f32, now: f64) {
    let w = p.w;
    let h = 38.0;
    let (bg, border, fg, dot) = match banner.kind {
        BannerKind::Error => (pal.coral_soft, alpha(pal.coral, 0.7), pal.coral_fg, pal.coral),
        BannerKind::Warn => (pal.amber_soft, alpha(pal.amber, 0.7), pal.amber_fg, pal.amber),
        BannerKind::Busy => (pal.royal_soft, alpha(pal.royal, 0.7), pal.royal_fg, pal.royal),
    };
    p.rect(M, y, w - 2.0 * M, h, 10.0, bg);
    p.outline(M, y, w - 2.0 * M, h, 10.0, 1.2, border);
    if banner.kind == BannerKind::Busy {
        let pulse = 0.45 + 0.55 * ((now * 5.0).sin() as f32 * 0.5 + 0.5);
        p.circle(M + 18.0, y + h / 2.0, 5.0, alpha(dot, pulse));
    } else {
        p.circle(M + 18.0, y + h / 2.0, 4.5, dot);
    }
    let text = p.fit(&banner.text, w - 2.0 * M - 46.0, 15.0, Weight::Bold);
    p.text_mid(&text, M + 32.0, y + h / 2.0, 15.0, Weight::Bold, fg);
}

#[allow(clippy::too_many_arguments)]
fn draw_game_row(
    p: &mut Painter,
    c: &Controls,
    pal: &Palette,
    accent: Color,
    lang: Lang,
    row: &GameRow,
    x: f32,
    y: f32,
    w: f32,
    focused: bool,
    now: f64,
) {
    let is_dimmed = matches!(row.state, RowState::NotFound { .. });

    // Determine semantic colors, badge text, detail subtitle, and focused primary action.
    let (bar_color, badge_bg, badge_border, badge_fg, badge_text, detail_text, detail_color, action_pill) = match &row
        .state
    {
        RowState::Installed { playability, loc } => {
            if playability.is_ready() {
                let detail = match loc {
                    Some(m) => format_location(m),
                    None => match lang {
                        Lang::Zh => format!("已就绪 · {}", row.game.id),
                        Lang::En => format!("Ready · {}", row.game.id),
                    },
                };
                let act =
                    Some((pal.emerald, pal.white, format!("{} {}", c.label(Button::A), lang.pick("启动", "Launch"))));
                (
                    pal.emerald,
                    pal.emerald_soft,
                    alpha(pal.emerald, 0.65),
                    pal.emerald_fg,
                    lang.pick("已安装", "Installed").to_string(),
                    detail,
                    pal.muted,
                    act,
                )
            } else {
                let (badge, detail) = match playability {
                    Playability::Offline => (
                        lang.pick("已安装 · 离线", "Installed · Offline").to_string(),
                        lang.pick("⚠ 存储卷未挂载，请插入对应存储卡", "⚠ Storage volume offline").to_string(),
                    ),
                    _ => (
                        lang.pick("已安装 · 缺资源", "Installed · Missing").to_string(),
                        lang.pick("⚠ 缺少必需的本地游戏文件", "⚠ Required local game data missing").to_string(),
                    ),
                };
                let act = Some((
                    pal.amber_soft,
                    pal.amber_fg,
                    format!("{} {}", c.label(Button::A), lang.pick("需修复", "Check")),
                ));
                (pal.amber, pal.amber_soft, alpha(pal.amber, 0.7), pal.amber_fg, badge, detail, pal.amber_fg, act)
            }
        }
        RowState::Installable { loc } => {
            let badge = match lang {
                Lang::Zh => format!("可安装 · {}", loc.volume_label),
                Lang::En => format!("Installable · {}", loc.volume_label),
            };
            let detail = format_location(loc);
            let act = Some((pal.royal, pal.white, format!("{} {}", c.label(Button::A), lang.pick("安装", "Install"))));
            (pal.royal, pal.royal_soft, alpha(pal.royal, 0.75), pal.royal_fg, badge, detail, pal.muted, act)
        }
        RowState::Installing { percent, stage: _, loc } => {
            let pulse = 0.65 + 0.35 * ((now * 4.5).sin() as f32 * 0.5 + 0.5);
            let badge = match percent {
                Some(pct) => match lang {
                    Lang::Zh => format!("安装中 {pct}%"),
                    Lang::En => format!("Installing {pct}%"),
                },
                None => lang.pick("安装中…", "Installing…").to_string(),
            };
            let detail = match loc {
                Some(m) => match lang {
                    Lang::Zh => format!("正在后台下载并绑定 · {}", format_location(m)),
                    Lang::En => format!("Downloading & binding · {}", format_location(m)),
                },
                None => lang.pick("正在质子商店队列中安装…", "Queued in Gizlet Store downloads…").to_string(),
            };
            (
                alpha(pal.amber, pulse),
                pal.amber_soft,
                alpha(pal.amber, 0.75),
                pal.amber_fg,
                badge,
                detail,
                pal.amber_fg,
                None,
            )
        }
        RowState::NotFound { missing_slots, found_preview } => {
            let detail = if let Some(preview) = found_preview {
                let missing = missing_slots.join(", ");
                match lang {
                    Lang::Zh => format!("缺少 {missing} · 已找到 {preview}"),
                    Lang::En => format!("Missing {missing} · Found {preview}"),
                }
            } else {
                lang.pick("未在已索引存储卷中找到匹配文件", "No matching local files found on indexed volumes")
                    .to_string()
            };
            let act =
                Some((pal.slate_soft, pal.faint, format!("{} {}", c.label(Button::A), lang.pick("不可用", "N/A"))));
            (
                pal.slate,
                pal.slate_soft,
                alpha(pal.slate, 0.45),
                pal.muted,
                lang.pick("未找到", "Not Found").to_string(),
                detail,
                pal.faint,
                act,
            )
        }
    };

    // Card surface + focus outline.
    let card_bg = if focused {
        mix(pal.panel_hi, bar_color, if is_dimmed { 0.04 } else { 0.09 })
    } else if is_dimmed {
        pal.panel_dim
    } else {
        pal.panel
    };
    let card_border = if focused {
        if is_dimmed {
            pal.line_hi
        } else {
            mix(bar_color, accent, 0.25)
        }
    } else {
        alpha(pal.line, if is_dimmed { 0.55 } else { 0.9 })
    };
    let border_w = if focused { 2.2 } else { 1.0 };

    if focused {
        p.shadow(x, y, w, ROW_H, 12.0, 10.0, if pal.ink.r < 30 { 0.35 } else { 0.14 });
    }
    p.rect(x, y, w, ROW_H, 12.0, card_bg);
    p.outline(x, y, w, ROW_H, 12.0, border_w, card_border);

    // Left vertical status accent bar.
    let bar_alpha = if is_dimmed && !focused { 0.45 } else { 1.0 };
    p.rect(x + 7.0, y + 11.0, 5.0, ROW_H - 22.0, 2.5, alpha(bar_color, bar_alpha));

    // Right-side action pill (when focused) + status badge pill.
    let mut right_cursor = x + w - 14.0;
    if focused {
        if let Some((abg, afg, atxt)) = action_pill {
            let aw = p.measure(&atxt, 14.0, Weight::Bold) + 22.0;
            right_cursor -= aw;
            p.rect(right_cursor, y + 20.0, aw, 32.0, 16.0, abg);
            if is_dimmed {
                p.outline(right_cursor, y + 20.0, aw, 32.0, 16.0, 1.0, alpha(pal.line_hi, 0.5));
            }
            p.text_center(&atxt, right_cursor + aw / 2.0, y + 36.0, 14.0, Weight::Bold, afg);
            right_cursor -= 10.0;
        }
    }

    let badge_fit = p.fit(&badge_text, 200.0, 14.0, Weight::Bold);
    let bw = p.measure(&badge_fit, 14.0, Weight::Bold) + 22.0;
    right_cursor -= bw;
    p.rect(right_cursor, y + 21.0, bw, 30.0, 15.0, badge_bg);
    p.outline(right_cursor, y + 21.0, bw, 30.0, 15.0, 1.2, badge_border);
    p.text_center(&badge_fit, right_cursor + bw / 2.0, y + 36.0, 14.0, Weight::Bold, badge_fg);

    // Left text block (constrained strictly left of badges).
    let text_x = x + 22.0;
    let text_max_w = (right_cursor - text_x - 16.0).max(120.0);

    let title_color = if is_dimmed && !focused { pal.muted } else { pal.text };
    let primary_name = row.game.display_name(lang);
    let title_fit = p.fit(primary_name, text_max_w, 20.0, Weight::Bold);
    let primary_w = p.text(&title_fit, text_x, y + 12.0, 20.0, Weight::Bold, title_color);

    // Optional secondary name (e.g. original English title beside Chinese title) + multi-slot badge.
    let mut meta_x = text_x + primary_w + 10.0;
    if row.game.slots.len() > 1 {
        let slot_tag = row.game.slots.iter().map(|s| s.asset.to_ascii_uppercase()).collect::<Vec<_>>().join("+");
        let stw = p.measure(&slot_tag, 11.0, Weight::Bold) + 12.0;
        if meta_x + stw < text_x + text_max_w {
            p.rect(meta_x, y + 16.0, stw, 18.0, 9.0, alpha(pal.line, 0.7));
            p.text_center(&slot_tag, meta_x + stw / 2.0, y + 25.0, 11.0, Weight::Bold, pal.muted);
            meta_x += stw + 8.0;
        }
    }
    if let Some(sec) = row.game.secondary_name(lang) {
        let avail = text_x + text_max_w - meta_x;
        if avail > 70.0 {
            let sec_fit = p.fit(sec, avail, 14.0, Weight::Regular);
            p.text(&sec_fit, meta_x, y + 17.0, 14.0, Weight::Regular, pal.faint);
        }
    }

    // Detail line (matched display_path / zip_entry / playability warning / installing progress).
    let detail_fit = p.fit(&detail_text, text_max_w, 14.0, Weight::Regular);
    p.text(&detail_fit, text_x, y + 43.0, 14.0, Weight::Regular, detail_color);

    // Inline progress bar along the bottom edge when Installing.
    if let RowState::Installing { percent, .. } = &row.state {
        let bar_x = x + 22.0;
        let bar_w = w - 36.0;
        let bar_y = y + ROW_H - 5.0;
        p.rect(bar_x, bar_y, bar_w, 3.0, 1.5, alpha(pal.amber, 0.22));
        let frac = match percent {
            Some(pct) => (*pct as f32 / 100.0).clamp(0.05, 1.0),
            None => 0.25 + 0.15 * ((now * 2.5).sin() as f32 * 0.5 + 0.5),
        };
        p.rect(bar_x, bar_y, bar_w * frac, 3.0, 1.5, pal.amber);
    }
}

fn format_location(m: &crate::app::MatchSummary) -> String {
    let base = match &m.zip_entry {
        Some(entry) => format!("{} / {} → {}", m.volume_label, m.display_path, entry),
        None => format!("{} / {}", m.volume_label, m.display_path),
    };
    if m.extra_slots.is_empty() {
        base
    } else {
        format!("{base} (+ {})", m.extra_slots.join(", "))
    }
}

fn draw_empty_state(app: &App, p: &mut Painter, pal: &Palette, top: f32, bottom: f32) {
    let w = p.w;
    let lang = app.lang;
    let cy = (top + bottom) / 2.0;
    let box_w = (w - 2.0 * M).min(560.0);
    let box_h = 132.0;
    let bx = (w - box_w) / 2.0;
    let by = cy - box_h / 2.0;
    p.rect(bx, by, box_w, box_h, 16.0, pal.panel);
    p.outline(bx, by, box_w, box_h, 16.0, 1.2, pal.line);

    let (title, sub) = if app.catalog.games.is_empty() {
        (
            lang.pick("此安装器规则清单为空", "No entries in this installer catalog"),
            lang.pick("请等待商店规则更新或检查规则文件", "Check bundled rules/asset-rules.json"),
        )
    } else {
        match app.tab {
            FilterTab::Installable => (
                lang.pick("当前没有可安装的游戏", "No installable games right now"),
                lang.pick(
                    "放入本地游戏文件后按 Y 刷新存储卷 L1 索引",
                    "Add local game files and press Y to refresh the L1 index",
                ),
            ),
            FilterTab::Installed => (
                lang.pick("尚未安装此平台的游戏", "No installed games for this platform yet"),
                lang.pick(
                    "切换到「可安装」并按 A 或 X 安装匹配的游戏",
                    "Switch to Installable and press A or X to install matched games",
                ),
            ),
            FilterTab::NotFound => (
                lang.pick("所有收录游戏均已匹配或安装", "Every catalog game is matched or installed"),
                lang.pick("切换到「可安装」或「已安装」查看", "Switch to Installable or Installed to browse"),
            ),
            FilterTab::All => (
                lang.pick("列表为空", "No games to display"),
                lang.pick("按 Y 刷新存储卷索引", "Press Y to refresh storage index"),
            ),
        }
    };

    p.text_center(title, w / 2.0, by + 48.0, 21.0, Weight::Bold, pal.text);
    let sub_fit = p.fit(sub, box_w - 40.0, 15.0, Weight::Regular);
    p.text_center(&sub_fit, w / 2.0, by + 84.0, 15.0, Weight::Regular, pal.muted);
}

fn draw_footer(p: &mut Painter, c: &Controls, pal: &Palette, lang: Lang) {
    let (w, h) = (p.w, p.h);
    let fy = h - 32.0;
    p.rect(M, h - 60.0, w - 2.0 * M, 1.2, 0.0, pal.line);

    let hints: [(&str, &str); 6] = [
        (c.label(Button::A), lang.pick("安装/启动", "Install/Launch")),
        (c.label(Button::X), lang.pick("批量安装", "Install All")),
        (c.label(Button::Y), lang.pick("刷新 L1 索引", "Refresh L1")),
        ("L1/R1", lang.pick("筛选", "Filter")),
        (c.label(Button::Select), lang.pick("切换语言", "Language")),
        (c.label(Button::B), lang.pick("退出", "Quit")),
    ];

    let mut x = M;
    for (key, label) in hints {
        let kw = keycap(p, pal, x, fy, key);
        x += kw + 7.0;
        let lw = p.text_mid(label, x, fy, 15.0, Weight::Regular, pal.muted);
        x += lw + 18.0;
        if x > w - M - 40.0 {
            break;
        }
    }
}

fn keycap(p: &mut Painter, pal: &Palette, x: f32, cy: f32, key: &str) -> f32 {
    let w = (p.measure(key, 13.0, Weight::Bold) + 14.0).max(26.0);
    p.rect(x, cy - 13.0, w, 26.0, 6.0, pal.panel_hi);
    p.outline(x, cy - 13.0, w, 26.0, 6.0, 1.2, pal.line_hi);
    p.text_center(key, x + w / 2.0, cy, 13.0, Weight::Bold, pal.text);
    w
}

fn format_count(n: usize) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, &b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(b as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_thousands_counts() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(999), "999");
        assert_eq!(format_count(1842), "1,842");
        assert_eq!(format_count(1234567), "1,234,567");
    }
}
