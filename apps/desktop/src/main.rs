//! med-ia desktop settings app. Edits the same `config.toml` the command line
//! reads, and can run the library on one file to see what the settings do.

mod state;

use std::path::PathBuf;

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::label::Label;
use gpui_kit::component::setting::{
    NumberFieldOptions, SelectIndex, SettingField, SettingGroup, SettingItem, SettingPage, Settings,
};
use gpui_kit::component::{ActiveTheme, Disableable, Root};
use gpui_kit::*;
use med_ia_config::Config;

use state::{Session, TryResult, SIZES, TYPES};

/// A finished "try it" run.
struct Outcome {
    source: PathBuf,
    result: Result<TryResult, String>,
}

struct MedIaApp {
    /// Page shown first: 0 Compression, 1 Output, 2 Try it.
    start_page: usize,
    session: Session,
    trying: bool,
    last: Option<Outcome>,
}

impl MedIaApp {
    fn new(start_page: usize) -> Self {
        MedIaApp {
            start_page,
            session: Session::open(Config::default_path()),
            trying: false,
            last: None,
        }
    }
}

fn options(pairs: &[(&'static str, &'static str)]) -> Vec<(SharedString, SharedString)> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect()
}

impl MedIaApp {
    fn pages(&self, this: &Entity<MedIaApp>) -> Vec<SettingPage> {
        let t = this.clone();
        let level = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Level",
                SettingField::number_input(
                    NumberFieldOptions {
                        min: 5.0,
                        max: 100.0,
                        step: 5.0,
                    },
                    move |cx: &App| f64::from(get.read(cx).session.draft.level),
                    move |v: f64, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.level = v.round().clamp(0.0, 255.0) as u8;
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description("5 is gentle, 100 is strong. Higher levels accept a lower quality score.")
        };
        let summary = {
            let t = t.clone();
            SettingItem::render(move |_, _, cx| {
                let text = t.read(cx).session.draft.level_summary();
                div().py_2().child(Label::new(text))
            })
        };
        let strip = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Strip metadata",
                SettingField::switch(
                    move |cx: &App| get.read(cx).session.draft.strip_metadata,
                    move |v: bool, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.strip_metadata = v;
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description("Drop EXIF, colour profiles and text. Rotation is applied to the pixels first. Also accepts a colour shift when a wide-gamut profile is lost on re-encoding.")
        };
        let lossless = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Lossless only",
                SettingField::switch(
                    move |cx: &App| get.read(cx).session.draft.lossless_only,
                    move |v: bool, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.lossless_only = v;
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description(
                "Never change a pixel. Cannot be combined with a size, or with JPEG or GIF output.",
            )
        };
        let kind = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Output format",
                SettingField::dropdown(
                    options(&TYPES),
                    move |cx: &App| get.read(cx).session.draft.target.clone().into(),
                    move |v: SharedString, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.target = v.to_string();
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description("A format other than the input's is written as a new file. Animated GIFs cannot be converted.")
        };
        let size = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Scale down to fit",
                SettingField::dropdown(
                    options(&SIZES),
                    move |cx: &App| get.read(cx).session.draft.size.clone().into(),
                    move |v: SharedString, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.size = v.to_string();
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description("Keeps the aspect ratio, never enlarges, and ignores orientation: a portrait photo is not squeezed into a landscape box.")
        };
        let custom = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Custom box",
                SettingField::input(
                    move |cx: &App| get.read(cx).session.draft.custom_size.clone().into(),
                    move |v: SharedString, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.custom_size = v.to_string();
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description(
                "WIDTHxHEIGHT, for example 1600x900. Used when the choice above is Custom box.",
            )
        };
        let background = {
            let (get, set) = (t.clone(), t.clone());
            SettingItem::new(
                "Background for JPEG",
                SettingField::input(
                    move |cx: &App| get.read(cx).session.draft.background.clone().into(),
                    move |v: SharedString, cx: &mut App| {
                        set.update(cx, |s, cx| {
                            s.session.draft.background = v.to_string();
                            s.session.message = None;
                            cx.notify();
                        })
                    },
                ),
            )
            .description("#rrggbb. JPEG has no transparency, so it is flattened onto this colour.")
        };

        let try_it = {
            let t = t.clone();
            SettingItem::render(move |_, _, cx| try_panel(&t, cx))
        };

        vec![
            SettingPage::new("Compression")
                .default_open(true)
                .group(SettingGroup::new().title("Quality").items([level, summary]))
                .group(SettingGroup::new().title("Safety").items([strip, lossless])),
            SettingPage::new("Output")
                .group(SettingGroup::new().title("Format").item(kind))
                .group(SettingGroup::new().title("Size").items([size, custom]))
                .group(SettingGroup::new().title("Transparency").item(background)),
            SettingPage::new("Try it")
                .group(SettingGroup::new().title("Run on one image").item(try_it)),
        ]
    }
}

/// The "try it" panel: pick a file, see what the current (unsaved) settings do.
fn try_panel(this: &Entity<MedIaApp>, cx: &mut App) -> impl IntoElement {
    let (trying, problem) = {
        let s = this.read(cx);
        (s.trying, s.session.draft.problem())
    };
    let pick = {
        let this = this.clone();
        Button::new("try-pick")
            .primary()
            .label(if trying {
                "Working..."
            } else {
                "Choose an image..."
            })
            .disabled(trying || problem.is_some())
            .on_click(move |_, _, cx| {
                let rx = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Choose an image".into()),
                });
                let config = this.read(cx).session.draft.to_config();
                this.update(cx, |_, cx| {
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
                });
            })
    };

    let mut column = div().flex().flex_col().gap_3().child(pick);
    if let Some(p) = &problem {
        column = column.child(
            Label::new(format!("Fix the settings first: {p}")).text_color(cx.theme().danger),
        );
    }
    match &this.read(cx).last {
        None => {
            column = column.child(Label::new(
                "Nothing run yet. The settings used are the ones on screen, saved or not.",
            ))
        }
        Some(Outcome { result: Err(e), .. }) => {
            column = column.child(Label::new(format!("Failed: {e}")).text_color(cx.theme().danger));
        }
        Some(Outcome {
            source,
            result: Ok(r),
        }) => {
            column = column.child(Label::new(r.describe()));
            let (data, out_path) = (r.data.clone(), state::suggested_output(source, &r.format));
            let dir = out_path.parent().map(PathBuf::from).unwrap_or_default();
            let name = out_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let this = this.clone();
            column = column.child(
                Button::new("try-save")
                    .label("Save this result as...")
                    .on_click(move |_, _, cx| {
                        let rx = cx.prompt_for_new_path(&dir, Some(&name));
                        let data = data.clone();
                        this.update(cx, |_, cx| {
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
                        });
                    }),
            );
        }
    }
    column
}

impl Render for MedIaApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        let problem = self.session.draft.problem();
        let dirty = self.session.dirty();

        let status = match (&problem, &self.session.message) {
            (Some(p), _) => Label::new(p.clone()).text_color(cx.theme().danger),
            (None, Some((true, m))) => Label::new(m.clone()).text_color(cx.theme().danger),
            (None, Some((false, m))) => Label::new(m.clone()),
            (None, None) if dirty => Label::new("Unsaved changes"),
            (None, None) => Label::new(match &self.session.config_path {
                Some(p) => format!("Settings file: {}", p.display()),
                None => "No settings file location".to_string(),
            }),
        };

        let bar = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .child(div().flex_1().child(status))
            .child({
                let t = this.clone();
                Button::new("defaults")
                    .label("Defaults")
                    .on_click(move |_, _, cx| {
                        t.update(cx, |s, cx| {
                            s.session.defaults();
                            cx.notify();
                        })
                    })
            })
            .child({
                let t = this.clone();
                Button::new("revert")
                    .label("Revert")
                    .disabled(!dirty)
                    .on_click(move |_, _, cx| {
                        t.update(cx, |s, cx| {
                            s.session.revert();
                            cx.notify();
                        })
                    })
            })
            .child({
                let t = this.clone();
                Button::new("save")
                    .primary()
                    .label("Save")
                    .disabled(problem.is_some() || !dirty)
                    .on_click(move |_, _, cx| {
                        t.update(cx, |s, cx| {
                            s.session.save();
                            cx.notify();
                        })
                    })
            });

        div().size_full().flex().flex_col().child(bar).child(
            div().flex_1().min_h_0().child(
                Settings::new("med-ia-settings")
                    .pages(self.pages(&this))
                    .default_selected_index(SelectIndex {
                        page_ix: self.start_page,
                        group_ix: None,
                    }),
            ),
        )
    }
}

/// `med-ia-app --page output` opens on that page: compression, output or try.
fn start_page() -> usize {
    let args: Vec<String> = std::env::args().collect();
    match args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
    {
        Some("output") => 1,
        Some("try") => 2,
        _ => 0,
    }
}

fn main() {
    let start_page = start_page();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(980.), px(680.)),
                    cx,
                ))),
                titlebar: Some(TitlebarOptions {
                    title: Some("med-ia".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, move |window, cx| {
                let view = cx.new(|_| MedIaApp::new(start_page));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
