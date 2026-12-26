//! Start-up and application state.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

#[cfg(feature = "dev")]
use std::io::Write;
#[cfg(feature = "dev")]
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use eframe::egui;
use egui::{CursorIcon, Rect, Stroke, SurrenderFocusOn, Ui, UiBuilder, vec2};
use vert_core::engine::Settings as EngineSettings;
use vert_core::engine::{Engine, EngineError, Route, Translation};
use vert_core::lang::Lang;
use vert_core::settings::Settings as UserSettings;
use vert_core::sound::{self, Output, Stop};

use crate::history::{self, History};
use crate::i18n::{self, Strings};
use crate::widgets::{
    self, Icon, IconButton, Picker, PrimaryButton, RoundButton, TextButton, Voice,
};
use crate::{frame, mark, paint, theme};

/// Options for opening the main window.
#[derive(Debug, Clone)]
pub struct LaunchOptions {
    /// Initial window size in points.
    pub inner_size: [f32; 2],
    /// Smallest window size in points.
    pub min_inner_size: [f32; 2],
    /// Colour variant; [`theme::Theme::System`] leaves it to the setting and,
    /// after it, to the desktop.
    pub theme: theme::Theme,
    /// Hooks for the development scripts (measurements and screenshots).
    #[cfg(feature = "dev")]
    pub dev: DevHooks,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        let options = Self {
            inner_size: [860.0, 600.0],
            min_inner_size: [520.0, 400.0],
            theme: theme::Theme::System,
            #[cfg(feature = "dev")]
            dev: DevHooks::default(),
        };
        // What the development scripts ask for wins over the defaults.
        #[cfg(feature = "dev")]
        let options = options.tuned();
        options
    }
}

impl LaunchOptions {
    /// Reads the development hooks and lets them set the size and the colour
    /// variant of the window.
    #[cfg(feature = "dev")]
    fn tuned(mut self) -> Self {
        self.dev = DevHooks::from_env();
        self.inner_size = self.dev.size.unwrap_or(self.inner_size);
        self.theme = self.dev.theme.unwrap_or(self.theme);
        self
    }
}

/// Hooks used by the development scripts to measure and photograph the window.
///
/// They exist only in builds with the `dev` feature and are controlled by
/// environment variables, so the application that reaches the user has no
/// timers and no extra threads.
#[cfg(feature = "dev")]
#[derive(Debug, Clone, Default)]
pub struct DevHooks {
    /// Close the window after this delay (`VERT_GUI_EXIT_AFTER_MS`).
    pub exit_after: Option<Duration>,
    /// Save a screenshot of the window to this file (`VERT_GUI_SCREENSHOT`).
    pub screenshot: Option<PathBuf>,
    /// When to take that screenshot (`VERT_GUI_SCREENSHOT_AT_MS`).
    pub screenshot_after: Option<Duration>,
    /// Append `seconds rss_bytes cpu_ms frames` lines to this file once a
    /// second (`VERT_GUI_REPORT`).
    pub report: Option<PathBuf>,
    /// Text put into the input at start, translated at once (`VERT_GUI_INPUT`).
    pub input: Option<String>,
    /// Pronounce the translation once it arrives (`VERT_GUI_SPEAK`).
    pub speak: bool,
    /// A window to open, or a picker to hold open, by name (`VERT_GUI_OPEN`).
    pub open: Option<String>,
    /// Show the speaker of the answer as if the sound were playing
    /// (`VERT_GUI_FAKE_SPEAK`).
    pub fake_speak: bool,
    /// A colour variant instead of the setting (`VERT_GUI_THEME`).
    pub theme: Option<theme::Theme>,
    /// A window size instead of the default, as `WxH` (`VERT_GUI_SIZE`).
    pub size: Option<[f32; 2]>,
    /// Save the icon of the window to this file (`VERT_GUI_ICON`).
    pub icon: Option<PathBuf>,
    /// The side of that icon in pixels (`VERT_GUI_ICON_SIZE`): the mark is
    /// drawn at any size, for the icon files a desktop keeps.
    pub icon_size: u32,
    /// How far the change of page has got, from 0 to 1 (`VERT_GUI_SLIDE`),
    /// to photograph it under way.
    pub slide: Option<f32>,
}

#[cfg(feature = "dev")]
impl DevHooks {
    /// Reads the hooks from the environment.
    pub fn from_env() -> Self {
        let number = |name: &str| {
            std::env::var(name)
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
        };
        let size = std::env::var("VERT_GUI_SIZE").ok().and_then(|size| {
            let (width, height) = size.split_once(['x', '×'])?;
            Some([width.trim().parse().ok()?, height.trim().parse().ok()?])
        });
        Self {
            exit_after: number("VERT_GUI_EXIT_AFTER_MS").map(Duration::from_millis),
            screenshot: std::env::var_os("VERT_GUI_SCREENSHOT").map(PathBuf::from),
            screenshot_after: number("VERT_GUI_SCREENSHOT_AT_MS").map(Duration::from_millis),
            report: std::env::var_os("VERT_GUI_REPORT").map(PathBuf::from),
            input: std::env::var("VERT_GUI_INPUT").ok(),
            speak: std::env::var_os("VERT_GUI_SPEAK").is_some(),
            open: std::env::var("VERT_GUI_OPEN").ok(),
            fake_speak: std::env::var_os("VERT_GUI_FAKE_SPEAK").is_some(),
            theme: std::env::var("VERT_GUI_THEME")
                .ok()
                .and_then(|v| theme::Theme::parse(&v)),
            size,
            icon: std::env::var_os("VERT_GUI_ICON").map(PathBuf::from),
            icon_size: number("VERT_GUI_ICON_SIZE")
                .unwrap_or(u64::from(mark::ICON_SIZE))
                .clamp(16, 1024) as u32,
            slide: std::env::var("VERT_GUI_SLIDE")
                .ok()
                .and_then(|value| value.trim().parse().ok()),
        }
    }

    /// Whether the watcher thread is needed at all.
    fn is_active(&self) -> bool {
        self.exit_after.is_some() || self.screenshot.is_some() || self.report.is_some()
    }
}

/// Opens the desktop application. Returns when the window is closed.
pub fn launch(options: LaunchOptions) -> eframe::Result<()> {
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Vert")
            .with_app_id("vert")
            .with_inner_size(options.inner_size)
            .with_min_inner_size(options.min_inner_size)
            // The window is drawn entirely by the application.
            .with_decorations(false)
            .with_transparent(true)
            // The icon of the taskbar is made in the background and set once
            // it is ready (see [`Reply::Icon`]), so that the window opens
            // without waiting for it.
            .with_icon(egui::IconData::default()),
        // OpenGL: lighter than the Vulkan stack, it starts faster and works
        // everywhere, including on machines without a GPU.
        renderer: eframe::Renderer::Glow,
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native(
        "Vert",
        native,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            // The field keeps the keyboard when a button of the window is
            // clicked: one types, translates, copies or listens, and types on.
            // It gives the keyboard up when its page leaves.
            cc.egui_ctx.options_mut(|options| {
                options.input_options.surrender_focus_on = SurrenderFocusOn::Never;
            });
            Ok(Box::new(VertApp::new(cc, &options)))
        }),
    )
}

/// Adds the bundled fonts: Inter for the interface and DejaVu Sans as the
/// fallback that is certain to have every sign.
///
/// No other fonts are installed, so this is the whole set the window knows:
/// a character that none of them has is drawn as an empty box.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    };
    add("inter", include_bytes!("../assets/Inter-Regular.ttf"));
    add(
        "inter-semibold",
        include_bytes!("../assets/Inter-SemiBold.ttf"),
    );
    add("dejavu", include_bytes!("../assets/DejaVuSans.ttf"));

    fonts.families.insert(
        egui::FontFamily::Proportional,
        vec!["inter".to_owned(), "dejavu".to_owned()],
    );
    fonts
        .families
        .insert(egui::FontFamily::Monospace, vec!["dejavu".to_owned()]);
    fonts.families.insert(
        egui::FontFamily::Name(theme::SEMIBOLD.into()),
        vec![
            "inter-semibold".to_owned(),
            "inter".to_owned(),
            "dejavu".to_owned(),
        ],
    );
    ctx.set_fonts(fonts);
}

/// What a worker thread sends back to the window.
enum Reply {
    /// A translation or a dictionary lookup, asked for explicitly or because
    /// the text changed.
    Translated {
        result: Box<Result<Translation, EngineError>>,
        explicit: bool,
        elapsed: Duration,
    },
    /// The icon of the window has been made.
    Icon(Arc<egui::IconData>),
    /// The voice is ready and the sound is starting (`job`).
    Sounding { job: u64 },
    /// What became of a pronunciation.
    Heard { job: u64, result: Pronounced },
}

/// What became of a pronunciation.
enum Pronounced {
    /// The sound was heard, through this way.
    Played(Output),
    /// It was stopped before the end.
    Stopped,
    /// Nothing could play it. The sound is in the file, when it could be saved.
    Failed {
        failure: sound::Failure,
        saved: Option<PathBuf>,
    },
    /// There was no sound to play: the voice itself failed.
    Unsayable(String),
}

/// Which text a pronunciation reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Source,
    Target,
}

/// A page of the window: what fills the area below the title bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    /// The text, its translation and the dictionary.
    Translate,
    /// The last translations.
    History,
    /// The settings.
    Settings,
}

/// How long one page takes to give way to another, in seconds.
const SLIDE: f64 = 0.34;
/// The width of the control of a setting, on the right of its row.
const SETTING_WIDTH: f32 = 216.0;
/// The height of a row of a setting or of a pack.
const SETTING_ROW: f32 = 46.0;
/// The height of one translation in the history.
const HISTORY_ROW: f32 = 60.0;
/// The width of the notice at the bottom of the window.
const NOTICE_WIDTH: f32 = 480.0;

/// A pronunciation in progress.
struct Speaking {
    /// Identifies the job, so that the answer of a replaced one is ignored.
    job: u64,
    /// Which text is being read.
    side: Side,
    /// The sound has not started yet: the voice is loading or being made.
    preparing: bool,
    /// Stops the sound.
    stop: Stop,
}

/// What the window must tell the user before anything else.
#[derive(Debug, Clone)]
enum Notice {
    /// The sound could not be played: what was tried, and where it is instead.
    Sound {
        attempts: Vec<(&'static str, String)>,
        path: Option<PathBuf>,
    },
    /// Any other message.
    Message(String),
}

/// The main application.
pub struct VertApp {
    /// The development hooks; see [`DevHooks`].
    #[cfg(feature = "dev")]
    dev: DevHooks,
    /// Set by the watcher thread when the window should close.
    #[cfg(feature = "dev")]
    exit_now: Arc<AtomicBool>,
    /// Set by the watcher thread when a screenshot should be taken.
    #[cfg(feature = "dev")]
    screenshot_due: Arc<AtomicBool>,
    /// Frames drawn so far; read by the watcher thread.
    #[cfg(feature = "dev")]
    frames: Arc<AtomicU64>,

    /// The engine, or why it could not be built.
    engine: Result<Arc<Engine>, String>,
    settings: UserSettings,
    strings: &'static Strings,
    /// The languages an installed voice speaks.
    voice_languages: Vec<String>,

    /// The text being translated.
    input: String,
    /// Source language; `None` means "detect".
    from: Option<Lang>,
    to: Lang,
    /// The last answer, kept while the next one is made.
    answer: Option<Translation>,
    error: Option<String>,
    notice: Option<Notice>,
    busy: bool,
    /// The pronunciation in progress, if any.
    speaking: Option<Speaking>,
    /// A pronunciation asked for while another one is still ending.
    pending_speak: Option<(Side, Option<Lang>, String)>,
    /// The id of the next pronunciation.
    next_job: u64,
    /// How the last sound reached the speakers, for the tooltip of a speaker.
    heard_through: Option<Output>,
    /// The development hook already pronounced the answer.
    #[cfg(feature = "dev")]
    spoken: bool,
    elapsed: Option<Duration>,
    /// When the output was copied, for the short confirmation.
    copied_at: Option<Instant>,
    /// How far the swap icon has been turned, in radians.
    swap_turn: f32,
    /// The field gets the focus on the next frame it is drawn: when the
    /// window opens, and when the translation page comes back.
    focus_field: bool,
    /// The field, to take the focus from it when its page leaves.
    field: Option<egui::Id>,
    /// The moment of the input whose keys were last read. A frame may run
    /// its pass more than once, on the same input, and a key must act once.
    keys_read_at: Option<f64>,
    /// When the answer on show arrived; it fades in.
    answer_at: Option<Instant>,
    replies: mpsc::Receiver<Reply>,
    replies_tx: mpsc::Sender<Reply>,

    history: History,

    /// The page on show, the one it took the place of, and when: for a moment
    /// after that, both are drawn, each on its way.
    page: Page,
    page_from: Page,
    page_at: f64,
    /// The notice that is being closed, drawn while it sinks away.
    fading: Option<Notice>,
    /// Whether the notice shows what there is to know about the trouble.
    notice_details: bool,
}

/// Height of the footer row of the card.
const ROW: f32 = 30.0;
/// The width the two buttons of a footer take, which its note may not use.
const BUTTONS: f32 = 72.0;

impl VertApp {
    fn new(cc: &eframe::CreationContext<'_>, options: &LaunchOptions) -> Self {
        let settings = UserSettings::load();
        let strings = i18n::strings(&settings.ui_lang);
        // A named variant wins, as the development scripts need it; otherwise
        // the setting decides, and the desktop after it.
        apply_theme(
            &cc.egui_ctx,
            match options.theme {
                theme::Theme::Dark => Some("dark"),
                theme::Theme::Light => Some("light"),
                theme::Theme::System => settings.theme.as_deref(),
            },
        );
        let engine = build_engine(&settings);
        let to = default_target(&engine);
        let voice_languages = engine
            .as_ref()
            .map(|engine| engine.voice_languages())
            .unwrap_or_default();
        let (replies_tx, replies) = mpsc::channel();
        let app = Self {
            #[cfg(feature = "dev")]
            dev: options.dev.clone(),
            #[cfg(feature = "dev")]
            exit_now: Arc::default(),
            #[cfg(feature = "dev")]
            screenshot_due: Arc::default(),
            #[cfg(feature = "dev")]
            frames: Arc::default(),
            engine,
            settings,
            strings,
            voice_languages,
            input: String::new(),
            from: None,
            to,
            answer: None,
            error: None,
            notice: None,
            busy: false,
            speaking: None,
            pending_speak: None,
            next_job: 0,
            heard_through: None,
            #[cfg(feature = "dev")]
            spoken: false,
            elapsed: None,
            copied_at: None,
            swap_turn: 0.0,
            focus_field: true,
            field: None,
            keys_read_at: None,
            answer_at: None,
            replies,
            replies_tx,
            history: History::load(),
            page: Page::Translate,
            page_from: Page::Translate,
            page_at: 0.0,
            fading: None,
            notice_details: false,
        };
        // The development hooks put the window into a state to measure or to
        // photograph.
        #[cfg(feature = "dev")]
        let app = app.follow_hooks(&cc.egui_ctx);
        app.make_icon(&cc.egui_ctx);
        app
    }

    /// Has the icon of the window made on its own thread; it is set on the
    /// window once it arrives.
    fn make_icon(&self, ctx: &egui::Context) {
        let tx = self.replies_tx.clone();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("vert-icon".into())
            .spawn(move || {
                let _ = tx.send(Reply::Icon(Arc::new(mark::icon())));
                ctx.request_repaint();
            })
            .ok();
    }

    /// Puts the window into the state the development hooks ask for, and
    /// starts their watcher.
    #[cfg(feature = "dev")]
    fn follow_hooks(mut self, ctx: &egui::Context) -> Self {
        if let Some(text) = self.dev.input.clone() {
            self.input = text;
            self.focus_field = false;
            self.translate_now(ctx, true);
        }
        // A page or a notice asked for is shown as it is when it has settled.
        self.page = match self.dev.open.as_deref() {
            Some("settings") => Page::Settings,
            Some("history") => Page::History,
            _ => Page::Translate,
        };
        self.page_from = self.page;
        self.page_at = -SLIDE;
        // A page photographed in the middle of its change comes in over the
        // translation page.
        if self.dev.slide.is_some() {
            self.page_from = Page::Translate;
            self.page = match self.dev.open.as_deref() {
                Some("history") => Page::History,
                _ => Page::Settings,
            };
            self.focus_field = false;
        }
        if let Some(path) = self.dev.icon.clone() {
            let icon = mark::icon_sized(self.dev.icon_size);
            let side = usize::try_from(icon.width).expect("the icon is small");
            let pixels = icon
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|pixel| {
                    egui::Color32::from_rgba_unmultiplied(pixel[0], pixel[1], pixel[2], pixel[3])
                })
                .collect();
            let image = egui::ColorImage::new([side, side], pixels);
            if let Err(error) = save_png(&path, &image) {
                eprintln!("vert: cannot save the icon: {error}");
            }
        }
        match self.dev.open.as_deref() {
            Some("notice") => {
                self.notice = Some(Notice::Sound {
                    attempts: vec![
                        (
                            "ALSA",
                            "device `default`: No such file or directory (-2)".into(),
                        ),
                        ("PulseAudio", "Connection refused (6)".into()),
                        (
                            "audio program",
                            "none of pw-play, paplay, aplay, ffplay, mpv is installed".into(),
                        ),
                    ],
                    path: Some(PathBuf::from("/home/anna/vert-data/speech.wav")),
                });
                self.notice_details = true;
            }
            Some("notice-compact") => {
                self.notice = Some(Notice::Sound {
                    attempts: Vec::new(),
                    path: None,
                })
            }
            Some("message") => {
                self.notice = Some(Notice::Message(
                    "The language of the text is unclear; choose the source language".into(),
                ))
            }
            _ => {}
        }
        if self.dev.fake_speak {
            self.speaking = Some(Speaking {
                job: 0,
                side: Side::Target,
                preparing: false,
                stop: Stop::default(),
            });
            self.heard_through = Some(Output::Alsa);
        }
        if self.dev.is_active() {
            let watcher = Watcher {
                hooks: self.dev.clone(),
                exit_now: Arc::clone(&self.exit_now),
                screenshot_due: Arc::clone(&self.screenshot_due),
                frames: Arc::clone(&self.frames),
                ctx: ctx.clone(),
            };
            std::thread::Builder::new()
                .name("vert-gui-watch".into())
                .spawn(move || watcher.run())
                .expect("spawn the watcher thread");
        }
        self
    }

    /// The hook that pronounces the first answer once (`VERT_GUI_SPEAK`).
    #[cfg(feature = "dev")]
    fn hook_speaks(&mut self, ctx: &egui::Context, answer: &Translation) {
        if self.dev.speak && !self.spoken && !answer.output.is_empty() {
            self.spoken = true;
            self.start_speaking(
                ctx,
                Side::Target,
                Some(answer.to.clone()),
                answer.output.clone(),
            );
        }
    }

    /// Whether a development script holds the picker `name` open.
    fn picker_held(&self, name: &str) -> bool {
        #[cfg(feature = "dev")]
        return self.dev.open.as_deref() == Some(name);
        #[cfg(not(feature = "dev"))]
        {
            let _ = name;
            false
        }
    }

    /// The languages the installed packs cover.
    fn languages(&self) -> Vec<String> {
        self.engine
            .as_ref()
            .map(|engine| engine.languages())
            .unwrap_or_default()
    }

    fn language_name(&self, code: &str) -> String {
        i18n::language_name(code, self.strings)
    }

    /// Whether the answer on show belongs to the text on show.
    fn answer_is_current(&self) -> bool {
        self.answer
            .as_ref()
            .is_some_and(|answer| answer.input == self.input.trim())
    }

    /// Whether the answer has a dictionary to show.
    fn has_dictionary(&self) -> bool {
        self.answer.as_ref().is_some_and(|answer| {
            !answer.dictionary.entries.is_empty()
                || !answer.dictionary.reverse.is_empty()
                || !answer.dictionary.suggestions.is_empty()
        })
    }

    /// Clears the answer when the input becomes empty.
    ///
    /// Translation is explicit: the button above the swap control or
    /// `Ctrl+Enter`. Nothing is sent while the user is still typing.
    fn input_changed(&mut self) {
        if self.input.trim().is_empty() {
            self.answer = None;
            self.error = None;
            self.busy = false;
        }
    }

    fn clear(&mut self) {
        self.input.clear();
        self.answer = None;
        self.error = None;
    }

    /// Asks the engine to translate the input, on a worker thread.
    fn translate_now(&mut self, ctx: &egui::Context, explicit: bool) {
        let Ok(engine) = &self.engine else {
            return;
        };
        let text = self.input.trim().to_owned();
        if text.is_empty() {
            return;
        }
        // With "detect" as the source, text in the target language is meant
        // for the other language: the direction turns around by itself.
        if self.from.is_none()
            && let Some(other) = engine.turn_round(&text, &self.to)
        {
            self.to = other;
        }
        let engine = Arc::clone(engine);
        let from = self.from.clone();
        let to = self.to.clone();
        let tx = self.replies_tx.clone();
        let ctx = ctx.clone();
        self.busy = true;
        std::thread::Builder::new()
            .name("vert-translate".into())
            .spawn(move || {
                let started = Instant::now();
                let result = engine.translate(&text, from.as_ref(), &to);
                let _ = tx.send(Reply::Translated {
                    result: Box::new(result),
                    explicit,
                    elapsed: started.elapsed(),
                });
                ctx.request_repaint();
            })
            .ok();
    }

    /// Reads `text` of `side` aloud. Without `language`, the language of the
    /// text is detected.
    fn start_speaking(
        &mut self,
        ctx: &egui::Context,
        side: Side,
        language: Option<Lang>,
        text: String,
    ) {
        let Ok(engine) = &self.engine else {
            return;
        };
        if text.trim().is_empty() {
            return;
        }
        if let Some(current) = &self.speaking {
            // The sound being played has to finish stopping first: a device
            // may not open twice. The request waits for it.
            current.stop.stop();
            self.pending_speak = Some((side, language, text));
            return;
        }
        let engine = Arc::clone(engine);
        let tx = self.replies_tx.clone();
        let ctx = ctx.clone();
        let unclear = self.strings.undetectable.to_owned();
        let stop = Stop::default();
        let job = self.next_job;
        self.next_job += 1;
        self.speaking = Some(Speaking {
            job,
            side,
            preparing: true,
            stop: stop.clone(),
        });
        let spawned = std::thread::Builder::new()
            .name("vert-speak".into())
            .spawn(move || {
                let language = match language.or_else(|| engine.detect_language(&text)) {
                    Some(language) => language,
                    None => {
                        let _ = tx.send(Reply::Heard {
                            job,
                            result: Pronounced::Unsayable(unclear),
                        });
                        return;
                    }
                };
                let audio = match engine.speak(language.code(), &text) {
                    Ok(audio) => audio,
                    Err(error) => {
                        let _ = tx.send(Reply::Heard {
                            job,
                            result: Pronounced::Unsayable(error.to_string()),
                        });
                        return;
                    }
                };
                let _ = tx.send(Reply::Sounding { job });
                ctx.request_repaint();
                let result = match sound::play(&audio, &stop) {
                    Ok(sound::Played::Heard(output)) => Pronounced::Played(output),
                    Ok(sound::Played::Stopped) => Pronounced::Stopped,
                    Err(failure) => {
                        // Nothing could play it: keep the sound where the user
                        // can find it with any audio program.
                        let path = vert_core::packs::InstalledPacks::data_dir().join("speech.wav");
                        let saved = sound::save(&path, &audio)
                            .ok()
                            .map(|()| std::fs::canonicalize(&path).unwrap_or(path.clone()));
                        Pronounced::Failed { failure, saved }
                    }
                };
                let _ = tx.send(Reply::Heard { job, result });
                ctx.request_repaint();
            })
            .is_ok();
        if !spawned {
            self.speaking = None;
        }
    }

    /// The state of the speaker button of `side`.
    fn voice_state(&self, side: Side, text: &str, language: Option<&Lang>) -> Voice {
        if let Some(current) = &self.speaking
            && current.side == side
        {
            return if current.preparing {
                Voice::Preparing
            } else {
                Voice::Speaking
            };
        }
        let Some(language) = language else {
            return if text.trim().is_empty() {
                Voice::Muted
            } else {
                Voice::Idle
            };
        };
        if !self
            .voice_languages
            .iter()
            .any(|spoken| spoken == language.code())
        {
            return Voice::Muted;
        }
        Voice::Idle
    }

    /// The speaker button of `side`; `true` on the frame it is clicked.
    fn speaker_button(
        &self,
        ui: &mut egui::Ui,
        side: Side,
        text: &str,
        language: Option<&Lang>,
    ) -> bool {
        let state = self.voice_state(side, text, language);
        let mut tip = match state {
            Voice::Speaking => self.strings.stop,
            Voice::Preparing => self.strings.preparing_voice,
            Voice::Muted if text.trim().is_empty() => self.strings.nothing_to_say,
            Voice::Muted => self.strings.no_voice,
            Voice::Idle => self.strings.speak,
        }
        .to_owned();
        if let Some(output) = self.heard_through {
            tip.push('\n');
            tip.push_str(&format!(
                "{} {}",
                self.strings.played_through,
                output.name()
            ));
        }
        ui.add(IconButton::speaker(state))
            .on_hover_text(tip)
            .clicked()
    }

    /// The button that copies the translation; `true` on the frame it is
    /// clicked.
    fn copy_button(&mut self, ui: &mut egui::Ui) -> bool {
        let copied = self
            .copied_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(1200));
        ui.add(IconButton::new(if copied { Icon::Check } else { Icon::Copy }).checked(copied))
            .on_hover_text(if copied {
                self.strings.copied
            } else {
                self.strings.copy
            })
            .clicked()
    }

    /// The button that empties the field; `true` on the frame it is clicked.
    fn clear_button(&mut self, ui: &mut egui::Ui) -> bool {
        ui.add(IconButton::new(Icon::Close))
            .on_hover_text(self.strings.clear)
            .clicked()
    }

    /// Swaps the languages, and the texts with them when there is a translation.
    fn swap(&mut self, ctx: &egui::Context) {
        let detected = self
            .answer
            .as_ref()
            .filter(|_| self.answer_is_current())
            .map(|answer| answer.from.clone())
            .or_else(|| self.from.clone());
        let new_to = match detected {
            Some(language) if language != self.to => language,
            _ => self.other_language(),
        };
        self.from = Some(self.to.clone());
        self.to = new_to;
        self.swap_turn += std::f32::consts::PI;
        if let Some(answer) = self.answer.take()
            && !answer.output.is_empty()
        {
            self.input = answer.output;
        }
        self.input_changed();
        let _ = ctx;
    }

    /// The language the text to translate is read in: the chosen source, else
    /// the one detected for the answer on show.
    fn source_language(&self) -> Option<Lang> {
        self.from.clone().or_else(|| {
            self.answer
                .as_ref()
                .filter(|_| self.answer_is_current())
                .map(|answer| answer.from.clone())
        })
    }

    /// Another installed language than the target, for swapping from "detect".
    fn other_language(&self) -> Lang {
        self.languages()
            .into_iter()
            .find(|language| *language != self.to.code())
            .map(Lang::new)
            .unwrap_or_else(|| self.to.clone())
    }

    fn handle_replies(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            match reply {
                Reply::Translated {
                    result,
                    explicit,
                    elapsed,
                } => {
                    self.busy = false;
                    self.elapsed = Some(elapsed);
                    match *result {
                        Ok(answer) => {
                            if explicit {
                                self.history.push(history::Entry {
                                    time: history::now(),
                                    from: answer.from.code().to_owned(),
                                    to: answer.to.code().to_owned(),
                                    input: answer.input.clone(),
                                    output: answer.output.clone(),
                                });
                            }
                            self.error = None;
                            #[cfg(feature = "dev")]
                            self.hook_speaks(ctx, &answer);
                            self.answer = Some(answer);
                            self.answer_at = Some(Instant::now());
                        }
                        Err(error) => {
                            self.error = Some(error.to_string());
                            self.answer = None;
                        }
                    }
                }
                Reply::Icon(icon) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(icon)));
                }
                Reply::Sounding { job } => {
                    if let Some(current) = self.speaking.as_mut()
                        && current.job == job
                    {
                        current.preparing = false;
                    }
                }
                Reply::Heard { job, result } => {
                    let current = self.speaking.as_ref().is_some_and(|s| s.job == job);
                    if !current {
                        continue; // a job that was replaced
                    }
                    self.speaking = None;
                    match result {
                        Pronounced::Played(output) => self.heard_through = Some(output),
                        Pronounced::Stopped => {}
                        Pronounced::Failed { failure, saved } => {
                            // The notice comes folded: the headline first.
                            self.notice_details = false;
                            self.notice = Some(Notice::Sound {
                                attempts: failure.attempts,
                                path: saved,
                            });
                        }
                        Pronounced::Unsayable(message) => {
                            self.notice = Some(Notice::Message(message));
                        }
                    }
                    if let Some((side, language, text)) = self.pending_speak.take() {
                        self.start_speaking(ctx, side, language, text);
                    }
                }
            }
        }
    }

    /// What the title bar shows, gathered so that the bar needs no access to
    /// the whole application while the content is drawn.
    fn title_data(&self) -> TitleData {
        let empty = self.languages().is_empty();
        TitleData {
            page: match self.page {
                Page::Translate => None,
                Page::History => Some(self.strings.history),
                Page::Settings => Some(self.strings.settings),
            },
            back: self.strings.back,
            history: self.strings.history,
            settings: self.strings.settings,
            mode: if empty {
                self.strings.no_packs_short.to_owned()
            } else {
                match self.settings.cloud.as_deref() {
                    Some("deepl") => "DeepL".to_owned(),
                    Some("openai") => "OpenAI".to_owned(),
                    Some(other) => other.to_owned(),
                    None => self.strings.offline.to_owned(),
                }
            },
            cloud: !empty && self.settings.cloud.is_some(),
            empty,
            on: (self.page != Page::Translate).then_some(self.page),
        }
    }

    /// The languages from the left edge: the source picker, the control that
    /// swaps them and the target picker.
    fn language_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 6.0;
        self.source_picker(ui);
        self.swap_button(ui);
        self.target_picker(ui);
    }

    /// The control that swaps the languages: its arrows turn a little on the way.
    fn swap_button(&mut self, ui: &mut egui::Ui) {
        let angle = ui.ctx().animate_value_with_time(
            egui::Id::unique("vert:swap-turn"),
            self.swap_turn,
            0.32,
        );
        let clicked = ui
            .add(IconButton::new(Icon::Swap).outlined().angle(angle))
            .on_hover_text(format!("{} (Ctrl+Shift+S)", self.strings.swap))
            .clicked();
        if clicked {
            self.swap(ui.ctx());
        }
    }

    /// The small label that says which language the text turned out to be in.
    fn detected_chip(&mut self, ui: &mut egui::Ui) {
        if let Some(answer) = self.answer.as_ref().filter(|_| self.answer_is_current())
            && answer.route != Route::Identical
        {
            widgets::chip(
                ui,
                format!(
                    "{}: {}",
                    self.strings.detected,
                    self.language_name(answer.from.code())
                ),
                true,
            );
        }
    }

    /// The round button that translates: the primary action of the window.
    fn translate_round(&mut self, ui: &mut egui::Ui) {
        let ready = !self.input.trim().is_empty();
        let clicked = ui
            .add(
                RoundButton::new(Icon::Translate)
                    .busy(self.busy)
                    .enabled(ready && !self.busy),
            )
            .on_hover_text(format!(
                "{} ({})",
                self.strings.translate, self.strings.translate_hint
            ))
            .clicked();
        if clicked {
            self.translate_now(ui.ctx(), true);
        }
    }

    /// The translation page: a bar with the languages and, once a text has
    /// been told apart, the language it turned out to be in; then one card in
    /// which the text, the round button and the answer follow each other down
    /// a line; then the dictionary.
    fn content(&mut self, ui: &mut egui::Ui) {
        if self.languages().is_empty() {
            self.empty_state(ui);
            return;
        }
        let full = ui.available_size();
        let palette = theme::palette(ui.visuals());
        let strings = self.strings;
        let compact = full.y < 420.0;
        let space = if compact { 8.0 } else { 12.0 };
        let gap = if compact { 10.0 } else { 14.0 };
        ui.spacing_mut().item_spacing.y = 0.0;

        ui.horizontal(|ui| {
            self.language_bar(ui);
            ui.add_space(6.0);
            self.detected_chip(ui);
            // The shortcut of the round button, for whoever looks for it.
            if !compact {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    widgets::keycap(ui, strings.translate_hint, strings.translate);
                });
            }
        });
        ui.add_space(space);

        let has_dictionary = self.has_dictionary();
        let dictionary_height = if has_dictionary {
            (full.y * 0.34).clamp(if compact { 84.0 } else { 100.0 }, 230.0)
        } else {
            0.0
        };
        let error_height = if self.error.is_some() { ROW + gap } else { 0.0 };
        let card_height = full.y
            - ROW
            - space
            - dictionary_height
            - if has_dictionary { gap } else { 0.0 }
            - error_height;
        let inner = card_height - 2.0 * widgets::CARD_MARGIN;

        // The text takes a little less than half of the card. The round button
        // sits in what is left between it and the answer, past a gutter that
        // holds the line.
        let gutter = 56.0;
        let between = if compact { 44.0 } else { 58.0 };
        let source_line = ui
            .fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(palette.size_source)));
        let target_line = ui
            .fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(palette.size_target)));
        let least = ROW + source_line + 6.0;
        let source_height = ((inner - between) * 0.45)
            .max(least)
            .min(190.0)
            .min((inner - between - ROW - target_line - 6.0).max(least));
        let target_height = (inner - source_height - between).max(ROW + target_line);

        widgets::card(ui, inner, |ui| {
            let card = ui.max_rect();
            // The text and the answer, one under the other.
            let rows =
                egui::Rect::from_min_max(egui::pos2(card.left() + gutter, card.top()), card.max);
            let mut column = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rows)
                    .layout(egui::Layout::top_down(egui::Align::Min)),
            );
            column.spacing_mut().item_spacing.y = 0.0;
            self.source_row(&mut column, source_height - ROW);
            let source_bottom = column.cursor().top();
            column.add_space(between);
            let target_top = column.cursor().top();
            self.target_row(&mut column, target_height - ROW);

            // The line joins the first line of the text to the first line of
            // the answer, with a node on each end.
            let axis = card.left() + gutter * 0.5;
            let start = card.top() + source_line * 0.5 + 1.5;
            let end = target_top + target_line * 0.5 + 1.0;
            let painter = ui.painter().clone();
            painter.vline(axis, start..=end, egui::Stroke::new(1.5, palette.border));
            let typed = !self.input.trim().is_empty();
            painter.circle_stroke(
                egui::pos2(axis, start),
                5.0,
                egui::Stroke::new(
                    1.5,
                    if typed {
                        palette.accent
                    } else {
                        palette.text_faint
                    },
                ),
            );
            if self.answer_is_current() {
                painter.circle_filled(egui::pos2(axis, end), 5.0, palette.accent);
            } else {
                painter.circle_stroke(
                    egui::pos2(axis, end),
                    5.0,
                    egui::Stroke::new(1.5, palette.text_faint),
                );
            }

            // The round button sits halfway down the line.
            let line =
                egui::Rect::from_min_max(card.min, egui::pos2(card.left() + gutter, card.bottom()));
            let mut on_line = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(line)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            on_line.add_space((source_bottom + target_top) * 0.5 - card.top() - 22.0);
            self.translate_round(&mut on_line);
        });
        if has_dictionary {
            ui.add_space(gap);
            let inside = dictionary_height - 2.0 * widgets::CARD_MARGIN;
            widgets::card(ui, inside, |ui| self.dictionary_panel(ui, inside));
        }
        if self.error.is_some() {
            ui.add_space(gap);
            self.error_strip(ui);
        }
    }

    /// The text to translate over the footer row of the source.
    fn source_row(&mut self, ui: &mut egui::Ui, text_height: f32) {
        self.source_text(ui, text_height);
        let (clear, speak) = self.source_footer(ui);
        if clear {
            self.clear();
        }
        if speak {
            self.toggle_speak(ui.ctx(), Side::Source);
        }
    }

    /// The translation over the footer row of the target.
    fn target_row(&mut self, ui: &mut egui::Ui, text_height: f32) {
        self.target_text(ui, text_height);
        let (copy, speak) = self.target_footer(ui);
        if copy {
            self.copy_output(ui);
        }
        if speak {
            self.toggle_speak(ui.ctx(), Side::Target);
        }
    }

    /// The width the picker of `names` takes when it shows `shown`: the width
    /// that fits the longest name, unless the one on show is cut by the clamp.
    fn picker_size(ui: &egui::Ui, names: &[String], shown: &str) -> f32 {
        let set = Self::picker_width(ui, names).clamp(84.0, 150.0);
        let text = ui
            .painter()
            .layout_no_wrap(
                shown.to_owned(),
                theme::semibold(13.5),
                egui::Color32::PLACEHOLDER,
            )
            .size()
            .x;
        set.max(text + 36.0)
    }

    /// The width that fits the longest of `names` in a picker.
    fn picker_width(ui: &egui::Ui, names: &[String]) -> f32 {
        names
            .iter()
            .map(|name| {
                ui.painter()
                    .layout_no_wrap(
                        name.clone(),
                        theme::semibold(13.5),
                        egui::Color32::PLACEHOLDER,
                    )
                    .size()
                    .x
            })
            .fold(0.0, f32::max)
            + 36.0
    }

    /// The picker of the source language; "detect" comes first.
    fn source_picker(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        let mut names = vec![strings.auto.to_owned()];
        names.extend(self.languages().iter().map(|code| self.language_name(code)));
        let shown = self.from.as_ref().map_or_else(
            || strings.auto.to_owned(),
            |language| self.language_name(language.code()),
        );
        let width = Self::picker_size(ui, &names, &shown);
        let mut chosen: Option<Option<Lang>> = None;
        let closed = Picker::new(shown)
            .width(width)
            .open(self.picker_held("from-picker"))
            .show(ui, "from", |ui| {
                if widgets::menu_row(ui, strings.auto, self.from.is_none()).clicked() {
                    chosen = Some(None);
                }
                for code in self.languages() {
                    let selected = self
                        .from
                        .as_ref()
                        .is_some_and(|language| language.code() == code);
                    if widgets::menu_row(ui, &self.language_name(&code), selected).clicked() {
                        chosen = Some(Some(Lang::new(code)));
                    }
                }
            });
        if let Some(choice) = chosen {
            self.from = choice;
            if !self.input.trim().is_empty() {
                self.translate_now(ui.ctx(), false);
            }
        }
        // The list took the keyboard from the field; it gives it back.
        self.focus_field |= closed;
    }

    /// The picker of the target language.
    fn target_picker(&mut self, ui: &mut egui::Ui) {
        let names: Vec<String> = self
            .languages()
            .iter()
            .map(|code| self.language_name(code))
            .collect();
        let shown = self.language_name(self.to.code());
        let width = Self::picker_size(ui, &names, &shown);
        let mut chosen: Option<Lang> = None;
        let closed = Picker::new(self.language_name(self.to.code()))
            .width(width)
            .open(self.picker_held("to-picker"))
            .show(ui, "to", |ui| {
                for code in self.languages() {
                    let selected = self.to.code() == code;
                    if widgets::menu_row(ui, &self.language_name(&code), selected).clicked() {
                        chosen = Some(Lang::new(code));
                    }
                }
            });
        if let Some(language) = chosen
            && language != self.to
        {
            self.to = language;
            if !self.input.trim().is_empty() {
                self.translate_now(ui.ctx(), false);
            }
        }
        self.focus_field |= closed;
    }

    /// Starts or stops the pronunciation of `side`, by a click on its speaker.
    fn toggle_speak(&mut self, ctx: &egui::Context, side: Side) {
        if self
            .speaking
            .as_ref()
            .is_some_and(|current| current.side == side)
        {
            if let Some(current) = &self.speaking {
                current.stop.stop();
            }
            return;
        }
        match side {
            Side::Source => {
                let language = self.source_language();
                let text = self.input.clone();
                self.start_speaking(ctx, side, language, text);
            }
            Side::Target => {
                let text = self
                    .answer
                    .as_ref()
                    .map(|answer| answer.output.clone())
                    .unwrap_or_default();
                self.start_speaking(ctx, side, Some(self.to.clone()), text);
            }
        }
    }

    fn copy_output(&mut self, ui: &mut egui::Ui) {
        if let Some(output) = self.answer.as_ref().map(|answer| answer.output.clone())
            && !output.is_empty()
        {
            ui.ctx().copy_text(output);
            self.copied_at = Some(Instant::now());
            ui.ctx().request_repaint_after(Duration::from_millis(1300));
        }
    }

    /// The field the text to translate is typed into, at least `height` points
    /// tall.
    fn source_text(&mut self, ui: &mut egui::Ui, height: f32) {
        let palette = theme::palette(ui.visuals());
        let size = palette.size_source;
        let rows = (height / (size * 1.4)).max(1.0) as usize;
        let editor = ui.add(
            egui::TextEdit::multiline(&mut self.input)
                .frame(egui::Frame::NONE)
                .hint_text(
                    egui::RichText::new(self.strings.placeholder)
                        .font(egui::FontId::proportional(size))
                        .color(palette.text_faint),
                )
                .desired_width(f32::INFINITY)
                .desired_rows(rows)
                // Escape clears the field from the window's own keys; the
                // field must not take it as the end of its turn with the keyboard.
                .event_filter(egui::EventFilter {
                    escape: true,
                    ..Default::default()
                })
                .font(egui::FontId::proportional(size))
                .text_color(palette.text)
                .margin(egui::Margin::ZERO),
        );
        if editor.changed() {
            self.input_changed();
        }
        self.field = Some(editor.id);
        if self.focus_field {
            self.focus_field = false;
            ui.memory_mut(|memory| memory.request_focus(editor.id));
        }
    }

    /// The translation, or a quiet hint that there is none yet.
    fn target_text(&mut self, ui: &mut egui::Ui, height: f32) {
        let palette = theme::palette(ui.visuals());
        let size = palette.size_target;
        let current = self.answer_is_current();
        let output = self
            .answer
            .as_ref()
            .map(|answer| answer.output.clone())
            .unwrap_or_default();
        let stale = self.answer.is_some() && !current;
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if output.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(self.strings.target_placeholder)
                                .font(egui::FontId::proportional(size - 3.0))
                                .color(palette.text_faint),
                        )
                        .wrap(),
                    );
                } else {
                    // An answer that no longer matches the text on show is kept,
                    // but drawn quieter until it is made again.
                    // A fresh answer fades in over a quarter of a second.
                    let age = self
                        .answer_at
                        .map_or(1.0, |at| (at.elapsed().as_secs_f32() / 0.25).min(1.0));
                    if age < 1.0 {
                        ui.ctx().request_repaint_after(Duration::from_millis(16));
                    }
                    let color = if stale {
                        palette.text_dim
                    } else {
                        palette.text
                    }
                    .gamma_multiply(age);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(output)
                                .font(egui::FontId::proportional(size))
                                .color(color),
                        )
                        .wrap(),
                    );
                }
            });
    }

    /// The bottom row of the source: the count of characters, the speaker and
    /// the clear button. Returns `(clear, speak)` for the frame they are used.
    fn source_footer(&mut self, ui: &mut egui::Ui) -> (bool, bool) {
        let strings = self.strings;
        let mut clear = false;
        let mut speak = false;
        let count = self.input.chars().filter(|ch| !ch.is_whitespace()).count();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            widgets::note(
                ui,
                i18n::characters(strings, count),
                ui.available_width() - BUTTONS,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if self.source_speaker(ui) {
                    speak = true;
                }
                if !self.input.is_empty() && self.clear_button(ui) {
                    clear = true;
                }
            });
        });
        (clear, speak)
    }

    /// The speaker of the text to translate; `true` on the frame it is clicked.
    fn source_speaker(&self, ui: &mut egui::Ui) -> bool {
        let language = self.source_language();
        self.speaker_button(ui, Side::Source, &self.input, language.as_ref())
    }

    /// The bottom row of the target: how the answer was made and how fast, the
    /// speaker and the copy button. Returns `(copy, speak)`.
    fn target_footer(&mut self, ui: &mut egui::Ui) -> (bool, bool) {
        let mut copy = false;
        let mut speak = false;
        let output = self
            .answer
            .as_ref()
            .map(|answer| answer.output.clone())
            .unwrap_or_default();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if let Some(route) = self.route_text() {
                // In a narrow window the note gives way to the buttons.
                widgets::note(ui, route, ui.available_width() - BUTTONS);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if !output.is_empty() && self.copy_button(ui) {
                    copy = true;
                }
                if self.speaker_button(ui, Side::Target, &output, Some(&self.to)) {
                    speak = true;
                }
            });
        });
        (copy, speak)
    }

    /// How the answer on show was made, for the footer of the translation.
    fn route_text(&self) -> Option<String> {
        let answer = self.answer.as_ref()?;
        if !self.answer_is_current() || answer.route == Route::Identical {
            return None;
        }
        let route = match answer.route {
            Route::Dictionary => self.strings.route_dictionary,
            Route::Model => self.strings.route_model,
            Route::Cloud => self.strings.route_cloud,
            Route::Identical => "",
        };
        Some(match self.elapsed {
            Some(elapsed) => format!(
                "{} {} · {:.0} ms",
                self.strings.route,
                route,
                elapsed.as_secs_f64() * 1000.0
            ),
            None => format!("{} {}", self.strings.route, route),
        })
    }

    /// The strip that says what went wrong with the last translation.
    fn error_strip(&mut self, ui: &mut egui::Ui) {
        let Some(error) = self.error.clone() else {
            return;
        };
        let palette = theme::palette(ui.visuals());
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::hover());
        ui.painter()
            .rect_filled(rect, palette.radius_small, theme::tint(palette.danger, 30));
        let font = egui::FontId::proportional(12.5);
        let galley = ui
            .painter()
            .layout_no_wrap(error, font.clone(), palette.danger);
        let galley = if galley.size().x > rect.width() - 28.0 {
            ui.painter().layout(
                galley.text().to_owned(),
                font,
                palette.danger,
                rect.width() - 28.0,
            )
        } else {
            galley
        };
        ui.painter().galley(
            egui::pos2(rect.left() + 14.0, rect.center().y - galley.size().y * 0.5),
            galley,
            palette.danger,
        );
    }

    /// What the window says when no pack is installed.
    fn empty_state(&mut self, ui: &mut egui::Ui) {
        let palette = theme::palette(ui.visuals());
        let free = ui.available_height();
        ui.vertical_centered(|ui| {
            ui.add_space(((free - 300.0) * 0.3).max(12.0));
            ui.add(widgets::AppMark::new().size(58.0));
            ui.add_space(22.0);
            ui.label(
                egui::RichText::new(self.strings.no_packs)
                    .font(theme::semibold(23.0))
                    .color(palette.text),
            );
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new(self.strings.no_packs_hint)
                    .size(13.5)
                    .color(palette.text_dim),
            );
            ui.add_space(10.0);
            widgets::command_pill(ui, self.strings.no_packs_command);
            ui.add_space(22.0);
            if ui
                .add(PrimaryButton::new(self.strings.reload_packs).icon(Icon::Refresh))
                .clicked()
            {
                self.reload(ui.ctx());
            }
        });
    }

    /// Rebuilds the engine from the installed packs and the settings.
    fn reload(&mut self, ctx: &egui::Context) {
        self.engine = build_engine(&self.settings);
        self.voice_languages = self
            .engine
            .as_ref()
            .map(|engine| engine.voice_languages())
            .unwrap_or_default();
        if !self
            .languages()
            .iter()
            .any(|language| language == self.to.code())
        {
            self.to = default_target(&self.engine);
        }
        let _ = ctx;
    }

    /// The dictionary below the card: what the dictionary says about the word.
    fn dictionary_panel(&mut self, ui: &mut egui::Ui, height: f32) {
        let palette = theme::palette(ui.visuals());
        let strings = self.strings;
        let Some(answer) = self.answer.clone() else {
            return;
        };
        let mut picked: Option<String> = None;
        egui::ScrollArea::vertical()
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(strings.dictionary.to_uppercase())
                        .size(10.5)
                        .extra_letter_spacing(1.0)
                        .color(palette.text_faint),
                );
                ui.add_space(6.0);
                let lookup = &answer.dictionary;
                if !lookup.entries.is_empty() || !lookup.reverse.is_empty() {
                    for (index, entry) in lookup.entries.iter().enumerate() {
                        if index > 0 {
                            ui.add_space(10.0);
                            widgets::hairline(ui, palette.border_soft);
                            ui.add_space(10.0);
                        }
                        entry_ui(ui, entry, strings);
                    }
                    for entry in &lookup.reverse {
                        ui.add_space(10.0);
                        widgets::hairline(ui, palette.border_soft);
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 7.0;
                            ui.add_space(2.0);
                            widgets::paint(
                                ui.painter(),
                                egui::Rect::from_center_size(
                                    ui.cursor().min + egui::vec2(9.0, 11.0),
                                    egui::vec2(18.0, 18.0),
                                ),
                                Icon::Translate,
                                palette.accent,
                                0.0,
                            );
                            ui.label(
                                egui::RichText::new(&entry.word)
                                    .font(egui::FontId::proportional(16.5))
                                    .strong()
                                    .color(palette.accent),
                            );
                        });
                        ui.add_space(3.0);
                        entry_ui(ui, entry, strings);
                    }
                } else if !lookup.suggestions.is_empty() {
                    ui.label(
                        egui::RichText::new(strings.not_found)
                            .size(13.0)
                            .color(palette.text_dim),
                    );
                    ui.add_space(2.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new(strings.did_you_mean)
                                .size(13.0)
                                .color(palette.text_faint),
                        );
                        for suggestion in &lookup.suggestions {
                            if ui
                                .link(
                                    egui::RichText::new(suggestion)
                                        .size(13.5)
                                        .strong()
                                        .color(palette.accent),
                                )
                                .on_hover_text(strings.translate)
                                .clicked()
                            {
                                picked = Some(suggestion.clone());
                            }
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(strings.not_found)
                            .size(13.0)
                            .color(palette.text_dim),
                    );
                }
            });
        if let Some(word) = picked {
            self.input = word;
            self.translate_now(ui.ctx(), false);
        }
    }

    /// Shows another page in the window. It slides in from the side the pages
    /// further from the translation lie on, while the page on show slides out
    /// the other way.
    fn show_page(&mut self, ctx: &egui::Context, page: Page) {
        if page == self.page {
            return;
        }
        self.page_from = self.page;
        self.page = page;
        self.page_at = ctx.input(|input| input.time);
        if page == Page::Translate {
            // The field takes the keyboard back.
            self.focus_field = true;
        } else if let Some(field) = self.field {
            // A field that is not on show must not keep the keyboard.
            ctx.memory_mut(|memory| memory.surrender_focus(field));
        }
        ctx.request_repaint();
    }

    /// Puts a translation of the history back into the field, in its
    /// direction, and shows the answer again.
    fn recall(&mut self, ctx: &egui::Context, input: String, to: &str) {
        self.input = input;
        if self.to.code() != to
            && self
                .languages()
                .iter()
                .any(|language| language.as_str() == to)
        {
            self.to = Lang::new(to);
            if self
                .from
                .as_ref()
                .is_some_and(|from| from.code() == self.to.code())
            {
                self.from = None;
            }
        }
        self.show_page(ctx, Page::Translate);
        self.translate_now(ctx, false);
    }

    /// Closes the notice: it stays a moment more while it sinks away.
    fn close_notice(&mut self) {
        self.fading = self.notice.take().or(self.fading.take());
    }

    /// The notice at the bottom of the window: something that must be read,
    /// such as a pronunciation that could not be played.
    ///
    /// It slides up into place and sinks away when it is closed. What there
    /// is to know about the trouble is folded away until it is asked for.
    fn notice_toast(&mut self, ctx: &egui::Context) {
        let notice_id = egui::Id::unique("vert:notice");
        let on = self.notice.is_some();
        let Some(notice) = self.notice.as_ref().or(self.fading.as_ref()) else {
            return;
        };
        let up = ctx.animate_bool_with_time(notice_id, on, 0.24);
        if !on && up <= 0.0 {
            self.fading = None;
            return;
        }
        let eased = up * up * (3.0 - 2.0 * up);
        let strings = self.strings;
        let palette = theme::palette(&ctx.style_of(ctx.theme()).visuals);
        let details = self.notice_details;
        let width = (ctx.content_rect().width() - 56.0).clamp(280.0, NOTICE_WIDTH);
        let mut dismiss = false;
        let mut toggle = false;
        let mut open = false;
        let mut failed_open: Option<String> = None;
        egui::Area::new(notice_id)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -22.0))
            .fade_in(false)
            .show(ctx, |ui| {
                ui.set_max_width(width);
                ui.multiply_opacity(eased);
                // The shadow goes under the notice, so its place is taken
                // before anything is drawn.
                let under = ui.painter().add(egui::Shape::Noop);
                let response = egui::Frame::new()
                    .fill(palette.menu)
                    .stroke(Stroke::new(1.0, palette.border))
                    .corner_radius(palette.radius)
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        // As wide as the notice, whatever it has to say.
                        ui.set_min_width(width - 34.0);
                        let (title, line) = match notice {
                            Notice::Sound { .. } => (strings.pronunciation, strings.sound_failed),
                            Notice::Message(message) => (strings.notice, message.as_str()),
                        };
                        // What went wrong, and the ways out of it.
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 10.0;
                            let (mark, _) = ui
                                .allocate_exact_size(egui::vec2(30.0, 30.0), egui::Sense::hover());
                            ui.painter().circle_filled(
                                mark.center(),
                                15.0,
                                theme::tint(palette.danger, 40),
                            );
                            widgets::paint(
                                ui.painter(),
                                mark.shrink(7.0),
                                Icon::Alert,
                                palette.danger,
                                0.0,
                            );
                            // What is wrong takes the room the buttons leave it.
                            let room = ui.available_width() - 104.0;
                            ui.allocate_ui_with_layout(
                                vec2(room, 0.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    ui.label(
                                        egui::RichText::new(title.to_uppercase())
                                            .size(10.5)
                                            .extra_letter_spacing(1.0)
                                            .color(palette.text_faint),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(line)
                                                .font(theme::semibold(14.5))
                                                .color(palette.text),
                                        )
                                        .wrap(),
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if ui
                                        .add(IconButton::new(Icon::Close))
                                        .on_hover_text(strings.close)
                                        .clicked()
                                    {
                                        dismiss = true;
                                    }
                                    if matches!(notice, Notice::Sound { .. })
                                        && ui
                                            .add(
                                                TextButton::new(strings.details)
                                                    .icon(Icon::Chevron)
                                                    .angle(if details {
                                                        std::f32::consts::PI
                                                    } else {
                                                        0.0
                                                    })
                                                    .active(details),
                                            )
                                            .on_hover_text(strings.details)
                                            .clicked()
                                    {
                                        toggle = true;
                                    }
                                },
                            );
                        });
                        if details && let Notice::Sound { attempts, path } = notice {
                            ui.add_space(12.0);
                            ui.label(
                                egui::RichText::new(strings.what_was_tried.to_uppercase())
                                    .size(10.5)
                                    .extra_letter_spacing(1.0)
                                    .color(palette.text_faint),
                            );
                            ui.add_space(6.0);
                            for (way, why) in attempts {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let (dot, _) = ui.allocate_exact_size(
                                        egui::vec2(7.0, 9.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(
                                        dot.center() - egui::vec2(0.0, 1.5),
                                        2.5,
                                        palette.danger,
                                    );
                                    ui.label(
                                        egui::RichText::new(*way).size(13.0).color(palette.text),
                                    );
                                    ui.label(
                                        egui::RichText::new(why).size(13.0).color(palette.text_dim),
                                    );
                                });
                            }
                            if let Some(path) = path {
                                ui.add_space(10.0);
                                ui.label(
                                    egui::RichText::new(strings.saved_to)
                                        .size(13.0)
                                        .color(palette.text_dim),
                                );
                                ui.add_space(6.0);
                                egui::Frame::new()
                                    .fill(palette.well)
                                    .corner_radius(palette.radius_small)
                                    .inner_margin(egui::Margin::symmetric(10, 7))
                                    .show(ui, |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(path.display().to_string())
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(palette.text),
                                            )
                                            .wrap()
                                            .selectable(true),
                                        );
                                    });
                                ui.add_space(12.0);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if sound::opener().is_some()
                                            && ui
                                                .add(
                                                    PrimaryButton::new(strings.open_file)
                                                        .icon(Icon::Open),
                                                )
                                                .on_hover_text(path.display().to_string())
                                                .clicked()
                                        {
                                            // The desktop opens the file with its own program.
                                            match sound::open_with(path) {
                                                Err(error) => failed_open = Some(error),
                                                Ok(()) => open = true,
                                            }
                                        }
                                    },
                                );
                            }
                        }
                    })
                    .response;
                ui.painter().set(
                    under,
                    paint::shadow_shape(
                        response.rect,
                        palette.radius,
                        palette.shadow_raised,
                        26.0,
                        egui::vec2(0.0, 12.0),
                    ),
                );
            });
        if eased < 1.0 {
            ctx.transform_layer_shapes(
                egui::LayerId::new(egui::Order::Foreground, notice_id),
                egui::emath::TSTransform::from_translation(egui::vec2(0.0, (1.0 - eased) * 28.0)),
            );
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        if failed_open.is_some() {
            self.notice = failed_open.map(Notice::Message);
        } else if open || dismiss {
            self.close_notice();
        }
        if toggle {
            self.notice_details = !self.notice_details;
        }
    }

    /// The page with the last translations, newest first.
    fn history_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let strings = self.strings;
        let palette = theme::palette(ui.visuals());
        let entries = self.history.entries();
        let mut clear = false;
        let mut picked: Option<(String, String)> = None;
        widgets::centered_column(ui, 760.0, |ui| {
            ui.add_space(10.0);
            // Above the list: how much there is, and the way to throw it away.
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(i18n::translations(strings, entries.len()))
                        .size(13.0)
                        .color(palette.text_dim),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !entries.is_empty()
                        && ui
                            .add(
                                TextButton::new(strings.clear_history)
                                    .icon(Icon::Trash)
                                    .danger(true),
                            )
                            .clicked()
                    {
                        clear = true;
                    }
                });
            });
            ui.add_space(10.0);
            if entries.is_empty() {
                ui.add_space(((ui.available_height() - 240.0) * 0.3).max(8.0));
                ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
                    let (ring, _) =
                        ui.allocate_exact_size(egui::vec2(76.0, 76.0), egui::Sense::hover());
                    ui.painter()
                        .circle_filled(ring.center(), 38.0, palette.surface_alt);
                    widgets::paint(
                        ui.painter(),
                        ring.shrink(22.0),
                        Icon::Clock,
                        palette.text_dim,
                        0.0,
                    );
                    ui.add_space(18.0);
                    ui.label(
                        egui::RichText::new(strings.history_empty)
                            .font(theme::semibold(17.0))
                            .color(palette.text),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(strings.history_hint)
                                .size(13.0)
                                .color(palette.text_dim),
                        )
                        .wrap(),
                    );
                });
            } else {
                // The list fills the page down to its last row and scrolls
                // when there is more than fits.
                // The list fills the page down to its last row and scrolls
                // when there is more than fits.
                let fill = ui.available_height();
                let last = entries.len() - 1;
                widgets::card(ui, fill, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (index, entry) in entries.iter().enumerate() {
                                if history_row(ui, entry, strings, index == last) {
                                    picked = Some((entry.input.clone(), entry.to.clone()));
                                }
                            }
                        });
                });
            }
        });
        if clear {
            self.history.clear();
        }
        if let Some((input, to)) = picked {
            self.recall(&ctx, input, &to);
        }
    }

    /// The page with the settings, in a column down the middle of the window.
    fn settings_page(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                widgets::centered_column(ui, 640.0, |ui| {
                    ui.add_space(10.0);
                    self.settings_body(ui);
                    ui.add_space(18.0);
                });
            });
    }

    /// The settings, group by group: the window itself, the voices that read
    /// the languages, and the packs that are installed.
    fn settings_body(&mut self, ui: &mut egui::Ui) {
        let strings = self.strings;
        let palette = theme::palette(ui.visuals());

        section(ui, strings.general, palette, |ui| {
            let mut first = true;
            setting_row(
                ui,
                &mut first,
                strings.interface_language,
                Some(strings.interface_language_note),
                |ui| {
                    Picker::new(match self.settings.ui_lang.as_str() {
                        "ru" => "Русский",
                        _ => "English",
                    })
                    .show(ui, "ui_lang", |ui| {
                        for (code, name) in [("en", "English"), ("ru", "Русский")] {
                            if widgets::menu_row(ui, name, self.settings.ui_lang == code).clicked()
                            {
                                self.settings.ui_lang = code.to_owned();
                                let _ = self.settings.save();
                                self.strings = i18n::strings(code);
                            }
                        }
                    });
                },
            );
            setting_row(
                ui,
                &mut first,
                strings.theme,
                Some(strings.theme_note),
                |ui| {
                    Picker::new(match self.settings.theme.as_deref() {
                        Some("dark") => strings.dark,
                        Some("light") => strings.light,
                        _ => strings.system,
                    })
                    .show(ui, "theme", |ui| {
                        for (value, name) in [
                            (None, strings.system),
                            (Some("dark"), strings.dark),
                            (Some("light"), strings.light),
                        ] {
                            if widgets::menu_row(ui, name, self.settings.theme.as_deref() == value)
                                .clicked()
                                && self.settings.theme.as_deref() != value
                            {
                                self.settings.theme = value.map(str::to_owned);
                                let _ = self.settings.save();
                                apply_theme(ui.ctx(), value);
                            }
                        }
                    });
                },
            );
            setting_row(
                ui,
                &mut first,
                strings.cloud_provider,
                Some(strings.keys_note),
                |ui| {
                    Picker::new(match self.settings.cloud.as_deref() {
                        Some("deepl") => "DeepL",
                        Some("openai") => "OpenAI",
                        _ => strings.none,
                    })
                    .show(ui, "cloud", |ui| {
                        for (value, name) in [
                            (None, strings.none),
                            (Some("deepl"), "DeepL"),
                            (Some("openai"), "OpenAI"),
                        ] {
                            if widgets::menu_row(ui, name, self.settings.cloud.as_deref() == value)
                                .clicked()
                            {
                                self.settings.cloud = value.map(str::to_owned);
                                let _ = self.settings.save();
                                self.reload(ui.ctx());
                            }
                        }
                    });
                },
            );
        });

        ui.add_space(24.0);
        let voice_languages = self.voice_languages.clone();
        section(ui, strings.voices, palette, |ui| {
            if voice_languages.is_empty() {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(strings.no_voices)
                            .size(13.0)
                            .color(palette.text_dim),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                widgets::command_pill(ui, "vert lang add voice-en-kristin");
                ui.add_space(6.0);
            } else {
                let mut first = true;
                for language in &voice_languages {
                    let voices = self
                        .engine
                        .as_ref()
                        .map(|engine| engine.voices(language))
                        .unwrap_or_default();
                    let chosen = self.settings.voices.get(language).cloned();
                    let shown = voices
                        .iter()
                        .find(|(id, _)| chosen.as_ref() == Some(id))
                        .or(voices.first())
                        .map(|(_, name)| name.clone())
                        .unwrap_or_default();
                    let name = self.language_name(language);
                    setting_row(ui, &mut first, &name, Some(strings.voice_note), |ui| {
                        Picker::new(shown).show(ui, ("voice", language.clone()), |ui| {
                            for (id, name) in &voices {
                                if widgets::menu_row(ui, name, Some(id) == chosen.as_ref())
                                    .clicked()
                                {
                                    self.settings.voices.insert(language.clone(), id.clone());
                                    let _ = self.settings.save();
                                    self.reload(ui.ctx());
                                }
                            }
                        });
                    });
                }
            }
        });

        ui.add_space(24.0);
        ui.horizontal(|ui| {
            section_label(ui, strings.packs, palette);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(IconButton::new(Icon::Refresh))
                    .on_hover_text(strings.reload_packs)
                    .clicked()
                {
                    self.reload(ui.ctx());
                }
            });
        });
        ui.add_space(8.0);
        let packs: Vec<(String, String, Vec<String>)> = match &self.engine {
            Ok(engine) => engine
                .packs()
                .packs()
                .iter()
                .map(|pack| {
                    let info = &pack.manifest.info;
                    (
                        info.id.clone(),
                        info.version.clone(),
                        info.languages.clone(),
                    )
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        let failure = self.engine.as_ref().err().cloned();
        widgets::card(ui, 0.0, |ui| {
            ui.add_space(6.0);
            for (index, (id, version, languages)) in packs.iter().enumerate() {
                if index > 0 {
                    widgets::hairline(ui, palette.border_soft);
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(SETTING_ROW);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        egui::RichText::new(id)
                            .font(theme::semibold(13.5))
                            .color(palette.text),
                    );
                    ui.label(
                        egui::RichText::new(format!("v{version}"))
                            .size(12.0)
                            .color(palette.text_faint),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(languages.join(" · "))
                                    .size(12.0)
                                    .color(palette.text_dim),
                            )
                            .truncate(),
                        );
                    });
                });
            }
            if packs.is_empty() {
                if let Some(failure) = failure {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(failure)
                                .size(13.0)
                                .color(palette.danger),
                        )
                        .wrap(),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(strings.no_packs)
                                .size(13.0)
                                .color(palette.text_dim),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    widgets::command_pill(ui, strings.no_packs_command);
                }
            }
            ui.add_space(6.0);
        });

        // What this is, at the end of the page.
        ui.add_space(28.0);
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            ui.add(widgets::AppMark::new().size(30.0));
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(format!("Vert {}", env!("CARGO_PKG_VERSION")))
                    .font(theme::semibold(13.5))
                    .color(palette.text_dim),
            );
            ui.label(
                egui::RichText::new(strings.tagline)
                    .size(12.0)
                    .color(palette.text_faint),
            );
        });
    }
}

/// What the title bar shows, gathered so that the bar needs no access to the
/// whole application while the content is drawn.
struct TitleData {
    /// The name of the page on show, when it is not the translation itself.
    page: Option<&'static str>,
    back: &'static str,
    history: &'static str,
    settings: &'static str,
    mode: String,
    cloud: bool,
    empty: bool,
    /// Which of the history and the settings is open, for its button to look
    /// pressed.
    on: Option<Page>,
}

/// What a click in the title bar asked for.
#[derive(Default)]
struct TitleAction {
    back: bool,
    history: bool,
    settings: bool,
}

/// The title bar: the mark and the name, then the page on show when it is
/// not the translation; on the right the engine mode and the two doors, to
/// the history and the settings. An open door leads back to the translation.
fn title_bar_ui(ui: &mut Ui, data: &TitleData, action: &mut TitleAction) {
    let palette = theme::palette(ui.visuals());
    ui.spacing_mut().item_spacing.x = 9.0;
    if data.page.is_some()
        && ui
            .add(IconButton::new(Icon::Back))
            .on_hover_text(format!("{} (Esc)", data.back))
            .clicked()
    {
        action.back = true;
    }
    ui.add(widgets::AppMark::new().size(21.0));
    ui.label(
        egui::RichText::new("Vert")
            .font(theme::semibold(16.5))
            .color(palette.text),
    );
    if let Some(page) = data.page {
        ui.label(
            egui::RichText::new("›")
                .size(20.0)
                .color(palette.text_faint),
        );
        ui.label(egui::RichText::new(page).size(13.5).color(palette.text_dim));
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let dot = if data.empty {
            palette.danger
        } else if data.cloud {
            palette.accent
        } else {
            palette.positive
        };
        widgets::status_pill(ui, &data.mode, dot);
        ui.add_space(2.0);
        if ui
            .add(IconButton::new(Icon::Sliders).checked(data.on == Some(Page::Settings)))
            .on_hover_text(format!("{} (Ctrl+,)", data.settings))
            .clicked()
        {
            action.settings = true;
        }
        if ui
            .add(IconButton::new(Icon::Clock).checked(data.on == Some(Page::History)))
            .on_hover_text(data.history)
            .clicked()
        {
            action.history = true;
        }
    });
}

/// A small spaced heading above a group of settings.
fn section_label(ui: &mut Ui, text: &str, palette: &theme::Palette) {
    ui.label(
        egui::RichText::new(text.to_uppercase())
            .size(10.5)
            .extra_letter_spacing(1.0)
            .color(palette.text_faint),
    );
}

/// A group of settings: its heading, and a card with the settings in it.
fn section(ui: &mut Ui, heading: &str, palette: &theme::Palette, rows: impl FnOnce(&mut Ui)) {
    section_label(ui, heading, palette);
    ui.add_space(8.0);
    widgets::card(ui, 0.0, |ui| {
        ui.add_space(6.0);
        rows(ui);
        ui.add_space(6.0);
    });
}

/// One setting in a card of settings: its name and an explanation on the
/// left, its control on the right. A hairline separates it from the setting
/// before it, which is what `first` keeps track of.
fn setting_row(
    ui: &mut Ui,
    first: &mut bool,
    name: &str,
    note: Option<&str>,
    control: impl FnOnce(&mut Ui),
) {
    let palette = theme::palette(ui.visuals());
    if !*first {
        widgets::hairline(ui, palette.border_soft);
    }
    *first = false;
    ui.horizontal(|ui| {
        ui.set_min_height(SETTING_ROW);
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width() - SETTING_WIDTH - 12.0, 0.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add(
                    egui::Label::new(egui::RichText::new(name).size(14.0).color(palette.text))
                        .truncate(),
                );
                if let Some(note) = note {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(note)
                                .size(12.0)
                                .color(palette.text_faint),
                        )
                        .wrap(),
                    );
                }
            },
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            control(ui)
        });
    });
}

/// One translation in the history: what was asked and what came back, with
/// the direction and the time at the right, and a hairline under it unless
/// it is the last. Returns `true` on the frame it is clicked.
fn history_row(ui: &mut Ui, entry: &history::Entry, strings: &Strings, last: bool) -> bool {
    let palette = theme::palette(ui.visuals());
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), HISTORY_ROW),
        egui::Sense::click(),
    );
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.1);
    if hover > 0.01 {
        ui.painter().rect_filled(
            rect.shrink2(egui::vec2(6.0, 2.0)),
            palette.radius_small,
            theme::tint(palette.accent, (30.0 * hover) as u8),
        );
    }
    if !last {
        ui.painter().hline(
            rect.left() + 16.0..=rect.right() - 16.0,
            rect.bottom(),
            Stroke::new(1.0, palette.border_soft),
        );
    }
    let direction = format!(
        "{} → {}",
        i18n::language_name(&entry.from, strings),
        i18n::language_name(&entry.to, strings)
    );
    let painter = ui.painter();
    let side = painter
        .layout_no_wrap(
            direction.clone(),
            egui::FontId::proportional(12.0),
            palette.text_dim,
        )
        .size()
        .x;
    // The texts at the right, so that they never run into those at the left.
    let right = rect.right() - 16.0;
    let galley = painter.layout_no_wrap(
        direction,
        egui::FontId::proportional(12.0),
        palette.text_dim,
    );
    painter.galley(
        egui::pos2(right - galley.size().x, rect.top() + 11.0),
        galley,
        palette.text_dim,
    );
    let galley = painter.layout_no_wrap(
        entry.time.clone(),
        egui::FontId::proportional(11.5),
        palette.text_faint,
    );
    painter.galley(
        egui::pos2(
            right - galley.size().x,
            rect.bottom() - galley.size().y - 9.0,
        ),
        galley,
        palette.text_faint,
    );
    // What was asked and what came back, one line each, the pair of them
    // standing in the middle of the row.
    let asked = ui.fonts_mut(|fonts| fonts.row_height(&theme::semibold(14.5)));
    let answered = ui.fonts_mut(|fonts| fonts.row_height(&egui::FontId::proportional(13.5)));
    let block = asked + 3.0 + answered;
    let text = Rect::from_min_max(
        egui::pos2(rect.left() + 16.0, rect.center().y - block * 0.5),
        egui::pos2(right - side - 24.0, rect.bottom()),
    );
    ui.scope_builder(UiBuilder::new().max_rect(text), |ui| {
        ui.spacing_mut().item_spacing.y = 3.0;
        ui.add(
            egui::Label::new(
                egui::RichText::new(&entry.input)
                    .font(theme::semibold(14.5))
                    .color(palette.text),
            )
            .truncate(),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(&entry.output)
                    .size(13.5)
                    .color(palette.text_dim),
            )
            .truncate(),
        );
    });
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// One dictionary entry as the panel shows it.
fn entry_ui(ui: &mut egui::Ui, entry: &vert_core::dict::Entry, strings: &Strings) {
    let palette = theme::palette(ui.visuals());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(7.0, 6.0);
        ui.label(
            egui::RichText::new(&entry.word)
                .font(egui::FontId::proportional(19.0))
                .strong()
                .color(palette.text),
        );
        widgets::chip(ui, i18n::pos_name(strings, entry.pos), false);
        if let Some(ipa) = &entry.ipa {
            widgets::chip(ui, format!("/{ipa}/"), false);
        }
        if let Some(gender) = entry.gender {
            widgets::chip(ui, gender.to_string(), false);
        }
    });
    if !entry.senses.is_empty() {
        ui.add_space(6.0);
    }
    for (index, sense) in entry.senses.iter().enumerate() {
        let translations = sense
            .translations
            .iter()
            .map(|translation| match translation.gender {
                Some(gender) => format!("{} ({gender})", translation.word),
                None => translation.word.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        let (body, gloss) = if entry.lang == 0 && !translations.is_empty() {
            (translations, sense.gloss.as_str())
        } else {
            (sense.gloss.clone(), "")
        };
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &body,
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(15.0),
                color: palette.text,
                ..Default::default()
            },
        );
        if !gloss.is_empty() {
            job.append(
                "  —  ",
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(13.0),
                    color: palette.text_faint,
                    ..Default::default()
                },
            );
            job.append(
                gloss,
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(13.0),
                    color: palette.text_dim,
                    ..Default::default()
                },
            );
        }
        if !sense.tags.is_empty() {
            job.append(
                &format!("  [{}]", sense.tags.join(", ")),
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(11.5),
                    color: palette.text_faint,
                    ..Default::default()
                },
            );
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(1.0);
            widgets::badge(ui, &(index + 1).to_string(), 19.0);
            ui.add(egui::Label::new(job).wrap());
        });
    }
    if let Some(example) = entry.senses.iter().find_map(|sense| sense.example.as_ref()) {
        ui.add_space(5.0);
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &format!("“{}”", example.text),
            0.0,
            egui::TextFormat {
                font_id: egui::FontId::proportional(13.0),
                color: palette.text_dim,
                italics: true,
                ..Default::default()
            },
        );
        if let Some(translation) = &example.translation {
            job.append(
                &format!("  {translation}"),
                0.0,
                egui::TextFormat {
                    font_id: egui::FontId::proportional(13.0),
                    color: palette.text_faint,
                    ..Default::default()
                },
            );
        }
        ui.horizontal_top(|ui| {
            ui.add_space(29.0);
            ui.add(egui::Label::new(job).wrap());
        });
    }
    if !entry.forms.is_empty() {
        let forms = entry
            .forms
            .iter()
            .map(|form| format!("{} ({})", form.text, form.tags.join(" ")))
            .collect::<Vec<_>>()
            .join(", ");
        ui.add_space(3.0);
        ui.horizontal_top(|ui| {
            ui.add_space(29.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(format!("{}: {forms}", strings.forms))
                        .size(11.5)
                        .color(palette.text_faint),
                )
                .wrap(),
            );
        });
    }
}

/// Builds the engine from the installed packs and the settings.
fn build_engine(settings: &UserSettings) -> Result<Arc<Engine>, String> {
    let packs = vert_core::packs::InstalledPacks::open().map_err(|error| error.to_string())?;
    let engine_settings = EngineSettings {
        cloud: settings.cloud.clone(),
        voices: settings.voices.clone().into_iter().collect(),
        ..EngineSettings::default()
    };
    Ok(Arc::new(Engine::with_packs(packs, engine_settings)))
}

/// The target language of a fresh window: the other half of the installed pair.
fn default_target(engine: &Result<Arc<Engine>, String>) -> Lang {
    let languages = engine
        .as_ref()
        .map(|engine| engine.languages())
        .unwrap_or_default();
    for preferred in ["ru", "en"] {
        if languages.iter().any(|language| language == preferred) {
            return Lang::new(preferred);
        }
    }
    languages
        .first()
        .map(Lang::new)
        .unwrap_or_else(|| Lang::new("ru"))
}

/// Applies the palettes and the colour variant: `preference` names one
/// (`dark`, `light`), or the desktop decides.
fn apply_theme(ctx: &egui::Context, preference: Option<&str>) {
    theme::apply(ctx);
    ctx.set_theme(match preference {
        Some("dark") => egui::ThemePreference::Dark,
        Some("light") => egui::ThemePreference::Light,
        _ => egui::ThemePreference::System,
    });
}

/// What the watcher thread may tell the application.
#[cfg(feature = "dev")]
struct Watcher {
    hooks: DevHooks,
    exit_now: Arc<AtomicBool>,
    screenshot_due: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    ctx: egui::Context,
}

#[cfg(feature = "dev")]
impl Watcher {
    /// Samples the process once a second, asks for a screenshot, and closes the
    /// window when the time has come.
    ///
    /// This runs in its own thread so that measuring the idle state does not
    /// itself cause repaints: the window is redrawn only for the screenshot and
    /// just before it closes.
    fn run(self) {
        let started = Instant::now();
        let mut last_report = Duration::ZERO;
        let screenshot_at = self
            .hooks
            .screenshot_after
            .unwrap_or(Duration::from_millis(1200));
        let mut screenshot_requested = self.hooks.screenshot.is_none();
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let elapsed = started.elapsed();
            if let Some(report) = &self.hooks.report
                && elapsed >= last_report + Duration::from_secs(1)
            {
                last_report = elapsed;
                self.report(report, elapsed);
            }
            if !screenshot_requested && elapsed >= screenshot_at {
                screenshot_requested = true;
                self.screenshot_due.store(true, Ordering::Relaxed);
                self.ctx.request_repaint();
            }
            if self.hooks.exit_after.is_some_and(|limit| elapsed >= limit) {
                self.exit_now.store(true, Ordering::Relaxed);
                self.ctx.request_repaint();
                return;
            }
        }
    }

    fn report(&self, path: &std::path::Path, elapsed: Duration) {
        let rss = vert_core::stats::mem_info().map_or(0, |m| m.rss);
        let cpu = vert_core::stats::cpu_time().map_or(0, |d| d.as_millis());
        let frames = self.frames.load(Ordering::Relaxed);
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            && let Err(error) = writeln!(file, "{:.2} {rss} {cpu} {frames}", elapsed.as_secs_f64())
        {
            eprintln!("vert: cannot write the report: {error}");
        }
    }
}

impl VertApp {
    /// The page on show in the area below the title bar; while one page is
    /// giving way to another, both of them, each on its way.
    fn pages(&mut self, ui: &mut Ui) {
        let stage = ui.max_rect();
        let now = ui.input(|input| input.time);
        let slide = ((now - self.page_at) / SLIDE).clamp(0.0, 1.0);
        #[cfg(feature = "dev")]
        let slide = self.dev.slide.map_or(slide, f64::from);
        let eased = (1.0 - (1.0 - slide).powi(3)) as f32;
        if slide < 1.0 {
            ui.ctx().request_repaint();
        }
        // The page on show comes in from the side it lies on, the translation
        // being the first of them, and the page before goes out the other
        // way: the two move together, as if they were side by side.
        let way = |page: Page| match page {
            Page::Translate => 0.0,
            Page::History | Page::Settings => 1.0,
        };
        let (from, page) = (self.page_from, self.page);
        let direction = way(page) - way(from);
        let mut show = |page: Page, offset: f32| {
            let mut content = ui.new_child(
                UiBuilder::new()
                    .scope_id(egui::Id::unique(("vert:page", page as u8)))
                    .max_rect(stage.translate(egui::vec2(offset, 0.0))),
            );
            content.set_clip_rect(stage);
            match page {
                Page::Translate => self.content(&mut content),
                Page::History => self.history_page(&mut content),
                Page::Settings => self.settings_page(&mut content),
            }
        };
        // Once the change is over, the page that left is not drawn at all:
        // drawn out of sight, its field would still take the keyboard.
        if from != page && slide < 1.0 {
            show(from, -eased * direction * stage.width());
        }
        show(page, (1.0 - eased) * direction * stage.width());
    }
}

impl eframe::App for VertApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Transparent, so that the rounded corners of the frame are real.
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(feature = "dev")]
        self.frames.fetch_add(1, Ordering::Relaxed);

        self.handle_replies(ctx);
        // A pronunciation that is being made or played animates its button.
        if let Some(current) = &self.speaking
            && !current.preparing
        {
            ctx.request_repaint_after(Duration::from_millis(40));
        }

        // Keep the release of idle models and voices going: the window is
        // redrawn every few seconds while something large is resident.
        if let Ok(engine) = &self.engine {
            let busy = engine.model_loaded(&Lang::new("en"), &Lang::new("ru"))
                || engine.model_loaded(&Lang::new("ru"), &Lang::new("en"))
                || engine.voice_loaded();
            if busy {
                engine.release_idle();
                ctx.request_repaint_after(Duration::from_secs(2));
            }
        }

        // The keys of the translation act on its page alone: elsewhere they
        // would change what is not on show.
        let translating =
            self.page == Page::Translate && ctx.input(|input| input.time) - self.page_at >= SLIDE;
        let now = ctx.input(|input| input.time);
        let first_read = self.keys_read_at != Some(now);
        self.keys_read_at = Some(now);
        // The shortcuts are read off the key events themselves, which carry
        // the modifiers held when they were struck: a key that comes and goes
        // between two frames would find none left in the input.
        let pressed = |held: fn(egui::Modifiers) -> bool, key: egui::Key| {
            ctx.input(|input| {
                input.events.iter().any(|event| {
                    matches!(
                        event,
                        egui::Event::Key {
                            key: struck,
                            modifiers,
                            pressed: true,
                            ..
                        } if *struck == key && held(*modifiers)
                    )
                })
            })
        };
        let (translate, swap, escape, settings) = if first_read {
            (
                pressed(|held| held.command, egui::Key::Enter),
                pressed(|held| held.command && held.shift, egui::Key::S),
                pressed(|held| !held.any(), egui::Key::Escape),
                pressed(|held| held.command, egui::Key::Comma),
            )
        } else {
            (false, false, false, false)
        };
        if translate && translating {
            self.translate_now(ctx, true);
        }
        if swap && translating {
            self.swap(ctx);
        }
        if settings {
            let page = if self.page == Page::Settings {
                Page::Translate
            } else {
                Page::Settings
            };
            self.show_page(ctx, page);
        }
        if escape {
            if egui::Popup::is_any_open(ctx) {
                // The list that is open closes by itself; the key is not for anything else.
            } else if self.page != Page::Translate {
                self.show_page(ctx, Page::Translate);
            } else if self.notice.is_some() {
                self.close_notice();
            } else {
                self.clear();
            }
        }

        // What the development hooks ask for: a screenshot, and the exit.
        #[cfg(feature = "dev")]
        {
            if self.screenshot_due.swap(false, Ordering::Relaxed)
                && let Some(path) = self.dev.screenshot.clone()
            {
                ctx.request_screenshot(move |image| {
                    if let Err(error) = save_png(&path, &image) {
                        eprintln!("vert: screenshot failed: {error}");
                    }
                });
            }
            if self.exit_now.load(Ordering::Relaxed) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let title = self.title_data();
        let mut action = TitleAction::default();
        frame::window_frame(
            ui,
            |ui| title_bar_ui(ui, &title, &mut action),
            |ui| self.pages(ui),
        );
        let ctx = ui.ctx().clone();
        // A door that is open leads back to the translation.
        let back = action.back
            || (action.settings && self.page == Page::Settings)
            || (action.history && self.page == Page::History);
        if back {
            self.show_page(&ctx, Page::Translate);
        } else if action.settings {
            self.show_page(&ctx, Page::Settings);
        } else if action.history {
            self.show_page(&ctx, Page::History);
        }
        self.notice_toast(&ctx);
    }
}

/// Writes an egui screenshot to a PNG file.
#[cfg(feature = "dev")]
fn save_png(path: &std::path::Path, image: &egui::ColorImage) -> Result<(), png::EncodingError> {
    let file = std::fs::File::create(path).map_err(png::EncodingError::IoError)?;
    let mut encoder = png::Encoder::new(
        std::io::BufWriter::new(file),
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(image.as_raw())
}
