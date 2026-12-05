//! Music, in a call (everyone hears it) or out of one (this PC alone), in
//! two places:
//!
//! - the **mini player** in the side panel, above the call panel: the
//!   cover, the song, pause and skip, and the way into…
//! - the **music window**, over the app (like the Cyborg Music app): a
//!   field that takes a song's name or a YouTube/SoundCloud link and
//!   suggests artists as one types, Deezer's chart ("Em alta") or what the
//!   search found as cards with their covers, and at the right what plays
//!   now, the radio, the volume and what comes next. A click out of it, or
//!   Escape, puts it away; the music goes on.

use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Modifiers, Order,
    Rect, ScrollArea, Sense, Stroke, TextEdit, Ui, UiBuilder, Vec2, pos2, vec2,
};

use super::Acts;
use super::widgets::{self, Button, Ib};
use crate::core::Core;
use crate::icons::Icon;
use crate::music::{Item, Search, State, Suggest, View, catalog, extractor};
use crate::theme::{self, *};
use crate::{t, tf};

/// Width of the window's right side (what plays now and the queue).
const SIDE_W: f32 = 320.0;

/// The music window over the app, drawn this frame while it is open.
pub fn overlay(ctx: &egui::Context, core: &mut Core, acts: &mut Acts) {
    let rect = place(ctx, core);
    // A click anywhere out of it puts it away (the music goes on).
    let pressed_out = ctx.input(|i| {
        i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|p| !rect.contains(p))
    });
    if pressed_out {
        acts.later(Core::close_music);
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        if core.music_suggest_open {
            core.music_suggest_open = false;
        } else {
            acts.later(Core::close_music);
        }
    }
    let shown = ctx.animate_bool_with_time(Id::unique("music-window-shown"), true, 0.12);
    egui::Area::new(Id::unique("music-window"))
        .order(Order::Foreground)
        .fixed_pos(rect.min)
        .show(ctx, |ui| {
            ui.set_opacity(shown);
            Frame::new()
                .fill(BG2())
                .corner_radius(CornerRadius::same(14))
                .stroke(Stroke::new(1.0, BG0()))
                .shadow(egui::Shadow {
                    offset: [0, 10],
                    blur: 32,
                    spread: 0,
                    color: Color32::from_black_alpha(140),
                })
                .show(ui, |ui| {
                    ui.set_min_size(rect.size());
                    ui.set_max_size(rect.size());
                    body(ui, core, rect, acts);
                });
        });
}

/// Where the window goes: over the conversation, beside the side panel,
/// as big as fits up to a comfortable size.
fn place(ctx: &egui::Context, core: &Core) -> Rect {
    let content = ctx.content_rect();
    let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
    let mut area = content;
    if !fullscreen {
        area.min.y += TITLEBAR_H;
        if core.phase == crate::core::Phase::Ready && content.width() > 900.0 {
            area.min.x += RAIL_W + SIDEBAR_W;
        }
    }
    let area = area.shrink(16.0);
    let size = vec2(area.width().min(1240.0), area.height().min(860.0));
    Rect::from_center_size(area.center(), size)
}

fn body(ui: &mut Ui, core: &mut Core, rect: Rect, acts: &mut Acts) {
    let in_call = core.voice.channel_id().is_some();
    let view = core.music.view();
    // Keep the clock ticking: without this egui would only redraw when the
    // mouse moved, and the time on screen would freeze.
    if !view.items.is_empty() && view.state == State::Playing {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
    let split = rect.right() - SIDE_W;
    let left = Rect::from_min_max(rect.min, pos2(split, rect.bottom()));
    let right = Rect::from_min_max(pos2(split, rect.top()), rect.max);
    ui.painter().rect_filled(
        right,
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 14,
            se: 14,
        },
        BG1(),
    );
    ui.scope_builder(UiBuilder::new().max_rect(right.shrink(18.0)), |ui| {
        ScrollArea::vertical()
            .id_salt("music-side")
            .auto_shrink([false, false])
            .show(ui, |ui| side(ui, core, &view, in_call, acts));
    });
    ui.scope_builder(
        UiBuilder::new().max_rect(Rect::from_min_max(
            left.min + vec2(24.0, 18.0),
            left.max - vec2(12.0, 0.0),
        )),
        |ui| {
            head(ui, core, acts);
            ui.add_space(4.0);
            ScrollArea::vertical()
                .id_salt("music-browse")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    browse(ui, core, in_call, acts);
                    ui.add_space(16.0);
                });
        },
    );
}

/// The title, the field (a song's name or a link, with the artists it
/// suggests) and what is happening with it.
fn head(ui: &mut Ui, core: &mut Core, acts: &mut Acts) {
    let title = if core.voice.channel_id().is_some() {
        t!("music.title")
    } else {
        t!("music.short_title")
    };
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(theme::bold(18.0))
                .color(TEXT()),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::icon_button(ui, Icon::Down, 30.0, Ib::Bare, t!("music.minimize")).clicked() {
                acts.later(Core::close_music);
            }
        });
    });
    ui.add_space(8.0);
    let focus = std::mem::take(&mut core.music_focus);
    let name = my_name(core);
    let extracting = core.music.extracting();
    let suggest = core.music.suggest_view();
    let id = Id::unique("music-field");
    let mut picked: Option<String> = None;
    let field_rect = ui
        .horizontal(|ui| {
            let typed_before = core.music_field.trim().to_owned();
            let top = completion(&suggest, &typed_before);
            // Tab takes the suggested artist (the field keeps the keyboard).
            let tab = top.is_some()
                && ui.memory(|m| m.has_focus(id))
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
            if tab && let Some(full) = &top {
                core.music_field = full.clone();
                set_caret_end(ui.ctx(), id, full.chars().count());
            }
            let field = &mut core.music_field;
            let out = TextEdit::singleline(field)
                .id(id)
                .hint_text(t!("music.link_or_search_hint"))
                .desired_width(ui.available_width() - 110.0)
                .margin(Margin::symmetric(14, 10))
                .background_color(BG1())
                .font(theme::body())
                .lock_focus(true)
                .show(ui);
            let resp = out.response.clone();
            if focus {
                resp.request_focus();
            }
            // The rest of the artist's name, faint, after what was typed.
            if resp.has_focus()
                && let Some(full) = completion(&suggest, field.trim())
                && field.trim() == field.as_str()
            {
                let rest: String = full.chars().skip(field.chars().count()).collect();
                let at = out.galley_pos + vec2(out.galley.size().x, 0.0);
                ui.painter().text(
                    at,
                    egui::Align2::LEFT_TOP,
                    format!("{rest}   ⇥"),
                    theme::body(),
                    FAINT(),
                );
            }
            if resp.changed() {
                core.music_suggest_open = !field.trim().is_empty();
                let text = field.clone();
                acts.later(move |c| c.music.suggest(&text));
            }
            let typed = field.trim().to_owned();
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            // A link goes in the queue; anything else is a song to look up.
            let is_link = extractor::classify(&typed).is_some();
            let label = if is_link {
                t!("music.add")
            } else {
                t!("music.search")
            };
            let clicked = Button::primary(label)
                .enabled(!typed.is_empty())
                .show(ui)
                .clicked();
            if (clicked || enter) && !typed.is_empty() {
                core.music_suggest_open = false;
                if is_link {
                    field.clear();
                    acts.later(move |c| c.music.add_url(typed, name.clone()));
                } else {
                    acts.later(move |c| c.music.search(typed));
                }
            }
            resp.rect
        })
        .inner;
    if core.music_suggest_open
        && !suggest.artists.is_empty()
        && suggest.query == core.music_field.trim()
        && let Some(artist) = suggestions(ui, core, &suggest, field_rect)
    {
        picked = Some(artist);
    }
    if let Some(artist) = picked {
        core.music_field = artist.clone();
        core.music_suggest_open = false;
        acts.later(move |c| c.music.search(artist));
    }
    ui.add_space(6.0);
    match extracting {
        0 => widgets::sub(ui, t!("music.link_help")),
        1 => note(ui, t!("music.searching"), ACCENT()),
        n => note(ui, &tf!("music.searching_many", n = n), ACCENT()),
    }
}

/// The best-known artist whose name begins with what was typed, written
/// the artist's way: what Tab puts in the field.
fn completion(suggest: &Suggest, typed: &str) -> Option<String> {
    if typed.is_empty() || suggest.query != typed {
        return None;
    }
    let typed_low = typed.to_lowercase();
    suggest
        .artists
        .iter()
        .map(|a| &a.name)
        .find(|n| {
            let low = n.to_lowercase();
            low.starts_with(&typed_low) && low != typed_low
        })
        .map(|n| {
            // The letters typed stay as typed; the rest is the artist's.
            let rest: String = n.chars().skip(typed.chars().count()).collect();
            format!("{typed}{rest}")
        })
}

fn set_caret_end(ctx: &egui::Context, id: Id, chars: usize) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    let caret = egui::text::CCursor::new(egui::text::CharIndex(chars));
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(caret)));
    state.store(ctx, id);
}

/// The artists under the field, over the cards. Returns the one clicked.
fn suggestions(ui: &Ui, core: &Core, suggest: &Suggest, field: Rect) -> Option<String> {
    let mut picked = None;
    egui::Area::new(Id::unique("music-suggest"))
        .order(Order::Tooltip)
        .fixed_pos(field.left_bottom() + vec2(0.0, 6.0))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(BG1())
                .corner_radius(CornerRadius::same(10))
                .stroke(Stroke::new(1.0, BG0()))
                .inner_margin(Margin::same(6))
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 18,
                    spread: 0,
                    color: Color32::from_black_alpha(110),
                })
                .show(ui, |ui| {
                    ui.set_width(field.width() - 12.0);
                    ui.label(
                        egui::RichText::new(t!("music.artists"))
                            .font(theme::tiny())
                            .color(MUTED()),
                    );
                    ui.add_space(2.0);
                    for artist in &suggest.artists {
                        let (row, resp) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
                        if resp.hovered() {
                            ui.painter().rect_filled(row, CornerRadius::same(8), BG3());
                        }
                        let pic = Rect::from_min_size(row.min + vec2(6.0, 4.0), Vec2::splat(32.0));
                        paint_cover(ui, core, artist.picture_url.as_deref(), pic, 16);
                        ui.painter().text(
                            pos2(pic.right() + 10.0, row.center().y),
                            egui::Align2::LEFT_CENTER,
                            &artist.name,
                            theme::body(),
                            TEXT(),
                        );
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            picked = Some(artist.name.clone());
                        }
                    }
                });
        });
    picked
}

fn note(ui: &mut Ui, text: &str, color: Color32) {
    ui.label(egui::RichText::new(text).font(theme::small()).color(color));
}

/// The cards: what the search found, or Deezer's chart when nothing was
/// searched.
fn browse(ui: &mut Ui, core: &Core, in_call: bool, acts: &mut Acts) {
    let search = core.music.search_view();
    if !search.query.is_empty() {
        ui.horizontal(|ui| {
            section(ui, &tf!("music.search_results", q = search.query));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(12.0);
                if Button::ghost(t!("music.search_clear")).small().show(ui).clicked() {
                    acts.later(|c| {
                        c.music_field.clear();
                        c.music.search(String::new());
                        c.music.suggest("");
                    });
                }
            });
        });
        let busy = tf!("music.search_busy", q = search.query);
        shelf(ui, core, &search, in_call, acts, &busy);
        return;
    }
    section(ui, t!("music.chart"));
    let chart = core.music.chart_view();
    if chart.error.is_some() && chart.found.is_empty() && !chart.busy {
        if Button::ghost(t!("music.chart_retry")).small().show(ui).clicked() {
            acts.later(|c| c.music.load_chart());
        }
    }
    shelf(ui, core, &chart, in_call, acts, t!("music.chart_busy"));
}

fn section(ui: &mut Ui, text: &str) {
    ui.add_space(6.0);
    ui.label(egui::RichText::new(text).font(theme::bold(20.0)).color(TEXT()));
    ui.add_space(8.0);
}

/// The smallest and largest side of a card's cover, in points: the cards
/// grow to fill the row.
const CARD_MIN: f32 = 150.0;
const CARD_MAX: f32 = 220.0;
const GAP: f32 = 16.0;

/// Songs as cards, as many to a row as fit, the row filled.
fn shelf(ui: &mut Ui, core: &Core, list: &Search, in_call: bool, acts: &mut Acts, busy: &str) {
    if list.busy {
        widgets::sub(ui, busy);
        return;
    }
    if let Some(e) = &list.error {
        widgets::sub(ui, e);
    }
    let width = ui.available_width() - 12.0;
    let per_row = (((width + GAP) / (CARD_MIN + GAP)).floor() as usize).max(1);
    let side = ((width - GAP * (per_row - 1) as f32) / per_row as f32).min(CARD_MAX);
    for row in list.found.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for found in row {
                card(ui, core, found, side, in_call, acts);
            }
        });
        ui.add_space(GAP);
    }
}

/// One song: its cover, its name and artist. A click puts it in the queue
/// (the cover darkens and shows the + while the pointer is over it).
fn card(ui: &mut Ui, core: &Core, found: &catalog::Found, side: f32, in_call: bool, acts: &mut Acts) {
    let text_h = 42.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(side, side + text_h), Sense::click());
    let art = Rect::from_min_size(rect.min, Vec2::splat(side));
    paint_cover(ui, core, found.cover_url.as_deref(), art, 10);
    if resp.hovered() {
        ui.painter()
            .rect_filled(art, CornerRadius::same(10), Color32::from_black_alpha(110));
        let disc = Rect::from_center_size(art.center(), Vec2::splat(52.0));
        widgets::paint_gradient(ui, disc, CornerRadius::same(26), 1.0);
        let icon = crate::icons::LARGE;
        Icon::Plus
            .image(icon, ACCENT_INK())
            .paint_at(ui, Rect::from_center_size(disc.center(), Vec2::splat(icon)));
    }
    let mut text = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_size(
                pos2(rect.min.x, art.max.y + 6.0),
                vec2(side, text_h - 6.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text.spacing_mut().item_spacing.y = 1.0;
    widgets::ellipsis(&mut text, &found.title, theme::bold(14.0), TEXT());
    widgets::ellipsis(&mut text, &found.artist, theme::small(), MUTED());
    let mut tip = format!(
        "{}\n{} · {}",
        if in_call {
            t!("music.add_to_queue")
        } else {
            t!("music.play_here")
        },
        found.title,
        found.artist
    );
    if !found.album.is_empty() && found.album != found.title {
        tip.push_str(" · ");
        tip.push_str(&found.album);
    }
    if found.duration > 0 {
        tip.push_str(" · ");
        tip.push_str(&format_time(found.duration));
    }
    if resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
        .clicked()
    {
        let name = my_name(core);
        let song = found.clone();
        acts.later(move |c| c.music.add_found(song, name));
    }
}

/// The right side: what plays now, big, with its buttons; the radio; the
/// volume(s); and what comes next.
fn side(ui: &mut Ui, core: &Core, view: &View, in_call: bool, acts: &mut Acts) {
    ui.label(
        egui::RichText::new(t!("music.now_playing"))
            .font(theme::small())
            .color(ACCENT()),
    );
    if !in_call {
        widgets::sub(ui, t!("music.solo"));
    }
    ui.add_space(8.0);
    let width = ui.available_width() - 4.0;
    let art = ui.allocate_exact_size(Vec2::splat(width), Sense::hover()).0;
    let now = view.items.front();
    match now {
        Some(item) => paint_cover(ui, core, item.cover.as_deref(), art, 12),
        None => {
            ui.painter().rect_filled(art, CornerRadius::same(12), BG2());
            Icon::Play
                .image(48.0, FAINT())
                .paint_at(ui, Rect::from_center_size(art.center(), Vec2::splat(48.0)));
        }
    }
    ui.add_space(10.0);
    match now {
        Some(item) => {
            widgets::ellipsis(ui, &item.title, theme::bold(17.0), TEXT());
            let sub = subtitle_for(item, in_call);
            if !sub.is_empty() {
                widgets::ellipsis(ui, &sub, theme::small(), MUTED());
            }
            ui.add_space(8.0);
            progress(ui, view, item, width);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = (width - (52.0 + 40.0 + 12.0)) / 2.0;
                ui.add_space(pad.max(0.0));
                ui.spacing_mut().item_spacing.x = 12.0;
                play_pause(ui, view, 52.0, Ib::On, acts);
                skip(ui, item, 40.0, acts);
            });
        }
        None => widgets::sub(ui, t!("music.nothing_playing")),
    }
    ui.add_space(12.0);
    radio_row(ui, core, width, acts);
    volumes(ui, core, view, in_call, width, acts);
    coming_up(ui, core, view, acts);
}

/// The radio's switch: songs like the last one when the queue runs out.
fn radio_row(ui: &mut Ui, core: &Core, width: f32, acts: &mut Acts) {
    let on = core.music.autoplay();
    let (row, resp) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(if on {
        t!("music.radio_on")
    } else {
        t!("music.radio_off")
    });
    ui.painter().text(
        pos2(row.left(), row.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        t!("music.radio"),
        theme::bold(14.0),
        TEXT(),
    );
    ui.painter().text(
        pos2(row.left(), row.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        t!("music.radio_hint"),
        theme::tiny(),
        MUTED(),
    );
    let knob_box = Rect::from_center_size(pos2(row.right() - 22.0, row.center().y), vec2(44.0, 26.0));
    let fill = if on {
        ACCENT()
    } else if resp.hovered() {
        BG4().lerp_to_gamma(Color32::WHITE, 0.1)
    } else {
        BG4()
    };
    ui.painter().rect_filled(knob_box, CornerRadius::same(13), fill);
    let knob = if on {
        knob_box.right() - 13.0
    } else {
        knob_box.left() + 13.0
    };
    ui.painter()
        .circle_filled(pos2(knob, knob_box.center().y), 9.5, Color32::WHITE);
    if resp.clicked() {
        acts.later(move |c| c.music.set_autoplay(!on));
    }
}

/// The time bar with where the song is and how long it is.
fn progress(ui: &mut Ui, view: &View, item: &Item, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), BG3());
    if let Some(dur) = item.duration.filter(|d| *d > 0) {
        let frac = (view.elapsed / dur as f32).clamp(0.0, 1.0);
        let fill = Rect::from_min_size(rect.min, vec2(rect.width() * frac, rect.height()));
        ui.painter()
            .rect_filled(fill, CornerRadius::same(2), ACCENT());
    }
    let elapsed = format_time(view.elapsed as u32);
    let total = item
        .duration
        .map(format_time)
        .unwrap_or_else(|| t!("music.live").to_owned());
    let (row, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    ui.painter().text(
        row.left_center(),
        egui::Align2::LEFT_CENTER,
        elapsed,
        theme::tiny(),
        MUTED(),
    );
    ui.painter().text(
        row.right_center(),
        egui::Align2::RIGHT_CENTER,
        total,
        theme::tiny(),
        MUTED(),
    );
}

fn play_pause(ui: &mut Ui, view: &View, side: f32, style: Ib, acts: &mut Acts) {
    let (icon, label): (Icon, &str) = match view.state {
        State::Playing => (Icon::Pause, t!("music.pause")),
        State::Paused => (Icon::Play, t!("music.play")),
    };
    if widgets::icon_button(ui, icon, side, style, label).clicked() {
        let paused = view.state == State::Playing;
        acts.later(move |c| {
            if paused {
                c.music.pause();
            } else {
                c.music.resume();
            }
        });
    }
}

fn skip(ui: &mut Ui, item: &Item, side: f32, acts: &mut Acts) {
    let id = item.id.clone();
    if widgets::icon_button(ui, Icon::Right, side, Ib::Bare, t!("music.skip")).clicked() {
        acts.later(move |c| c.music.skip(&id));
    }
}

/// In a call, the music's two volumes: for everyone (the DJ sends it that
/// loud) and only for me (this PC plays it that loud). Out of one, only
/// this PC's.
fn volumes(ui: &mut Ui, core: &Core, view: &View, in_call: bool, width: f32, acts: &mut Acts) {
    ui.add_space(6.0);
    if in_call
        && let Some((v, _)) =
            super::modals::slider(ui, width, t!("music.volume_all"), view.volume, 1.0, false)
    {
        acts.later(move |c| c.music.set_volume(v));
    }
    let label = if in_call {
        t!("music.volume_me")
    } else {
        t!("music.volume")
    };
    if let Some((v, done)) = super::modals::slider(ui, width, label, core.music_volume(), 2.0, false)
    {
        acts.later(move |c| c.set_music_volume(v, done));
    }
    if in_call {
        widgets::sub(ui, t!("music.volume_help"));
    }
}

fn coming_up(ui: &mut Ui, core: &Core, view: &View, acts: &mut Acts) {
    if view.items.len() <= 1 {
        return;
    }
    ui.add_space(12.0);
    ui.label(
        egui::RichText::new(tf!("music.queue_count", n = view.items.len() - 1))
            .font(theme::bold(13.0))
            .color(TEXT()),
    );
    ui.add_space(4.0);
    for item in view.items.iter().skip(1) {
        queue_row(ui, core, item, acts);
    }
}

/// Side of the small covers (queue, side panel).
const THUMB: f32 = 40.0;

fn queue_row(ui: &mut Ui, core: &Core, item: &Item, acts: &mut Acts) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(THUMB), Sense::hover());
        paint_cover(ui, core, item.cover.as_deref(), rect, 6);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_width(ui.available_width() - 36.0);
            widgets::ellipsis(ui, &item.title, theme::body(), TEXT());
            let sub = item.uploader.clone().unwrap_or_else(|| item.service.clone());
            widgets::ellipsis(ui, &sub, theme::tiny(), MUTED());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let id = item.id.clone();
            if widgets::icon_button(ui, Icon::Trash, 28.0, Ib::Bare, t!("music.remove_from_queue"))
                .clicked()
            {
                acts.later(move |c| c.music.skip(&id));
            }
        });
    });
    ui.add_space(4.0);
}

/// The mini player in the side panel: the song with its cover, pause and
/// skip, and the button to the music window (the cover and the names open
/// it too). With nothing playing, the way into the music window.
pub fn mini_player(ui: &mut Ui, core: &mut Core, acts: &mut Acts) {
    let view = core.music.view();
    let Some(item) = view.items.front() else {
        let resp = ui
            .horizontal(|ui| {
                let resp = ui
                    .vertical(|ui| {
                        ui.set_width(ui.available_width() - 40.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        widgets::ellipsis(ui, t!("music.short_title"), theme::bold(13.0), TEXT());
                        widgets::ellipsis(
                            ui,
                            t!("music.nothing_playing_short"),
                            theme::tiny(),
                            MUTED(),
                        );
                    })
                    .response
                    .interact(Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                let button = ui
                    .with_layout(Layout::right_to_left(Align::Center), |ui| {
                        widgets::icon_button(ui, Icon::Search, 30.0, Ib::Bare, t!("music.open_window"))
                    })
                    .inner;
                resp.clicked() || button.clicked()
            })
            .inner;
        if resp {
            acts.later(Core::open_music);
        }
        return;
    };
    if view.state == State::Playing {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, cover) = ui.allocate_exact_size(Vec2::splat(THUMB), Sense::click());
        paint_cover(ui, core, item.cover.as_deref(), rect, 6);
        let texts = ui
            .vertical(|ui| {
                ui.set_width((ui.available_width() - 3.0 * 28.0 - 4.0).max(30.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                widgets::ellipsis(ui, &item.title, theme::bold(13.0), TEXT());
                let sub = item.uploader.clone().unwrap_or_else(|| item.service.clone());
                widgets::ellipsis(ui, &sub, theme::tiny(), MUTED());
            })
            .response
            .interact(Sense::click());
        if cover.on_hover_cursor(CursorIcon::PointingHand).clicked()
            || texts.on_hover_cursor(CursorIcon::PointingHand).clicked()
        {
            acts.later(Core::open_music);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if widgets::icon_button(ui, Icon::Search, 28.0, Ib::Bare, t!("music.open_window"))
                .clicked()
            {
                acts.later(Core::open_music);
            }
            skip(ui, item, 28.0, acts);
            play_pause(ui, &view, 28.0, Ib::Bare, acts);
        });
    });
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 3.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), BG0());
    if let Some(dur) = item.duration.filter(|d| *d > 0) {
        let frac = (view.elapsed / dur as f32).clamp(0.0, 1.0);
        let fill = Rect::from_min_size(rect.min, vec2(rect.width() * frac, rect.height()));
        ui.painter()
            .rect_filled(fill, CornerRadius::same(2), ACCENT());
    }
}

fn my_name(core: &Core) -> String {
    core.me
        .as_ref()
        .map(|m| m.name().to_owned())
        .unwrap_or_default()
}

/// A cover in `rect`: the picture once it is here (fetched the first time it
/// is asked for), a plain square until then.
fn paint_cover(ui: &Ui, core: &Core, url: Option<&str>, rect: Rect, radius: u8) {
    let tex = url.and_then(|url| {
        let img = core.music.cover(url)?;
        Some(cover_texture(ui, url, &img))
    });
    match tex {
        Some(tex) => {
            egui::Image::new((tex.id(), rect.size()))
                .corner_radius(CornerRadius::same(radius))
                .paint_at(ui, rect);
        }
        None => {
            ui.painter()
                .rect_filled(rect, CornerRadius::same(radius), BG3());
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(radius),
                Stroke::new(1.0, BG0()),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// The cover as a texture, made once and kept in egui's memory by its URL.
fn cover_texture(ui: &Ui, url: &str, img: &egui::ColorImage) -> egui::TextureHandle {
    let id = Id::unique(("music-cover", url));
    if let Some(tex) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return tex;
    }
    let tex = ui.ctx().load_texture(
        format!("music-cover-{url}"),
        img.clone(),
        egui::TextureOptions::LINEAR,
    );
    ui.ctx().data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}

fn subtitle_for(item: &Item, in_call: bool) -> String {
    let service = &item.service;
    let by = (in_call && !item.by_name.is_empty()).then(|| tf!("music.added_by", name = item.by_name));
    match (item.uploader.as_deref(), by) {
        (Some(up), Some(by)) => format!("{up} · {by}"),
        (Some(up), None) => up.to_owned(),
        (None, Some(by)) => format!("{service} · {by}"),
        (None, None) => service.clone(),
    }
}

fn format_time(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
