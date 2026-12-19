//! med-ia desktop settings app. Edits the same `config.toml` the command line
//! reads, and can run the library on one file to see what the settings do.
//!
//! Layout: a fixed sidebar to pick a section, the section's form on the right,
//! and a bar with Defaults, Revert and Save along the bottom.

mod state;

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarFooter, SidebarHeader, SidebarMenu, SidebarMenuItem,
};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    h_flex, v_flex, ActiveTheme, Disableable, Icon, IconName, Root, StyledExt,
};
use gpui_kit::*;
use med_ia_config::Config;

use state::{Session, TryResult, SIZES, TYPES};

/// The sections in the sidebar.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Compression,
    Output,
    Safety,
    TryIt,
}

impl Page {
    const ALL: [Page; 4] = [Page::Compression, Page::Output, Page::Safety, Page::TryIt];

    fn title(self) -> &'static str {
        match self {
            Page::Compression => "Compression",
            Page::Output => "Output",
            Page::Safety => "Safety",
            Page::TryIt => "Try it",
        }
    }

    fn blurb(self) -> &'static str {
        match self {
            Page::Compression => "How hard the images are squeezed.",
            Page::Output => "Which format and size the results come out in.",
            Page::Safety => "What is kept, and what is never allowed to change.",
            Page::TryIt => "Run the settings on one image to see what they do.",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Page::Compression => IconName::Settings2,
            Page::Output => IconName::Frame,
            Page::Safety => IconName::EyeOff,
            Page::TryIt => IconName::Play,
        }
    }

    fn from_arg(name: &str) -> Page {
        match name {
            "output" => Page::Output,
            "safety" => Page::Safety,
            "try" => Page::TryIt,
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
    level_slider: Entity<SliderState>,
    custom_size: Entity<InputState>,
    background: Entity<InputState>,
    trying: bool,
    last: Option<Outcome>,
    _subscriptions: Vec<Subscription>,
}

impl MedIaApp {
    fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = Session::open(Config::default_path());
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
                .text_color(cx.theme().muted_foreground)
                .child(hint.to_string()),
        )
}

/// A form row with a short control on the right (a switch or a small input).
fn row(title: &str, hint: &str, control: impl IntoElement, cx: &App) -> Div {
    h_flex()
        .items_center()
        .justify_between()
        .gap_8()
        .py_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(label_block(title, hint, cx))
        .child(div().flex_none().child(control))
}

/// A form row whose control is wide (a slider, a set of choices): the control
/// goes under the text instead of beside it.
fn stacked(title: &str, hint: &str, control: impl IntoElement, cx: &App) -> Div {
    v_flex()
        .gap_3()
        .py_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(label_block(title, hint, cx))
        .child(control)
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
        let footer = v_flex()
            .gap_1()
            .p_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(Icon::new(if dirty {
                        IconName::TriangleAlert
                    } else {
                        IconName::CircleCheck
                    }))
                    .child(Label::new(if dirty {
                        "Unsaved changes"
                    } else {
                        "All changes saved"
                    })),
            )
            .child(
                Label::new(match &self.session.config_path {
                    Some(p) => p.display().to_string(),
                    None => "No settings file location".into(),
                })
                .text_color(cx.theme().muted_foreground)
                .text_xs(),
            );

        Sidebar::<SidebarMenu>::new("sidebar")
            .collapsible(false)
            .w(px(250.))
            .header(
                SidebarHeader::new().child(
                    v_flex()
                        .gap_1()
                        .child(div().text_lg().font_semibold().child("med-ia"))
                        .child(
                            Label::new(format!(
                                "Image compression  v{}",
                                env!("CARGO_PKG_VERSION")
                            ))
                            .text_color(cx.theme().muted_foreground)
                            .text_xs(),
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
        let summary = d.level_summary();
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
        let control = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_4()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Slider::new(&self.level_slider)),
                    )
                    .child(
                        div()
                            .w(px(40.))
                            .text_xl()
                            .font_semibold()
                            .child(level.to_string()),
                    ),
            )
            .child(preset_row);
        v_flex()
            .child(stacked(
                "Level",
                "5 is gentle, 100 is strong. Higher levels accept a lower quality score.",
                control,
                cx,
            ))
            .child(
                div()
                    .py_4()
                    .w_full()
                    .text_color(cx.theme().muted_foreground)
                    .child(summary),
            )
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
            .child(stacked(
                "Output format",
                "A format other than the input's is written as a new file. Animated GIFs cannot be converted.",
                format,
                cx,
            ))
            .child(stacked(
                "Scale down to fit",
                "Keeps the aspect ratio, never enlarges, and ignores orientation: a portrait photo is not squeezed into a landscape box.",
                scale,
                cx,
            ))
            .child(row(
                "Custom box",
                "WIDTHxHEIGHT, for example 1600x900. Used when the choice above is Custom box.",
                div().w(px(220.)).child(Input::new(&self.custom_size).disabled(!is_custom)),
                cx,
            ))
            .child(row(
                "Background for JPEG",
                "#rrggbb. JPEG has no transparency, so it is flattened onto this colour.",
                div().w(px(220.)).child(Input::new(&self.background)),
                cx,
            ))
    }

    fn safety(&mut self, cx: &mut Context<Self>) -> Div {
        let d = &self.session.draft;
        let (strip, lossless) = (d.strip_metadata, d.lossless_only);
        v_flex()
            .child(row(
                "Strip metadata",
                "Drop EXIF, colour profiles and text. Rotation is applied to the pixels first. Also accepts a colour shift when a wide-gamut profile is lost on re-encoding.",
                Switch::new("strip")
                    .checked(strip)
                    .on_change(cx.listener(|this, v: &bool, _, cx| {
                        let v = *v;
                        this.edit(cx, |d| d.strip_metadata = v)
                    })),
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
                cx,
            ))
    }

    fn try_it(&mut self, cx: &mut Context<Self>) -> Div {
        let problem = self.session.draft.problem();
        let mut column = v_flex().gap_4().py_4().items_start();
        column = column.child(
            Button::new("try-pick")
                .primary()
                .label(if self.trying {
                    "Working..."
                } else {
                    "Choose an image..."
                })
                .disabled(self.trying || problem.is_some())
                .on_click(cx.listener(|this, _, _, cx| this.choose_image(cx))),
        );
        if let Some(p) = &problem {
            column = column.child(
                Label::new(format!("Fix the settings first: {p}")).text_color(cx.theme().danger),
            );
        }
        match &self.last {
            None => {
                column = column.child(
                    Label::new(
                        "Nothing run yet. The settings used are the ones on screen, saved or not.",
                    )
                    .text_color(cx.theme().muted_foreground),
                );
            }
            Some(Outcome { result: Err(e), .. }) => {
                column =
                    column.child(Label::new(format!("Failed: {e}")).text_color(cx.theme().danger));
            }
            Some(Outcome { result: Ok(r), .. }) => {
                column = column.child(Label::new(r.describe())).child(
                    Button::new("try-save")
                        .label("Save this result as...")
                        .on_click(cx.listener(|this, _, _, cx| this.save_result(cx))),
                );
            }
        }
        column
    }
}

impl Render for MedIaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let problem = self.session.draft.problem();
        let dirty = self.session.dirty();

        let status = match (&problem, &self.session.message) {
            (Some(p), _) => Label::new(p.clone()).text_color(cx.theme().danger),
            (None, Some((true, m))) => Label::new(m.clone()).text_color(cx.theme().danger),
            (None, Some((false, m))) => Label::new(m.clone()),
            (None, None) => Label::new(""),
        };

        let body = match self.page {
            Page::Compression => self.compression(cx),
            Page::Output => self.output(cx),
            Page::Safety => self.safety(cx),
            Page::TryIt => self.try_it(cx),
        };

        let header = v_flex()
            .gap_1()
            .px_8()
            .pt_6()
            .pb_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(div().text_2xl().font_semibold().child(self.page.title()))
            .child(Label::new(self.page.blurb()).text_color(cx.theme().muted_foreground));

        let actions = h_flex()
            .items_center()
            .gap_3()
            .px_8()
            .py_3()
            .border_t_1()
            .border_color(cx.theme().border)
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
                .child(header)
                .child(
                    div()
                        .id("page-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .px_8()
                        .child(body),
                )
                .child(actions),
        )
    }
}

/// `med-ia-app --page output` opens on that section: compression, output,
/// safety or try.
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
                    size(px(1040.), px(700.)),
                    cx,
                ))),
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
