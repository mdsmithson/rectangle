#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(test)]
mod artwork;
mod audio;
mod clipboard;
mod design;
mod files;
mod graphics;
mod images;
mod launch_trace;
#[cfg(target_os = "macos")]
mod mac_audio;
#[cfg(target_os = "macos")]
mod mac_quit;
mod mark;
mod memory;
mod navigation;
mod ports;
mod preferences;
mod preview;
mod proton;
mod resize;
mod rfb;
mod saved;
mod session;
mod settings;
mod startup;
mod terminal;
mod tiling;
mod update;
mod workspace;
use tiling::Snap;

use eframe::egui::{self, Color32, Event, Key, PointerButton, Pos2, Rect, RichText, Sense, Vec2};
use ports::Ports;
use session::Session;
use std::time::{Duration, Instant};

const INK: Color32 = Color32::from_rgb(237, 239, 245);
const MUTED: Color32 = Color32::from_rgb(158, 168, 182);
const MINT: Color32 = Color32::from_rgb(108, 225, 186);
const MAX_TABS: usize = 6;
const IDLE_LIMIT: Duration = Duration::from_secs(30 * 60);
const IDLE_MESSAGE: &str = "Container stopped after 30 minutes of inactivity.";

#[derive(Default)]
struct Rectangle {
    workspace_state: workspace::State,
    preference_writes: preferences::Writes,
    agent_images: Vec<images::AgentImage>,
    dragging_tab: Option<u64>,
    dragging_detached: Option<u64>,
    parked: Vec<saved::Parked>,
    startup: Vec<(Backend, Connection, startup::Host)>,
    secondary: Connection,
    secondary_entries: Vec<saved::Entry>,
    library_loaded: Option<Backend>,
    library_host: Backend,
    new_tab_address: String,
    browser_address: String,
    address_tab: Option<u64>,
    address_rect: Option<Rect>,
    address_headers: Vec<(u64, Rect)>,
    terminal_directory: Option<(u64, Option<terminal::WorkingDirectory>)>,
    proton: proton::Proton,
    primary_memory: memory::HostMeter,
    primary_disk: memory::HostMeter,
    marble: Option<egui::TextureHandle>,
    host: String,
    identity: Option<std::path::PathBuf>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    error: Option<String>,
    home: bool,
    startup_page: String,
    browser: settings::BrowserSettings,
    open_tabs_detached: bool,
    settings_edit: Option<SettingsEdit>,
    entries: Vec<saved::Entry>,
    job: Option<(Job, std::sync::mpsc::Receiver<std::io::Result<String>>)>,
    dialog: Option<Dialog>,
    quitting: bool,
    updater: update::Updater,
    pending_update: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Backend {
    #[default]
    Primary,
    Secondary,
}
impl Backend {
    fn name(self, host: &str) -> &str {
        match self {
            Self::Primary => host
                .trim()
                .split_once('@')
                .filter(|(user, server)| !user.is_empty() && !server.is_empty())
                .map_or("Primary", |(user, _)| user),
            Self::Secondary => "Secondary",
        }
    }
}
#[derive(Default, Clone)]
struct Connection {
    host: String,
    key: Option<std::path::PathBuf>,
}
struct SettingsEdit {
    host: String,
    key: String,
    secondary: String,
    secondary_key: String,
    startup_page: String,
    browser: settings::BrowserSettings,
    open_tabs_detached: bool,
    section: SettingsSection,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    Updates,
    Startup,
    Browser,
    Connections,
    Proton,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TabHeaderLocation {
    Docked,
    Detached,
    Home,
}

enum TabAction {
    Select,
    Restart,
    Close,
    Rename,
    Clone,
    PasteImage,
    ToggleDetached,
    Snap(Option<Snap>),
    Park,
    Mute,
    Volume(u8),
    Navigate(&'static str),
    ToggleVideoMode,
    TabResolution(TabResolution),
    ToggleAlwaysOn,
    AgentMemory,
    OpenAgentView(AgentView),
    Preview,
    Info(AgentInfo),
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AgentView {
    #[default]
    Freebuff,
    Codex,
    Desktop,
    Browser,
    Files,
    Shell,
}

impl AgentView {
    const ALL: [Self; 4] = [Self::Files, Self::Shell, Self::Freebuff, Self::Browser];

    fn command(self) -> &'static str {
        match self {
            Self::Freebuff => "freebuff",
            Self::Codex => "codex",
            Self::Desktop => "main",
            Self::Browser => "browser",
            Self::Files => "files",
            Self::Shell => "sh",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Freebuff => "Freebuff Terminal",
            Self::Codex => "ChatGPT Codex",
            Self::Desktop => "Application",
            Self::Browser => "Browser",
            Self::Files => "File Manager",
            Self::Shell => "SH Terminal",
        }
    }
}

impl Tab {
    fn has_audio(&self) -> bool {
        self.agent_ports.is_none() || self.agent_view == AgentView::Desktop
    }

    fn terminal_view(&self) -> Option<String> {
        self.agent_ports.as_ref()?;
        match (self.agent_view, self.agent_owner, self.file_editor) {
            (
                AgentView::Files | AgentView::Browser | AgentView::Codex | AgentView::Desktop,
                _,
                _,
            ) => None,
            (_, _, Some(display)) => Some(format!("edit{display}")),
            (_, None, _) => Some("main".into()),
            (view, Some(_), _) => Some(view.command().into()),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum TabResolution {
    #[default]
    MatchTile,
    MatchHalfTile,
    MatchThirdTile,
    MatchHost,
    Uhd,
    Qhd,
    FullHd,
    Dci2k,
    OneK,
}

impl TabResolution {
    fn code(self) -> &'static str {
        match self {
            Self::MatchTile => "tile",
            Self::MatchHalfTile => "half-tile",
            Self::MatchThirdTile => "third-tile",
            Self::MatchHost => "host",
            Self::Uhd => "uhd",
            Self::Qhd => "qhd",
            Self::FullHd => "full-hd",
            Self::Dci2k => "dci-2k",
            Self::OneK => "one-k",
        }
    }
    fn parse(value: &str) -> Option<Self> {
        Self::OPTIONS
            .into_iter()
            .map(|(mode, _)| mode)
            .find(|mode| mode.code() == value)
    }
    const OPTIONS: [(Self, &str); 9] = [
        (Self::Uhd, "4K UHD (3840 × 2160)"),
        (Self::Qhd, "QHD (2560 × 1440)"),
        (Self::FullHd, "Full HD (1920 × 1080)"),
        (Self::Dci2k, "2K (2048 × 1080)"),
        (Self::OneK, "1K (1024 × 576)"),
        (Self::MatchTile, "Match Tile"),
        (Self::MatchHalfTile, "Match Half Tile"),
        (Self::MatchThirdTile, "Match Third Tile"),
        (Self::MatchHost, "Match Host"),
    ];

    fn follows_tile(self) -> bool {
        matches!(
            self,
            Self::MatchTile | Self::MatchHalfTile | Self::MatchThirdTile
        )
    }

    fn target(self, tile: Vec2, host: Option<Vec2>) -> rfb::Resolution {
        match self {
            Self::MatchHalfTile | Self::MatchThirdTile => {
                let fraction: f32 = if self == Self::MatchHalfTile {
                    0.5
                } else {
                    1.0 / 3.0
                };
                let scale = fraction.max(320.0 / tile.x).max(200.0 / tile.y);
                rfb::Resolution::fit((tile.x * scale).max(320.0), (tile.y * scale).max(200.0))
            }
            Self::MatchTile => rfb::Resolution::fit(tile.x.max(320.0), tile.y.max(200.0)),
            Self::MatchHost => host.map_or_else(
                || Self::MatchTile.target(tile, None),
                |size| rfb::Resolution::fit(size.x, size.y),
            ),
            Self::Uhd => rfb::Resolution(3840, 2160),
            Self::Qhd => rfb::Resolution(2560, 1440),
            Self::FullHd => rfb::Resolution(1920, 1080),
            Self::Dci2k => rfb::Resolution(2048, 1080),
            Self::OneK => rfb::Resolution(1024, 576),
        }
    }
}

enum Job {
    AgentInfo(AgentInfo, String),
    AgentMemory(u64),
    SetAgentMemory(AgentMemoryDraft),
    OpenPreview(u64),
    BuildAgent(Backend, String, String, Ports, Option<Snap>),
    CloneTab(Backend),
    SavedName(SavedName),
    List(Backend),
    ParkedList(Backend),
    OpenSaved(Backend, saved::Entry, Option<Snap>, bool),
    PrepareAgentMedia(Backend, saved::Entry, Option<Snap>),
    RestartAgentMedia(u64),
    Park(u64, Backend, bool),
    StopParked(Backend),
    Close(u64, Backend),
    IdleSave(u64, Backend),
    AlwaysOn(u64, bool),
    Forget(Backend),
    StartupPage(Backend, saved::Entry),
    StartupPorts(Backend, saved::Entry, String),
}
enum Dialog {
    AgentInfo(AgentInfo, String, String),
    AgentMemory(AgentMemoryDraft),
    Rename(u64, String),
    Clone(u64, String),
    SavedName(SavedName),
    Close(u64, String),
    Forget(Backend, saved::Entry),
    StopParked(Backend, saved::Parked),
    StartupPage(Backend, saved::Entry, String, Option<String>),
    StartupPorts(Backend, saved::Entry, String, Option<String>),
    NewTab(NewTab),
}

struct SavedName {
    backend: Backend,
    entry: saved::Entry,
    clone: bool,
    name: String,
    error: Option<String>,
}

impl SavedName {
    fn new(backend: Backend, entry: &saved::Entry, clone: bool) -> Self {
        let name = if clone {
            String::new()
        } else {
            entry.title.clone()
        };
        Self {
            backend,
            entry: entry.clone(),
            clone,
            name,
            error: None,
        }
    }

    fn label(&self) -> &'static str {
        if self.clone {
            "Clone Tab"
        } else {
            "Rename Tab"
        }
    }
}

#[derive(Clone, Copy)]
struct AgentMemory {
    usage: u64,
    limit: u64,
    host_total: u64,
}

impl AgentMemory {
    const MIB: u64 = 1_048_576;

    fn parse(data: &str) -> std::io::Result<Self> {
        let invalid = || std::io::Error::other("Unexpected Agent memory data from the host.");
        let mut fields = data.split_ascii_whitespace();
        if fields.next() != Some("RECTAGENTMEM1") {
            return Err(invalid());
        }
        let mut number = || {
            fields
                .next()
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(invalid)
        };
        let (usage, limit, host_total) = (number()?, number()?, number()?);
        if limit == 0 || host_total == 0 || fields.next().is_some() {
            return Err(invalid());
        }
        Ok(Self {
            usage,
            limit,
            host_total,
        })
    }

    fn check_limit(self, mib: u64) -> Result<(), &'static str> {
        if !(256..=1_048_576).contains(&mib) {
            return Err("Enter a whole number from 256 to 1,048,576 MiB.");
        }
        let bytes = mib * Self::MIB;
        if bytes < self.limit && bytes <= self.usage {
            return Err("Set a limit above the Agent’s current memory usage.");
        }
        if bytes > self.limit && bytes > self.host_total {
            return Err("The limit cannot exceed the host’s total RAM.");
        }
        Ok(())
    }
}

struct AgentMemoryDraft {
    tab: u64,
    data: AgentMemory,
    mib: u64,
    error: Option<String>,
}

enum MemoryDialogAction {
    KeepOpen,
    Apply,
    Refresh,
    Close,
}

#[derive(Clone, Copy)]
enum AgentInfo {
    Ports,
    Health,
}

impl AgentInfo {
    fn label(self) -> &'static str {
        match self {
            Self::Ports => "Open ports",
            Self::Health => "Container health",
        }
    }

    fn command(self) -> &'static str {
        match self {
            Self::Ports => "agent-ports",
            Self::Health => "agent-health",
        }
    }
}

#[derive(Default)]
struct NewTab {
    slot: Option<Snap>,
    backend: Backend,
    image: usize,
    codex: bool,
    name: String,
    publish_ports: bool,
    ports: String,
    port_lookup: Option<std::sync::mpsc::Receiver<std::io::Result<String>>>,
    port_error: Option<String>,
    dockerfile: Option<String>,
    copy_name: String,
    error: Option<String>,
}

#[derive(Default)]
struct Tab {
    browser: settings::Browser,
    editor_file: Option<(String, String)>,
    preferences: preferences::State,
    navigation: Option<navigation::Navigation>,
    page_rect: Option<Rect>,
    detached: Option<DetachedWindow>,
    preview: Option<preview::Preview>,
    agent_ports: Option<Ports>,
    codex: bool,
    agent_view: AgentView,
    agent_owner: Option<u64>,
    agent_parent_title: Option<String>,
    file_editor: Option<u16>,
    explorer: files::Explorer,
    sizing: resize::Sizing,
    snap: Option<Snap>,
    audio: Option<audio::Audio>,
    audio_error: Option<String>,
    muted: bool,
    volume: Option<u8>,
    video_mode: bool,
    tab_resolution: TabResolution,
    always_on: bool,
    backend: Backend,
    connection: Connection,
    id: u64,
    title: String,
    profile: Option<String>,
    session: Option<Session>,
    texture: Option<egui::TextureHandle>,
    size: [u16; 2],
    error: Option<String>,
    started: Option<Instant>,
    last_input: Option<Instant>,
    ran: bool,
    restart_message: Option<&'static str>,
    reconnect_token: Option<String>,
    launch_page: Option<session::StartPage>,
    cursor: Option<Pos2>,
    buttons: u8,
    captured: bool,
    clipboard: Option<clipboard::Clipboard>,
    clipboard_error: Option<&'static str>,
    copy_until: Option<Instant>,
    paste_pending: bool,
    text_paste_key: bool,
    image_paste: Option<std::sync::mpsc::Receiver<std::io::Result<bool>>>,
    image_paste_error: Option<String>,
    paste_canceled: bool,
    memory: Option<memory::Meter>,
    memory_failed: bool,
}

struct DetachedWindow {
    initial_size: [u32; 2],
    settings: workspace::DetachedSettings,
}

impl DetachedWindow {
    fn new(settings: workspace::DetachedSettings) -> Self {
        Self {
            initial_size: settings.size,
            settings,
        }
    }
}

fn main() -> eframe::Result {
    launch_trace::checkpoint("main");
    let host = std::env::args().nth(1).unwrap_or_default();
    let identity = std::env::args_os().nth(2).map(std::path::PathBuf::from);
    let (host, identity, error) = match settings::load() {
        Ok((host, identity)) => (host, identity, None),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (host, identity, None),
        Err(error) => (
            host,
            identity,
            Some(format!("Could not load SSH settings: {error}")),
        ),
    };
    let secondary = settings::load_secondary()
        .map(|(host, key)| Connection { host, key })
        .unwrap_or_default();
    let (startup_page, error) = match settings::load_startup_page() {
        Ok(page) => (page, error),
        Err(err) => (
            String::new(),
            error.or_else(|| Some(format!("Could not load the startup page: {err}"))),
        ),
    };
    let (browser, error) = match settings::load_browser() {
        Ok(browser) => (browser, error),
        Err(err) => (
            settings::BrowserSettings::default(),
            error.or_else(|| Some(format!("Could not load the browser settings: {err}"))),
        ),
    };
    let (open_tabs_detached, error) = match settings::load_open_tabs_detached() {
        Ok(enabled) => (enabled, error),
        Err(err) => (
            false,
            error.or_else(|| Some(format!("Could not load the detached tabs setting: {err}"))),
        ),
    };
    let (agent_images, error) = match settings::agent_images() {
        Ok(images) => (images, error),
        Err(err) => (
            Vec::new(),
            error.or_else(|| Some(format!("Could not load Agent images: {err}"))),
        ),
    };
    let (workspace_state, error) = match workspace::State::load() {
        Ok(state) => (state, error),
        Err(problem) => (
            workspace::State::default(),
            error.or_else(|| Some(format!("Could not restore the workspace: {problem}"))),
        ),
    };
    launch_trace::checkpoint("settings-loaded");
    let mut options = eframe::NativeOptions {
        persistence_path: settings::window_path().ok(),
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 790.0])
            .with_min_inner_size([640.0, 420.0])
            .with_icon(egui::IconData {
                rgba: include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    options.wgpu_options.wgpu_setup = graphics::setup();
    launch_trace::checkpoint("graphics-prepared");
    eframe::run_native(
        "Rectangle",
        options,
        Box::new(move |cc| {
            launch_trace::checkpoint("graphics-ready");
            #[cfg(target_os = "macos")]
            mac_quit::install(&cc.egui_ctx)?;
            design::theme(&cc.egui_ctx);
            let mut app = Rectangle {
                workspace_state,
                marble: Some(design::marble(&cc.egui_ctx)),
                host,
                identity,
                startup_page,
                browser,
                open_tabs_detached,
                agent_images,
                secondary,
                home: true,
                error,
                ..Default::default()
            };
            launch_trace::checkpoint("artwork-ready");
            if let Some(layout) = &app.workspace_state.layout {
                if !app.secondary.host.is_empty() && layout.library_host == app.secondary.host {
                    app.library_host = Backend::Secondary;
                }
                app.home = layout.home;
            }
            app.find_parked_on_startup(&cc.egui_ctx);
            launch_trace::checkpoint("app-ready");
            Ok(Box::new(app))
        }),
    )
}

#[test]
#[ignore = "startup performance measurement"]
fn startup_artwork_timing() {
    let ctx = egui::Context::default();
    for _ in 0..5 {
        let start = Instant::now();
        std::hint::black_box(include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba")).to_vec());
        let icon = start.elapsed();
        let start = Instant::now();
        let _ = std::hint::black_box(design::marble(&ctx));
        println!(
            "icon_ms={:.3} background_ms={:.3}",
            icon.as_secs_f64() * 1000.0,
            start.elapsed().as_secs_f64() * 1000.0
        );
    }
}

impl Tab {
    fn stop_for_idle(&mut self) {
        self.remember_browser_url();
        self.reconnect_token = None;
        self.stop_for_restart(IDLE_MESSAGE);
    }

    fn remember_browser_url(&mut self) {
        if self.profile.is_none()
            && let Some(page) = self
                .navigation
                .as_ref()
                .and_then(navigation::Navigation::state)
            && !page.url.is_empty()
            && let Ok(url) = settings::startup_page(&page.url)
        {
            self.launch_page = Some(session::StartPage::Url(url));
        }
    }

    fn stop_for_restart(&mut self, message: &'static str) {
        self.close();
        self.restart_message = Some(message);
        self.error = None;
    }

    fn fail_connection(&mut self, error: impl Into<String>) {
        let error = error.into();
        self.remember_browser_url();
        if session::reconnect_unavailable(&error) {
            self.reconnect_token = None;
        } else if self.ran
            && self.agent_owner.is_none()
            && let Some(session) = &self.session
        {
            self.reconnect_token = Some(session.token.clone());
        }
        let message = if self.ran || self.reconnect_token.is_some() {
            "Session disconnected."
        } else {
            "Session could not start."
        };
        self.stop_for_restart(message);
        self.error = Some(error);
    }

    fn attach_restart(&mut self, session: std::io::Result<Session>) {
        match session {
            Ok(session) => {
                self.session = Some(session);
                self.started = Some(Instant::now());
                self.ran = false;
                self.error = None;
                self.memory_failed = false;
                self.audio_error = None;
                self.clipboard_error = None;
            }
            Err(error) => {
                self.started = None;
                self.error = Some(error.to_string());
            }
        }
    }

    fn close(&mut self) {
        self.navigation = None;
        self.page_rect = None;
        self.preview = None;
        self.sizing = resize::Sizing::default();
        self.audio = None;
        self.clipboard = None;
        self.image_paste = None;
        self.image_paste_error = None;
        self.paste_pending = false;
        self.text_paste_key = false;
        self.memory = None;
        self.session = None;
        self.texture = None;
        self.started = None;
        self.last_input = None;
        self.buttons = 0;
        self.captured = false;
        self.cursor = None;
    }

    fn blur(&mut self) {
        self.clipboard = None;
        self.copy_until = None;
        self.paste_pending = false;
        self.text_paste_key = false;
        self.paste_canceled = true;
        if self.buttons != 0
            && let Some(session) = &self.session
        {
            let _ = session.send(rfb::pointer(0, 0, 0), false);
        }
        self.buttons = 0;
        self.captured = false;
        self.cursor = None;
    }

    fn poll(&mut self, ctx: &egui::Context, show_home_memory: bool) {
        let Some(session) = &self.session else { return };
        let (frame, error) = {
            let mut view = session.view.lock().unwrap();
            (view.frame.take(), view.error.take())
        };
        if let Some(mut error) = error {
            if self.browser == settings::Browser::Brave
                && error.contains("Invalid Rectangle display resolution.")
            {
                error = format!("Update this host in Settings → Updates to use Brave.\n{error}");
            }
            self.fail_connection(error);
            return;
        }
        if let Some(frame) = frame {
            if !self.ran {
                self.ran = true;
                self.reconnect_token = None;
                if self.restart_message.take().is_some() && self.video_mode {
                    session.send(rfb::encodings(true), false);
                }
                self.last_input = Some(Instant::now());
                ctx.request_repaint();
            }
            if self.agent_ports.is_none() && self.navigation.is_none() {
                let repaint = ctx.clone();
                self.navigation = navigation::Navigation::start(
                    self.connection.host.trim(),
                    self.connection.key.as_deref(),
                    &session.token,
                    move || repaint.request_repaint(),
                )
                .ok();
            }
            let size = [frame.width, frame.height];
            let width = usize::from(frame.width);
            if let Some(texture) = &mut self.texture
                && self.size == size
                && let Some(dirty) = frame.dirty
            {
                let w = dirty.right - dirty.x;
                let h = dirty.bottom - dirty.y;
                let mut pixels = Vec::with_capacity(w * h);
                for y in dirty.y..dirty.bottom {
                    let start = (y * width + dirty.x) * 4;
                    pixels.extend(
                        frame.rgba[start..start + w * 4]
                            .chunks_exact(4)
                            .map(|px| Color32::from_rgba_unmultiplied(px[0], px[1], px[2], px[3])),
                    );
                }
                texture.set_partial(
                    [dirty.x, dirty.y],
                    egui::ColorImage::new([w, h], pixels),
                    egui::TextureOptions::LINEAR,
                );
            } else {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [width, usize::from(frame.height)],
                    &frame.rgba,
                );
                if let Some(texture) = &mut self.texture {
                    texture.set(image, egui::TextureOptions::LINEAR);
                } else {
                    self.texture = Some(ctx.load_texture(
                        "remote display",
                        image,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            self.size = size;
        }
        if self.texture.is_some()
            && (show_home_memory
                || self.sizing.presented()
                || (self.agent_view == AgentView::Files && self.preferences.ready))
            && self.memory.is_none()
            && !self.memory_failed
        {
            let repaint = ctx.clone();
            match memory::Meter::start(
                self.connection.host.trim(),
                self.connection.key.as_deref(),
                &session.token,
                move || repaint.request_repaint(),
            ) {
                Ok(meter) => self.memory = Some(meter),
                Err(_) => self.memory_failed = true,
            }
        }
        if self.texture.is_none() {
            if self
                .started
                .is_some_and(|t| t.elapsed() > Duration::from_secs(30))
            {
                self.fail_connection(
                    "The remote session did not send a display within 30 seconds.",
                );
            } else {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
    }

    fn pointer(&self, pos: Pos2, rect: Rect, buttons: u8, droppable: bool) -> bool {
        let fraction = (pos - rect.min) / rect.size();
        let x =
            (fraction.x * f32::from(self.size[0])).clamp(0.0, f32::from(self.size[0] - 1)) as u16;
        let y =
            (fraction.y * f32::from(self.size[1])).clamp(0.0, f32::from(self.size[1] - 1)) as u16;
        self.session
            .as_ref()
            .unwrap()
            .send(rfb::pointer(buttons, x, y), droppable)
    }

    fn input(&mut self, ctx: &egui::Context, rect: Rect, events: Vec<Event>) -> bool {
        for event in events {
            let activity = match &event {
                Event::PointerMoved(pos) => rect.contains(*pos),
                Event::PointerButton { pos, pressed, .. } => *pressed && rect.contains(*pos),
                Event::MouseWheel { delta, .. } => {
                    *delta != Vec2::ZERO && self.cursor.is_some_and(|pos| rect.contains(pos))
                }
                Event::Text(_)
                | Event::Key { pressed: true, .. }
                | Event::Copy
                | Event::Cut
                | Event::Paste(_) => self.captured,
                _ => false,
            };
            if activity {
                self.last_input = Some(Instant::now());
            }
            let ok = match event {
                Event::PointerMoved(pos) => {
                    self.cursor = Some(pos);
                    !rect.contains(pos) && self.buttons == 0
                        || self.pointer(pos, rect, self.buttons, true)
                }
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    ..
                } => {
                    if pressed {
                        self.captured = rect.contains(pos);
                        self.paste_canceled |= !self.captured;
                    }
                    let bit = match button {
                        PointerButton::Primary => 1,
                        PointerButton::Middle => 2,
                        PointerButton::Secondary => 4,
                        _ => continue,
                    };
                    if pressed && rect.contains(pos) {
                        self.buttons |= bit;
                        self.pointer(pos, rect, self.buttons, false)
                    } else if !pressed && self.buttons & bit != 0 {
                        self.buttons &= !bit;
                        self.pointer(pos, rect, self.buttons, false)
                    } else {
                        true
                    }
                }
                Event::WindowFocused(false) => {
                    self.paste_canceled = true;
                    self.buttons = 0;
                    self.cursor
                        .is_none_or(|pos| self.pointer(pos, rect, 0, false))
                }
                Event::MouseWheel { delta, .. } => {
                    if let Some(pos) = self.cursor.filter(|p| rect.contains(*p)) {
                        if delta.y != 0.0 {
                            let bit = if delta.y > 0.0 { 8 } else { 16 };
                            self.pointer(pos, rect, self.buttons | bit, false)
                                && self.pointer(pos, rect, self.buttons, false)
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                }
                Event::Text(text) if self.captured => {
                    let mut packet = Vec::new();
                    for c in text.chars().filter(|c| !c.is_control()).take(256) {
                        let c = c as u32;
                        let symbol = if c <= 0xff { c } else { c | 0x0100_0000 };
                        packet.extend(rfb::key(symbol, true));
                        packet.extend(rfb::key(symbol, false));
                    }
                    packet.is_empty() || self.session.as_ref().unwrap().send(packet, false)
                }
                Event::Copy | Event::Cut if self.captured => {
                    self.copy_until = Some(Instant::now() + Duration::from_secs(2));
                    self.shortcut(if matches!(event, Event::Cut) {
                        b'x'
                    } else {
                        b'c'
                    })
                }
                Event::Paste(text) if self.captured => {
                    self.text_paste_key = true;
                    if !self.paste_pending && self.image_paste.is_none() {
                        if text.len() > clipboard::LIMIT {
                            self.clipboard_error = Some("Clipboard text is over 1 MiB.");
                        } else if self.clipboard.as_ref().is_some_and(|clip| clip.paste(text)) {
                            self.paste_pending = true;
                            self.paste_canceled = false;
                            self.clipboard_error = None;
                            self.image_paste_error = None;
                        } else {
                            self.clipboard_error = Some("Clipboard paste is unavailable.");
                        }
                    }
                    true
                }
                Event::Key {
                    key: key @ (Key::V | Key::Paste | Key::Insert),
                    pressed: false,
                    modifiers,
                    ..
                } => {
                    let text_paste = std::mem::take(&mut self.text_paste_key);
                    // egui-winit consumes the press and emits Paste only when it reads text.
                    if self.captured
                        && !text_paste
                        && (key == Key::Paste
                            || (key == Key::V && modifiers.command)
                            || (cfg!(windows) && key == Key::Insert && modifiers.shift))
                    {
                        self.start_image_paste(ctx, false);
                    }
                    true
                }
                Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if self.captured => {
                    let modified = modifiers.ctrl || modifiers.command || modifiers.alt;
                    let Some(symbol) = keysym(key, modified) else {
                        continue;
                    };
                    let mods = [
                        (modifiers.ctrl || modifiers.command, 0xffe3),
                        (modifiers.alt, 0xffe9),
                        (modifiers.shift, 0xffe1),
                    ];
                    let mut packet = Vec::new();
                    for (on, m) in mods {
                        if on {
                            packet.extend(rfb::key(m, true));
                        }
                    }
                    packet.extend(rfb::key(symbol, true));
                    packet.extend(rfb::key(symbol, false));
                    for (on, m) in mods.into_iter().rev() {
                        if on {
                            packet.extend(rfb::key(m, false));
                        }
                    }
                    self.session.as_ref().unwrap().send(packet, false)
                }
                _ => true,
            };
            if !ok {
                return false;
            }
        }
        true
    }

    fn shortcut(&self, key: u8) -> bool {
        let symbol = u32::from(key);
        self.session.as_ref().unwrap().send(
            [
                rfb::key(0xffe3, true),
                rfb::key(symbol, true),
                rfb::key(symbol, false),
                rfb::key(0xffe3, false),
            ]
            .concat(),
            false,
        )
    }

    fn start_image_paste(&mut self, ctx: &egui::Context, report_empty: bool) {
        if self.paste_pending || self.image_paste.is_some() {
            return;
        }
        let Some(session) = &self.session else { return };
        self.last_input = Some(Instant::now());
        self.paste_canceled = false;
        self.image_paste_error = None;
        match clipboard::paste_image(
            self.connection.clone(),
            session.token.clone(),
            self.clipboard_view(),
            report_empty,
            ctx.clone(),
        ) {
            Ok(request) => self.image_paste = Some(request),
            Err(error) => self.image_paste_error = Some(error.to_string()),
        }
    }

    fn clipboard_view(&self) -> Option<String> {
        self.agent_owner.map(|_| {
            self.file_editor.map_or_else(
                || self.agent_view.command().to_owned(),
                |display| format!("edit{display}"),
            )
        })
    }

    fn poll_clipboard(&mut self, ctx: &egui::Context, focused: bool) -> bool {
        if let Some(request) = &self.image_paste {
            let result = match request.try_recv() {
                Ok(result) => Some(result),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err(std::io::Error::other("Image paste was interrupted.")))
                }
            };
            if let Some(result) = result {
                self.image_paste = None;
                match result {
                    Ok(true) if !self.paste_canceled && self.captured && focused => {
                        return self.shortcut(b'v');
                    }
                    Ok(_) => {}
                    Err(error) => self.image_paste_error = Some(error.to_string()),
                }
            }
        }
        let Some(clip) = &self.clipboard else {
            return true;
        };
        let update = clip.poll();
        if let Some(text) = update.text
            && ((focused && self.captured)
                || self.copy_until.is_some_and(|until| Instant::now() < until))
        {
            ctx.copy_text(text);
            self.copy_until = None;
        }
        if update.disconnected {
            self.clipboard = None;
            self.paste_pending = false;
            self.clipboard_error =
                Some("Clipboard connection ended. Switch tabs or reconnect to retry.");
            return true;
        }
        if let Some(ready) = update.paste_ready
            && std::mem::take(&mut self.paste_pending)
            && !self.paste_canceled
            && self.captured
            && focused
        {
            if ready {
                return self.shortcut(b'v');
            }
            self.clipboard_error = Some("Could not set the remote clipboard.");
        }
        true
    }

    fn memory_badge(&self, ctx: &egui::Context) -> (Option<(f32, Color32)>, String) {
        let now = Instant::now();
        let status = self.memory.as_ref().map(memory::Meter::status);
        let Some(memory::Status::Live(reading)) = status
            .filter(|status| matches!(status, memory::Status::Live(reading) if now.saturating_duration_since(reading.received) < Duration::from_secs(4)))
        else {
            let label = if self.session.is_some() && !self.memory_failed
                && matches!(status, None | Some(memory::Status::Connecting)) {
                "Tab RAM: measuring…"
            } else {
                "Tab RAM: unavailable"
            };
            return (None, label.into());
        };
        ctx.request_repaint_after(Duration::from_secs(1));
        let (status, color) = match reading.level(now) {
            memory::Level::Normal => ("", MINT),
            memory::Level::NearLimit => (" · Near limit", Color32::GOLD),
            memory::Level::Pressure => (" · Memory pressure", Color32::GOLD),
            memory::Level::Reclaim => (" · At limit: reclaiming", Color32::LIGHT_RED),
            memory::Level::Throttling => (" · Memory throttling", Color32::LIGHT_RED),
            memory::Level::Killed => (" · Process killed: out of memory", Color32::LIGHT_RED),
        };
        let sample = reading.sample;
        let gib = (1u64 << 30) as f64;
        (
            Some((reading.ratio().clamp(0.0, 1.0), color)),
            format!(
                "Tab RAM: {:.2} / {:.2} GiB ({:.0}%){status}\nMemory stalls (10 s): {}\nThrottling events: {} · Hard-limit events: {} · OOM kills: {}",
                sample.used as f64 / gib,
                sample.limit as f64 / gib,
                reading.ratio() * 100.0,
                sample
                    .stall
                    .map_or_else(|| "unavailable".into(), |stall| format!("{stall:.2}%")),
                sample.high,
                sample.max,
                sample.oom_kills
            ),
        )
    }
}

impl Rectangle {
    fn poll_preferences(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            let Some(session) = &tab.session else {
                continue;
            };
            if !tab.ran {
                continue;
            }
            let target = tab.profile.as_deref().unwrap_or(&session.token).to_owned();
            if let Some(result) = tab.preferences.poll(&tab.connection, &target, ctx) {
                match result {
                    Ok(snapshot) => {
                        if !tab
                            .preferences
                            .changed_locally(preferences::Field::Resolution)
                            && let Some(resolution) = snapshot.resolution
                        {
                            tab.tab_resolution = resolution;
                        }
                        if tab.agent_ports.is_none()
                            && !tab.preferences.changed_locally(preferences::Field::Smooth)
                        {
                            tab.video_mode = snapshot.smooth;
                            session.send(rfb::encodings(snapshot.smooth), false);
                        }
                        if !tab.preferences.changed_locally(preferences::Field::Folder)
                            && let Some(folder) = snapshot.folder
                        {
                            tab.preferences.folder = folder.clone();
                            if let Err(error) = tab.explorer.restore(&folder) {
                                self.error = Some(format!("Could not restore the folder: {error}"));
                            }
                        }
                        ctx.request_repaint();
                    }
                    Err(error) => {
                        self.error = Some(format!("Could not load tab preferences: {error}"))
                    }
                }
            }
            if tab.agent_view == AgentView::Files
                && let Some(folder) = tab.explorer.confirmed_path()
                && folder != tab.preferences.folder
            {
                tab.preferences.folder = folder.to_owned();
                tab.preferences.changed(preferences::Field::Folder);
                self.preference_writes.push(
                    &tab.connection,
                    target,
                    preferences::Field::Folder,
                    saved::encode(folder),
                );
            }
        }
        if let Some(error) = self.preference_writes.tick(ctx) {
            self.error = Some(format!("Could not save tab preferences: {error}"));
            self.quitting = false;
        }
    }
    fn snap_tab(&mut self, id: u64, snap: Option<Snap>) {
        let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
            return;
        };
        if let Some(slot) = snap {
            for tab in &mut self.tabs {
                if tab.id != id && tab.snap.is_some_and(|other| slot.overlaps(other)) {
                    tab.snap = None;
                }
            }
        }
        self.tabs[index].snap = snap;
        if !self.workspace_state.applying {
            self.select_tab(index);
        }
    }

    fn place_new_tab(&mut self, count: usize, slot: Option<Snap>) {
        if self.tabs.len() > count
            && let Some(tab) = self.tabs.last()
            && tab.detached.is_none()
            && let Some(slot) = slot
        {
            self.place_in_vacant_tile(tab.id, slot);
        }
    }

    fn place_in_vacant_tile(&mut self, id: u64, slot: Snap) {
        if self
            .tabs
            .iter()
            .all(|tab| tab.id == id || !tab.snap.is_some_and(|existing| existing.overlaps(slot)))
        {
            self.snap_tab(id, Some(slot));
        }
    }

    fn find_parked_on_startup(&mut self, ctx: &egui::Context) {
        for backend in [Backend::Primary, Backend::Secondary] {
            let connection = self.connection(backend);
            let host = connection.host.trim();
            if !host.is_empty() {
                let job = startup::Host::start(host, connection.key.as_deref(), ctx);
                self.startup.push((backend, connection, job));
            }
        }
    }

    fn poll_startup(&mut self, ctx: &egui::Context) {
        let mut ready = Vec::new();
        self.startup.retain_mut(|(backend, connection, job)| {
            if let Some(result) = job.poll() {
                ready.push((*backend, connection.clone(), result));
                false
            } else {
                true
            }
        });
        for (backend, connection, result) in ready {
            let current = self.connection(backend);
            if current.host != connection.host || current.key != connection.key {
                continue;
            }
            self.finish_startup_host(ctx, backend, result);
        }
    }

    fn startup_pending(&self, backend: Backend) -> bool {
        self.startup
            .iter()
            .any(|(pending, _, _)| *pending == backend)
    }

    fn finish_startup_host(
        &mut self,
        ctx: &egui::Context,
        backend: Backend,
        result: startup::Snapshot,
    ) {
        let restore = self.workspace_state.layout.is_some();
        let available = result.entries.is_some() && result.parked.is_some();
        let workspace_entries = result.entries.clone().unwrap_or_default();
        let workspace_parked = result.parked.clone().unwrap_or_default();
        let mut errors: Vec<_> = result
            .errors
            .into_iter()
            .map(|error| format!("{}: {error}", backend.name(&self.host)))
            .collect();
        errors.extend(self.error.take());
        if let Some(entries) = result.entries {
            match backend {
                Backend::Primary => self.entries = entries,
                Backend::Secondary => self.secondary_entries = entries,
            }
        }
        if backend == self.library_host {
            self.library_loaded = Some(backend);
            self.parked = result.parked.clone().unwrap_or_default();
        }
        if restore {
            self.restore_workspace_host(
                ctx,
                backend,
                &workspace_entries,
                &workspace_parked,
                available,
            );
            errors.extend(self.error.take());
        } else {
            // A slow second host must not delay this one or take focus away from a
            // tab the user is already working in when its own results arrive later.
            let focus = self.tabs.is_empty();
            let mut parked = result.parked.unwrap_or_default();
            parked.sort_by_key(|entry| (entry.expires, entry.token.clone()));
            for entry in parked {
                self.resume_parked_with_focus(ctx, backend, entry, focus, false);
                errors.extend(self.error.take());
            }
            if focus && let Some(index) = self.tabs.iter().position(|tab| tab.snap.is_some()) {
                self.select_tab(index);
            }
        }
        if !errors.is_empty() {
            self.error = Some(errors.join("\n"));
        }
    }

    fn resume_parked(
        &mut self,
        ctx: &egui::Context,
        backend: Backend,
        entry: saved::Parked,
        takeover: bool,
    ) {
        self.unminimize_workspace(
            &self.connection(backend).host,
            entry.profile.as_deref().unwrap_or(&entry.token),
        );
        if !self.workspace_state.applying {
            self.workspace_state.focus_pending = false;
        }
        self.resume_parked_with_focus(ctx, backend, entry, true, takeover);
    }

    fn resume_parked_with_focus(
        &mut self,
        ctx: &egui::Context,
        backend: Backend,
        entry: saved::Parked,
        focus: bool,
        takeover: bool,
    ) {
        let connection = self.connection(backend);
        let volume = settings::tab_volume(
            connection.host.trim(),
            entry.profile.as_deref().unwrap_or(&entry.token),
        );
        let launch_page = entry.profile.is_none().then(|| {
            if let Some(ports) = &entry.agent_ports {
                session::StartPage::Agent(
                    entry.agent_image.clone().unwrap_or_else(|| {
                        if entry.application {
                            "application"
                        } else if entry.codex {
                            "codex"
                        } else {
                            "demo"
                        }
                        .into()
                    }),
                    ports.clone(),
                    entry.file_manager,
                )
            } else {
                session::StartPage::Url(self.startup_page.clone())
            }
        });
        let repaint = ctx.clone();
        let resume = if takeover {
            Session::takeover
        } else {
            Session::resume
        };
        match resume(
            connection.host.trim(),
            connection.key.as_deref(),
            &entry.token,
            move || repaint.request_repaint(),
        ) {
            Ok(session) => {
                self.next_id += 1;
                self.tabs.push(Tab {
                    id: self.next_id,
                    backend,
                    connection,
                    title: entry.title,
                    reconnect_token: Some(entry.token.clone()),
                    browser: entry.browser,
                    launch_page,
                    volume,
                    profile: entry.profile,
                    agent_ports: entry.agent_ports,
                    codex: entry.codex,
                    tab_resolution: if entry.codex {
                        TabResolution::Qhd
                    } else {
                        TabResolution::MatchTile
                    },
                    agent_view: if entry.application {
                        AgentView::Desktop
                    } else if entry.file_manager {
                        AgentView::Files
                    } else if entry.codex {
                        AgentView::Codex
                    } else {
                        AgentView::Freebuff
                    },
                    always_on: entry.always_on,
                    snap: entry.snap.filter(|slot| {
                        !self
                            .tabs
                            .iter()
                            .any(|tab| tab.snap.is_some_and(|existing| existing.overlaps(*slot)))
                    }),
                    session: Some(session),
                    started: Some(Instant::now()),
                    ..Default::default()
                });
                self.present_new_tab(focus);
                self.parked.retain(|parked| parked.token != entry.token);
                self.error = None;
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn expire_idle_tabs(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let linked_activity: Vec<_> = self
            .tabs
            .iter()
            .filter_map(|tab| {
                tab.agent_owner.map(|owner| {
                    (
                        owner,
                        if tab.explorer.uploading() {
                            Some(now)
                        } else {
                            tab.last_input
                        },
                    )
                })
            })
            .collect();
        for (owner, input) in linked_activity {
            if let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == owner) {
                tab.last_input = tab.last_input.max(input);
            }
        }
        let mut save = None;
        let mut stopped = Vec::new();
        for tab in &self.tabs {
            if tab.always_on
                || tab.agent_owner.is_some()
                || tab.explorer.uploading()
                || matches!(&self.dialog, Some(Dialog::Close(id, _)) if *id == tab.id)
                || matches!(&self.job, Some((Job::AlwaysOn(id, _), _)) if *id == tab.id)
            {
                continue;
            }
            let Some(last) = tab.last_input else { continue };
            let remaining = IDLE_LIMIT.saturating_sub(now.saturating_duration_since(last));
            if !remaining.is_zero() {
                ctx.request_repaint_after(remaining);
            } else if tab.profile.is_some() {
                if self.job.is_none()
                    && save.is_none()
                    && let (Some(session), Some(profile)) = (&tab.session, &tab.profile)
                {
                    save = Some((
                        tab.id,
                        tab.backend,
                        format!(
                            "save {} {profile} {}",
                            session.token,
                            saved::encode(&tab.title),
                        ),
                    ));
                }
            } else {
                stopped.push(tab.id);
            }
        }
        for id in stopped {
            self.stop_idle_group(id);
        }
        if let Some((id, backend, cmd)) = save {
            self.request(ctx, Job::IdleSave(id, backend), backend, &cmd);
            if self.job.is_none()
                && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id)
            {
                tab.last_input = Some(now);
                ctx.request_repaint_after(IDLE_LIMIT);
            }
        }
    }

    fn stop_idle_group(&mut self, owner: u64) {
        for tab in &mut self.tabs {
            if tab.id == owner || tab.agent_owner == Some(owner) {
                tab.stop_for_idle();
            }
        }
    }

    fn can_reconnect_tab(&self, index: usize) -> bool {
        if index >= self.tabs.len() {
            return false;
        }
        let owner = self.agent_owner_index(index);
        self.tabs[owner].reconnect_token.is_some()
            || (owner != index && self.tabs[owner].session.is_some())
    }

    fn restart_tab(&mut self, ctx: &egui::Context, index: usize) {
        let tab = &self.tabs[index];
        if self.job.is_some() || tab.restart_message.is_none() || tab.started.is_some() {
            return;
        }
        let owner = self.agent_owner_index(index);
        if owner != index && self.tabs[owner].session.is_some() {
            self.tabs[index].started = Some(Instant::now());
        } else {
            let owner_id = self.tabs[owner].id;
            let now = Instant::now();
            for tab in &mut self.tabs {
                if tab.id == owner_id
                    || (tab.agent_owner == Some(owner_id) && tab.restart_message.is_some())
                {
                    tab.started = Some(now);
                    tab.error = None;
                }
            }
            let tab = &self.tabs[owner];
            if let Some(token) = &tab.reconnect_token {
                let repaint = ctx.clone();
                let result = Session::takeover(
                    tab.connection.host.trim(),
                    tab.connection.key.as_deref(),
                    token,
                    move || repaint.request_repaint(),
                );
                self.tabs[owner].attach_restart(result);
                ctx.request_repaint();
                return;
            }
            if let Some(profile) = &tab.profile
                && tab.agent_ports.is_some()
            {
                self.request(
                    ctx,
                    Job::RestartAgentMedia(owner_id),
                    tab.backend,
                    &format!("agent-prepare-media {profile}"),
                );
            }
            if self.job.is_none() {
                self.launch_restart(ctx, owner);
            }
        }
        ctx.request_repaint();
    }

    fn launch_restart(&mut self, ctx: &egui::Context, index: usize) {
        let tab = &mut self.tabs[index];
        let size = if tab.size == [0, 0] {
            rfb::Resolution::FALLBACK
        } else {
            rfb::Resolution::fit(f32::from(tab.size[0]), f32::from(tab.size[1]))
        };
        let empty = session::StartPage::Url(String::new());
        let page = if tab.profile.is_some() {
            &empty
        } else {
            tab.launch_page.as_ref().unwrap_or(&empty)
        };
        let repaint = ctx.clone();
        tab.attach_restart(Session::start_profile(
            tab.connection.host.trim(),
            tab.connection.key.as_deref(),
            size,
            tab.profile.as_deref(),
            page,
            if tab.agent_ports.is_some() {
                settings::BrowserSettings::default()
            } else {
                settings::BrowserSettings {
                    engine: tab.browser,
                    ..self.browser
                }
            },
            move || repaint.request_repaint(),
        ));
        ctx.request_repaint();
    }

    fn poll_restarting_views(&mut self, ctx: &egui::Context) {
        for index in 0..self.tabs.len() {
            let tab = &self.tabs[index];
            if tab.restart_message.is_none() || tab.started.is_none() || tab.session.is_some() {
                continue;
            }
            let Some(owner_id) = tab.agent_owner else {
                continue;
            };
            let Some(owner) = self.tabs.iter().find(|owner| owner.id == owner_id) else {
                continue;
            };
            let session = match &owner.session {
                Some(session) if owner.ran => session,
                Some(_) => continue,
                None if owner.started.is_some() => continue,
                None => {
                    self.tabs[index].attach_restart(Err(std::io::Error::other(
                        "The parent Agent could not restart.",
                    )));
                    ctx.request_repaint();
                    continue;
                }
            };
            let repaint = ctx.clone();
            let result = if let (Some(display), Some((directory, name))) =
                (tab.file_editor, &tab.editor_file)
            {
                Session::agent_editor(
                    tab.connection.host.trim(),
                    tab.connection.key.as_deref(),
                    &session.token,
                    &files::FileEditor {
                        directory: directory.clone(),
                        name: name.clone(),
                    },
                    display,
                    move || repaint.request_repaint(),
                )
            } else {
                Session::agent_view(
                    tab.connection.host.trim(),
                    tab.connection.key.as_deref(),
                    &session.token,
                    tab.agent_view,
                    move || repaint.request_repaint(),
                )
            };
            self.tabs[index].attach_restart(result);
            ctx.request_repaint();
        }
    }

    fn sync_audio(&mut self, ctx: &egui::Context) {
        for tab in &mut self.tabs {
            if !tab.has_audio() {
                continue;
            }
            let live = tab.session.as_ref().filter(|session| {
                let view = session.view.lock().unwrap();
                view.error.is_none() && (tab.ran || view.frame.is_some())
            });
            let Some(session) = live.filter(|_| !tab.muted) else {
                tab.audio = None;
                continue;
            };
            if tab.audio.is_some() || tab.audio_error.is_some() {
                continue;
            }
            let repaint = ctx.clone();
            match audio::Audio::start(
                tab.connection.host.trim(),
                tab.connection.key.as_deref(),
                &session.token,
                tab.volume.unwrap_or(100),
                move || repaint.request_repaint(),
            ) {
                Ok(audio) => tab.audio = Some(audio),
                Err(error) => tab.audio_error = Some(error.to_string()),
            }
        }
    }

    #[cfg(test)]
    fn add_tab(&mut self, ctx: &egui::Context) {
        self.open_tab(ctx, Backend::Primary, None, None);
    }

    fn connection(&self, backend: Backend) -> Connection {
        match backend {
            Backend::Primary => Connection {
                host: self.host.clone(),
                key: self.identity.clone(),
            },
            Backend::Secondary => self.secondary.clone(),
        }
    }

    fn open_tab(
        &mut self,
        ctx: &egui::Context,
        backend: Backend,
        entry: Option<saved::Entry>,
        address: Option<session::StartPage>,
    ) {
        let connection = self.connection(backend);
        if self.tabs.len() >= MAX_TABS {
            return;
        }
        if connection.host.trim().is_empty() {
            self.edit_settings(ctx);
            return;
        }
        if let Some(index) = entry.as_ref().and_then(|entry| {
            self.tabs.iter().position(|tab| {
                tab.backend == backend
                    && tab.profile.as_ref() == Some(&entry.id)
                    && tab.session.is_some()
            })
        }) {
            self.activate_open_tab(ctx, index);
            return;
        }
        let repaint = ctx.clone();
        let pixels_per_point = ctx.pixels_per_point();
        let mut size = ctx
            .input(|input| input.viewport().monitor_size)
            .map(|points| {
                rfb::Resolution::fit(points.x * pixels_per_point, points.y * pixels_per_point)
            })
            .unwrap_or(rfb::Resolution::FALLBACK);
        let agent_ports = match &address {
            Some(session::StartPage::Agent(_, ports, _)) => Some(ports.clone()),
            _ => entry.as_ref().and_then(|entry| entry.agent_ports.clone()),
        };
        let file_manager = matches!(&address, Some(session::StartPage::Agent(_, _, true)))
            || entry.as_ref().is_some_and(|entry| entry.file_manager);
        let codex = matches!(&address, Some(session::StartPage::Agent(image, _, _)) if image == "codex")
            || entry.as_ref().is_some_and(|entry| entry.codex);
        let application = matches!(
            &address,
            Some(session::StartPage::Agent(image, _, _)) if image == "application"
        ) || entry.as_ref().is_some_and(|entry| entry.application);
        if file_manager {
            size = rfb::Resolution::FALLBACK;
        } else if codex {
            size = rfb::Resolution(2560, 1440);
        }
        let start = address.unwrap_or_else(|| {
            session::StartPage::Url(if agent_ports.is_some() {
                String::new()
            } else {
                self.startup_page.clone()
            })
        });
        let browser = if agent_ports.is_some() {
            settings::BrowserSettings::default()
        } else {
            settings::BrowserSettings {
                engine: entry
                    .as_ref()
                    .map_or(self.browser.engine, |entry| entry.browser),
                ..self.browser
            }
        };
        match Session::start_profile(
            connection.host.trim(),
            connection.key.as_deref(),
            size,
            entry.as_ref().map(|entry| entry.id.as_str()),
            &start,
            browser,
            move || repaint.request_repaint(),
        ) {
            Ok(session) => {
                self.next_id += 1;
                let title = entry.as_ref().map_or_else(
                    || format!("Tab {}", self.next_id),
                    |entry| entry.title.clone(),
                );
                let volume = entry
                    .as_ref()
                    .and_then(|entry| settings::tab_volume(connection.host.trim(), &entry.id));
                self.tabs.push(Tab {
                    id: self.next_id,
                    title,
                    volume,
                    browser: browser.engine,
                    backend,
                    agent_ports,
                    codex,
                    tab_resolution: if codex {
                        TabResolution::Qhd
                    } else {
                        TabResolution::MatchTile
                    },
                    agent_view: if application {
                        AgentView::Desktop
                    } else if file_manager {
                        AgentView::Files
                    } else if codex {
                        AgentView::Codex
                    } else {
                        AgentView::Freebuff
                    },
                    connection,
                    launch_page: entry.is_none().then_some(start),
                    profile: entry.map(|entry| entry.id),
                    session: Some(session),
                    size: [size.0, size.1],
                    started: Some(Instant::now()),
                    ..Default::default()
                });
                self.present_new_tab(!self.workspace_state.applying);
                if let Some(tab) = self.tabs.last()
                    && let Some(key) = self.workspace_key(tab)
                {
                    self.unminimize_workspace(&key.host, &key.profile);
                }
                self.error = None;
                ctx.request_repaint();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn close_tab(&mut self, index: usize) {
        if !self.quitting
            && let Some(key) = self.workspace_key(&self.tabs[index])
        {
            self.workspace_state
                .closed(&key, self.tabs[index].agent_owner.is_none());
        }
        let closed = self.tabs[index].id;
        let active = self.tabs.get(self.active).map(|tab| tab.id);
        self.tabs
            .retain(|tab| tab.id != closed && tab.agent_owner != Some(closed));
        self.active = self
            .tabs
            .iter()
            .position(|tab| Some(tab.id) == active)
            .unwrap_or_else(|| {
                index
                    .saturating_sub(1)
                    .min(self.tabs.len().saturating_sub(1))
            });
        self.select_docked_fallback();
    }

    fn select_docked_fallback(&mut self) {
        if self
            .tabs
            .get(self.active)
            .is_none_or(|tab| tab.detached.is_some())
        {
            if let Some(index) = self.tabs.iter().position(|tab| tab.detached.is_none()) {
                self.active = index;
            } else {
                self.home = true;
            }
        }
    }

    fn agent_owner_index(&self, index: usize) -> usize {
        self.tabs[index]
            .agent_owner
            .and_then(|id| self.tabs.iter().position(|tab| tab.id == id))
            .unwrap_or(index)
    }

    fn open_file_editor(&mut self, ctx: &egui::Context, index: usize, editor: files::FileEditor) {
        let preferred_display = self.workspace_state.editor_display.take();
        let owner = &self.tabs[self.agent_owner_index(index)];
        if self.tabs.len() >= MAX_TABS {
            self.error = Some("Close a tab before opening Vim.".into());
            return;
        }
        let (Some(session), Some(ports)) = (&owner.session, &owner.agent_ports) else {
            return;
        };
        let available = |display: &u16| {
            !self.tabs.iter().any(|tab| {
                tab.agent_owner == Some(owner.id)
                    && tab.file_editor == Some(*display)
                    && tab.session.is_some()
            })
        };
        let Some(display) = preferred_display
            .filter(|display| (103..=127).contains(display) && available(display))
            .or_else(|| (103..=127).find(available))
        else {
            self.error =
                Some("Close a Vim tab before opening another editor for this Agent.".into());
            return;
        };
        let repaint = ctx.clone();
        match Session::agent_editor(
            owner.connection.host.trim(),
            owner.connection.key.as_deref(),
            &session.token,
            &editor,
            display,
            move || repaint.request_repaint(),
        ) {
            Ok(session) => {
                self.error = None;
                self.next_id += 1;
                self.tabs.push(Tab {
                    id: self.next_id,
                    backend: owner.backend,
                    connection: owner.connection.clone(),
                    title: format!("SH Terminal · {}", editor.name),
                    agent_ports: Some(ports.clone()),
                    codex: owner.codex,
                    agent_view: AgentView::Shell,
                    agent_owner: Some(owner.id),
                    agent_parent_title: Some(owner.title.clone()),
                    file_editor: Some(display),
                    editor_file: Some((editor.directory.clone(), editor.name.clone())),
                    always_on: owner.always_on,
                    session: Some(session),
                    started: Some(Instant::now()),
                    ..Default::default()
                });
                if !self.detach_new_tab() {
                    self.select_tab(self.tabs.len() - 1);
                }
                ctx.request_repaint();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn open_agent_view(&mut self, ctx: &egui::Context, index: usize, kind: AgentView) {
        let owner = &self.tabs[self.agent_owner_index(index)];
        let owner_id = owner.id;
        if let Some(existing) = self.tabs.iter().position(|tab| {
            (tab.id == owner_id || tab.agent_owner == Some(owner_id))
                && tab.agent_view == kind
                && tab.file_editor.is_none()
                && (tab.session.is_some() || tab.restart_message.is_some())
        }) {
            self.activate_open_tab(ctx, existing);
            if !self.workspace_state.applying {
                self.restart_tab(ctx, existing);
            }
            return;
        }
        if self.tabs.len() >= MAX_TABS {
            self.error = Some("Close a tab before opening another view.".into());
            return;
        }
        let (Some(session), Some(ports)) = (&owner.session, &owner.agent_ports) else {
            return;
        };
        let connection = owner.connection.clone();
        let repaint = ctx.clone();
        match Session::agent_view(
            connection.host.trim(),
            connection.key.as_deref(),
            &session.token,
            kind,
            move || repaint.request_repaint(),
        ) {
            Ok(session) => {
                self.next_id += 1;
                self.tabs.push(Tab {
                    id: self.next_id,
                    backend: owner.backend,
                    connection,
                    title: kind.label().into(),
                    agent_ports: Some(ports.clone()),
                    codex: owner.codex,
                    tab_resolution: owner.tab_resolution,
                    agent_view: kind,
                    agent_owner: Some(owner_id),
                    agent_parent_title: Some(owner.title.clone()),
                    always_on: owner.always_on,
                    session: Some(session),
                    started: Some(Instant::now()),
                    ..Default::default()
                });
                if !self.detach_new_tab() {
                    self.select_tab(self.tabs.len() - 1);
                }
                ctx.request_repaint();
            }
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn present_new_tab(&mut self, focus: bool) {
        if self.detach_new_tab() || !focus {
            return;
        }
        let index = self.tabs.len() - 1;
        if self.active != index
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.blur();
        }
        if !self.workspace_state.applying {
            self.workspace_state.focus_pending = false;
        }
        self.active = index;
        self.home = false;
    }

    fn detach_new_tab(&mut self) -> bool {
        if !self.open_tabs_detached || self.workspace_state.applying {
            return false;
        }
        let tab = self.tabs.last_mut().unwrap();
        tab.detached = Some(DetachedWindow::new(workspace::DetachedSettings::default()));
        tab.snap = None;
        self.workspace_state.focus_pending = false;
        true
    }

    fn activate_open_tab(&mut self, ctx: &egui::Context, index: usize) {
        let tab = &self.tabs[index];
        if tab.detached.is_some() {
            ctx.send_viewport_cmd_to(
                Self::floating_viewport(tab.id),
                egui::ViewportCommand::Focus,
            );
        } else {
            self.select_tab(index);
        }
    }

    fn select_tab(&mut self, index: usize) {
        if !self.workspace_state.applying {
            self.workspace_state.focus_pending = false;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.blur();
        }
        self.active = index;
        self.home = false;
        self.tabs[index].clipboard_error = None;
        if self.tabs[index].terminal_view().is_some() && self.tabs[index].session.is_some() {
            self.address_tab = Some(self.tabs[index].id);
            self.browser_address.clear();
        }
    }

    fn settings_viewport() -> egui::ViewportId {
        egui::ViewportId::from_hash_of("Rectangle Settings")
    }

    fn edit_settings(&mut self, ctx: &egui::Context) {
        if self.settings_edit.is_some() {
            ctx.send_viewport_cmd_to(Self::settings_viewport(), egui::ViewportCommand::Focus);
            return;
        }
        let path = |key: &Option<std::path::PathBuf>| {
            key.as_ref()
                .map_or_else(String::new, |p| p.to_string_lossy().into_owned())
        };
        self.settings_edit = Some(SettingsEdit {
            host: self.host.clone(),
            key: path(&self.identity),
            secondary: self.secondary.host.clone(),
            secondary_key: path(&self.secondary.key),
            startup_page: self.startup_page.clone(),
            browser: self.browser,
            open_tabs_detached: self.open_tabs_detached,
            section: if self.host.is_empty() && self.secondary.host.is_empty() {
                SettingsSection::Connections
            } else {
                SettingsSection::Startup
            },
            error: None,
        });
    }

    fn request(&mut self, ctx: &egui::Context, job: Job, backend: Backend, request: &str) {
        self.request_with_input(ctx, job, backend, request, None);
    }

    fn request_with_input(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        backend: Backend,
        request: &str,
        input: Option<Vec<u8>>,
    ) {
        if self.job.is_some() {
            return;
        }
        self.error = None;
        let repaint = ctx.clone();
        let connection = self.connection(backend);
        match saved::run_with_input(
            connection.host.trim(),
            connection.key.as_deref(),
            request,
            input,
            move || repaint.request_repaint(),
        ) {
            Ok(task) => self.job = Some((job, task)),
            Err(error) => {
                self.quitting = false;
                self.error = Some(error.to_string());
            }
        }
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let backend = self.library_host;
        if self.job.is_none() && !self.connection(backend).host.trim().is_empty() {
            self.library_loaded = Some(backend);
            self.request(ctx, Job::List(backend), backend, "list-v2");
        }
    }

    fn poll_job(&mut self, ctx: &egui::Context) {
        use std::sync::mpsc::TryRecvError;
        let Some((_, rx)) = &self.job else {
            return;
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(std::io::Error::other("Saved session request disconnected"))
            }
        };
        let (job, _) = self.job.take().unwrap();
        let previous_applying = self.workspace_state.applying;
        if let Job::PrepareAgentMedia(backend, entry, _) = &job
            && self
                .workspace_state
                .is_opening(&self.connection(*backend).host, &entry.id)
        {
            self.workspace_state.applying = true;
        }
        let idle_id = match &job {
            Job::IdleSave(id, _) => Some(*id),
            _ => None,
        };
        let result = match job {
            Job::CloneTab(backend) => result.and_then(|data| {
                let mut entries = saved::parse(&data)?;
                let entry = entries
                    .pop()
                    .filter(|_| entries.is_empty())
                    .ok_or_else(|| {
                        std::io::Error::other("The server did not return the cloned tab.")
                    })?;
                match backend {
                    Backend::Primary => &mut self.entries,
                    Backend::Secondary => &mut self.secondary_entries,
                }
                .push(entry.clone());
                if !self.quitting {
                    self.open_tab(ctx, backend, Some(entry), None);
                }
                Ok(())
            }),
            Job::SavedName(mut draft) => {
                let result = result.and_then(|data| {
                    let entries = match draft.backend {
                        Backend::Primary => &mut self.entries,
                        Backend::Secondary => &mut self.secondary_entries,
                    };
                    if draft.clone {
                        let mut cloned = saved::parse(&data)?;
                        let entry = cloned
                            .pop()
                            .filter(|entry| cloned.is_empty() && entry.id != draft.entry.id)
                            .ok_or_else(|| {
                                std::io::Error::other("The server did not return the cloned tab.")
                            })?;
                        entries.push(entry);
                    } else {
                        if data.trim() != "OK" {
                            return Err(std::io::Error::other(
                                "The server did not confirm the rename.",
                            ));
                        }
                        let name = draft.name.trim();
                        if let Some(entry) =
                            entries.iter_mut().find(|entry| entry.id == draft.entry.id)
                        {
                            entry.title = name.into();
                        }
                        let owner = self
                            .tabs
                            .iter_mut()
                            .find(|tab| {
                                tab.backend == draft.backend
                                    && tab.profile.as_deref() == Some(&draft.entry.id)
                            })
                            .map(|tab| {
                                tab.title = name.into();
                                tab.id
                            });
                        if let Some(owner) = owner {
                            for tab in self
                                .tabs
                                .iter_mut()
                                .filter(|tab| tab.agent_owner == Some(owner))
                            {
                                tab.agent_parent_title = Some(name.into());
                            }
                        }
                    }
                    Ok(())
                });
                if let Err(error) = result {
                    draft.error = Some(error.to_string());
                    if !self.quitting {
                        self.dialog = Some(Dialog::SavedName(draft));
                    }
                    self.quitting = false;
                }
                Ok(())
            }
            Job::OpenPreview(id) => result.and_then(|report| {
                if !self.quitting
                    && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id)
                    && let Some(session) = &tab.session
                    && let Some(port) = tab.agent_ports.as_ref().and_then(Ports::first)
                {
                    if let Some(url) = preview::published_url(&report, port) {
                        preview::open_brave(&url)?;
                        tab.preview = None;
                    } else if let Some(preview) = &tab.preview {
                        preview.open_brave()?;
                    } else {
                        let preview = preview::Preview::start(
                            tab.connection.host.trim(),
                            tab.connection.key.as_deref(),
                            &session.token,
                        )?;
                        preview.open_brave()?;
                        tab.preview = Some(preview);
                    }
                }
                Ok(())
            }),
            Job::AgentInfo(info, title) => result.map(|data| {
                if !self.quitting {
                    self.dialog = Some(Dialog::AgentInfo(info, title, data));
                }
            }),
            Job::AgentMemory(tab) => result.and_then(|data| {
                let data = AgentMemory::parse(&data)?;
                if !self.quitting {
                    self.dialog = Some(Dialog::AgentMemory(AgentMemoryDraft {
                        tab,
                        mib: data.limit.div_ceil(AgentMemory::MIB),
                        data,
                        error: None,
                    }));
                }
                Ok(())
            }),
            Job::SetAgentMemory(mut draft) => {
                if let Err(error) = result.and_then(|data| AgentMemory::parse(&data))
                    && !self.quitting
                {
                    draft.error = Some(error.to_string());
                    self.dialog = Some(Dialog::AgentMemory(draft));
                }
                Ok(())
            }
            Job::BuildAgent(backend, image, name, ports, slot) => result.map(|_| {
                if !self.quitting {
                    let count = self.tabs.len();
                    self.launch_agent(ctx, backend, &image, &name, &ports, false);
                    self.place_new_tab(count, slot);
                }
            }),
            Job::OpenSaved(backend, entry, slot, true)
                if result.as_ref().is_err_and(|error| {
                    error
                        .to_string()
                        .contains("Invalid Rectangle display resolution.")
                }) =>
            {
                self.request(
                    ctx,
                    Job::OpenSaved(backend, entry, slot, false),
                    backend,
                    "parked-list",
                );
                Ok(())
            }
            Job::OpenSaved(backend, entry, slot, takeover) => result.and_then(|data| {
                let list = saved::parse_parked(&data)?;
                if !self.quitting {
                    if let Some(index) = self.tabs.iter().position(|tab| {
                        tab.backend == backend
                            && tab.profile.as_deref() == Some(&entry.id)
                            && (tab.session.is_some() || tab.restart_message.is_some())
                    }) {
                        if self.tabs[index].restart_message.is_some() {
                            self.activate_open_tab(ctx, index);
                            self.restart_tab(ctx, index);
                        } else if self.tabs[index].detached.is_some() {
                            self.activate_open_tab(ctx, index);
                        } else if let Some(slot) = slot {
                            let id = self.tabs[index].id;
                            self.place_in_vacant_tile(id, slot);
                        } else {
                            self.select_tab(index);
                        }
                    } else if let Some(mut parked) = list
                        .into_iter()
                        .find(|item| item.profile.as_deref().unwrap_or(&item.token) == entry.id)
                    {
                        parked.profile = Some(entry.id);
                        let count = self.tabs.len();
                        self.resume_parked(ctx, backend, parked, takeover);
                        self.place_new_tab(count, slot);
                    } else if entry.agent_ports.is_some() {
                        let command = format!("agent-prepare-media {}", entry.id);
                        self.request(
                            ctx,
                            Job::PrepareAgentMedia(backend, entry, slot),
                            backend,
                            &command,
                        );
                    } else {
                        let count = self.tabs.len();
                        self.open_tab(ctx, backend, Some(entry), None);
                        self.place_new_tab(count, slot);
                    }
                }
                Ok(())
            }),
            Job::PrepareAgentMedia(backend, entry, slot) => {
                if !self.quitting {
                    let problem = match result {
                        Ok(reply) if reply.trim() == "RECTSMBPREP1" => None,
                        Ok(_) => Some("The server did not confirm SMB preparation.".into()),
                        Err(error)
                            if error
                                .to_string()
                                .contains("Invalid Rectangle display resolution.") =>
                        {
                            None
                        }
                        Err(error) => Some(error.to_string()),
                    };
                    let count = self.tabs.len();
                    self.open_tab(ctx, backend, Some(entry), None);
                    self.place_new_tab(count, slot);
                    if let Some(error) = problem {
                        self.error = Some(format!("SMB is still pending: {error}"));
                    }
                }
                Ok(())
            }
            Job::List(backend) => {
                let result =
                    result
                        .and_then(|data| saved::parse(&data))
                        .map(|list| match backend {
                            Backend::Primary => self.entries = list,
                            Backend::Secondary => self.secondary_entries = list,
                        });
                if result.is_ok() && !self.quitting && backend == self.library_host {
                    self.request(ctx, Job::ParkedList(backend), backend, "parked-list");
                }
                result
            }
            Job::ParkedList(backend) => {
                result
                    .and_then(|data| saved::parse_parked(&data))
                    .map(|list| {
                        if self.library_host == backend {
                            self.parked = list;
                        }
                    })
            }
            Job::Park(id, backend, minimized) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other("The host did not confirm parking."));
                }
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    if minimized {
                        self.remember_minimized(index);
                    }
                    self.close_tab(index);
                }
                if self.quitting {
                    ctx.request_repaint();
                } else {
                    self.library_host = backend;
                    self.parked.clear();
                    self.refresh(ctx);
                }
                Ok(())
            }),
            Job::StopParked(backend) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other(
                        "The host did not confirm stopping the parked session.",
                    ));
                }
                self.request(ctx, Job::ParkedList(backend), backend, "parked-list");
                Ok(())
            }),
            Job::Close(id, backend) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other(
                        "The server did not confirm the close",
                    ));
                }
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.close_tab(index);
                }
                if !self.quitting {
                    self.request(ctx, Job::List(backend), backend, "list-v2");
                }
                Ok(())
            }),
            Job::IdleSave(id, backend) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other(
                        "The server did not confirm the idle session was saved",
                    ));
                }
                self.stop_idle_group(id);
                if !self.quitting {
                    self.request(ctx, Job::List(backend), backend, "list-v2");
                }
                Ok(())
            }),
            Job::RestartAgentMedia(id) => {
                if !self.quitting
                    && let Some(index) = self.tabs.iter().position(|tab| tab.id == id)
                {
                    self.launch_restart(ctx, index);
                    if let Err(problem) = result {
                        self.error = Some(format!("SMB is still pending: {problem}"));
                    }
                }
                Ok(())
            }
            Job::AlwaysOn(id, enabled) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other(
                        "The server did not confirm Always on.",
                    ));
                }
                for tab in self
                    .tabs
                    .iter_mut()
                    .filter(|tab| tab.id == id || tab.agent_owner == Some(id))
                {
                    tab.always_on = enabled;
                    tab.last_input = Some(Instant::now());
                }
                Ok(())
            }),
            Job::Forget(backend) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other("The server did not confirm deletion"));
                }
                self.request(ctx, Job::List(backend), backend, "list-v2");
                Ok(())
            }),
            Job::StartupPorts(backend, entry, input) => {
                if result.as_ref().is_ok_and(|reply| reply.trim() == "OK") {
                    let entries = match backend {
                        Backend::Primary => &mut self.entries,
                        Backend::Secondary => &mut self.secondary_entries,
                    };
                    if let Some(item) = entries.iter_mut().find(|item| item.id == entry.id) {
                        item.agent_ports = entry.agent_ports;
                    }
                } else if !self.quitting {
                    let error = result.err().map_or_else(
                        || "The server did not confirm the startup ports.".to_owned(),
                        |error| error.to_string(),
                    );
                    self.dialog = Some(Dialog::StartupPorts(backend, entry, input, Some(error)));
                }
                Ok(())
            }
            Job::StartupPage(backend, entry) => result.and_then(|data| {
                if data.trim() != "OK" {
                    return Err(std::io::Error::other(
                        "The server did not confirm the startup page change",
                    ));
                }
                let entries = match backend {
                    Backend::Primary => &mut self.entries,
                    Backend::Secondary => &mut self.secondary_entries,
                };
                if let Some(item) = entries.iter_mut().find(|item| item.id == entry.id) {
                    item.startup_page = entry.startup_page;
                }
                Ok(())
            }),
        };
        if let Err(error) = result {
            if let Some(id) = idle_id
                && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == id)
            {
                tab.last_input = Some(Instant::now());
                ctx.request_repaint_after(IDLE_LIMIT);
            }
            self.error = Some(error.to_string());
            self.quitting = false;
        }
        self.workspace_state.applying = previous_applying;
    }

    fn park_tab(&mut self, ctx: &egui::Context, index: usize) {
        let index = self.agent_owner_index(index);
        if self.job.is_none()
            && let Some(tab) = self.tabs.get_mut(index)
            && let Some(session) = &tab.session
        {
            let cmd = format!(
                "park {} {} {}",
                session.token,
                saved::encode(&tab.title),
                tab.snap.map_or("-", Snap::code)
            );
            let (id, backend) = (tab.id, tab.backend);
            tab.blur();
            self.request(ctx, Job::Park(id, backend, !self.quitting), backend, &cmd);
        }
    }

    fn park_on_quit(&mut self, ctx: &egui::Context) {
        if !self.workspace_state.frozen {
            self.freeze_workspace();
        }
        if self.job.is_some() || self.preference_writes.pending() {
            return;
        }
        // A stopped tab has no browser to park. Process the rest one at a time.
        while let Some(index) = self.tabs.len().checked_sub(1) {
            let tab = &mut self.tabs[index];
            if tab.agent_owner.is_some() {
                self.close_tab(index);
                continue;
            }
            tab.poll(ctx, false);
            if tab.session.is_none() {
                self.close_tab(index);
                continue;
            }
            if tab.ran {
                self.park_tab(ctx, index);
            }
            return;
        }
        if let Some(candidate) = self.pending_update.take()
            && let Err(error) = update::install(&candidate)
        {
            self.error = Some(format!("Could not restart to install the update: {error}"));
            self.quitting = false;
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn ask_close(&mut self, ctx: &egui::Context, index: usize) {
        if self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.agent_owner.is_some())
        {
            self.close_tab(index);
            return;
        }
        if self.job.is_none()
            && self.dialog.is_none()
            && let Some(tab) = self.tabs.get_mut(index)
        {
            tab.blur();
            if tab.restart_message.is_some() && tab.session.is_none() {
                self.close_tab(index);
                return;
            }
            if let Some(profile) = &tab.profile {
                if let Some(session) = &tab.session {
                    let (id, backend) = (tab.id, tab.backend);
                    let name = saved::title(&tab.title).expect("tab has a valid title");
                    let cmd = format!("save {} {profile} {}", session.token, saved::encode(name));
                    self.request(ctx, Job::Close(id, backend), backend, &cmd);
                } else {
                    // The remote browser is already gone. Keep its saved profile in Home.
                    self.close_tab(index);
                }
            } else {
                self.dialog = Some(Dialog::Close(tab.id, tab.title.clone()));
            }
        }
    }

    fn launch_agent(
        &mut self,
        ctx: &egui::Context,
        backend: Backend,
        id: &str,
        name: &str,
        ports: &Ports,
        file_manager: bool,
    ) {
        let count = self.tabs.len();
        self.open_tab(
            ctx,
            backend,
            None,
            Some(session::StartPage::Agent(
                id.into(),
                ports.clone(),
                file_manager,
            )),
        );
        if self.tabs.len() > count {
            self.tabs.last_mut().unwrap().title = name.into();
        }
    }

    fn start_new_tab(&mut self, ctx: &egui::Context, draft: NewTab) {
        let count = self.tabs.len();
        let slot = draft.slot;
        if draft.image == 0 {
            self.open_tab(ctx, draft.backend, None, None);
        } else if let Some(name) = saved::title(&draft.name)
            && let Ok(ports) = Ports::parse(if draft.publish_ports {
                &draft.ports
            } else {
                ""
            })
            && (!draft.publish_ports || ports.first().is_some())
        {
            if draft.image <= 3 {
                let flavor = match draft.image {
                    3 => "application",
                    _ if draft.codex => "codex",
                    _ => "demo",
                };
                self.launch_agent(ctx, draft.backend, flavor, name, &ports, draft.image == 2);
            } else if let Some(image) = self.agent_images.get(draft.image - 4).cloned() {
                self.request_with_input(
                    ctx,
                    Job::BuildAgent(
                        draft.backend,
                        image.id.clone(),
                        name.to_owned(),
                        ports,
                        slot,
                    ),
                    draft.backend,
                    &format!("agent-build {}", image.id),
                    Some(image.dockerfile.into_bytes()),
                );
            }
        } else {
            self.dialog = Some(Dialog::NewTab(NewTab {
                error: Some(
                    "Enter a tab name and valid TCP ports if publishing is enabled.".into(),
                ),
                ..draft
            }));
        }
        self.place_new_tab(count, slot);
    }

    fn suggest_port(&self, ctx: &egui::Context, draft: &mut NewTab, ports: &Ports) {
        let connection = self.connection(draft.backend);
        let request = format!("agent-next-port {}", ports.wire());
        let repaint = ctx.clone();
        draft.port_error = None;
        match saved::run(
            connection.host.trim(),
            connection.key.as_deref(),
            &request,
            move || repaint.request_repaint(),
        ) {
            Ok(job) => draft.port_lookup = Some(job),
            Err(error) => draft.port_error = Some(error.to_string()),
        }
    }

    fn poll_port_suggestion(draft: &mut NewTab) {
        let Some(job) = &draft.port_lookup else {
            return;
        };
        let result = match job.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(std::io::Error::other("The port lookup disconnected."))
            }
        };
        draft.port_lookup = None;
        let next = result.and_then(|response| {
            response
                .trim()
                .strip_prefix("RECTAGENTPORT1 ")
                .and_then(|port| port.parse::<u16>().ok())
                .filter(|port| *port >= 4000)
                .ok_or_else(|| std::io::Error::other("The server did not return a free port."))
        });
        match next {
            Ok(port) => {
                if !draft.ports.trim().is_empty() {
                    draft.ports.push_str(", ");
                }
                draft.ports.push_str(&port.to_string());
            }
            Err(error) => draft.port_error = Some(error.to_string()),
        }
    }

    fn show_new_tab(&mut self, ctx: &egui::Context, draft: &mut NewTab) -> u8 {
        let mut choice = 0;
        egui::Window::new("New tab · Choose image")
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false).resizable(false)
            .show(ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 70.0).clamp(325.0, 615.0));
                ui.horizontal(|ui| {
                    ui.label("Run on");
                    for backend in [Backend::Primary, Backend::Secondary] {
                        let label = if self.connection(backend).host.is_empty() {
                            format!("{} (not configured)", backend.name(""))
                        } else { backend.name(&self.host).to_owned() };
                        if ui.selectable_value(&mut draft.backend, backend, label).changed() {
                            draft.port_lookup = None;
                            draft.port_error = None;
                        }
                    }
                });
                let names: Vec<_> = ["Browser", "Agent", "File Manager", "Application"].into_iter().chain(self.agent_images.iter().map(|image| image.name.as_str())).collect();
                ui.horizontal(|ui| {
                    ui.label("Image");
                    egui::ComboBox::from_id_salt("new-tab-image")
                        .selected_text(names.get(draft.image).copied().unwrap_or("Browser"))
                        .show_ui(ui, |ui| {
                            for (index, name) in names.iter().enumerate() {
                                if ui.selectable_value(&mut draft.image, index, *name).changed() {
                                    draft.dockerfile = None;
                                    draft.copy_name.clear();
                                    draft.error = None;
                                }
                            }
                        });
                    if ui.button(if matches!(draft.image, 0 | 3) { "View Dockerfile" } else { "Edit Dockerfile" }).clicked() {
                        draft.dockerfile = Some(match draft.image {
                            0 => images::BROWSER.to_owned(),
                            1 | 2 if draft.codex => images::CODEX.to_owned(),
                            1 | 2 => images::AGENT.to_owned(),
                            3 => images::APPLICATION.to_owned(),
                            index => self.agent_images[index - 4].dockerfile.clone(),
                        });
                    }
                });
                if draft.image != 0 {
                    Self::poll_port_suggestion(draft);
                    if draft.image <= 2 {
                        ui.horizontal(|ui| {
                            ui.label("Agent app");
                            let freebuff = ui.selectable_value(&mut draft.codex, false, "Freebuff").changed();
                            let codex = ui.selectable_value(&mut draft.codex, true, "ChatGPT Codex").changed();
                            if freebuff || codex {
                                draft.dockerfile = None;
                            }
                        });
                    }
                    ui.label(match draft.image {
                        2 => "Agent workspace in a file explorer",
                        3 => "Debian desktop with Wine and Agent coding tools",
                        _ if draft.codex => "ChatGPT Codex desktop app · Debian 13",
                        _ => "Alpine terminal with Node.js and Freebuff",
                    });
                    ui.horizontal(|ui| {
                        ui.label("Tab name");
                        ui.add(egui::TextEdit::singleline(&mut draft.name).hint_text("Required"));
                    });
                    if ui.checkbox(&mut draft.publish_ports, "Publish TCP ports").changed() {
                        draft.port_lookup = None;
                        draft.port_error = None;
                    }
                    if draft.publish_ports {
                        ui.horizontal(|ui| {
                            ui.add_enabled(
                                draft.port_lookup.is_none(),
                                egui::TextEdit::singleline(&mut draft.ports).desired_width(220.0).hint_text("4002, 8080"),
                            );
                            let ports = Ports::parse(&draft.ports);
                            if draft.port_lookup.is_some() { ui.spinner(); }
                            if ui.add_enabled(draft.port_lookup.is_none() && ports.is_ok(), egui::Button::new("Add free port")).clicked()
                                && let Ok(ports) = ports
                            {
                                self.suggest_port(ctx, draft, &ports);
                            }
                        });
                        if let Err(error) = Ports::parse(&draft.ports) {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                        if let Some(error) = &draft.port_error {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                    }
                    ui.label(RichText::new("Check Open ports for the host binding. This tab uses the server network outside the Browser VPN.").small().color(MUTED));
                }
                if let Some(file) = &mut draft.dockerfile {
                    ui.separator();
                    let read_only = matches!(draft.image, 0 | 3);
                    ui.label(if read_only { "Dockerfile · read only" } else { "Agent Dockerfile · save changes as a named copy" });
                    egui::ScrollArea::both().max_height((ctx.content_rect().height() - 240.0).clamp(100.0, 330.0)).show(ui, |ui| {
                        ui.add(egui::TextEdit::multiline(file).code_editor().desired_width(ui.available_width()).desired_rows(9).interactive(!read_only));
                    });
                    if !read_only {
                        ui.horizontal(|ui| {
                            ui.add(egui::TextEdit::singleline(&mut draft.copy_name).hint_text("New image name"));
                            if ui.button("Save as new image").clicked() { choice = 2; }
                        });
                    }
                    if ui.button("Close Dockerfile").clicked() { draft.dockerfile = None; }
                }
                if let Some(err) = &draft.error { ui.label(RichText::new(err).color(Color32::LIGHT_RED)); }
                ui.separator();
                ui.horizontal(|ui| {
                    let name = if draft.image > 3 { "Build and open" } else { "Open tab" };
                    let source = match draft.image { 0 => images::BROWSER, 1 | 2 if draft.codex => images::CODEX, 1 | 2 => images::AGENT, 3 => images::APPLICATION, index => &self.agent_images[index - 4].dockerfile };
                    let edits_saved = draft.dockerfile.as_ref().is_none_or(|draft| draft == source);
                    let valid_agent = draft.image == 0 || (saved::title(&draft.name).is_some() && (!draft.publish_ports || Ports::parse(&draft.ports).is_ok_and(|ports| ports.first().is_some())));
                    if ui.add_enabled(self.job.is_none() && edits_saved && valid_agent && self.tabs.len() < MAX_TABS, egui::Button::new(name))
                        .on_disabled_hover_text("Save Dockerfile changes as a new image before opening.").clicked() { choice = 1; }
                    if ui.button("Cancel").clicked() { choice = 3; }
                });
            });
        choice
    }

    fn agent_memory_dialog(&mut self, ctx: &egui::Context, mut draft: AgentMemoryDraft) {
        let Some(tab) = self.tabs.iter().find(|tab| tab.id == draft.tab) else {
            return;
        };
        let Some(session) = &tab.session else {
            self.error = Some("This Agent is no longer running.".into());
            return;
        };
        let gib = |bytes| bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let viewport = egui::ViewportId::from_hash_of("Rectangle memory limit");
        let builder = egui::ViewportBuilder::default()
            .with_title("Agent memory limit")
            .with_inner_size([440.0, 250.0])
            .with_active(true)
            .with_always_on_top()
            .with_resizable(false);
        let action = ctx.show_viewport_immediate(viewport, builder, |ui, _| {
            if ui
                .input(|input| input.viewport().close_requested() || input.key_pressed(Key::Escape))
            {
                return MemoryDialogAction::Close;
            }
            let mut action = MemoryDialogAction::KeepOpen;
            egui::Frame::new().inner_margin(12).show(ui, |ui| {
                ui.label(RichText::new(&tab.title).strong());
                ui.label(format!(
                    "{:.2} GiB used / {:.2} GiB limit · {:.2} GiB host RAM",
                    gib(draft.data.usage),
                    gib(draft.data.limit),
                    gib(draft.data.host_total)
                ));
                ui.horizontal(|ui| {
                    ui.label("New limit");
                    if ui
                        .add(
                            egui::DragValue::new(&mut draft.mib)
                                .range(256..=1_048_576)
                                .suffix(" MiB"),
                        )
                        .changed()
                    {
                        draft.error = None;
                    }
                });
                let validation = draft.data.check_limit(draft.mib);
                if let Err(error) = validation {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                if let Some(error) = &draft.error {
                    ui.colored_label(Color32::LIGHT_RED, error);
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            self.job.is_none() && validation.is_ok(),
                            egui::Button::new("Apply"),
                        )
                        .clicked()
                    {
                        action = MemoryDialogAction::Apply;
                    }
                    if ui
                        .add_enabled(self.job.is_none(), egui::Button::new("Refresh usage"))
                        .clicked()
                    {
                        action = MemoryDialogAction::Refresh;
                    }
                    if ui.button("Close").clicked() {
                        action = MemoryDialogAction::Close;
                    }
                });
            });
            action
        });
        let (job, command) = match action {
            MemoryDialogAction::KeepOpen => {
                self.dialog = Some(Dialog::AgentMemory(draft));
                return;
            }
            MemoryDialogAction::Apply => {
                let command = format!("agent-memory {} {}", session.token, draft.mib);
                (Job::SetAgentMemory(draft), command)
            }
            MemoryDialogAction::Refresh => (
                Job::AgentMemory(draft.tab),
                format!("agent-memory {}", session.token),
            ),
            MemoryDialogAction::Close => {
                ctx.request_repaint();
                return;
            }
        };
        self.request(ctx, job, tab.backend, &command);
        ctx.request_repaint();
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if let Some(mut draft) = self.settings_edit.take() {
            use SettingsSection::{Browser, Connections, Proton, Startup, Updates};
            let update_hosts: Vec<_> = [Backend::Primary, Backend::Secondary]
                .into_iter()
                .map(|backend| self.connection(backend))
                .filter(|connection| !connection.host.trim().is_empty())
                .collect();
            let mut save = false;
            let mut cancel = false;
            let mut update = None;
            let key_path = |draft: &str| {
                (!draft.trim().is_empty()).then(|| std::path::PathBuf::from(draft.trim()))
            };
            let builder = egui::ViewportBuilder::default()
                .with_title("Rectangle Settings")
                .with_inner_size([530.0, 440.0])
                .with_min_inner_size([400.0, 300.0])
                .with_active(true)
                .with_always_on_top();
            ctx.show_viewport_immediate(Self::settings_viewport(), builder, |ui, _| {
                cancel = ui.input(|input| {
                    input.viewport().close_requested() || input.key_pressed(Key::Escape)
                });
                egui::Frame::new().inner_margin(12).show(ui, |ui| {
                    let width = ui.available_width();
                    ui.horizontal_wrapped(|ui| {
                        for (section, label) in [
                            (Startup, "Startup"),
                            (Browser, "Browser"),
                            (Connections, "Connections"),
                            (Proton, "Proton VPN"),
                            (Updates, "Updates"),
                        ] {
                            ui.selectable_value(&mut draft.section, section, label);
                        }
                    });
                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt(draft.section as u8)
                        .max_height((ui.available_height() - 75.0).max(60.0))
                        .show(ui, |ui| match draft.section {
                            Startup => {
                                ui.checkbox(&mut draft.open_tabs_detached, "Opening tabs always begins detached");
                            }
                            Browser => {
                                ui.heading("Default browser container");
                                ui.horizontal_wrapped(|ui| {
                                    ui.selectable_value(&mut draft.browser.engine, settings::Browser::Firefox, "Firefox + uBlock Origin");
                                    ui.selectable_value(&mut draft.browser.engine, settings::Browser::Brave, "Brave + Shields");
                                });
                                ui.label(RichText::new("Applies to new Browser tabs. Saved tabs reopen in their original browser.").color(MUTED));
                                ui.add_space(12.0);
                                ui.heading("Startup page");
                                ui.label(RichText::new("Opens when a new session starts.").color(MUTED));
                                ui.add_space(8.0);
                                ui.label("Website address");
                                ui.add(egui::TextEdit::singleline(&mut draft.startup_page)
                                    .desired_width(width - 24.0)
                                    .hint_text("https://example.com"));
                                ui.label(RichText::new("Leave blank to open the Rectangle welcome page.").color(MUTED));
                                ui.add_space(12.0);
                                ui.heading("Website theme");
                                ui.horizontal(|ui| {
                                    use settings::WebsiteTheme::{Dark, Default, Light};
                                    ui.selectable_value(&mut draft.browser.theme, Default, "Browser default");
                                    ui.selectable_value(&mut draft.browser.theme, Light, "Light");
                                    ui.selectable_value(&mut draft.browser.theme, Dark, "Dark");
                                });
                                ui.label(RichText::new("Applies when a Browser container starts. Save and reopen running sessions to apply it.").color(MUTED));
                                ui.label(RichText::new("Light and Dark require a Rectangle 0.1.4 or newer server.").color(MUTED));
                            }
                            Connections => {
                                ui.heading("SSH connections");
                                ui.label(RichText::new("Rectangle starts on Home. Choose a host when opening a tab.").color(MUTED));
                                let primary_label = Backend::Primary.name(&draft.host).to_owned();
                                for (label, example, host, key) in [
                                    (primary_label.as_str(), "user@host", &mut draft.host, &mut draft.key),
                                    ("Secondary", "user@host", &mut draft.secondary, &mut draft.secondary_key),
                                ] {
                                    ui.add_space(8.0);
                                    design::frame(egui::Color32::from_rgb(22, 24, 30), 10, 12).show(ui, |ui| {
                                        ui.strong(label);
                                        ui.label("SSH host or user@host");
                                        ui.add(egui::TextEdit::singleline(host)
                                            .desired_width(width - 48.0)
                                            .hint_text(example));
                                        ui.label("Private key file path (optional)");
                                        ui.add(egui::TextEdit::singleline(key)
                                            .desired_width(width - 48.0)
                                            .hint_text("Use SSH defaults if blank"));
                                    });
                                }
                            }
                            Proton => self.proton.settings(ui, Backend::Primary.name(&self.host), self.host.trim(), self.identity.as_deref()),
                            Updates => { update = self.updater.show(ui, &update_hosts); }
                        });
                    if let Some(error) = &draft.error {
                        ui.label(RichText::new(error).color(Color32::LIGHT_RED));
                    }
                    ui.add_space(6.0);
                    ui.separator();
                    ui.horizontal(|ui| {
                        if draft.section != Updates {
                            save = ui.add_enabled(self.job.is_none(), egui::Button::new("Save settings")).clicked();
                        }
                        cancel |= ui.button("Close").clicked();
                    });
                });
            });
            if let Some(candidate) = update {
                self.pending_update = Some(candidate);
                self.quitting = true;
                ctx.request_repaint();
                return;
            }
            if save {
                let host = draft.host.trim();
                let secondary = draft.secondary.trim();
                let primary_key = key_path(&draft.key);
                let secondary_key = key_path(&draft.secondary_key);
                let primary_changed = host != self.host || primary_key != self.identity;
                let secondary_changed =
                    secondary != self.secondary.host || secondary_key != self.secondary.key;
                let result = settings::startup_page(&draft.startup_page)
                    .inspect_err(|_| draft.section = Browser)
                    .and_then(|page| {
                        if self.tabs.iter().any(|tab| match tab.backend {
                            Backend::Primary => primary_changed,
                            Backend::Secondary => secondary_changed,
                        }) {
                            draft.section = Connections;
                            return Err(std::io::Error::other(
                                "Close the tabs for the connection you’re changing.",
                            ));
                        }
                        settings::save(
                            host,
                            draft.key.trim(),
                            secondary,
                            draft.secondary_key.trim(),
                            &page,
                            draft.browser,
                            draft.open_tabs_detached,
                        )?;
                        Ok(page)
                    });
                match result {
                    Ok(page) => {
                        self.startup_page = page;
                        self.browser = draft.browser;
                        self.open_tabs_detached = draft.open_tabs_detached;
                        if primary_changed {
                            self.proton = proton::Proton::default();
                            self.primary_memory = memory::HostMeter::default();
                            self.primary_disk = memory::HostMeter::default();
                            self.entries.clear();
                        }
                        if secondary_changed {
                            self.secondary_entries.clear();
                        }
                        self.host = host.to_owned();
                        self.identity = primary_key;
                        self.secondary = Connection {
                            host: secondary.to_owned(),
                            key: secondary_key,
                        };
                        self.error = None;
                        if self.home && (primary_changed || secondary_changed) {
                            self.refresh(ctx);
                        }
                    }
                    Err(error) => {
                        draft.error = Some(error.to_string());
                        self.settings_edit = Some(draft);
                    }
                }
            } else if !cancel {
                self.settings_edit = Some(draft);
            }
            if self.settings_edit.is_none() {
                ctx.request_repaint();
            }
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        if let Dialog::NewTab(mut draft) = dialog {
            match self.show_new_tab(ctx, &mut draft) {
                1 => self.start_new_tab(ctx, draft),
                2 => {
                    let result = images::AgentImage::create(
                        &draft.copy_name,
                        draft.dockerfile.clone().unwrap_or_default(),
                        &self.agent_images,
                    )
                    .and_then(|image| {
                        settings::save_agent_image(&image)?;
                        Ok(image)
                    });
                    match result {
                        Ok(image) => {
                            self.agent_images.push(image);
                            draft.image = self.agent_images.len() + 3;
                            draft.dockerfile = None;
                            draft.copy_name.clear();
                            draft.error = None;
                        }
                        Err(err) => draft.error = Some(err.to_string()),
                    }
                    self.dialog = Some(Dialog::NewTab(draft));
                }
                3 => {}
                _ => self.dialog = Some(Dialog::NewTab(draft)),
            }
            return;
        }
        if let Dialog::AgentMemory(draft) = dialog {
            self.agent_memory_dialog(ctx, draft);
            return;
        }
        let mut choice = 0;
        let heading = match dialog {
            Dialog::AgentInfo(info, ..) => info.label(),
            Dialog::AgentMemory(_) => unreachable!(),
            Dialog::Rename(..) => "Rename tab",
            Dialog::Clone(..) => "Clone tab",
            Dialog::SavedName(ref draft) => draft.label(),
            Dialog::Close(..) => "Close tab",
            Dialog::Forget(..) => "Delete saved session",
            Dialog::StopParked(..) => "Stop parked session",
            Dialog::StartupPage(..) => "Saved session startup page",
            Dialog::StartupPorts(..) => "Saved session startup ports",
            Dialog::NewTab(_) => unreachable!(),
        };
        egui::Window::new(heading)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                match &mut dialog {
                    Dialog::AgentInfo(info, title, data) => {
                        ui.label(RichText::new(title.as_str()).strong());
                        if matches!(info, AgentInfo::Ports) {
                            ui.label("TCP listeners and bound UDP sockets. A published port may have no service listening.");
                        }
                        egui::ScrollArea::vertical().max_height(350.0).show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(data.trim()).monospace()).selectable(true));
                        });
                        if ui.button("Close").clicked() || ctx.input(|input| input.key_pressed(Key::Escape)) {
                            choice = 3;
                        }
                        return;
                    }
                    Dialog::AgentMemory(_) | Dialog::NewTab(_) => unreachable!(),
                    Dialog::Rename(_, name) | Dialog::Close(_, name) => {
                        ui.text_edit_singleline(name);
                    }
                    Dialog::Clone(_, name) => {
                        ui.label("Name the new tab");
                        ui.text_edit_singleline(name);
                        ui.label("The source pauses during copying. The clone is saved to Home and opens when ready.");
                    }
                    Dialog::SavedName(draft) => {
                        ui.label(&draft.entry.title);
                        let input = ui.text_edit_singleline(&mut draft.name);
                        if input.changed() {
                            draft.error = None;
                        }
                        if let Some(error) = &draft.error {
                            ui.label(RichText::new(error).color(Color32::LIGHT_RED));
                        }
                    }
                    Dialog::Forget(_, entry) => {
                        let data = if entry.agent_ports.is_some() { "Agent workspace" } else { "browser data" };
                        ui.label(format!("Delete “{}” and its {data}?", entry.title));
                    }
                    Dialog::StopParked(_, entry) => {
                        ui.label(format!(
                            "Stop “{}”? {}",
                            entry.title,
                            if entry.agent_ports.is_some() {
                                "The running terminal will close. An unsaved workspace will be deleted."
                            } else {
                                "Its open page will no longer be resumable."
                            }
                        ));
                        ui.horizontal(|ui| {
                            if ui.button("Stop session").clicked() {
                                choice = 2;
                            }
                            if ui.button("Cancel").clicked() {
                                choice = 3;
                            }
                        });
                        return;
                    }
                    Dialog::StartupPorts(_, entry, ports, error) => {
                        ui.label(RichText::new(&entry.title).strong());
                        ui.label("TCP ports to publish");
                        if ui.add(egui::TextEdit::singleline(ports)
                            .desired_width(360.0)
                            .hint_text("4002, 8080")).changed()
                        {
                            *error = None;
                        }
                        ui.label("Separate ports with commas. Leave blank to publish none.");
                        ui.label("Changes apply the next time the container starts.");
                        let validation = Ports::parse(ports);
                        if let Err(error) = validation {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                        if let Some(error) = error {
                            ui.colored_label(Color32::LIGHT_RED, error);
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(self.job.is_none() && validation.is_ok(), egui::Button::new("Save"))
                                .clicked()
                            {
                                choice = 1;
                            }
                            if ui.button("Cancel").clicked() {
                                choice = 3;
                            }
                        });
                        return;
                    }
                    Dialog::StartupPage(_, entry, page, error) => {
                        ui.label(RichText::new(&entry.title).strong());
                        ui.label("Website address");
                        ui.add(
                            egui::TextEdit::singleline(page)
                                .desired_width(360.0)
                                .hint_text("https://example.com"),
                        );
                        ui.label("Leave blank to use the global startup page.");
                        if let Some(error) = error {
                            ui.label(RichText::new(error.as_str()).color(Color32::LIGHT_RED));
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(self.job.is_none(), egui::Button::new("Save"))
                                .clicked()
                            {
                                choice = 1;
                            }
                            if ui.button("Cancel").clicked() {
                                choice = 3;
                            }
                        });
                        return;
                    }
                }
                if let Dialog::Close(id, _) = &dialog {
                    let agent = self.tabs.iter().any(|tab| tab.id == *id && tab.agent_ports.is_some());
                    ui.label(if agent {
                        "Save to Home to keep the Agent workspace and app data. Park to keep the app and port running."
                    } else {
                        "Save to Home to keep cookies and site data on the server."
                    });
                    if agent && ui.button("Park tab").clicked() {
                        choice = 4;
                    }
                }
                let waiting_for_preferences = self.preference_writes.pending() && (matches!(dialog, Dialog::Close(..) | Dialog::Clone(..))
                        || matches!(&dialog, Dialog::SavedName(draft) if draft.clone));
                if waiting_for_preferences {
                    ui.horizontal(|ui| { ui.spinner(); ui.label("Saving tab settings…"); });
                }
                ui.horizontal(|ui| {
                    match &dialog {
                        Dialog::Rename(_, name) | Dialog::Close(_, name) => {
                            let label = if matches!(dialog, Dialog::Rename(..)) {
                                "Rename"
                            } else {
                                "Save and close"
                            };
                            if ui
                                .add_enabled(saved::title(name).is_some() && !waiting_for_preferences, egui::Button::new(label))
                                .clicked()
                            {
                                choice = 1;
                            }
                        }
                        Dialog::SavedName(draft) => {
                            let enabled = saved::title(&draft.name).is_some() && self.job.is_none() && !waiting_for_preferences;
                            if ui.add_enabled(enabled, egui::Button::new(draft.label())).clicked() {
                                choice = 1;
                            }
                        }
                        Dialog::Clone(id, name) => {
                            let valid = saved::title(name).is_some_and(|name| {
                                self.tabs.iter().any(|tab| tab.id == *id && tab.session.is_some())
                                    && self.tabs.iter().all(|tab| !tab.title.eq_ignore_ascii_case(name))
                            });
                            if ui.add_enabled(valid && self.job.is_none() && self.tabs.len() < MAX_TABS && !waiting_for_preferences, egui::Button::new("Clone")).clicked() {
                                choice = 1;
                            }
                        }
                        _ => {}
                    }
                    if !matches!(dialog, Dialog::Rename(..) | Dialog::Clone(..) | Dialog::SavedName(..)) && ui.add_enabled(!waiting_for_preferences, egui::Button::new("Delete")).clicked() {
                        choice = 2;
                    }
                    if ui.button("Cancel").clicked() {
                        choice = 3;
                    }
                });
            });
        match (choice, dialog) {
            (0, dialog) => self.dialog = Some(dialog),
            (4, Dialog::Close(id, _)) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.park_tab(ctx, index);
                }
            }
            (1, Dialog::Rename(id, name)) => {
                for tab in &mut self.tabs {
                    if tab.id == id {
                        tab.title = name.trim().into();
                    } else if tab.agent_owner == Some(id) {
                        tab.agent_parent_title = Some(name.trim().into());
                    }
                }
            }
            (1, Dialog::SavedName(draft)) => {
                let operation = if draft.clone {
                    "clone-saved"
                } else {
                    "rename-saved"
                };
                let command = format!(
                    "{operation} {} {}",
                    draft.entry.id,
                    saved::encode(draft.name.trim())
                );
                let backend = draft.backend;
                self.request(ctx, Job::SavedName(draft), backend, &command);
            }
            (1, Dialog::Clone(id, name)) => {
                if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id)
                    && let Some(session) = &tab.session
                {
                    let mut request =
                        format!("clone-tab {} {}", session.token, saved::encode(name.trim()));
                    if let Some(page) = tab
                        .navigation
                        .as_ref()
                        .and_then(navigation::Navigation::state)
                        .and_then(|state| settings::startup_page(&state.url).ok())
                        .filter(|page| !page.is_empty())
                    {
                        request.push(' ');
                        request.push_str(&saved::encode(&page));
                    }
                    self.request(ctx, Job::CloneTab(tab.backend), tab.backend, &request);
                }
            }
            (1 | 2, Dialog::Close(id, name)) => {
                let Some(index) = self.tabs.iter().position(|tab| tab.id == id) else {
                    return;
                };
                let tab = &self.tabs[index];
                if let Some(session) = &tab.session {
                    let profile = tab.profile.as_deref().unwrap_or(&session.token);
                    let cmd = if choice == 1 {
                        format!(
                            "save {} {profile} {}",
                            session.token,
                            saved::encode(name.trim())
                        )
                    } else {
                        format!("discard {} {profile}", session.token)
                    };
                    self.request(ctx, Job::Close(id, tab.backend), tab.backend, &cmd);
                } else if choice == 2 {
                    self.close_tab(index);
                } else {
                    self.error = Some("This tab is no longer running. Reopen a previously saved session from Home.".into());
                    self.quitting = false;
                }
            }
            (2, Dialog::Forget(backend, entry)) => self.request(
                ctx,
                Job::Forget(backend),
                backend,
                &format!("forget {}", entry.id),
            ),
            (2, Dialog::StopParked(backend, entry)) => self.request(
                ctx,
                Job::StopParked(backend),
                backend,
                &format!("stop-park {}", entry.token),
            ),
            (1, Dialog::StartupPorts(backend, mut entry, input, _)) => {
                if let Ok(ports) = Ports::parse(&input) {
                    let command = format!("startup-ports {} {}", entry.id, ports.wire());
                    entry.agent_ports = Some(ports);
                    self.request(
                        ctx,
                        Job::StartupPorts(backend, entry, input),
                        backend,
                        &command,
                    );
                }
            }
            (1, Dialog::StartupPage(backend, mut entry, input, _)) => {
                match settings::startup_page(&input) {
                    Ok(page) => {
                        let encoded = if page.is_empty() {
                            "-".into()
                        } else {
                            saved::encode(&page)
                        };
                        let cmd = format!("startup-page {} {encoded}", entry.id);
                        entry.startup_page = page;
                        self.request(ctx, Job::StartupPage(backend, entry), backend, &cmd);
                    }
                    Err(err) => {
                        self.dialog = Some(Dialog::StartupPage(
                            backend,
                            entry,
                            input,
                            Some(err.to_string()),
                        ));
                    }
                }
            }
            _ => self.quitting = false,
        }
    }
}

impl eframe::App for Rectangle {
    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        launch_trace::frame(ui.ctx());
        let outer = ui.available_rect_before_wrap();
        if let Some(texture) = &self.marble {
            design::background(ui, texture, outer);
        }
        let inner = outer.shrink(10.0);
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            self.workspace(ui)
        });
        if !self.quitting {
            self.detached_windows(ui.ctx());
            self.settings_window(ui.ctx());
            self.workspace_state.frozen = false;
            self.persist_workspace();
        }
    }
}

impl Rectangle {
    fn address_bar(
        &mut self,
        ui: &mut egui::Ui,
        width: f32,
        enabled: bool,
    ) -> (Option<bool>, bool) {
        let id = ui.make_persistent_id(("rectangle address", self.address_tab));
        let focused = ui.memory(|memory| memory.has_focus(id));
        let tab = self
            .address_tab
            .and_then(|id| self.tabs.iter().find(|tab| tab.id == id));
        let files = tab.is_some_and(|tab| tab.agent_view == AgentView::Files);
        let file_command = tab.filter(|_| files).and_then(|tab| {
            let session = tab.session.as_ref()?;
            Some(terminal::shell_command(
                tab.connection.host.trim(),
                &session.token,
                tab.explorer.path(),
            ))
        });
        let view = tab.and_then(Tab::terminal_view);
        let watch = tab
            .zip(view.as_deref())
            .and_then(|(tab, mode)| Some((tab, mode, tab.session.as_ref()?)));
        if self.terminal_directory.as_ref().map(|(id, _)| *id) != watch.map(|(tab, _, _)| tab.id) {
            self.terminal_directory = watch.map(|(tab, mode, session)| {
                let repaint = ui.ctx().clone();
                let directory = terminal::WorkingDirectory::start(
                    tab.connection.host.trim(),
                    tab.connection.key.as_deref(),
                    &session.token,
                    mode,
                    move || repaint.request_repaint(),
                )
                .ok();
                (tab.id, directory)
            });
        }
        let enabled = enabled
            && self.job.is_none()
            && (self.address_tab.is_some() || self.tabs.len() < MAX_TABS);
        if let Some((tab, _, session)) = watch {
            self.browser_address = self
                .terminal_directory
                .as_ref()
                .and_then(|(_, directory)| directory.as_ref())
                .and_then(terminal::WorkingDirectory::path)
                .map(|path| {
                    terminal::shell_command(tab.connection.host.trim(), &session.token, &path)
                })
                .unwrap_or_default();
        } else if !focused && self.address_tab.is_some() {
            self.browser_address = if files {
                file_command.clone()
            } else {
                tab.and_then(|tab| tab.navigation.as_ref())
                    .and_then(navigation::Navigation::state)
                    .map(|page| page.url)
            }
            .unwrap_or_default();
        }
        let linked = self.address_tab.is_some();
        let fill = if linked {
            ui.visuals().selection.bg_fill
        } else {
            ui.visuals().extreme_bg_color
        };
        let address = if linked {
            &mut self.browser_address
        } else {
            &mut self.new_tab_address
        };
        let submit = if focused && enabled && view.is_none() {
            ui.input(|input| {
                input.events.iter().find_map(|event| match event {
                    Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } if !modifiers.alt && !modifiers.shift && !modifiers.mac_cmd => {
                        Some(modifiers.ctrl)
                    }
                    _ => None,
                })
            })
        } else {
            None
        };
        let has_address = !address.trim().is_empty()
            && !file_command
                .as_deref()
                .is_some_and(|command| command == address.trim());
        let editor = |ui: &mut egui::Ui, text: &mut dyn egui::TextBuffer| {
            ui.add_enabled(
                enabled,
                egui::TextEdit::singleline(text)
                    .id(id)
                    .background_color(fill)
                    .desired_width(width)
                    .margin(egui::Margin::symmetric(12, 7))
                    .hint_text(if view.is_some() {
                        "SSH command for this terminal"
                    } else if width < 190.0 {
                        "Search or URL"
                    } else {
                        "Search or enter a URL"
                    }),
            )
        };
        let response = if view.is_some() {
            let mut read_only = address.as_str();
            editor(ui, &mut read_only)
        } else {
            editor(ui, address)
        }
        .on_hover_text(if view.is_some() {
            "Copy this command into your local terminal to open a shell in this folder."
        } else if files {
            "Copy this command to open a shell here. To change folders, replace it with an absolute folder path and press Enter."
        } else if self.address_tab.is_some() {
            "Enter navigates this tab. Ctrl+Enter completes a site name."
        } else {
            "Enter opens a new tab. Ctrl+Enter completes a site name."
        });
        self.address_rect = Some(response.rect);
        (
            submit.filter(|_| has_address),
            focused || response.has_focus(),
        )
    }

    fn open_address(&mut self, ctx: &egui::Context, complete: bool) {
        let backend = if self.home {
            self.library_host
        } else {
            self.tabs
                .get(self.active)
                .map_or(self.library_host, |tab| tab.backend)
        };
        if self.connection(backend).host.trim().is_empty() {
            self.error = Some(format!("Configure {} in Settings first.", backend.name("")));
            return;
        }
        let input = if self.address_tab.is_some() {
            self.browser_address.trim()
        } else {
            self.new_tab_address.trim()
        };
        let tab_count = self.tabs.len();
        if input.len() > 2048 || input.chars().any(char::is_control) {
            self.error = Some("Enter a URL or search terms under 2,048 bytes.".into());
            return;
        }
        let wrapped = (complete && settings::is_bare_site_name(input))
            .then(|| format!("https://www.{input}.com"));
        let host = input.split(['/', '?', '#']).next().unwrap_or_default();
        let looks_like_url = input.contains("://")
            || (!input.chars().any(char::is_whitespace)
                && (host.contains('.')
                    || host.starts_with('[')
                    || host.contains(':')
                    || host == "localhost"));
        if let Some(tab) = self
            .address_tab
            .and_then(|id| self.tabs.iter_mut().find(|tab| tab.id == id))
        {
            if tab.terminal_view().is_some() {
                return;
            }
            if tab.agent_view == AgentView::Files {
                if let Some(session) = &tab.session {
                    self.error = tab
                        .explorer
                        .navigate(tab.connection.host.trim(), &session.token, input)
                        .err()
                        .map(|error| error.to_string());
                    if self.error.is_none() {
                        tab.preferences.changed(preferences::Field::Folder);
                        tab.last_input = Some(Instant::now());
                    }
                }
                return;
            }
            let page = if wrapped.is_some() || looks_like_url {
                settings::startup_page(wrapped.as_deref().unwrap_or(input))
            } else {
                let mut search = url::Url::parse("https://duckduckgo.com/").unwrap();
                search.query_pairs_mut().append_pair("q", input);
                Ok(search.into())
            };
            match page {
                Ok(page)
                    if tab.navigation.as_ref().is_some_and(|nav| {
                        nav.state().is_some() && nav.send(format!("navigate {page}"))
                    }) =>
                {
                    tab.last_input = Some(Instant::now());
                    self.error = None;
                }
                Ok(_) => self.error = Some(
                    "Browser controls are unavailable. Save and close this tab, then reopen it."
                        .into(),
                ),
                Err(err) => self.error = Some(err.to_string()),
            }
            return;
        }
        if wrapped.is_some() || looks_like_url {
            match settings::startup_page(wrapped.as_deref().unwrap_or(input)) {
                Ok(page) => self.open_tab(ctx, backend, None, Some(session::StartPage::Url(page))),
                Err(err) => self.error = Some(err.to_string()),
            }
        } else {
            let query = input.split_whitespace().collect::<Vec<_>>().join(" ");
            self.open_tab(ctx, backend, None, Some(session::StartPage::Search(query)));
        }
        if self.tabs.len() > tab_count {
            self.new_tab_address.clear();
        }
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.proton
            .tick(&ctx, self.host.trim(), self.identity.as_deref());
        self.primary_memory.tick(
            &ctx,
            self.host.trim(),
            self.identity.as_deref(),
            memory::HostMetric::Ram,
        );
        self.primary_disk.tick(
            &ctx,
            self.host.trim(),
            self.identity.as_deref(),
            memory::HostMetric::Disk,
        );
        self.poll_job(&ctx);
        self.poll_preferences(&ctx);
        if !self.quitting {
            self.pending_update = None;
            if let Some(candidate) = self.updater.poll() {
                self.pending_update = Some(candidate);
                self.settings_edit = None;
                self.dialog = None;
                self.quitting = true;
            }
        }
        if !ui.input(|i| i.viewport().close_requested()) && !self.quitting {
            self.poll_startup(&ctx);
            self.restore_workspace_tick(&ctx);
        }
        if ui.input(|input| input.viewport().close_requested())
            && (!self.tabs.is_empty() || self.preference_writes.pending())
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.settings_edit = None;
            self.dialog = None;
            self.quitting = true;
        }
        if self.quitting {
            self.park_on_quit(&ctx);
            if self.quitting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Parking tabs before closing…");
                });
                return;
            }
        }
        let visible_backend = if self.home {
            self.library_host
        } else {
            self.tabs
                .get(self.active)
                .map_or(self.library_host, |tab| tab.backend)
        };
        let restoring = self.startup_pending(visible_backend);
        let mut block_input = restoring
            || self.dialog.is_some()
            || self.job.as_ref().is_some_and(|(job, _)| {
                matches!(job, Job::Close(..) | Job::IdleSave(..) | Job::CloneTab(..))
            });
        self.dialogs(&ctx);
        if self.quitting {
            return;
        }
        for tab in &mut self.tabs {
            tab.poll(&ctx, self.home);
        }
        self.poll_restarting_views(&ctx);
        let disconnected: Vec<_> = self
            .tabs
            .iter()
            .filter(|tab| tab.agent_owner.is_none() && tab.session.is_none())
            .map(|tab| tab.id)
            .collect();
        for tab in &mut self.tabs {
            if tab.session.is_some() && tab.agent_owner.is_some_and(|id| disconnected.contains(&id))
            {
                tab.fail_connection("The owning tab disconnected.");
            }
        }
        if !self.quitting {
            self.expire_idle_tabs(&ctx);
        }
        block_input |= self
            .job
            .as_ref()
            .is_some_and(|(job, _)| matches!(job, Job::IdleSave(..)));
        let (fullscreen, toggle_fullscreen) = ui.input(|i| {
            let viewport = i.viewport();
            (
                viewport.fullscreen.unwrap_or(false),
                i.events.iter().any(|event| {
                    matches!(event, Event::Key {
                    key: Key::F11, pressed: true, repeat: false, modifiers, ..
                } if modifiers.is_none())
                }),
            )
        });
        if toggle_fullscreen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
        }
        let (new_shortcut, close_shortcut) = ui.input(|i| {
            let has = |wanted| {
                i.events.iter().any(|event| {
                    matches!(event,
                Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                if *key == wanted && (modifiers.ctrl || modifiers.command) && !modifiers.alt && !modifiers.shift)
                })
            };
            (has(Key::T), has(Key::W))
        });
        let close = (!block_input && !self.home && close_shortcut).then_some(self.active);
        let mut add = !block_input && new_shortcut;
        let mut home = false;
        let mut edit = false;
        let mut tab_action = None;
        let pane_headers = !self.home
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.snap.is_some());
        let mut dropped_tab = None;
        let mut address_submit = None;
        let mut address_focused = false;
        let mut monitor = false;
        let mut disk_monitor = false;
        if !block_input
            && let Some(pos) = ui.input(|input| {
                input
                    .pointer
                    .any_pressed()
                    .then(|| input.pointer.interact_pos())
                    .flatten()
            })
            && !self.address_rect.is_some_and(|rect| rect.contains(pos))
        {
            let tiled = self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.snap.is_some());
            let header = self
                .address_headers
                .iter()
                .find_map(|(id, rect)| rect.contains(pos).then_some(*id));
            let target = header.or_else(|| {
                (!self.home)
                    .then(|| {
                        self.tabs.iter().enumerate().find(|(i, tab)| {
                            (if tiled {
                                tab.snap.is_some()
                            } else {
                                *i == self.active
                            }) && tab.session.is_some()
                                && tab.page_rect.is_some_and(|rect| rect.contains(pos))
                        })
                    })
                    .flatten()
                    .map(|(_, tab)| tab.id)
            });
            if self.address_tab != target {
                self.address_tab = target;
                self.browser_address.clear();
            }
        }
        self.address_headers.clear();
        if self.home
            || !self
                .tabs
                .get(self.active)
                .is_some_and(|tab| Some(tab.id) == self.address_tab && tab.session.is_some())
                && !ui.input(|input| input.pointer.any_pressed())
        {
            if self.address_tab.take().is_some() {
                self.browser_address.clear();
            }
        }
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 7.0);
        design::frame(design::SURFACE, 13, 8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Give the right-aligned row a toolbar-sized height, not the whole viewport.
            let row_size = Vec2::new(ui.available_width(), 34.0);
            ui.allocate_ui_with_layout(
                row_size,
                egui::Layout::right_to_left(egui::Align::Center),
                |ui| {
                    if !self.home
                        && self
                            .tabs
                            .get(self.active)
                            .is_some_and(|tab| tab.backend == Backend::Secondary)
                    {
                        ui.label(
                            RichText::new("Secondary server")
                                .small()
                                .strong()
                                .color(design::ACCENT),
                        );
                    } else {
                        self.proton.badge(ui, !self.host.trim().is_empty());
                    }
                    let compact = ui.available_width() < 560.0;
                    let full_label = if compact {
                        "⛶"
                    } else if fullscreen {
                        "Exit full screen"
                    } else {
                        "Full screen"
                    };
                    if ui
                        .button(full_label)
                        .on_hover_text("Toggle full screen (F11)")
                        .clicked()
                        && !toggle_fullscreen
                    {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(!fullscreen));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        home = ui
                            .selectable_label(self.home || self.tabs.is_empty(), "Home")
                            .clicked();
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            let name = Backend::Primary.name(&self.host);
                            let configured = !self.host.trim().is_empty();
                            monitor = self.primary_memory.show(
                                ui,
                                name,
                                configured,
                                compact,
                                memory::HostMetric::Ram,
                            );
                            disk_monitor = self.primary_disk.show(
                                ui,
                                name,
                                configured,
                                compact,
                                memory::HostMetric::Disk,
                            );
                        });
                        edit = ui.button("Settings").clicked();
                        (address_submit, address_focused) =
                            self.address_bar(ui, ui.available_width(), !block_input);
                    });
                },
            );
        });
        {
            design::frame(Color32::from_rgb(17, 19, 24), 13, 6).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("rectangle tabs")
                    .max_height(36.0)
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            for (index, tab) in self.tabs.iter().enumerate() {
                                if tab.detached.is_some() || (pane_headers && tab.snap.is_some()) {
                                    continue;
                                }
                                let (action, drop, header) = Self::tab_header(
                                    ui,
                                    tab,
                                    TabHeaderLocation::Docked,
                                    !self.home && index == self.active,
                                    block_input,
                                    self.job.is_none(),
                                    &mut self.dragging_tab,
                                );
                                if tab.session.is_some() {
                                    self.address_headers.push((tab.id, header));
                                }
                                if let Some(action) = action {
                                    tab_action = Some((index, action));
                                }
                                if drop.is_some() {
                                    dropped_tab = drop;
                                    self.home = false;
                                }
                            }
                            add |= ui
                                .add_enabled(
                                    !block_input && self.tabs.len() < MAX_TABS,
                                    egui::Button::new(
                                        RichText::new("+ New Tab").color(design::ACCENT),
                                    ),
                                )
                                .on_hover_text("Start a separate browser container (Ctrl+T)")
                                .clicked();
                            if !self.home
                                && let Some(tab) = self.tabs.get(self.active)
                                && tab.texture.is_some()
                            {
                                ui.label(
                                    RichText::new(format!("{} × {}", tab.size[0], tab.size[1]))
                                        .color(MUTED)
                                        .small(),
                                )
                                .on_hover_text("Remote display resolution");
                            }
                        });
                    });
            });
        }
        if !block_input {
            if (monitor || disk_monitor)
                && let Err(err) =
                    session::monitor(self.host.trim(), self.identity.as_deref(), disk_monitor)
            {
                self.error = Some(format!(
                    "Could not open the monitor for {}: {err}",
                    Backend::Primary.name(&self.host)
                ));
            }
            if home {
                self.workspace_state.focus_pending = false;
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.blur();
                }
                self.home = true;
                self.refresh(&ctx);
            }
            if edit {
                self.edit_settings(&ctx);
            }
            if let Some((index, action)) = tab_action.take() {
                if matches!(action, TabAction::PasteImage) {
                    self.apply_tab_action(&ctx, index, TabAction::Select);
                    tab_action = Some((index, action));
                } else {
                    self.apply_tab_action(&ctx, index, action);
                }
            }
            if let Some(index) = close {
                self.ask_close(&ctx, index);
            }
            if add {
                self.dialog = Some(Dialog::NewTab(NewTab {
                    backend: self.library_host,
                    ..Default::default()
                }));
            }
        }
        if let Some(complete) = address_submit {
            self.open_address(&ctx, complete);
            if self.address_tab.is_some() {
                ctx.memory_mut(|memory| {
                    if let Some(id) = memory.focused() {
                        memory.surrender_focus(id);
                    }
                });
            }
            block_input = true;
        }
        if address_focused && let Some(tab) = self.tabs.get_mut(self.active) {
            tab.blur();
        }
        self.sync_audio(&ctx);
        if let Some(error) = &self.error {
            ui.label(RichText::new(error).color(Color32::LIGHT_RED));
        }
        if restoring {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Checking for parked tabs…");
            });
            return;
        }
        let progress = if matches!(&self.job, Some((Job::CloneTab(..), _))) {
            Some("Cloning tab… The source will resume when the copy is ready.")
        } else if matches!(&self.job, Some((Job::SavedName(draft), _)) if draft.clone) {
            Some("Cloning saved session…")
        } else if matches!(&self.job, Some((Job::PrepareAgentMedia(..), _))) {
            Some("Preparing shared folders… Large folders may take a while.")
        } else if self.job.is_some() && (self.home || block_input) {
            Some("Working with the session host…")
        } else {
            None
        };
        if let Some(message) = progress {
            // Transient jobs must not subtract a row from every desktop and
            // then expand them all again when the job completes.
            let area = ui.available_rect_before_wrap();
            egui::Area::new(egui::Id::new("session progress"))
                .order(egui::Order::Foreground)
                .fixed_pos(area.left_top() + Vec2::splat(8.0))
                .interactable(false)
                .show(&ctx, |ui| {
                    ui.set_max_width(area.width().min(450.0).max(80.0));
                    design::frame(design::SURFACE, 8, 8).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spinner();
                            ui.label(message);
                        });
                    });
                });
        }
        if self.home || self.tabs.is_empty() {
            self.home_library(ui, &ctx, block_input, None);
            return;
        }
        let area = ui.available_rect_before_wrap();
        if area.width() < 30.0 || area.height() < 30.0 {
            return;
        }
        if let Some((id, pos)) = dropped_tab.take().filter(|_| !block_input) {
            if area.contains(pos) {
                self.snap_tab(id, Snap::target(area, pos));
            }
            block_input = true;
        }
        let tiled = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.snap.is_some());
        let panes: Vec<_> = if tiled {
            self.tabs
                .iter()
                .enumerate()
                .filter_map(|(index, tab)| tab.snap.map(|snap| (index, snap.rect(area))))
                .collect()
        } else {
            vec![(self.active, area)]
        };
        let dragging = self.dragging_tab.is_some();
        if !block_input
            && !dragging
            && !address_focused
            && let Some(pos) = ui.input(|i| {
                i.pointer
                    .any_pressed()
                    .then(|| i.pointer.interact_pos())
                    .flatten()
            })
            && let Some((index, _)) = panes
                .iter()
                .find(|(_, pane)| pane.contains(pos) && (!tiled || pos.y >= pane.top() + 29.0))
            && *index != self.active
        {
            self.select_tab(*index);
        }
        let show_cursor = !block_input && !dragging && self.dialog.is_none();
        let mut pane_action = None;
        let mut filled_vacancy = false;
        if tiled {
            let vacant: Vec<_> =
                Snap::vacant(self.tabs.iter().filter_map(|tab| tab.snap)).collect();
            if !vacant.is_empty() && self.library_loaded != Some(self.library_host) && !dragging {
                self.refresh(&ctx);
            }
            for slot in vacant {
                let pane = slot.rect(area);
                let count = self.tabs.len();
                ui.scope_builder(
                    egui::UiBuilder::new()
                        .id_salt(("vacant tile", slot.code()))
                        .max_rect(pane),
                    |ui| {
                        ui.set_clip_rect(ui.clip_rect().intersect(pane));
                        ui.painter().rect_filled(pane, 12, design::SURFACE);
                        self.home_library(ui, &ctx, !show_cursor, Some(slot));
                    },
                );
                if self.tabs.len() != count {
                    filled_vacancy = true;
                    ctx.request_repaint();
                    break;
                }
            }
        }
        if filled_vacancy {
            return;
        }
        let waiting_for_selected = self.workspace_state.focus_pending
            && self
                .workspace_state
                .layout
                .as_ref()
                .and_then(|layout| layout.active.as_ref())
                .is_some_and(|key| {
                    !self
                        .tabs
                        .iter()
                        .any(|tab| self.workspace_key(tab).as_ref() == Some(key))
                })
            && (!self.startup.is_empty()
                || self.job.is_some()
                || self
                    .tabs
                    .iter()
                    .any(|tab| tab.session.is_some() && (!tab.ran || !tab.preferences.ready)));
        let sizing_ready = !waiting_for_selected;
        let mut edit_file = None;
        for (index, pane) in panes {
            let reconnect = self.can_reconnect_tab(index);
            let Some(tab) = self.tabs.get_mut(index) else {
                continue;
            };
            ui.scope_builder(
                egui::UiBuilder::new().id_salt(tab.id).max_rect(pane),
                |ui| {
                    ui.set_clip_rect(ui.clip_rect().intersect(pane));
                    if tiled {
                        ui.painter().rect_filled(pane, 6, design::SURFACE);
                        let (action, drop, header) = Self::tab_header(
                            ui,
                            tab,
                            TabHeaderLocation::Docked,
                            index == self.active,
                            block_input,
                            self.job.is_none(),
                            &mut self.dragging_tab,
                        );
                        if tab.session.is_some() {
                            self.address_headers.push((tab.id, header));
                        }
                        if let Some(action) = action {
                            pane_action = Some((index, action));
                        }
                        if drop.is_some() {
                            dropped_tab = drop;
                        }
                    }
                    if let Some(message) = tab.restart_message {
                        if design::restart_tab(
                            ui,
                            message,
                            tab.error.as_deref(),
                            tab.started,
                            reconnect,
                            !block_input && self.job.is_none(),
                        ) {
                            pane_action = Some((index, TabAction::Restart));
                        }
                        return;
                    }
                    if tab.agent_view == AgentView::Files
                        && let Some(session) = &tab.session
                        && tab.ran
                    {
                        if !tab.preferences.ready {
                            ui.spinner();
                            ui.label("Loading saved folder…");
                            return;
                        }
                        tab.page_rect = Some(pane);
                        let target = ctx
                            .pointer_latest_pos()
                            .map_or(index == self.active, |pos| pane.contains(pos));
                        let (activity, editor) = tab.explorer.show(
                            ui,
                            &tab.connection,
                            &session.token,
                            tab.agent_parent_title.as_deref().unwrap_or(&tab.title),
                            !block_input,
                            target,
                            pane,
                        );
                        if activity {
                            tab.last_input = Some(Instant::now());
                        }
                        if let Some(editor) = editor {
                            edit_file = Some((index, editor));
                        }
                        return;
                    }
                    Self::browser_pane(
                        ui,
                        &ctx,
                        tab,
                        !show_cursor,
                        show_cursor && !address_focused && index == self.active,
                        sizing_ready,
                    );
                },
            );
        }
        if !block_input {
            if let Some((index, editor)) = edit_file {
                self.open_file_editor(&ctx, index, editor);
            }
            if let Some((index, action)) = pane_action.or(tab_action) {
                self.apply_tab_action(&ctx, index, action);
            }
            if let Some((id, pos)) = dropped_tab
                && area.contains(pos)
            {
                self.snap_tab(id, Snap::target(area, pos));
            }
        }
        if dragging && let Some(pos) = ctx.pointer_hover_pos() {
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("Rectangle snap preview"),
            ));
            if let Some(slot) = Snap::target(area, pos) {
                let preview = slot.rect(area);
                painter.rect(
                    preview,
                    8,
                    Color32::from_rgba_unmultiplied(52, 145, 197, 80),
                    egui::Stroke::new(2.0, design::ACCENT),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    preview.center(),
                    egui::Align2::CENTER_CENTER,
                    slot.label(),
                    egui::FontId::proportional(18.0),
                    INK,
                );
            }
        }
    }

    fn home_library(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        block_input: bool,
        slot: Option<Snap>,
    ) {
        let mut active_action = None;
        egui::ScrollArea::vertical()
            .id_salt(("rectangle home", slot.map(Snap::code)))
            .max_height(ui.available_height())
            .show(ui, |ui| {
                design::frame(
                    Color32::from_rgb(16, 18, 23),
                    18,
                    if slot.is_some() { 9 } else { 18 },
                )
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("SESSION LIBRARY")
                            .small()
                            .color(design::ACCENT)
                            .strong(),
                    );
                    if slot.is_none() {
                        ui.heading("Active sessions");
                        let ready = self.job.is_none();
                        if self.tabs.iter().any(|tab| tab.session.is_some()) {
                            ui.scope_builder(
                                egui::UiBuilder::new().id_salt("home active tabs"),
                                |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        for (index, tab) in self
                                            .tabs
                                            .iter()
                                            .enumerate()
                                            .filter(|(_, tab)| tab.session.is_some())
                                        {
                                            let (action, _, _) = Self::tab_header(
                                                ui,
                                                tab,
                                                TabHeaderLocation::Home,
                                                false,
                                                block_input,
                                                ready,
                                                &mut self.dragging_tab,
                                            );
                                            if let Some(action) = action {
                                                active_action = Some((index, action));
                                            }
                                        }
                                    });
                                },
                            );
                        } else {
                            ui.label(RichText::new("No active sessions.").color(MUTED));
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                    }
                    ui.label(
                        RichText::new("Saved sessions")
                            .size(if slot.is_some() { 22.0 } else { 30.0 })
                            .strong(),
                    );
                    ui.label(
                        RichText::new("Reopen saved Browser profiles and Agent workspaces.")
                            .color(MUTED),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        for backend in [Backend::Primary, Backend::Secondary] {
                            if ui
                                .add_enabled(
                                    self.job.is_none() && !block_input,
                                    egui::Button::selectable(
                                        self.library_host == backend,
                                        backend.name(&self.host),
                                    ),
                                )
                                .clicked()
                            {
                                self.library_host = backend;
                                self.parked.clear();
                                self.refresh(ctx);
                            }
                        }
                        if ui
                            .add_enabled(!block_input, egui::Button::new("Connect"))
                            .clicked()
                        {
                            self.dialog = Some(Dialog::NewTab(NewTab {
                                backend: self.library_host,
                                slot,
                                ..Default::default()
                            }));
                        }
                    });
                    let backend = self.library_host;
                    let connection = self.connection(backend);
                    let entries = match backend {
                        Backend::Primary => self.entries.clone(),
                        Backend::Secondary => self.secondary_entries.clone(),
                    };
                    if connection.host.trim().is_empty() {
                        ui.label("Open Settings to configure this host.");
                    } else {
                        ui.horizontal(|ui| {
                            ui.label(&connection.host);
                            if ui
                                .add_enabled(
                                    self.job.is_none() && !block_input,
                                    egui::Button::new("Refresh"),
                                )
                                .clicked()
                            {
                                self.refresh(ctx);
                            }
                        });
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_secs();
                        let parked: Vec<_> = self.parked.iter().cloned().collect();
                        if !parked.is_empty() {
                            ctx.request_repaint_after(Duration::from_secs(15));
                            ui.heading("Parked sessions");
                            for entry in parked {
                                ui.push_id(&entry.token, |ui| {
                                    ui.horizontal(|ui| {
                                        let enabled = !block_input && self.job.is_none();
                                        if ui
                                            .add_enabled(
                                                enabled && self.tabs.len() < MAX_TABS,
                                                egui::Button::new("Resume"),
                                            )
                                            .clicked()
                                        {
                                            let count = self.tabs.len();
                                            self.resume_parked(ctx, backend, entry.clone(), true);
                                            self.place_new_tab(count, slot);
                                        }
                                        if ui
                                            .add_enabled(enabled, egui::Button::new("Stop"))
                                            .clicked()
                                        {
                                            self.dialog =
                                                Some(Dialog::StopParked(backend, entry.clone()));
                                        }
                                        let status = if entry.always_on {
                                            "Always on".into()
                                        } else if entry.expires <= now {
                                            "Still running after expiry".into()
                                        } else {
                                            format!(
                                                "{} min left",
                                                (entry.expires - now).div_ceil(60)
                                            )
                                        };
                                        ui.label(format!("{} · {status}", entry.title));
                                    });
                                });
                            }
                            ui.separator();
                        }
                        let mut open = None;
                        let mut forget = None;
                        let mut edit_startup = None;
                        for (heading, empty, agent, application) in [
                            ("Browsers", "No saved Browser sessions.", false, false),
                            ("Agents", "No saved Agent sessions.", true, false),
                            ("Applications", "No saved Application sessions.", true, true),
                        ] {
                            ui.heading(heading);
                            let mut group = entries
                                .iter()
                                .filter(|entry| {
                                    entry.agent_ports.is_some() == agent
                                        && entry.application == application
                                })
                                .peekable();
                            if group.peek().is_none() {
                                ui.label(empty);
                            }
                            for entry in group {
                                ui.push_id(&entry.id, |ui| {
                                    design::frame(Color32::from_rgb(26, 28, 34), 8, 4).show(
                                        ui,
                                        |ui| {
                                            ui.set_width(ui.available_width());
                                            let row = Vec2::new(ui.available_width(), 26.0);
                                            if !block_input && self.job.is_none() {
                                                let rect = Rect::from_min_size(
                                                    ui.next_widget_position(),
                                                    row,
                                                );
                                                ui.interact(
                                                    rect,
                                                    ui.id().with("saved actions"),
                                                    Sense::click(),
                                                )
                                                .context_menu(|ui| {
                                                    for (label, clone) in
                                                        [("Clone Tab", true), ("Rename Tab", false)]
                                                    {
                                                        if ui.button(label).clicked() {
                                                            self.dialog = Some(Dialog::SavedName(
                                                                SavedName::new(
                                                                    backend, entry, clone,
                                                                ),
                                                            ));
                                                            ui.close();
                                                        }
                                                    }
                                                });
                                            }
                                            ui.allocate_ui_with_layout(
                                                row,
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().interact_size.y = 24.0;
                                                    ui.spacing_mut().button_padding.y = 3.0;
                                                    ui.add_enabled_ui(
                                                        !block_input && self.job.is_none(),
                                                        |ui| {
                                                            ui.menu_button("⋯", |ui| {
                                                                if ui.button("Delete").clicked() {
                                                                    forget = Some(entry.clone());
                                                                    ui.close();
                                                                }
                                                            })
                                                            .response
                                                            .on_hover_text("More session actions");
                                                        },
                                                    );
                                                    if ui
                                                        .add_enabled(
                                                            !block_input && self.job.is_none(),
                                                            egui::Button::new(if agent {
                                                                "Edit startup ports"
                                                            } else if slot.is_some()
                                                                && ui.available_width() < 380.0
                                                            {
                                                                "Startup page"
                                                            } else {
                                                                "Edit startup page"
                                                            }),
                                                        )
                                                        .clicked()
                                                    {
                                                        edit_startup = Some(entry.clone());
                                                    }
                                                    ui.with_layout(
                                                        egui::Layout::left_to_right(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui
                                                                .add_enabled(
                                                                    !block_input
                                                                        && self.job.is_none()
                                                                        && self.tabs.len()
                                                                            < MAX_TABS,
                                                                    egui::Button::new("Open"),
                                                                )
                                                                .clicked()
                                                            {
                                                                open = Some(entry.clone());
                                                            }
                                                            ui.add(
                                                                egui::Label::new(
                                                                    RichText::new(&entry.title)
                                                                        .strong(),
                                                                )
                                                                .truncate()
                                                                .selectable(false),
                                                            )
                                                            .on_hover_text(&entry.title);
                                                            if let Some(ports) = &entry.agent_ports
                                                                && ports.first().is_some()
                                                            {
                                                                ui.label(
                                                                    RichText::new(format!(
                                                                        "TCP {}",
                                                                        ports.input()
                                                                    ))
                                                                    .small()
                                                                    .color(MUTED),
                                                                );
                                                            }
                                                        },
                                                    );
                                                },
                                            )
                                        },
                                    );
                                });
                            }
                        }
                        if let Some(entry) = open {
                            let command = format!("profile-session {}", entry.id);
                            self.request(
                                ctx,
                                Job::OpenSaved(backend, entry, slot, true),
                                backend,
                                &command,
                            );
                        }
                        if let Some(entry) = forget {
                            self.dialog = Some(Dialog::Forget(backend, entry));
                        }
                        if let Some(entry) = edit_startup {
                            self.dialog = Some(if let Some(ports) = &entry.agent_ports {
                                let input = ports.input();
                                Dialog::StartupPorts(backend, entry, input, None)
                            } else {
                                let page = entry.startup_page.clone();
                                Dialog::StartupPage(backend, entry, page, None)
                            });
                        }
                    }
                });
            });
        if let Some((index, action)) = active_action {
            if matches!(action, TabAction::Select) && self.tabs[index].detached.is_some() {
                self.activate_open_tab(ctx, index);
            } else {
                self.apply_tab_action(ctx, index, action);
            }
        }
    }

    fn tab_header(
        ui: &mut egui::Ui,
        tab: &Tab,
        location: TabHeaderLocation,
        selected: bool,
        block_input: bool,
        ready: bool,
        dragging_tab: &mut Option<u64>,
    ) -> (Option<TabAction>, Option<(u64, Pos2)>, Rect) {
        let host = tab.backend.name(&tab.connection.host);
        let mut label = if let Some(parent) = &tab.agent_parent_title {
            format!("{host} - {parent} - {}", tab.title)
        } else {
            format!("{host} · {}", tab.title)
        };
        if tab.muted {
            label.push_str(" (muted)");
        }
        let font = egui::TextStyle::Button.resolve(ui.style());
        let text = ui
            .painter()
            .layout_no_wrap(label.clone(), font.clone(), INK);
        let browser = tab.agent_ports.is_none();
        let width = (text.size().x + if browser { 166.0 } else { 94.0 }).min(336.0);
        let width = if location == TabHeaderLocation::Detached {
            ui.available_width()
        } else if ui.layout().is_horizontal() {
            width
        } else {
            width.min(ui.available_width().max(94.0))
        };
        let (_, outer) = ui.allocate_space(Vec2::new(width, 29.0));
        // Leave the detached window's options button clear at the right edge.
        let close_inset = if location == TabHeaderLocation::Detached {
            60.0
        } else {
            15.0
        };
        let close_rect = Rect::from_center_size(
            Pos2::new(outer.right() - close_inset, outer.center().y),
            Vec2::splat(22.0),
        );
        let detach_rect = close_rect.translate(Vec2::new(-24.0, 0.0));
        let minimize_rect = close_rect.translate(Vec2::new(-48.0, 0.0));
        let detach = ui
            .interact(
                detach_rect,
                ui.make_persistent_id((tab.id, "tab detach")),
                Sense::click(),
            )
            .on_hover_text(if tab.detached.is_some() {
                "Move this tab back to the main window"
            } else {
                "Detach this tab into its own window"
            });
        let can_minimize = tab.ran && tab.session.is_some() && ready;
        let minimize = ui
            .interact(
                minimize_rect,
                ui.make_persistent_id((tab.id, "tab minimize")),
                if can_minimize {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_text(if tab.agent_ports.is_some() {
                "Minimize and park this Agent and its linked views"
            } else {
                "Minimize and park this tab"
            });
        let controls_width = if browser && width >= 166.0 { 69.0 } else { 0.0 };
        let name_rect = Rect::from_min_max(
            outer.min + Vec2::new(controls_width, 0.0),
            Pos2::new(minimize_rect.left() - 3.0, outer.bottom()),
        );
        let (usage, ram) = tab.memory_badge(ui.ctx());
        let (sense, gesture) = match location {
            TabHeaderLocation::Docked => (Sense::click_and_drag(), "Drag to snap. "),
            TabHeaderLocation::Detached => (
                Sense::click_and_drag(),
                "Drag this tab onto the main window to reattach. ",
            ),
            TabHeaderLocation::Home => (Sense::click(), ""),
        };
        let response = ui
            .interact(
                name_rect,
                ui.make_persistent_id((tab.id, "tab name")),
                sense,
            )
            .on_hover_text(format!(
                "{label}\n{ram}\n{gesture}Right-click for tab options."
            ));
        let close = ui
            .interact(
                close_rect,
                ui.make_persistent_id((tab.id, "tab close")),
                Sense::click(),
            )
            .on_hover_text(format!(
                "{}\n{ram}",
                if tab.profile.is_some() {
                    "Save and close this session"
                } else {
                    "Close this tab"
                }
            ));
        let visuals = ui.visuals();
        let fill = if selected {
            visuals.selection.bg_fill
        } else if response.hovered() || close.hovered() || detach.hovered() || minimize.hovered() {
            visuals.widgets.hovered.weak_bg_fill
        } else {
            visuals.widgets.inactive.weak_bg_fill
        };
        ui.painter().rect(
            outer,
            8,
            fill,
            egui::Stroke::new(1.0, design::EDGE),
            egui::StrokeKind::Inside,
        );
        if let Some((ratio, color)) = usage.filter(|(ratio, _)| *ratio > 0.0) {
            let inner = outer.shrink(1.0);
            let clip = Rect::from_min_max(
                inner.min,
                Pos2::new(inner.left() + inner.width() * ratio, inner.bottom()),
            );
            ui.painter()
                .with_clip_rect(ui.clip_rect().intersect(clip))
                .rect_filled(inner, 7, fill.lerp_to_gamma(color, 0.23));
        }
        if close.hovered() && !block_input {
            ui.painter()
                .rect_filled(close_rect, 5, visuals.widgets.active.weak_bg_fill);
        }
        if minimize.hovered() && can_minimize && !block_input {
            ui.painter()
                .rect_filled(minimize_rect, 5, visuals.widgets.active.weak_bg_fill);
        }
        if detach.hovered() && !block_input {
            ui.painter()
                .rect_filled(detach_rect, 5, visuals.widgets.active.weak_bg_fill);
        }
        let center = detach_rect.center();
        let direction = if tab.detached.is_some() { -1.0 } else { 1.0 };
        ui.painter().add(egui::Shape::convex_polygon(
            vec![
                center + Vec2::new(-4.0, -2.5 * direction),
                center + Vec2::new(4.0, -2.5 * direction),
                center + Vec2::new(0.0, 3.5 * direction),
            ],
            INK,
            egui::Stroke::NONE,
        ));
        ui.painter().line_segment(
            [
                minimize_rect.center() - Vec2::new(4.0, 0.0),
                minimize_rect.center() + Vec2::new(4.0, 0.0),
            ],
            egui::Stroke::new(1.5, if can_minimize { INK } else { MUTED }),
        );
        ui.painter().text(
            close_rect.center(),
            egui::Align2::CENTER_CENTER,
            "\u{d7}",
            egui::FontId::proportional(15.0),
            INK,
        );
        let text_rect = Rect::from_min_max(name_rect.min + Vec2::new(9.0, 0.0), name_rect.max);
        let text = if text.size().x > text_rect.width() {
            let mut job = egui::text::LayoutJob::simple_singleline(label, font, INK);
            job.wrap = egui::text::TextWrapping::truncate_at_width(text_rect.width());
            ui.painter().layout_job(job)
        } else {
            text
        };
        let painter = ui
            .painter()
            .with_clip_rect(ui.clip_rect().intersect(text_rect));
        painter.galley(
            Pos2::new(text_rect.left(), text_rect.center().y - text.size().y * 0.5),
            text,
            INK,
        );
        let mut action = None;
        if controls_width > 0.0 {
            let state = tab
                .navigation
                .as_ref()
                .and_then(navigation::Navigation::state);
            for (i, (symbol, label, command, enabled)) in [
                (
                    "‹",
                    "Back",
                    "back",
                    state.as_ref().is_some_and(|page| page.back),
                ),
                (
                    "›",
                    "Forward",
                    "forward",
                    state.as_ref().is_some_and(|page| page.forward),
                ),
                ("↻", "Refresh", "reload", tab.session.is_some()),
            ]
            .into_iter()
            .enumerate()
            {
                let area = Rect::from_center_size(
                    Pos2::new(outer.left() + 13.0 + 22.0 * i as f32, outer.center().y),
                    Vec2::splat(21.0),
                );
                let button = ui
                    .interact(
                        area,
                        ui.make_persistent_id((tab.id, command)),
                        Sense::click(),
                    )
                    .on_hover_text(format!("{label}\n{ram}"));
                if enabled && button.hovered() && !block_input {
                    ui.painter()
                        .rect_filled(area, 5, visuals.widgets.active.weak_bg_fill);
                }
                ui.painter().text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    symbol,
                    egui::FontId::proportional(17.0),
                    if enabled { INK } else { MUTED },
                );
                if button.clicked() {
                    action = Some(if enabled {
                        TabAction::Navigate(command)
                    } else {
                        TabAction::Select
                    });
                }
            }
        }
        let mut dropped_tab = None;
        if !block_input && response.drag_started_by(PointerButton::Primary) {
            *dragging_tab = Some(tab.id);
        }
        if response.drag_stopped() && *dragging_tab == Some(tab.id) {
            *dragging_tab = None;
            if let Some(pos) = response
                .interact_pointer_pos()
                .or_else(|| ui.ctx().pointer_latest_pos())
            {
                dropped_tab = Some((tab.id, pos));
            }
        }
        if response.clicked() {
            action = Some(TabAction::Select);
        }
        if response.double_clicked() {
            action = Some(TabAction::Rename);
        }
        if !block_input {
            response.context_menu(|ui| {
                if tab.agent_ports.is_some() {
                    for kind in AgentView::ALL
                        .into_iter()
                        .map(|kind| {
                            if tab.codex && kind == AgentView::Freebuff {
                                AgentView::Codex
                            } else {
                                kind
                            }
                        })
                        .filter(|kind| *kind != tab.agent_view)
                    {
                        if ui
                            .add_enabled(
                                tab.ran && tab.session.is_some() && ready,
                                egui::Button::new(format!("Open {}", kind.label())),
                            )
                            .clicked()
                        {
                            action = Some(TabAction::OpenAgentView(kind));
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui
                        .add_enabled(
                            tab.session.is_some()
                                && ready
                                && tab.agent_ports.as_ref().and_then(Ports::first).is_some(),
                            egui::Button::new("Open preview in Brave"),
                        )
                        .clicked()
                    {
                        action = Some(TabAction::Preview);
                        ui.close();
                    }
                    for info in [AgentInfo::Ports, AgentInfo::Health] {
                        if ui
                            .add_enabled(
                                tab.session.is_some() && ready,
                                egui::Button::new(info.label()),
                            )
                            .clicked()
                        {
                            action = Some(TabAction::Info(info));
                            ui.close();
                        }
                    }
                    if ui
                        .add_enabled(
                            tab.ran && tab.session.is_some() && ready,
                            egui::Button::new("Memory limit…"),
                        )
                        .clicked()
                    {
                        action = Some(TabAction::AgentMemory);
                        ui.close();
                    }
                    ui.separator();
                }
                let mut always_on = tab.always_on;
                if ui
                    .add_enabled(
                        tab.ran && tab.session.is_some() && ready,
                        egui::Checkbox::new(&mut always_on, "Always on"),
                    )
                    .on_hover_text("Keep this tab running while idle or after Rectangle closes.")
                    .changed()
                {
                    action = Some(TabAction::ToggleAlwaysOn);
                    ui.close();
                }
                ui.menu_button("Snap tab", |ui| {
                    for slot in Snap::ALL {
                        if ui.button(slot.label()).clicked() {
                            action = Some(TabAction::Snap(Some(slot)));
                            ui.close();
                        }
                    }
                    if ui.button("Unsnap").clicked() {
                        action = Some(TabAction::Snap(None));
                        ui.close();
                    }
                });
                if ui
                    .add_enabled(
                        tab.ran && tab.session.is_some() && ready,
                        egui::Button::new("Park tab"),
                    )
                    .clicked()
                {
                    action = Some(TabAction::Park);
                    ui.close();
                }
                ui.menu_button("Resolution", |ui| {
                    for (resolution, label) in TabResolution::OPTIONS
                        .into_iter()
                        .filter(|(mode, _)| tab.agent_ports.is_some() || mode.follows_tile())
                    {
                        let selected = tab.tab_resolution == resolution;
                        let response = ui.selectable_label(selected, label);
                        let response = match resolution {
                            TabResolution::MatchHost => response.on_hover_text(
                                "Use the resolution of the monitor showing Rectangle.",
                            ),
                            _ => response,
                        };
                        if response.clicked() {
                            action = Some(TabAction::TabResolution(resolution));
                            ui.close();
                        }
                    }
                });
                if tab.agent_ports.is_none()
                    && ui
                        .selectable_label(tab.video_mode, "Smooth video (up to 1080p)")
                        .on_hover_text(
                            "Stream fewer display pixels for smoother motion in large panes.",
                        )
                        .clicked()
                {
                    action = Some(TabAction::ToggleVideoMode);
                    ui.close();
                }
                if tab.has_audio() {
                    let mut volume = tab.volume.unwrap_or(100);
                    if ui
                        .add(
                            egui::Slider::new(&mut volume, 0..=100)
                                .text("Volume")
                                .suffix("%"),
                        )
                        .changed()
                    {
                        action = Some(TabAction::Volume(volume));
                    }
                    if ui
                        .button(if tab.muted { "Unmute tab" } else { "Mute tab" })
                        .clicked()
                    {
                        action = Some(TabAction::Mute);
                        ui.close();
                    }
                }
                if tab.agent_owner.is_none()
                    && tab.session.is_some()
                    && ui
                        .add_enabled(ready, egui::Button::new("Clone tab…"))
                        .clicked()
                {
                    action = Some(TabAction::Clone);
                    ui.close();
                }
                if tab.agent_view != AgentView::Files
                    && ui
                        .add_enabled(
                            ready && tab.ran && tab.session.is_some(),
                            egui::Button::new("Paste image"),
                        )
                        .clicked()
                {
                    action = Some(TabAction::PasteImage);
                    ui.close();
                }
                if ui.button("Rename tab").clicked() {
                    action = Some(TabAction::Rename);
                    ui.close();
                }
                let audio_error = tab.audio_error.clone().or_else(|| {
                    tab.audio
                        .as_ref()
                        .and_then(|audio| match &*audio.status.lock().unwrap() {
                            audio::Status::Failed(error) => Some(error.clone()),
                            _ => None,
                        })
                });
                if let Some(error) = audio_error {
                    ui.label(format!("Audio: {error}"));
                }
            });
        }
        if block_input {
            action = None;
        } else if close.clicked() {
            action = Some(TabAction::Close);
        } else if detach.clicked() {
            action = Some(TabAction::ToggleDetached);
        } else if minimize.clicked() && can_minimize {
            action = Some(TabAction::Park);
        }
        (action, dropped_tab, outer.intersect(ui.clip_rect()))
    }

    fn apply_tab_action(&mut self, ctx: &egui::Context, index: usize, action: TabAction) {
        if matches!(
            action,
            TabAction::Select | TabAction::Navigate(_) | TabAction::PasteImage
        ) && self
            .tabs
            .get(index)
            .is_some_and(|tab| tab.detached.is_none())
        {
            if self.home || self.active != index {
                self.select_tab(index);
            }
            let tab = &self.tabs[index];
            let target = tab.session.is_some().then_some(tab.id);
            if self.address_tab != target {
                self.address_tab = target;
                self.browser_address.clear();
            }
            ctx.request_repaint();
        }
        let index = if matches!(action, TabAction::ToggleAlwaysOn) && index < self.tabs.len() {
            self.agent_owner_index(index)
        } else {
            index
        };
        let has_tab_slot = self.tabs.len() < MAX_TABS;
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        match action {
            TabAction::Select => {}
            TabAction::Restart => self.restart_tab(ctx, index),
            TabAction::ToggleDetached => self.toggle_detached(ctx, index),
            TabAction::PasteImage => {
                ctx.memory_mut(|memory| {
                    if let Some(id) = memory.focused() {
                        memory.surrender_focus(id);
                    }
                });
                tab.captured = true;
                tab.start_image_paste(ctx, true);
            }
            TabAction::Close => self.ask_close(ctx, index),
            TabAction::Rename => {
                tab.blur();
                self.dialog = Some(Dialog::Rename(tab.id, tab.title.clone()));
            }
            TabAction::Clone => {
                if !has_tab_slot {
                    self.error = Some("Close a tab before cloning.".into());
                } else if tab.agent_owner.is_none() && tab.session.is_some() {
                    self.dialog = Some(Dialog::Clone(tab.id, String::new()));
                }
            }
            TabAction::Snap(snap) => {
                let id = tab.id;
                if tab.detached.is_some() {
                    self.toggle_detached(ctx, index);
                }
                self.snap_tab(id, snap);
            }
            TabAction::Park => self.park_tab(ctx, index),
            TabAction::Mute => {
                tab.muted = !tab.muted;
                tab.audio_error = None;
            }
            TabAction::Volume(volume) => {
                tab.volume = Some(volume);
                if let Some(audio) = &tab.audio {
                    audio.set_volume(volume);
                }
                if let Some(id) = tab
                    .profile
                    .as_deref()
                    .or_else(|| tab.session.as_ref().map(|session| session.token.as_str()))
                    && let Err(error) =
                        settings::save_tab_volume(tab.connection.host.trim(), id, volume)
                {
                    self.error = Some(format!("Could not save tab volume: {error}"));
                }
            }
            TabAction::Navigate(command) => {
                let sent = tab
                    .navigation
                    .as_ref()
                    .is_some_and(|nav| nav.state().is_some() && nav.send(command.into()));
                if !sent
                    && command == "reload"
                    && let Some(session) = &tab.session
                {
                    session.send(rfb::key(0xffc2, true), false);
                    session.send(rfb::key(0xffc2, false), false);
                }
                tab.last_input = Some(Instant::now());
            }
            TabAction::ToggleVideoMode => {
                let enabled = !tab.video_mode;
                if tab
                    .session
                    .as_ref()
                    .is_some_and(|session| session.send(rfb::encodings(enabled), false))
                {
                    tab.video_mode = enabled;
                    tab.preferences.changed(preferences::Field::Smooth);
                    let target = tab
                        .profile
                        .clone()
                        .unwrap_or_else(|| tab.session.as_ref().unwrap().token.clone());
                    self.preference_writes.push(
                        &tab.connection,
                        target,
                        preferences::Field::Smooth,
                        if enabled { "on" } else { "off" }.into(),
                    );
                }
            }
            TabAction::TabResolution(resolution) => {
                tab.tab_resolution = resolution;
                tab.preferences.changed(preferences::Field::Resolution);
                if let Some(target) = tab
                    .profile
                    .clone()
                    .or_else(|| tab.session.as_ref().map(|session| session.token.clone()))
                {
                    self.preference_writes.push(
                        &tab.connection,
                        target,
                        preferences::Field::Resolution,
                        resolution.code().into(),
                    );
                }
                ctx.request_repaint();
            }
            TabAction::OpenAgentView(kind) => self.open_agent_view(ctx, index, kind),
            TabAction::ToggleAlwaysOn => {
                if let Some(session) = &tab.session {
                    let enabled = !tab.always_on;
                    let command = if enabled {
                        format!(
                            "always-on {} {} {}",
                            session.token,
                            saved::encode(&tab.title),
                            tab.snap.map_or("-", Snap::code),
                        )
                    } else {
                        format!("always-on {} off", session.token)
                    };
                    let (id, backend) = (tab.id, tab.backend);
                    self.request(ctx, Job::AlwaysOn(id, enabled), backend, &command);
                }
            }
            TabAction::Preview | TabAction::Info(_) | TabAction::AgentMemory => {
                let Some(session) = &tab.session else {
                    return;
                };
                let (job, command) = match action {
                    TabAction::Preview => (Job::OpenPreview(tab.id), "agent-ports"),
                    TabAction::AgentMemory => (Job::AgentMemory(tab.id), "agent-memory"),
                    TabAction::Info(info) => {
                        (Job::AgentInfo(info, tab.title.clone()), info.command())
                    }
                    _ => unreachable!(),
                };
                let backend = tab.backend;
                let request = format!("{command} {}", session.token);
                self.request(ctx, job, backend, &request);
            }
        }
    }

    fn floating_viewport(id: u64) -> egui::ViewportId {
        egui::ViewportId::from_hash_of(("Rectangle detached tab", id))
    }

    fn toggle_detached(&mut self, ctx: &egui::Context, index: usize) {
        let tab = &mut self.tabs[index];
        tab.blur();
        tab.detached = if tab.detached.is_some() {
            None
        } else {
            Some(DetachedWindow::new(workspace::DetachedSettings::default()))
        };
        tab.snap = None;
        if tab.detached.is_some() {
            if self.address_tab == Some(tab.id) {
                self.address_tab = None;
            }
            self.select_docked_fallback();
        } else {
            self.dragging_detached = None;
            self.select_tab(index);
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        ctx.request_repaint();
    }

    fn detached_windows(&mut self, ctx: &egui::Context) {
        let main_bounds = ctx
            .input(|input| input.viewport().inner_rect)
            .map(|rect| rect * ctx.pixels_per_point());
        let blocked = self.job.is_some() || self.dialog.is_some();
        let mut actions = Vec::new();
        let mut editors = Vec::new();
        for index in 0..self.tabs.len() {
            let reconnect = self.can_reconnect_tab(index);
            let tab = &mut self.tabs[index];
            let Some(window) = &tab.detached else {
                continue;
            };
            let viewport = Self::floating_viewport(tab.id);
            let builder = egui::ViewportBuilder::default()
                .with_title(format!("{} · Rectangle", tab.title))
                .with_inner_size(window.initial_size.map(|size| size as f32))
                .with_min_inner_size(workspace::DetachedSettings::MIN_SIZE.map(|size| size as f32));
            ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                let child = ui.ctx().clone();
                let close = ui.input(|input| input.viewport().close_requested());
                if close {
                    child.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    if !blocked {
                        actions.push((index, TabAction::Close));
                    }
                }
                let window = tab.detached.as_mut().unwrap();
                if let Some(inner) = ui.input(|input| input.viewport().inner_rect) {
                    let size = [inner.width().round() as u32, inner.height().round() as u32];
                    let measured = workspace::DetachedSettings {
                        size,
                        ..window.settings
                    };
                    if measured.valid() {
                        window.settings = measured;
                    }
                }
                let menu = egui::Area::new(egui::Id::new(("detached options", tab.id)))
                    .anchor(egui::Align2::RIGHT_TOP, [-6.0, 6.0])
                    .order(egui::Order::Foreground)
                    .show(&child, |ui| {
                        ui.menu_button("...", |ui| {
                            if ui
                                .checkbox(&mut window.settings.hide_tab_bar, "Hide Tab bar")
                                .changed()
                            {
                                ui.close();
                            }
                        })
                    });
                let menu_active = menu.inner.inner.is_some()
                    || child
                        .pointer_hover_pos()
                        .is_some_and(|pos| menu.response.rect.contains(pos));
                let blocked = blocked || menu_active;
                if !window.settings.hide_tab_bar {
                    let (mut action, drop, _) = Self::tab_header(
                        ui,
                        tab,
                        TabHeaderLocation::Detached,
                        true,
                        blocked,
                        !blocked,
                        &mut self.dragging_detached,
                    );
                    if let Some((_, point)) = drop
                        && let Some(inner) = ui.input(|input| input.viewport().inner_rect)
                        && !child.content_rect().contains(point)
                        && main_bounds.is_some_and(|bounds| {
                            bounds
                                .contains((inner.min + point.to_vec2()) * child.pixels_per_point())
                        })
                    {
                        action = Some(TabAction::ToggleDetached);
                    }
                    if let Some(action) = action {
                        actions.push((index, action));
                    }
                }
                if let Some(message) = tab.restart_message {
                    if design::restart_tab(
                        ui,
                        message,
                        tab.error.as_deref(),
                        tab.started,
                        reconnect,
                        !blocked,
                    ) {
                        actions.push((index, TabAction::Restart));
                    }
                    return;
                }
                if tab.agent_view == AgentView::Files
                    && let Some(session) = &tab.session
                    && tab.ran
                {
                    if !tab.preferences.ready {
                        ui.spinner();
                        ui.label("Loading saved folder…");
                        return;
                    }
                    let pane = ui.available_rect_before_wrap();
                    let (activity, editor) = tab.explorer.show(
                        ui,
                        &tab.connection,
                        &session.token,
                        tab.agent_parent_title.as_deref().unwrap_or(&tab.title),
                        !blocked,
                        true,
                        pane,
                    );
                    if activity {
                        tab.last_input = Some(Instant::now());
                    }
                    if let Some(editor) = editor {
                        editors.push((index, editor));
                    }
                } else {
                    Self::browser_pane(ui, &child, tab, blocked, !blocked, true);
                }
            });
        }
        for (index, editor) in editors {
            self.open_file_editor(ctx, index, editor);
        }
        // Closing a parent can remove several linked tabs, so resolve every action by id.
        let actions: Vec<_> = actions
            .into_iter()
            .map(|(index, action)| (self.tabs[index].id, action))
            .collect();
        for (id, action) in actions {
            if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                if matches!(action, TabAction::Close) {
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
                self.apply_tab_action(ctx, index, action);
            }
        }
    }

    fn browser_pane(
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        tab: &mut Tab,
        block_input: bool,
        interactive: bool,
        layout_ready: bool,
    ) {
        tab.page_rect = None;
        if !interactive && tab.image_paste.is_some() {
            tab.paste_canceled = true;
        }
        if interactive
            && tab.sizing.presented()
            && tab.texture.is_some()
            && tab.clipboard.is_none()
            && tab.clipboard_error.is_none()
            && let Some(session) = &tab.session
        {
            let repaint = ctx.clone();
            let view = tab.clipboard_view();
            match clipboard::Clipboard::start_view(
                tab.connection.host.trim(),
                tab.connection.key.as_deref(),
                &session.token,
                view.as_deref(),
                move || repaint.request_repaint(),
            ) {
                Ok(clipboard) => tab.clipboard = Some(clipboard),
                Err(_) => tab.clipboard_error = Some("Could not open the clipboard connection."),
            }
        }
        if let Some(ports) = &tab.agent_ports
            && !tab
                .detached
                .as_ref()
                .is_some_and(|window| window.settings.hide_tab_bar)
        {
            ui.label(
                RichText::new(format!(
                    "{} · {}{}",
                    if tab.agent_view == AgentView::Desktop {
                        "Application"
                    } else {
                        "Agent"
                    },
                    tab.backend.name(&tab.connection.host),
                    if ports.first().is_some() {
                        format!(" · TCP {}", ports.input())
                    } else {
                        String::new()
                    }
                ))
                .small()
                .color(MUTED),
            );
        }
        if let Some(texture) = &tab.texture {
            let available = ui.available_size().max(Vec2::ZERO);
            if available.x < 1.0 || available.y < 1.0 {
                return;
            }
            let (pane, _) = ui.allocate_exact_size(available, Sense::hover());
            let dpi = ctx.pixels_per_point();
            let tile = Vec2::new(
                (pane.right() * dpi).round() - (pane.left() * dpi).round(),
                (pane.bottom() * dpi).round() - (pane.top() * dpi).round(),
            )
            .max(Vec2::splat(1.0));
            let host = ctx
                .input(|input| input.viewport().monitor_size)
                .map(|size| size * dpi);
            let mut desired = tab.tab_resolution.target(tile, host);
            if tab.video_mode {
                desired = desired.video_size();
            }
            let now = Instant::now();
            let can_resize = tab.session.as_ref().is_some_and(Session::supports_resize);
            let remote = tab
                .session
                .as_ref()
                .and_then(Session::desktop_size)
                .unwrap_or(rfb::Resolution(tab.size[0], tab.size[1]));
            let known_mode = tab.preferences.received
                || tab
                    .preferences
                    .changed_locally(preferences::Field::Resolution)
                || tab.preferences.changed_locally(preferences::Field::Smooth);
            let tolerance = if tab.tab_resolution.follows_tile() {
                1
            } else {
                0
            };
            let plan = tab.sizing.plan(
                now,
                desired,
                remote,
                rfb::Resolution(tab.size[0], tab.size[1]),
                tab.preferences.ready && layout_ready && !ctx.will_discard(),
                can_resize && known_mode,
                tolerance,
            );
            if let Some(delay) = plan.repaint_after {
                ctx.request_repaint_after(delay);
            }
            if let Some(size) = plan.request {
                if tab
                    .session
                    .as_ref()
                    .is_some_and(|session| session.resize(size))
                {
                    tab.sizing.sent(size, now);
                }
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            if !plan.show {
                ui.scope_builder(egui::UiBuilder::new().max_rect(pane), |ui| {
                    design::loading(
                        ui,
                        "Restoring display…",
                        tab.started
                            .map_or(0.0, |start| start.elapsed().as_secs_f32()),
                    );
                });
                return;
            }
            // A resize is asynchronous, and older parked desktops can't resize.
            let rect = if matches!(
                tab.tab_resolution,
                TabResolution::MatchHalfTile | TabResolution::MatchThirdTile
            ) && tab.size[0].abs_diff(desired.0) <= tolerance
                && tab.size[1].abs_diff(desired.1) <= tolerance
            {
                pane
            } else {
                design::fit_desktop(pane, tab.size)
            };
            tab.page_rect = Some(rect);
            design::display(ui, texture.id(), rect);
            if let Some(error) = tab.image_paste_error.as_deref().or(tab.clipboard_error) {
                ui.painter().with_clip_rect(pane).text(
                    pane.left_bottom() + Vec2::new(8.0, -8.0),
                    egui::Align2::LEFT_BOTTOM,
                    error,
                    egui::FontId::proportional(12.0),
                    MUTED,
                );
            }
            if !can_resize
                && [desired.0, desired.1] != tab.size
                && tab
                    .started
                    .is_some_and(|started| started.elapsed() >= Duration::from_secs(2))
            {
                let notice = if tab.profile.is_some() {
                    "Fixed-size desktop · Close this tab and open it from Saved sessions to resize."
                } else {
                    "Fixed-size desktop · Start a fresh tab to resize."
                };
                ui.painter()
                    .with_clip_rect(pane.intersect(ui.clip_rect()))
                    .text(
                        pane.center_top() + Vec2::new(0.0, 8.0),
                        egui::Align2::CENTER_TOP,
                        notice,
                        egui::FontId::proportional(12.0),
                        Color32::GOLD,
                    );
            }
            let browser = ui.interact(rect, ui.id().with("remote cursor"), Sense::hover());
            if !block_input
                && browser.contains_pointer()
                && let Some(pos) = ctx.pointer_hover_pos().filter(|pos| rect.contains(*pos))
            {
                ctx.set_cursor_icon(egui::CursorIcon::None);
                design::remote_cursor(ui, rect, pos);
            }
            let events = ui.input(|input| {
                input
                    .events
                    .iter()
                    .filter(|event| {
                        !matches!(event,
                Event::Key { key: Key::T | Key::W, modifiers, .. }
                if (modifiers.ctrl || modifiers.command) && !modifiers.alt && !modifiers.shift)
                    })
                    .cloned()
                    .collect()
            });
            if !block_input
                && interactive
                && (!tab.input(ctx, rect, events)
                    || !tab.poll_clipboard(ctx, ui.input(|i| i.focused)))
            {
                tab.fail_connection("The remote input channel stopped responding.");
            }
        } else if tab.session.is_some() {
            design::loading(
                ui,
                &tab.title,
                tab.started.map_or(0.0, |t| t.elapsed().as_secs_f32()),
            );
        }
    }
}

fn keysym(key: Key, modified: bool) -> Option<u32> {
    Some(match key {
        Key::Backspace => 0xff08,
        Key::Tab => 0xff09,
        Key::Enter => 0xff0d,
        Key::Escape => 0xff1b,
        Key::Delete => 0xffff,
        Key::Insert => 0xff63,
        Key::Home => 0xff50,
        Key::End => 0xff57,
        Key::ArrowLeft => 0xff51,
        Key::ArrowUp => 0xff52,
        Key::ArrowRight => 0xff53,
        Key::ArrowDown => 0xff54,
        Key::PageUp => 0xff55,
        Key::PageDown => 0xff56,
        Key::F5 => 0xffc2,
        other if modified => {
            let name = other.name().as_bytes();
            if name.len() != 1 || !name[0].is_ascii_alphanumeric() {
                return None;
            }
            u32::from(name[0].to_ascii_lowercase())
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temporary_restore_jobs_do_not_change_the_display_area() {
        let ctx = egui::Context::default();
        design::theme(&ctx);
        let size = rfb::Resolution(1024, 640);
        let now = Instant::now();
        let mut sizing = resize::Sizing::default();
        sizing.plan(now - resize::SETTLE, size, size, size, true, false, 0);
        sizing.plan(now, size, size, size, true, false, 0);
        let mut preferences = preferences::State::default();
        preferences.ready = true;
        preferences.received = true;
        let mut app = Rectangle {
            tabs: vec![Tab {
                id: 1,
                size: [size.0, size.1],
                sizing,
                preferences,
                texture: Some(ctx.load_texture(
                    "test desktop",
                    egui::ColorImage::filled([4, 4], INK),
                    egui::TextureOptions::LINEAR,
                )),
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut areas = Vec::new();
        for busy in [false, true, false] {
            let (_send, receive) = std::sync::mpsc::channel();
            app.job = busy.then_some((Job::CloneTab(Backend::Primary), receive));
            // Keep the dummy job alive without contacting a host.
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 900.0))),
                    ..Default::default()
                },
                |ui| app.workspace(ui),
            );
            output.textures_delta.clear();
            areas.push(app.tabs[0].page_rect.unwrap());
        }
        assert_eq!(areas[0], areas[1]);
        assert_eq!(areas[1], areas[2]);
    }

    #[test]
    fn tab_resolution_selects_fixed_modes_or_tracks_tile_and_monitor_pixels() {
        use rfb::Resolution;
        let tile = Vec2::new(1200.0, 720.0);
        let host = Some(Vec2::new(2560.0, 1440.0));
        for (mode, expected) in [
            (TabResolution::Uhd, Resolution(3840, 2160)),
            (TabResolution::Qhd, Resolution(2560, 1440)),
            (TabResolution::FullHd, Resolution(1920, 1080)),
            (TabResolution::Dci2k, Resolution(2048, 1080)),
            (TabResolution::OneK, Resolution(1024, 576)),
            (TabResolution::MatchHost, Resolution(2560, 1440)),
            (TabResolution::MatchTile, Resolution(1200, 720)),
            (TabResolution::MatchHalfTile, Resolution(600, 360)),
            (TabResolution::MatchThirdTile, Resolution(400, 240)),
        ] {
            assert_eq!(mode.target(tile, host), expected);
        }
        assert_eq!(
            TabResolution::MatchHost.target(tile, None),
            Resolution(1200, 720)
        );
        assert_eq!(
            TabResolution::MatchThirdTile.target(Vec2::new(960.0, 540.0), None),
            Resolution(356, 200)
        );
        assert_eq!(
            TabResolution::MatchHalfTile.target(Vec2::new(7680.0, 4320.0), None),
            Resolution(3840, 2160)
        );
        assert_eq!(
            TabResolution::MatchHost.target(tile, Some(Vec2::new(7680.0, 4320.0))),
            Resolution(3965, 2230)
        );
    }

    #[test]
    fn detaching_releases_the_tile_and_docking_selects_the_same_tab() {
        let ctx = egui::Context::default();
        let mut app = Rectangle {
            tabs: vec![
                Tab {
                    id: 1,
                    snap: Some(Snap::Left),
                    ..Default::default()
                },
                Tab {
                    id: 2,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        app.toggle_detached(&ctx, 0);
        let detached = app.tabs[0].detached.as_ref().unwrap();
        assert_eq!(detached.initial_size, [1920, 1080]);
        assert!(detached.settings.hide_tab_bar && app.tabs[0].snap.is_none());
        assert_eq!(app.active, 1);
        app.toggle_detached(&ctx, 1);
        assert!(app.home);
        app.toggle_detached(&ctx, 0);
        assert!(app.tabs[0].detached.is_none() && !app.home);
        assert_eq!(app.tabs[app.active].id, 1);
    }

    #[test]
    fn opening_detached_keeps_the_docked_selection_and_saved_workspace_layout() {
        let mut app = Rectangle {
            open_tabs_detached: true,
            tabs: vec![
                Tab {
                    id: 1,
                    ..Default::default()
                },
                Tab {
                    id: 2,
                    snap: Some(Snap::Right),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        app.present_new_tab(true);
        app.place_new_tab(1, Some(Snap::Right));
        assert!(app.tabs[1].detached.is_some());
        assert!(app.tabs[1].snap.is_none());
        assert_eq!(app.active, 0);

        app.workspace_state.applying = true;
        app.tabs.push(Tab {
            id: 3,
            ..Default::default()
        });
        app.present_new_tab(false);
        assert!(app.tabs[2].detached.is_none());
        assert_eq!(app.active, 0);

        app.workspace_state.applying = false;
        app.open_tabs_detached = false;
        app.tabs.push(Tab {
            id: 4,
            ..Default::default()
        });
        app.present_new_tab(true);
        assert!(app.tabs[3].detached.is_none());
        assert_eq!(app.active, 3);
    }

    #[test]
    fn detached_tab_header_uses_the_available_width() {
        let ctx = egui::Context::default();
        let tab = Tab {
            detached: Some(DetachedWindow::new(workspace::DetachedSettings::default())),
            ..Default::default()
        };
        let mut result = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(960.0, 640.0))),
                ..Default::default()
            },
            |ui| {
                let width = ui.available_width();
                let (_, _, header) = Rectangle::tab_header(
                    ui,
                    &tab,
                    TabHeaderLocation::Detached,
                    true,
                    false,
                    true,
                    &mut None,
                );
                assert!(width > 336.0);
                assert_eq!(header.width(), width);
                ui.push_id("home", |ui| {
                    let (_, _, home_header) = Rectangle::tab_header(
                        ui,
                        &tab,
                        TabHeaderLocation::Home,
                        false,
                        false,
                        true,
                        &mut None,
                    );
                    assert!(home_header.width() <= 336.0);
                });
            },
        );
        result.textures_delta.clear();
    }

    #[test]
    fn memory_limit_success_closes_the_dialog_and_failure_allows_retry() {
        let ctx = egui::Context::default();
        for success in [true, false] {
            let (send, receive) = std::sync::mpsc::channel();
            let draft = AgentMemoryDraft {
                tab: 1,
                data: AgentMemory {
                    usage: 256 * AgentMemory::MIB,
                    limit: 512 * AgentMemory::MIB,
                    host_total: 1024 * AgentMemory::MIB,
                },
                mib: 768,
                error: None,
            };
            send.send(if success {
                Ok("RECTAGENTMEM1 268435456 805306368 1073741824".into())
            } else {
                Err(std::io::Error::other("Could not apply the memory limit."))
            })
            .unwrap();
            let mut app = Rectangle {
                job: Some((Job::SetAgentMemory(draft), receive)),
                ..Default::default()
            };
            app.poll_job(&ctx);
            if success {
                assert!(app.dialog.is_none());
            } else {
                assert!(matches!(app.dialog, Some(Dialog::AgentMemory(draft))
                    if draft.mib == 768 && draft.error.is_some()));
            }
        }
    }

    #[test]
    fn tiled_headers_follow_their_panes_and_close_the_right_tab() {
        let ctx = egui::Context::default();
        design::theme(&ctx);
        let mut app = Rectangle {
            tabs: [
                (1, "Left", Snap::Left),
                (2, "Upper", Snap::TopRight),
                (3, "Lower", Snap::BottomRight),
            ]
            .into_iter()
            .map(|(id, title, snap)| Tab {
                id,
                title: title.into(),
                snap: Some(snap),
                connection: Connection {
                    host: "Emerald@example.test".into(),
                    key: None,
                },
                ..Default::default()
            })
            .collect(),
            ..Default::default()
        };
        let mut frame = |events| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0))),
                    events,
                    ..Default::default()
                },
                |ui| app.workspace(ui),
            );
            output.textures_delta.clear();
            output
        };
        let output = frame(Vec::new());
        let text: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some((text.galley.job.text.as_str(), text.pos)),
                _ => None,
            })
            .collect();
        let locate = |name| text.iter().find(|(label, _)| *label == name).unwrap().1;
        let left = locate("Emerald · Left");
        let upper = locate("Emerald · Upper");
        let lower = locate("Emerald · Lower");
        assert!(left.x + 400.0 < upper.x);
        assert_eq!(left.y, upper.y);
        assert_eq!(upper.x, lower.x);
        assert!(lower.y > upper.y + 150.0);
        let button = text
            .iter()
            .find(|(label, pos)| *label == "×" && pos.x > lower.x && (pos.y - lower.y).abs() < 6.0)
            .unwrap()
            .1;
        let pos = button + Vec2::new(5.0, 8.0);
        let event = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(pos), event(true)]);
        frame(vec![event(false)]);
        assert!(matches!(app.dialog, Some(Dialog::Close(3, _))));
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires Primary and a Windows audio device"]
    fn plays_two_tabs_on_home_and_mutes_only_one() {
        let mut app = Rectangle {
            host: std::env::var("RECTANGLE_SMOKE_HOST").unwrap(),
            identity: std::env::var_os("RECTANGLE_SMOKE_IDENTITY").map(std::path::PathBuf::from),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        app.add_tab(&ctx);
        app.add_tab(&ctx);
        assert_eq!(app.tabs.len(), 2, "{:?}", app.error);
        app.home = true;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            app.sync_audio(&ctx);
            if app.tabs.iter().all(|tab| {
                tab.audio.as_ref().is_some_and(|audio| {
                    matches!(*audio.status.lock().unwrap(), audio::Status::Playing)
                })
            }) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "both audio streams did not start"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
        let second_stream = app.tabs[1].audio.as_ref().unwrap().status.clone();
        app.tabs[0].muted = true;
        app.sync_audio(&ctx);
        assert!(app.tabs[0].audio.is_none());
        assert!(std::sync::Arc::ptr_eq(
            &second_stream,
            &app.tabs[1].audio.as_ref().unwrap().status,
        ));
        app.tabs[0].muted = false;
        app.sync_audio(&ctx);
        assert!(app.tabs[0].audio.is_some());
    }

    #[test]
    fn idle_expiry_leaves_a_stopped_tab_and_keeps_recently_used_tabs() {
        let now = Instant::now();
        let mut app = Rectangle {
            tabs: vec![
                Tab {
                    id: 1,
                    last_input: Some(now - IDLE_LIMIT),
                    ..Default::default()
                },
                Tab {
                    id: 2,
                    last_input: Some(now - Duration::from_secs(1)),
                    ..Default::default()
                },
                Tab {
                    id: 3,
                    agent_ports: Ports::from_wire("8080"),
                    always_on: true,
                    last_input: Some(now - IDLE_LIMIT),
                    ..Default::default()
                },
                Tab {
                    id: 4,
                    agent_owner: Some(1),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        app.expire_idle_tabs(&egui::Context::default());
        assert_eq!(app.tabs.len(), 4);
        assert_eq!(app.tabs[0].restart_message, Some(IDLE_MESSAGE));
        assert!(app.tabs[1].restart_message.is_none());
        assert!(app.tabs[2].restart_message.is_none());
        assert_eq!(app.tabs[3].restart_message, Some(IDLE_MESSAGE));
    }

    #[test]
    fn connection_errors_keep_reconnect_available_until_the_session_is_gone() {
        let token = "a".repeat(32);
        let error =
            "The remote display connection closed.\nclient_loop: send disconnect: Connection reset";
        let mut app = Rectangle {
            tabs: vec![
                Tab {
                    id: 7,
                    reconnect_token: Some(token.clone()),
                    ..Default::default()
                },
                Tab {
                    id: 8,
                    agent_owner: Some(7),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        app.tabs[0].fail_connection(error);
        assert_eq!(app.tabs[0].restart_message, Some("Session disconnected."));
        assert_eq!(app.tabs[0].error.as_deref(), Some(error));
        assert_eq!(app.tabs[0].reconnect_token, Some(token));
        assert!(app.can_reconnect_tab(0) && app.can_reconnect_tab(1));

        let gone = "The remote display connection closed.\nThis session is no longer available.";
        app.tabs[0].fail_connection(gone);
        assert!(!app.can_reconnect_tab(0) && !app.can_reconnect_tab(1));
        assert!(app.tabs[0].restart_message.is_some());
        assert_eq!(app.tabs[0].error.as_deref(), Some(gone));
    }

    #[test]
    fn failed_restart_keeps_the_same_tab_and_allows_retry() {
        let mut app = Rectangle {
            tabs: vec![Tab {
                id: 7,
                title: "Work".into(),
                profile: Some("a".repeat(32)),
                snap: Some(Snap::Left),
                restart_message: Some(IDLE_MESSAGE),
                ..Default::default()
            }],
            ..Default::default()
        };
        app.restart_tab(&egui::Context::default(), 0);
        assert_eq!(app.tabs.len(), 1);
        let tab = &app.tabs[0];
        assert_eq!(tab.id, 7);
        assert_eq!(tab.title, "Work");
        assert_eq!(tab.profile, Some("a".repeat(32)));
        assert_eq!(tab.snap, Some(Snap::Left));
        assert_eq!(tab.restart_message, Some(IDLE_MESSAGE));
        assert!(tab.error.is_some());
        assert!(tab.started.is_none());
    }

    #[test]
    fn proton_badge_keeps_the_navigation_row_compact() {
        for (width, height) in [(640.0, 420.0), (1120.0, 790.0), (1920.0, 1080.0)] {
            let ctx = egui::Context::default();
            design::theme(&ctx);
            let mut app = Rectangle {
                home: true,
                library_host: Backend::Secondary,
                secondary: Connection {
                    host: "test-host".into(),
                    key: None,
                },
                secondary_entries: ["First saved session", "Second saved session"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, title)| saved::Entry {
                        browser: settings::Browser::Firefox,
                        codex: false,
                        application: false,
                        id: format!("{i:032x}"),
                        title: title.into(),
                        startup_page: String::new(),
                        agent_ports: None,
                        file_manager: false,
                    })
                    .collect(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
                    ..Default::default()
                },
                |ui| app.workspace(ui),
            );
            output.textures_delta.clear();
            let text_position = |label| {
                output
                    .shapes
                    .iter()
                    .find_map(|item| match &item.shape {
                        egui::Shape::Text(shape) if shape.galley.job.text == label => {
                            Some(shape.pos)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("{label:?} was not drawn at {width}×{height}"))
            };
            assert!(
                text_position("SESSION LIBRARY").y < 165.0,
                "toolbar expanded at {width}×{height}: {:?}",
                text_position("SESSION LIBRARY")
            );
            assert!(text_position("Active sessions").y < text_position("Saved sessions").y);
            let address = output
                .shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(shape) if shape.galley.job.text.starts_with("Search or") => {
                        Some(shape.pos)
                    }
                    _ => None,
                })
                .expect("address bar was not drawn");
            let new_tab = text_position("+ New Tab");
            let vpn = text_position("Proton VPN: Inactive");
            let memory = text_position("Primary RAM —");
            assert!(text_position("Home").x < memory.x && memory.x < text_position("Settings").x);
            assert!(text_position("Settings").x < address.x && address.x < vpn.x);
            assert!(new_tab.y > address.y && new_tab.x < address.x && vpn.x > width - 165.0);
            assert!(app.tabs.is_empty());
            if height > 420.0 {
                let first = text_position("First saved session");
                assert!(text_position("Open").x < first.x);
                assert!(first.x < text_position("Edit startup page").x);
                assert!(text_position("Edit startup page").x < text_position("⋯").x);
                let second = text_position("Second saved session");
                assert!((1.0..=48.0).contains(&(second.y - first.y)));
            }
        }
    }

    #[test]
    #[ignore = "requires an installed remote Rectangle host and an SSH key"]
    fn opening_and_closing_tabs_keeps_the_other_session() {
        let mut app = Rectangle {
            host: std::env::var("RECTANGLE_SMOKE_HOST").unwrap(),
            identity: std::env::var_os("RECTANGLE_SMOKE_IDENTITY").map(std::path::PathBuf::from),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        app.add_tab(&ctx);
        app.add_tab(&ctx);
        assert_eq!(app.tabs.len(), 2, "{:?}", app.error);
        assert_eq!(app.active, 1);
        for tab in &app.tabs {
            let started = Instant::now();
            loop {
                let view = tab.session.as_ref().unwrap().view.lock().unwrap();
                assert!(view.error.is_none(), "{:?}", view.error);
                if view.frame.is_some() {
                    break;
                }
                assert!(
                    started.elapsed() < Duration::from_secs(20),
                    "no frame for tab {}",
                    tab.id
                );
                drop(view);
                std::thread::sleep(Duration::from_millis(30));
            }
        }
        let surviving_id = app.tabs[1].id;
        let surviving_session = app.tabs[1].session.as_ref().unwrap().view.clone();
        app.close_tab(0);
        assert_eq!(app.active, 0);
        assert_eq!(app.tabs[0].id, surviving_id);
        assert!(std::sync::Arc::ptr_eq(
            &surviving_session,
            &app.tabs[0].session.as_ref().unwrap().view
        ));
        assert!(surviving_session.lock().unwrap().error.is_none());
        app.close_tab(0);
        assert!(app.tabs.is_empty());
    }
}

#[test]
fn embedded_artwork_matches_the_generated_pixels() {
    use std::io::Read;
    let mut marble = Vec::new();
    flate2::read::ZlibDecoder::new(
        &include_bytes!(concat!(env!("OUT_DIR"), "/marble.rgba.zlib"))[..],
    )
    .read_to_end(&mut marble)
    .unwrap();
    assert_eq!(marble, artwork::marble());
    assert_eq!(
        &include_bytes!(concat!(env!("OUT_DIR"), "/icon.rgba"))[..],
        artwork::icon(64)
    );
}

#[test]
fn startup_ready_host_does_not_wait_for_another_host_or_refresh_again() {
    use std::sync::mpsc;
    let ctx = egui::Context::default();
    let mut app = Rectangle {
        host: "ready-host".into(),
        secondary: Connection {
            host: "slow-host".into(),
            key: None,
        },
        home: true,
        ..Default::default()
    };
    let mut senders = Vec::new();
    for backend in [Backend::Primary, Backend::Secondary] {
        let (library_tx, library_rx) = mpsc::channel();
        let (parked_tx, parked_rx) = mpsc::channel();
        if backend == Backend::Primary {
            library_tx
                .send(Ok(
                    "RECTSAVED2\n1234567890abcdef1234567890abcdef 5265616479 browser\n".into(),
                ))
                .unwrap();
            parked_tx.send(Ok("RECTPARK1\n".into())).unwrap();
        }
        senders.push((library_tx, parked_tx));
        app.startup.push((
            backend,
            app.connection(backend),
            startup::Host::from_tasks(library_rx, parked_rx),
        ));
    }
    app.poll_startup(&ctx);
    assert!(!app.startup_pending(Backend::Primary));
    assert!(app.startup_pending(Backend::Secondary));
    assert_eq!(app.entries.len(), 1);
    assert_eq!(app.entries[0].title, "Ready");
    assert!(app.library_loaded == Some(Backend::Primary));
    assert!(app.job.is_none());
    assert!(app.home);
    assert!(app.error.is_none());
}

#[test]
fn late_startup_result_preserves_selection_and_ignores_reconfigured_host() {
    let ctx = egui::Context::default();
    let mut app = Rectangle {
        host: "new-host".into(),
        tabs: vec![Tab {
            id: 42,
            ..Default::default()
        }],
        ..Default::default()
    };
    let snapshot = startup::Snapshot {
        entries: Some(Vec::new()),
        parked: Some(Vec::new()),
        errors: vec!["offline".into()],
    };
    app.finish_startup_host(&ctx, Backend::Secondary, snapshot);
    assert_eq!(app.tabs[app.active].id, 42);
    assert!(!app.home);
    assert!(app.error.as_deref().unwrap().contains("offline"));
    let (library_tx, library_rx) = std::sync::mpsc::channel();
    let (parked_tx, parked_rx) = std::sync::mpsc::channel();
    library_tx.send(Ok("RECTSAVED2\n".into())).unwrap();
    parked_tx.send(Ok("RECTPARK1\n".into())).unwrap();
    app.startup.push((
        Backend::Primary,
        Connection {
            host: "old-host".into(),
            key: None,
        },
        startup::Host::from_tasks(library_rx, parked_rx),
    ));
    app.poll_startup(&ctx);
    assert!(app.library_loaded.is_none());
    assert_eq!(app.tabs[app.active].id, 42);
}
