//! med-ia desktop settings app. Edits the same `config.toml` the command line
//! reads, and can run the library on one file to see what the settings do.
//!
//! Layout: a fixed sidebar to pick a section, the section's cards on the
//! right, and a bar with Defaults, Revert and Save along the bottom.

mod prefs;
mod state;

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::sidebar::{
    Sidebar, SidebarFooter, SidebarHeader, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Icon, IconName, Root, StyledExt, Theme, ThemeMode,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use med_ia_config::Config;

use prefs::{Prefs, ACCENTS, MODES};
use state::{Session, TryResult, SIZES, TYPES};

/// The sections in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Compression,
    Output,
    Safety,
    TryIt,
    Appearance,
}

impl Page {
    const ALL: [Page; 5] = [
        Page::Compression,
        Page::Output,
        Page::Safety,
        Page::TryIt,
        Page::Appearance,
    ];

    fn title(self) -> &'static str {
        match self {
            Page::Compression => "Compression",
            Page::Output => "Output",
            Page::Safety => "Safety",
            Page::TryIt => "Try it",
            Page::Appearance => "Appearance",
        }
    }

    fn blurb(self) -> &'static str {
        match self {
            Page::Compression => "How hard the images are squeezed.",
            Page::Output => "Which format and size the results come out in.",
            Page::Safety => "What is kept, and what is never allowed to change.",
            Page::TryIt => "Run the settings on one image to see what they do.",
            Page::Appearance => "How this window looks. Not part of the compressor settings.",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Page::Compression => IconName::Settings2,
            Page::Output => IconName::Frame,
            Page::Safety => IconName::EyeOff,
            Page::TryIt => IconName::Play,
            Page::Appearance => IconName::Palette,
        }
    }

    fn from_arg(name: &str) -> Page {
        match name {
            "output" => Page::Output,
            "safety" => Page::Safety,
            "try" => Page::TryIt,
            "appearance" => Page::Appearance,
            _ => Page::Compression,
        }
    }
}

/// A finished "try it" run.
struct Outcome {
    source: PathBuf,
    result: Result<TryResult, String>,
}

struct MedIaApp {
    page: Page,
    session: Session,
    prefs: Prefs,
    level_slider: Entity<SliderState>,
    custom_size: Entity<InputState>,
    background: Entity<InputState>,
    trying: bool,
    last: Option<Outcome>,
    _subscriptions: Vec<Subscription>,
}

/// Apply the saved look to the global theme: light, dark or the system's, the
/// accent colour, and rounder corners than the stock theme.
fn apply_look(prefs: &Prefs, window: &mut Window, cx: &mut App) {
    match prefs.mode.as_str() {
        "light" => Theme::change(ThemeMode::Light, Some(window), cx),
        "dark" => Theme::change(ThemeMode::Dark, Some(window), cx),
        _ => Theme::sync_system_appearance(Some(window), cx),
    }
    // Switching mode reloads the theme's colours, so these edits come after it.
    let accent = prefs.accent_hsl();
    Theme::update(cx, |theme| {
        theme.radius = px(8.);
        theme.radius_lg = px(12.);
        if let Some((h, s, l)) = accent {
            let l = if theme.mode.is_dark() {
                (l + 0.10).min(0.72)
            } else {
                l
            };
            let base = hsla(h, s, l, 1.0);
            let hover = hsla(h, s, (l + 0.05).min(0.9), 1.0);
            let active = hsla(h, s, (l - 0.06).max(0.1), 1.0);
            let white = hsla(0.0, 0.0, 1.0, 1.0);
            // Buttons, the slider and the progress bar read their own colour
            // fields, not `primary`, so every one of them is set.
            let c = &mut theme.colors;
            c.primary = base;
            c.primary_hover = hover;
            c.primary_active = active;
            c.primary_foreground = white;
            c.button_primary = base;
            c.button_primary_hover = hover;
            c.button_primary_active = active;
            c.button_primary_foreground = white;
            c.slider_bar = base;
            c.slider_thumb = base;
            c.progress_bar = base;
            c.sidebar_primary = base;
            c.sidebar_primary_foreground = white;
            c.ring = base;
        }
    });
}

impl MedIaApp {
    fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = Session::open(Config::default_path());
        let prefs = Prefs::load(Prefs::path().as_deref());
        apply_look(&prefs, window, cx);
        let d = session.draft.clone();

        let level_slider = cx.new(|_| {
            SliderState::new()
                .min(5.0)
                .max(100.0)
                .step(5.0)
                .default_value(f32::from(d.level))
        });
        let custom_size =
            cx.new(|cx| InputState::new(window, cx).default_value(d.custom_size.clone()));
        let background =
            cx.new(|cx| InputState::new(window, cx).default_value(d.background.clone()));

        let subscriptions = vec![
            cx.subscribe(&level_slider, |this, _, event: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(v)) = event {
                    this.session.draft.level = v.round().clamp(5.0, 100.0) as u8;
                    this.session.message = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&custom_size, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.session.draft.custom_size = input.read(cx).value().to_string();
                    this.session.message = None;
                    cx.notify();
                }
            }),
            cx.subscribe(&background, |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.session.draft.background = input.read(cx).value().to_string();
                    this.session.message = None;
                    cx.notify();
                }
            }),
        ];

        MedIaApp {
            page,
            session,
            prefs,
            level_slider,
            custom_size,
            background,
            trying: false,
            last: None,
            _subscriptions: subscriptions,
        }
    }

    /// After Revert or Defaults replace the draft, make the controls that keep
    /// their own state show it.
    fn sync_controls(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let d = self.session.draft.clone();
        self.level_slider
            .update(cx, |s, cx| s.set_value(f32::from(d.level), window, cx));
        self.custom_size.update(cx, |i, cx| {
            if i.value().as_ref() != d.custom_size {
                i.set_value(d.custom_size.clone(), window, cx);
            }
        });
        self.background.update(cx, |i, cx| {
            if i.value().as_ref() != d.background {
                i.set_value(d.background.clone(), window, cx);
            }
        });
    }

    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut state::Draft)) {
        f(&mut self.session.draft);
        self.session.message = None;
        cx.notify();
    }

    /// Change the look, remember it, and redraw.
    fn set_look(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Prefs),
    ) {
        f(&mut self.prefs);
        if let Err(e) = self.prefs.save(Prefs::path().as_deref()) {
            self.session.message = Some((true, format!("Could not remember the look: {e}")));
        }
        apply_look(&self.prefs, window, cx);
        cx.notify();
    }

    fn choose_image(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an image".into()),
        });
        let config = self.session.draft.to_config();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(source) = paths.into_iter().next() else {
                return;
            };
            this.update(cx, |s, cx| {
                s.trying = true;
                cx.notify();
            })
            .ok();
            let src = source.clone();
            let result = cx
                .background_executor()
                .spawn(async move { state::try_file(&src, &config) })
                .await;
            this.update(cx, |s, cx| {
                s.trying = false;
                s.last = Some(Outcome { source, result });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn save_result(&mut self, cx: &mut Context<Self>) {
        let Some(Outcome {
            source,
            result: Ok(r),
        }) = &self.last
        else {
            return;
        };
        let out_path = state::suggested_output(source, &r.format);
        let dir = out_path.parent().map(PathBuf::from).unwrap_or_default();
        let name = out_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let data = r.data.clone();
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = rx.await else { return };
            let outcome = match std::fs::write(&path, &data) {
                Ok(()) => (false, format!("Wrote {}", path.display())),
                Err(e) => (true, format!("{}: {e}", path.display())),
            };
            this.update(cx, |s, cx| {
                s.session.message = Some(outcome);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

// ---- small pieces ----

/// A rounded, bordered panel that groups related settings.
fn card(cx: &App) -> Div {
    v_flex()
        .w_full()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .overflow_hidden()
}

/// A small coloured pill with a short piece of text.
fn chip(text: impl Into<SharedString>, color: Hsla) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_full()
        .text_xs()
        .font_semibold()
        .bg(color.opacity(0.14))
        .text_color(color)
        .child(text.into())
}

/// The name of a setting and a hint about it, wrapping within the available width.
fn label_block(title: &str, hint: &str, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_1()
        .child(div().font_semibold().child(title.to_string()))
        .child(
            div()
                .w_full()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(hint.to_string()),
        )
}

/// One setting inside a card, with a short control on the right.
fn row(title: &str, hint: &str, control: impl IntoElement, first: bool, cx: &App) -> Div {
    h_flex()
        .items_center()
        .justify_between()
        .gap_8()
        .px_5()
        .py_4()
        .when(!first, |d| d.border_t_1().border_color(cx.theme().border))
        .child(label_block(title, hint, cx))
        .child(div().flex_none().child(control))
}

/// One setting inside a card whose control is wide: it goes under the text.
fn stacked(title: &str, hint: &str, control: impl IntoElement, first: bool, cx: &App) -> Div {
    v_flex()
        .gap_3()
        .px_5()
        .py_4()
        .when(!first, |d| d.border_t_1().border_color(cx.theme().border))
        .child(label_block(title, hint, cx))
        .child(control)
}

/// A number with a caption, for the results of a run.
fn stat(label: &str, value: String, color: Option<Hsla>, cx: &App) -> Div {
    v_flex()
        .flex_1()
        .min_w(px(120.))
        .gap_1()
        .p_4()
        .rounded_lg()
        .border_1()
        .border_color(cx.theme().border)
        .bg(cx.theme().background)
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_xl()
                .font_semibold()
                .when_some(color, |d, c| d.text_color(c))
                .child(value),
        )
}

fn level_name(level: u8) -> &'static str {
    match level {
        0..=19 => "Gentle",
        20..=44 => "Balanced",
        45..=74 => "Strong",
        _ => "Maximum",
    }
}

impl MedIaApp {
    fn sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let items = Page::ALL.map(|page| {
            SidebarMenuItem::new(page.title())
                .id(page.title())
                .icon(Icon::new(page.icon()))
                .active(self.page == page)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.page = page;
                    cx.notify();
                }))
        });

        let dirty = self.session.dirty();
        let (note, tone) = if dirty {
            ("Unsaved changes", cx.theme().warning)
        } else {
            ("All changes saved", cx.theme().success)
        };
        let footer = v_flex()
            .gap_2()
            .p_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().size_2().rounded_full().bg(tone))
                    .child(div().text_sm().child(note)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(match &self.session.config_path {
                        Some(p) => p.display().to_string(),
                        None => "No settings file location".into(),
                    }),
            );

        let mark = div()
            .size_9()
            .flex_none()
            .rounded_lg()
            .bg(cx.theme().primary)
            .text_color(cx.theme().primary_foreground)
            .flex()
            .items_center()
            .justify_center()
            .text_lg()
            .font_bold()
            .child("m");

        Sidebar::<SidebarMenu>::new("sidebar")
            .collapsible(false)
            .w(px(250.))
            .header(
                SidebarHeader::new().child(
                    h_flex().gap_3().items_center().child(mark).child(
                        v_flex()
                            .child(div().text_lg().font_semibold().child("med-ia"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("v{}", env!("CARGO_PKG_VERSION"))),
                            ),
                    ),
                ),
            )
            .child(SidebarMenu::new().children(items))
            .footer(SidebarFooter::new().child(footer))
    }

    /// A wrapping row of buttons where exactly one is selected.
    fn choice(
        &self,
        id: &'static str,
        options: &[(&'static str, &'static str)],
        current: &str,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, &'static str, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let mut group = h_flex().flex_wrap().gap_2();
        for &(key, label) in options {
            let pick = pick.clone();
            let mut button = Button::new(SharedString::from(format!("{id}-{key}"))).label(label);
            if current == key {
                button = button.primary();
            }
            group = group
                .child(button.on_click(cx.listener(move |this, _, _, cx| pick(this, key, cx))));
        }
        group
    }

    fn compression(&mut self, cx: &mut Context<Self>) -> Div {
        let d = &self.session.draft;
        let level = d.level;
        let (floor, palette) = match med_ia::Level::new(level) {
            Ok(l) => (l.target_ssim(), l.max_palette_chroma_error()),
            Err(_) => (0.0, 0.0),
        };
        let accent = cx.theme().primary;
        let muted = cx.theme().muted_foreground;

        let presets = [
            ("Gentle", 15u8),
            ("Default", 30),
            ("Strong", 60),
            ("Maximum", 100),
        ];
        let mut preset_row = h_flex().gap_2();
        for (name, value) in presets {
            let mut button = Button::new(SharedString::from(format!("preset-{name}"))).label(name);
            if level == value {
                button = button.primary();
            }
            preset_row =
                preset_row.child(button.on_click(cx.listener(move |this, _, window, cx| {
                    this.edit(cx, |d| d.level = value);
                    this.sync_controls(window, cx);
                })));
        }

        let strength = v_flex()
            .gap_4()
            .px_5()
            .py_5()
            .child(
                h_flex()
                    .items_end()
                    .gap_3()
                    .child(div().text_3xl().font_bold().child(level.to_string()))
                    .child(chip(level_name(level), accent))
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child("5 is gentle, 100 is strong"),
                    ),
            )
            .child(Slider::new(&self.level_slider))
            .child(preset_row);

        let meaning = h_flex()
            .gap_3()
            .px_5()
            .py_4()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(chip(format!("Quality floor  SSIM {floor:.3}"), accent))
            .child(chip(format!("Palette colour limit  {palette:.1}"), accent));

        let explain = div().px_5().pb_4().text_sm().text_color(muted).child(
            "A lossy result is only used if it scores at least the quality floor against the \
                 original. A palette result (PNG, GIF) must also keep every 64x64 block within \
                 the colour limit.",
        );

        v_flex()
            .py_6()
            .child(card(cx).child(strength).child(meaning).child(explain))
    }

    fn output(&mut self, cx: &mut Context<Self>) -> Div {
        let (target, size) = (
            self.session.draft.target.clone(),
            self.session.draft.size.clone(),
        );
        let is_custom = size == "custom";
        let format = self.choice("type", &TYPES, &target, cx, |this, key, cx| {
            this.edit(cx, |d| d.target = key.to_string())
        });
        let scale = self.choice("size", &SIZES, &size, cx, |this, key, cx| {
            this.edit(cx, |d| d.size = key.to_string())
        });
        v_flex()
            .py_6()
            .gap_5()
            .child(
                card(cx)
                    .child(stacked(
                        "Output format",
                        "A format other than the input's is written as a new file. Animated GIFs cannot be converted.",
                        format,
                        true,
                        cx,
                    ))
                    .child(stacked(
                        "Background for JPEG",
                        "#rrggbb. JPEG has no transparency, so it is flattened onto this colour.",
                        div().w(px(220.)).child(Input::new(&self.background)),
                        false,
                        cx,
                    )),
            )
            .child(
                card(cx)
                    .child(stacked(
                        "Scale down to fit",
                        "Keeps the aspect ratio, never enlarges, and ignores orientation: a portrait photo is not squeezed into a landscape box.",
                        scale,
                        true,
                        cx,
                    ))
                    .child(row(
                        "Custom box",
                        "WIDTHxHEIGHT, for example 1600x900. Used when the choice above is Custom box.",
                        div()
                            .w(px(220.))
                            .child(Input::new(&self.custom_size).disabled(!is_custom)),
                        false,
                        cx,
                    )),
            )
    }

    fn safety(&mut self, cx: &mut Context<Self>) -> Div {
        let d = &self.session.draft;
        let (strip, lossless) = (d.strip_metadata, d.lossless_only);
        v_flex().py_6().child(
            card(cx)
                .child(row(
                    "Strip metadata",
                    "Drop EXIF, colour profiles and text. Rotation is applied to the pixels first. Also accepts a colour shift when a wide-gamut profile is lost on re-encoding.",
                    Switch::new("strip")
                        .checked(strip)
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            let v = *v;
                            this.edit(cx, |d| d.strip_metadata = v)
                        })),
                    true,
                    cx,
                ))
                .child(row(
                    "Lossless only",
                    "Never change a pixel. Cannot be combined with a size, or with JPEG or GIF output.",
                    Switch::new("lossless")
                        .checked(lossless)
                        .on_change(cx.listener(|this, v: &bool, _, cx| {
                            let v = *v;
                            this.edit(cx, |d| d.lossless_only = v)
                        })),
                    false,
                    cx,
                )),
        )
    }

    fn try_it(&mut self, cx: &mut Context<Self>) -> Div {
        let problem = self.session.draft.problem();
        let muted = cx.theme().muted_foreground;
        let mut page = v_flex().py_6().gap_5();

        let mut pick_card = v_flex().gap_3().px_5().py_5();
        pick_card = pick_card.child(
            h_flex()
                .gap_3()
                .items_center()
                .child(
                    Button::new("try-pick")
                        .primary()
                        .label(if self.trying {
                            "Working..."
                        } else {
                            "Choose an image..."
                        })
                        .disabled(self.trying || problem.is_some())
                        .on_click(cx.listener(|this, _, _, cx| this.choose_image(cx))),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child("Uses the settings on screen, saved or not."),
                ),
        );
        if let Some(p) = &problem {
            pick_card = pick_card.child(
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(format!("Fix the settings first: {p}")),
            );
        }
        page = page.child(card(cx).child(pick_card));

        match &self.last {
            None => {}
            Some(Outcome { result: Err(e), .. }) => {
                page = page.child(
                    card(cx).child(
                        div()
                            .px_5()
                            .py_4()
                            .text_color(cx.theme().danger)
                            .child(format!("Failed: {e}")),
                    ),
                );
            }
            Some(Outcome {
                source,
                result: Ok(r),
            }) => {
                let kb = |n: usize| format!("{:.1} KB", n as f64 / 1024.0);
                let saved_color = if !r.changed {
                    cx.theme().warning
                } else if r.larger_than_input {
                    cx.theme().danger
                } else {
                    cx.theme().success
                };
                let saved_text = if !r.changed {
                    "unchanged".to_string()
                } else {
                    format!("{:+.1}%", -r.saved_percent())
                };
                let file = source
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let note = if !r.changed {
                    Some("Nothing smaller was found, so the file would be left as it is.")
                } else if r.larger_than_input {
                    Some("Larger than the input: the settings ask for a format or size, so that is what you get.")
                } else {
                    None
                };
                page = page
                    .child(
                        h_flex()
                            .gap_3()
                            .items_center()
                            .child(div().font_semibold().child(file))
                            .child(chip(r.format.to_uppercase(), cx.theme().primary)),
                    )
                    .child(
                        h_flex()
                            .gap_3()
                            .flex_wrap()
                            .child(stat("Before", kb(r.in_bytes), None, cx))
                            .child(stat("After", kb(r.out_bytes), None, cx))
                            .child(stat("Saved", saved_text, Some(saved_color), cx))
                            .child(stat("Quality score", format!("{:.4}", r.ssim), None, cx))
                            .child(stat(
                                "Size",
                                format!("{} x {}", r.width, r.height),
                                None,
                                cx,
                            ))
                            .child(stat("Time", format!("{} ms", r.millis), None, cx)),
                    );
                if let Some(n) = note {
                    page = page.child(div().text_sm().text_color(muted).child(n));
                }
                page = page.child(
                    h_flex().child(
                        Button::new("try-save")
                            .label("Save this result as...")
                            .on_click(cx.listener(|this, _, _, cx| this.save_result(cx))),
                    ),
                );
            }
        }
        page
    }

    fn appearance(&mut self, cx: &mut Context<Self>) -> Div {
        let mode = self.prefs.mode.clone();
        let accent_now = self.prefs.accent.clone();

        let mut modes = h_flex().gap_2();
        for (key, label) in MODES {
            let mut button = Button::new(SharedString::from(format!("mode-{key}"))).label(label);
            if mode == key {
                button = button.primary();
            }
            modes = modes.child(button.on_click(cx.listener(move |this, _, window, cx| {
                this.set_look(window, cx, |p| p.mode = key.to_string())
            })));
        }

        let mut swatches = h_flex().gap_4().items_center();
        for &(key, label, h, s, l) in &ACCENTS {
            let color = if key == "ink" {
                cx.theme().foreground
            } else {
                hsla(h, s, l, 1.0)
            };
            let selected = accent_now == key;
            let ring = if selected {
                cx.theme().foreground
            } else {
                cx.theme().border
            };
            swatches = swatches.child(
                v_flex()
                    .gap_1()
                    .items_center()
                    .child(
                        div()
                            .id(SharedString::from(format!("accent-{key}")))
                            .size_8()
                            .rounded_full()
                            .bg(color)
                            .border_2()
                            .border_color(ring)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.set_look(window, cx, |p| p.accent = key.to_string())
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(label),
                    ),
            );
        }

        v_flex().py_6().child(
            card(cx)
                .child(stacked(
                    "Theme",
                    "System follows the operating system's light or dark setting.",
                    modes,
                    true,
                    cx,
                ))
                .child(stacked(
                    "Accent colour",
                    "Used for the selected buttons, the slider and the logo.",
                    swatches,
                    false,
                    cx,
                )),
        )
    }
}

impl Render for MedIaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.session.draft.problem();
        let dirty = self.session.dirty();

        let (status_text, status_color) = match (&problem, &self.session.message) {
            (Some(p), _) => (p.clone(), Some(cx.theme().danger)),
            (None, Some((true, m))) => (m.clone(), Some(cx.theme().danger)),
            (None, Some((false, m))) => (m.clone(), Some(cx.theme().success)),
            (None, None) => (String::new(), None),
        };
        let status = h_flex()
            .gap_2()
            .items_center()
            .when_some(status_color, |d, c| {
                d.child(div().size_2().flex_none().rounded_full().bg(c))
            })
            .child(
                div()
                    .text_sm()
                    .when_some(status_color, |d, c| d.text_color(c))
                    .child(status_text),
            );

        let body = match self.page {
            Page::Compression => self.compression(cx),
            Page::Output => self.output(cx),
            Page::Safety => self.safety(cx),
            Page::TryIt => self.try_it(cx),
            Page::Appearance => self.appearance(cx),
        };

        let header = v_flex()
            .gap_1()
            .px_8()
            .pt_6()
            .pb_4()
            .child(div().text_2xl().font_bold().child(self.page.title()))
            .child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.page.blurb()),
            );

        let actions = h_flex()
            .items_center()
            .gap_3()
            .px_8()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(div().flex_1().child(status))
            .child(
                Button::new("defaults")
                    .label("Defaults")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.session.defaults();
                        this.sync_controls(window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("revert")
                    .label("Revert")
                    .disabled(!dirty)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.session.revert();
                        this.sync_controls(window, cx);
                        cx.notify();
                    })),
            )
            .child(
                Button::new("save")
                    .primary()
                    .label("Save")
                    .disabled(problem.is_some() || !dirty)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.session.save();
                        cx.notify();
                    })),
            );

        h_flex().size_full().child(self.sidebar(cx)).child(
            v_flex()
                .flex_1()
                .h_full()
                .min_w_0()
                .bg(cx.theme().muted.opacity(0.35))
                .child(header)
                .child(
                    div()
                        .id("page-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_8()
                        .pb_6()
                        .child(body),
                )
                .child(actions),
        )
    }
}

/// `med-ia-app --page output` opens on that section: compression, output,
/// safety, try or appearance.
fn start_page() -> Page {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .map_or(Page::Compression, |name| Page::from_arg(name))
}

fn main() {
    let page = start_page();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1040.), px(720.)),
                    cx,
                ))),
                window_min_size: Some(size(px(820.), px(560.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("med-ia".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let view = cx.new(|cx| MedIaApp::new(page, window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
