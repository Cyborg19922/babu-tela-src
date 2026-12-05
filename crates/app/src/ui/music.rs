//! Music in the call, in two places:
//!
//! - the **mini player** in the side panel, under the channels, while in a
//!   call: the cover, the song, pause and skip, and the way into…
//! - the **music window**, a window of its own (like the Cyborg Music app):
//!   a field that takes a song's name or a YouTube/SoundCloud link, Deezer's
//!   chart ("Em alta") or what the search found as cards with their covers,
//!   and at the right what plays now, the volumes and what comes next.
//!
//! Everyone in the call sees the same queue; whoever added each song is the
//! DJ for it.

use std::sync::{Arc, OnceLock};

use egui::{
    Align, CornerRadius, CursorIcon, Event, Frame, Key, Layout, Margin, Panel, Rect, ScrollArea,
    Sense, Stroke, TextEdit, Ui, Vec2, ViewportBuilder, ViewportId,
};

use super::Acts;
use super::widgets::{self, Button, Ib};
use crate::core::Core;
use crate::icons::Icon;
use crate::music::{Item, Search, State, View, catalog, extractor};
use crate::theme::{self, *};
use crate::{t, tf};

/// The music window's id among the app's windows.
pub fn window_id() -> ViewportId {
    ViewportId::from_hash_of("babutela-musica")
}

/// The music window, drawn this frame while it is open (`Core::music_window`).
/// Closing it (its X, or Escape) only hides it: the music goes on.
pub fn window(ctx: &egui::Context, core: &mut Core, acts: &mut Acts) {
    let mut builder = ViewportBuilder::default()
        .with_title(format!("{} · {}", t!("music.title"), crate::NAME))
        .with_inner_size([940.0, 640.0])
        .with_min_inner_size([640.0, 460.0]);
    if let Some(icon) = icon() {
        builder = builder.with_icon(icon);
    }
    ctx.show_viewport_immediate(window_id(), builder, |ui, _class| {
        clipboard_keys(ui.ctx());
        if ui.input(|i| i.viewport().close_requested() || i.key_pressed(Key::Escape)) {
            acts.later(Core::close_music);
        }
        body(ui, core, acts);
    });
}

/// The app's icon on the window too, made once.
fn icon() -> Option<Arc<egui::IconData>> {
    static ICON: OnceLock<Option<Arc<egui::IconData>>> = OnceLock::new();
    ICON.get_or_init(|| crate::window_icon().map(Arc::new)).clone()
}

/// The app turns egui's own clipboard keys off and makes them itself, for
/// its main window only (`raw_input_hook`, clip.rs). Here they are made the
/// plain way: Ctrl+V pastes the text, so a link goes into the field.
fn clipboard_keys(ctx: &egui::Context) {
    use crate::clip::Shortcut;
    let has = ctx.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, Event::Key { key, pressed: true, modifiers, .. }
                if crate::clip::shortcut(*key, *modifiers).is_some())
        })
    });
    if !has {
        return;
    }
    ctx.input_mut(|i| {
        let events = std::mem::take(&mut i.events);
        for e in events {
            if let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = &e
            {
                match crate::clip::shortcut(*key, *modifiers) {
                    Some(Shortcut::Cut) => {
                        i.events.push(Event::Cut);
                        continue;
                    }
                    Some(Shortcut::Copy) => {
                        i.events.push(Event::Copy);
                        continue;
                    }
                    Some(Shortcut::Paste { .. }) => {
                        if let Some(text) = crate::clip::text() {
                            i.events.push(Event::Paste(text));
                        }
                        continue;
                    }
                    None => {}
                }
            }
            i.events.push(e);
        }
    });
}

fn body(ui: &mut Ui, core: &mut Core, acts: &mut Acts) {
    let in_call = core.voice.channel_id().is_some();
    let view = core.music.view();
    // Keep the clock ticking: without this egui would only redraw when the
    // mouse moved, and the time on screen would freeze.
    if !view.items.is_empty() && view.state == State::Playing {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }
    Panel::right("music-side")
        .exact_size(300.0)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(BG1()).inner_margin(Margin::same(16)))
        .show(ui, |ui| side(ui, core, &view, in_call, acts));
    Panel::top("music-head")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            Frame::new()
                .fill(BG2())
                .inner_margin(Margin {
                    left: 20,
                    right: 20,
                    top: 18,
                    bottom: 10,
                }),
        )
        .show(ui, |ui| head(ui, core, in_call, acts));
    egui::CentralPanel::default()
        .frame(Frame::new().fill(BG2()).inner_margin(Margin {
            left: 20,
            right: 8,
            top: 4,
            bottom: 12,
        }))
        .show(ui, |ui| {
            ScrollArea::vertical()
                .id_salt("music-browse")
                .auto_shrink([false, false])
                .show(ui, |ui| browse(ui, core, in_call, acts));
        });
}

/// The field (a song's name or a link) and what is happening with it.
fn head(ui: &mut Ui, core: &mut Core, in_call: bool, acts: &mut Acts) {
    let focus = std::mem::take(&mut core.music_focus);
    let name = my_name(core);
    let extracting = core.music.extracting();
    let field = &mut core.music_field;
    ui.horizontal(|ui| {
        let edit = TextEdit::singleline(field)
            .hint_text(t!("music.link_or_search_hint"))
            .desired_width(ui.available_width() - 110.0)
            .margin(Margin::symmetric(14, 10))
            .background_color(BG1())
            .font(theme::body());
        let resp = ui.add(edit);
        if focus {
            resp.request_focus();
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
            .enabled(!typed.is_empty() && (in_call || !is_link))
            .show(ui)
            .clicked();
        if (clicked || enter) && !typed.is_empty() {
            if is_link {
                if in_call {
                    field.clear();
                    acts.later(move |c| c.music.add_url(typed, name));
                }
            } else {
                acts.later(move |c| c.music.search(typed));
            }
        }
    });
    ui.add_space(6.0);
    if !in_call {
        note(ui, t!("music.join_to_play"), WARN);
    }
    match extracting {
        0 => widgets::sub(ui, t!("music.link_help")),
        1 => note(ui, t!("music.searching"), ACCENT()),
        n => note(ui, &tf!("music.searching_many", n = n), ACCENT()),
    }
}

fn note(ui: &mut Ui, text: &str, color: egui::Color32) {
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
                if Button::ghost(t!("music.search_clear")).small().show(ui).clicked() {
                    acts.later(|c| {
                        c.music_field.clear();
                        c.music.search(String::new());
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
    ui.add_space(8.0);
    ui.label(egui::RichText::new(text).font(theme::bold(20.0)).color(TEXT()));
    ui.add_space(8.0);
}

/// Side of a card's cover, in points.
const CARD: f32 = 148.0;
const GAP: f32 = 16.0;

/// Songs as cards, as many to a row as fit.
fn shelf(ui: &mut Ui, core: &Core, list: &Search, in_call: bool, acts: &mut Acts, busy: &str) {
    if list.busy {
        widgets::sub(ui, busy);
        return;
    }
    if let Some(e) = &list.error {
        widgets::sub(ui, e);
    }
    let per_row = (((ui.available_width() + GAP) / (CARD + GAP)).floor() as usize).max(1);
    for row in list.found.chunks(per_row) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            for found in row {
                card(ui, core, found, in_call, acts);
            }
        });
        ui.add_space(GAP);
    }
}

/// One song: its cover, its name and artist. A click puts it in the queue
/// (the cover darkens and shows the + while the pointer is over it).
fn card(ui: &mut Ui, core: &Core, found: &catalog::Found, in_call: bool, acts: &mut Acts) {
    let text_h = 40.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(CARD, CARD + text_h), Sense::click());
    let art = Rect::from_min_size(rect.min, Vec2::splat(CARD));
    paint_cover(ui, core, found.cover_url.as_deref(), art, 10);
    if resp.hovered() && in_call {
        ui.painter().rect_filled(
            art,
            CornerRadius::same(10),
            egui::Color32::from_black_alpha(110),
        );
        let disc = Rect::from_center_size(art.center(), Vec2::splat(52.0));
        widgets::paint_gradient(ui, disc, CornerRadius::same(26), 1.0);
        let side = crate::icons::LARGE;
        Icon::Plus
            .image(side, ACCENT_INK())
            .paint_at(ui, Rect::from_center_size(disc.center(), Vec2::splat(side)));
    }
    let mut text = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                egui::pos2(rect.min.x, art.max.y + 6.0),
                Vec2::new(CARD, text_h - 6.0),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    text.spacing_mut().item_spacing.y = 1.0;
    widgets::ellipsis(&mut text, &found.title, theme::bold(14.0), TEXT());
    widgets::ellipsis(&mut text, &found.artist, theme::small(), MUTED());
    let resp = if in_call {
        let mut tip = format!("{}
{} · {}", t!("music.add_to_queue"), found.title, found.artist);
        if !found.album.is_empty() && found.album != found.title {
            tip.push_str(" · ");
            tip.push_str(&found.album);
        }
        if found.duration > 0 {
            tip.push_str(" · ");
            tip.push_str(&format_time(found.duration));
        }
        resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip)
    } else {
        resp.on_hover_text(t!("music.join_to_play"))
    };
    if resp.clicked() && in_call {
        let name = my_name(core);
        let song = found.clone();
        acts.later(move |c| c.music.add_found(song, name));
    }
}

/// The right side: what plays now, big, with its buttons; the volumes; and
/// what comes next.
fn side(ui: &mut Ui, core: &Core, view: &View, in_call: bool, acts: &mut Acts) {
    ui.label(
        egui::RichText::new(t!("music.now_playing"))
            .font(theme::small())
            .color(ACCENT()),
    );
    ui.add_space(8.0);
    let width = ui.available_width();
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
            let sub = subtitle_for(item);
            if !sub.is_empty() {
                widgets::ellipsis(ui, &sub, theme::small(), MUTED());
            }
            ui.add_space(8.0);
            progress(ui, view, item);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let pad = (ui.available_width() - (52.0 + 40.0 + 12.0)) / 2.0;
                ui.add_space(pad.max(0.0));
                ui.spacing_mut().item_spacing.x = 12.0;
                play_pause(ui, view, 52.0, Ib::On, acts);
                skip(ui, item, 40.0, acts);
            });
        }
        None => widgets::sub(ui, t!("music.nothing_playing")),
    }
    if in_call {
        volumes(ui, core, view, acts);
    }
    coming_up(ui, core, view, acts);
}

/// The time bar with where the song is and how long it is.
fn progress(ui: &mut Ui, view: &View, item: &Item) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), BG3());
    if let Some(dur) = item.duration.filter(|d| *d > 0) {
        let frac = (view.elapsed / dur as f32).clamp(0.0, 1.0);
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
        ui.painter()
            .rect_filled(fill, CornerRadius::same(2), ACCENT());
    }
    let elapsed = format_time(view.elapsed as u32);
    let total = item
        .duration
        .map(format_time)
        .unwrap_or_else(|| t!("music.live").to_owned());
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(elapsed).font(theme::tiny()).color(MUTED()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(egui::RichText::new(total).font(theme::tiny()).color(MUTED()));
        });
    });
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

/// The music's two volumes: for everyone in the call (the DJ sends it that
/// loud), and only for me (this PC plays it that loud).
fn volumes(ui: &mut Ui, core: &Core, view: &View, acts: &mut Acts) {
    ui.add_space(12.0);
    let width = ui.available_width();
    if let Some((v, _)) =
        super::modals::slider(ui, width, t!("music.volume_all"), view.volume, 1.0, false)
    {
        acts.later(move |c| c.music.set_volume(v));
    }
    if let Some((v, done)) = super::modals::slider(
        ui,
        width,
        t!("music.volume_me"),
        core.music_volume(),
        2.0,
        false,
    ) {
        acts.later(move |c| c.set_music_volume(v, done));
    }
    widgets::sub(ui, t!("music.volume_help"));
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
    ScrollArea::vertical()
        .id_salt("music-queue")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for item in view.items.iter().skip(1) {
                queue_row(ui, core, item, acts);
            }
        });
}

/// Side of the small covers (queue, side panel).
const THUMB: f32 = 40.0;

fn queue_row(ui: &mut Ui, core: &Core, item: &Item, acts: &mut Acts) {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(THUMB), Sense::hover());
        paint_cover(ui, core, item.cover.as_deref(), rect, 6);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.set_width(ui.available_width() - 34.0);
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

/// The mini player in the side panel, under the channels, while in a call:
/// the song with its cover, pause and skip, and the button to the music
/// window (the cover and the names open it too).
pub fn mini_player(ui: &mut Ui, core: &mut Core, acts: &mut Acts) {
    let view = core.music.view();
    let Some(item) = view.items.front() else {
        ui.horizontal(|ui| {
            let resp = ui
                .vertical(|ui| {
                    ui.set_width(ui.available_width() - 40.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    widgets::ellipsis(ui, t!("music.title"), theme::bold(13.0), TEXT());
                    widgets::ellipsis(ui, t!("music.nothing_playing_short"), theme::tiny(), MUTED());
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if widgets::icon_button(ui, Icon::Search, 30.0, Ib::Bare, t!("music.open_window"))
                    .clicked()
                    || resp.clicked()
                {
                    acts.later(Core::open_music);
                }
            });
        });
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
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(2), BG0());
    if let Some(dur) = item.duration.filter(|d| *d > 0) {
        let frac = (view.elapsed / dur as f32).clamp(0.0, 1.0);
        let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height()));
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
fn paint_cover(
    ui: &Ui,
    core: &Core,
    url: Option<&str>,
    rect: Rect,
    radius: u8,
) {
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
    let id = egui::Id::unique(("music-cover", url));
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

fn subtitle_for(item: &Item) -> String {
    let service = &item.service;
    match (item.uploader.as_deref(), !item.by_name.is_empty()) {
        (Some(up), true) => format!("{up} · {}", tf!("music.added_by", name = item.by_name)),
        (Some(up), false) => up.to_owned(),
        (None, true) => format!("{service} · {}", tf!("music.added_by", name = item.by_name)),
        (None, false) => service.clone(),
    }
}

fn format_time(secs: u32) -> String {
    let m = secs / 60;
    let s = secs % 60;
    format!("{m}:{s:02}")
}
