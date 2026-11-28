use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use eframe::egui;
use egui::AtomExt as _;
use egui_material_icons::MaterialIcon;
use egui_material_icons::icons::*;

use crate::engine::{self, Control, CopyEvent, CopyJob, Progress};
use crate::fmt::{human_bytes, human_eta};
use crate::listing::{Entry, IndexItem, SortKey, compare_entries, compare_index};
use crate::selection::{Check, PlanItem, Selection};
use crate::text;

const MAX_ERRORS: usize = 500;
const INDENT: f32 = 18.0;
const ARROW: f32 = 18.0;
const ROW_HEIGHT: f32 = 30.0;
const DATE_COLUMN: f32 = 86.0;
const SIZE_COLUMN: f32 = 64.0;
const CARD_GAP: f32 = 10.0;
/// Narrowest the tree and the copy panel can get, so neither squeezes the other when resizing.
const TREE_MIN: f32 = 280.0;
const COPY_MIN: f32 = 360.0;
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0, 120, 212);
const ACCENT_HOVER: egui::Color32 = egui::Color32::from_rgb(22, 138, 228);
const ACCENT_PRESSED: egui::Color32 = egui::Color32::from_rgb(0, 96, 172);
const FOLDER: egui::Color32 = egui::Color32::from_rgb(232, 177, 62);
const OK_GREEN: egui::Color32 = egui::Color32::from_rgb(46, 160, 67);
const SEMIBOLD: &str = "semibold";

fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(SEMIBOLD.into()))
}

/// Inter as the interface font, Material Symbols for the icons, and a shared look for both themes:
/// soft buttons without borders, rounded corners and OneDrive blue as the accent.
pub fn setup_style(ctx: &egui::Context) {
    use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
    let font = |name: &str, data: &'static [u8], family: egui::FontFamily| {
        FontInsert::new(name, egui::FontData::from_static(data), vec![InsertFontFamily { family, priority: FontPriority::Highest }])
    };
    ctx.add_font(font("Inter", include_bytes!("../assets/fonts/Inter-Regular.otf"), egui::FontFamily::Proportional));
    ctx.add_font(font("Inter-SemiBold", include_bytes!("../assets/fonts/Inter-SemiBold.otf"), egui::FontFamily::Name(SEMIBOLD.into())));
    egui_material_icons::initialize(ctx);

    ctx.all_styles_mut(|style| {
        use egui::{Color32, FontId, Stroke, TextStyle};
        style.text_styles.insert(TextStyle::Body, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Button, FontId::proportional(13.5));
        style.text_styles.insert(TextStyle::Heading, semibold(16.0));
        style.text_styles.insert(TextStyle::Small, FontId::proportional(11.0));
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(12.0, 5.0);
        style.spacing.interact_size.y = 28.0;

        let dark = style.visuals.dark_mode;
        let gray = |d: u8, l: u8| Color32::from_gray(if dark { d } else { l });
        let v = &mut style.visuals;
        v.panel_fill = gray(24, 245);
        v.window_fill = gray(32, 255);
        v.extreme_bg_color = gray(16, 255);
        v.faint_bg_color = gray(30, 250);
        v.selection.bg_fill = ACCENT;
        v.selection.stroke = Stroke::new(1.0, Color32::WHITE);
        v.hyperlink_color = ACCENT;
        v.widgets.noninteractive.fg_stroke.color = gray(215, 40);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, gray(46, 222));
        // Buttons: a soft filled background that gets a bit stronger on hover and press, never a border.
        for (w, fill) in [
            (&mut v.widgets.inactive, gray(44, 232)),
            (&mut v.widgets.hovered, gray(56, 220)),
            (&mut v.widgets.active, gray(66, 208)),
            (&mut v.widgets.open, gray(56, 220)),
        ] {
            w.weak_bg_fill = fill;
            w.bg_fill = fill;
            w.bg_stroke = Stroke::NONE;
            w.expansion = 0.0;
            w.corner_radius = egui::CornerRadius::same(7);
            w.fg_stroke.color = gray(230, 30);
        }
        v.widgets.noninteractive.corner_radius = egui::CornerRadius::same(7);
        // Text fields and check boxes keep a thin border so they read as inputs.
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, gray(62, 205));
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}

fn icon(icon: MaterialIcon, size: f32) -> egui::RichText {
    icon.rich_text().size(size)
}

/// A titled, rounded box that groups related controls.
fn card<R>(ui: &mut egui::Ui, symbol: MaterialIcon, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let visuals = ui.visuals();
    egui::Frame::new()
        .fill(visuals.window_fill)
        .stroke(visuals.widgets.noninteractive.bg_stroke)
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(icon(symbol, 18.0).color(ACCENT));
                ui.label(egui::RichText::new(title).font(semibold(14.5)));
            });
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

/// Centres a column of at most 520 points for the screens that only show a message.
fn centered(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width().min(520.0);
    ui.add_space((ui.available_height() * 0.18).max(12.0));
    ui.horizontal(|ui| {
        ui.add_space((ui.available_width() - width) / 2.0);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui);
        });
    });
}

/// The main call to action: solid accent colour, white semibold text and an icon.
fn primary_button(ui: &mut egui::Ui, symbol: MaterialIcon, label: &str, enabled: bool) -> egui::Response {
    use egui::text::{LayoutJob, TextFormat};
    let white = egui::Color32::WHITE;
    let mut job = LayoutJob::default();
    let format = |font_id| TextFormat { font_id, color: white, valign: egui::Align::Center, ..Default::default() };
    job.append(symbol.codepoint, 0.0, format(egui::FontId::new(18.0, symbol.font_family())));
    job.append(label, 6.0, format(semibold(14.0)));
    let galley = ui.painter().layout_job(job);
    let size = egui::vec2((galley.size().x + 36.0).max(130.0), 36.0);
    let (rect, response) = ui.allocate_exact_size(size, if enabled { egui::Sense::click() } else { egui::Sense::hover() });
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            ACCENT.gamma_multiply(0.4)
        } else if response.is_pointer_button_down_on() {
            ACCENT_PRESSED
        } else if response.hovered() {
            ACCENT_HOVER
        } else {
            ACCENT
        };
        ui.painter().rect_filled(rect, 8.0, fill);
        let text_color = if enabled { white } else { white.gamma_multiply(0.7) };
        ui.painter().galley(rect.center() - galley.size() / 2.0, galley, text_color);
    }
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// A regular (soft) button with an icon in front of the text.
fn button(ui: &mut egui::Ui, symbol: MaterialIcon, label: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(enabled, egui::Button::new((icon(symbol, 17.0), label)));
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response
}

/// An icon without a frame that only shows its background on hover; `label` is the tooltip and the
/// accessible name.
fn icon_button(ui: &mut egui::Ui, symbol: MaterialIcon, label: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new(icon(symbol, 18.0)).frame_when_inactive(false).min_size(egui::vec2(28.0, 28.0)),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
    response.on_hover_text(label)
}

/// A right-aligned, fixed-width column of weak text, so dates and sizes line up from row to row.
fn column(ui: &mut egui::Ui, width: f32, text: String) {
    ui.allocate_ui_with_layout(egui::vec2(width, ui.available_height()), egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.set_width(width);
        ui.weak(text);
    });
}

enum Msg {
    LoginDone(Result<(), String>),
    Listed(String, Result<Vec<Entry>, String>),
    IndexBatch(u64, Vec<IndexItem>),
    IndexDone(u64, Result<Option<String>, String>),
    Size(Result<(u64, u64), String>),
    Copy(CopyEvent),
}

enum LoginState {
    Idle,
    Running,
    Failed(String),
}

enum NodeState {
    Loading,
    Loaded(Vec<Entry>),
    Failed(String),
}

enum IndexState {
    Idle,
    Running,
    Done(Option<String>),
    Failed(String),
}

enum SizeState {
    Unknown,
    Running,
    Done { files: u64, bytes: u64 },
    Failed(String),
}

enum CopyState {
    Idle,
    Running { index: usize, total: usize, name: String, progress: Progress },
    Finished(String),
}

enum Action {
    Toggle(String),
    Select { path: String, is_dir: bool, on: bool },
    Retry(String),
    Reveal(String),
}

enum Row<'a> {
    Entry { depth: usize, entry: &'a Entry },
    Match(&'a IndexItem),
    Loading(usize),
    Empty(usize),
    Failed { depth: usize, path: String, message: String },
}

fn describe(item: &PlanItem) -> String {
    match item {
        PlanItem::Folder { src, excludes, .. } if excludes.is_empty() => format!("{src} (carpeta completa)"),
        PlanItem::Folder { src, excludes, .. } => format!("{src} (carpeta, sin {} elementos)", excludes.len()),
        PlanItem::Files { src_dir, files, .. } => {
            let place = if src_dir.is_empty() { "la raíz" } else { src_dir.as_str() };
            format!("{} fichero(s) de {place}", files.len())
        }
    }
}

pub struct App {
    ctx: egui::Context,
    rclone: Option<PathBuf>,
    conf: PathBuf,
    logged_in: bool,
    login: LoginState,
    nodes: HashMap<String, NodeState>,
    expanded: HashSet<String>,
    sort: SortKey,
    query: String,
    index: Vec<IndexItem>,
    index_state: IndexState,
    index_run: u64,
    index_control: Control,
    scroll_to: Option<String>,
    selection: Selection,
    size: SizeState,
    dest: String,
    skip_existing: bool,
    transfers: u32,
    copy: CopyState,
    errors: Vec<String>,
    control: Control,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(ctx: egui::Context) -> Self {
        Self::with(ctx, engine::find_rclone(), engine::config_path())
    }

    fn with(ctx: egui::Context, rclone: Option<PathBuf>, conf: PathBuf) -> Self {
        let (tx, rx) = channel();
        Self {
            ctx,
            rclone,
            logged_in: engine::is_logged_in(&conf),
            conf,
            login: LoginState::Idle,
            nodes: HashMap::new(),
            expanded: HashSet::new(),
            sort: SortKey::NameAsc,
            query: String::new(),
            index: Vec::new(),
            index_state: IndexState::Idle,
            index_run: 0,
            index_control: Control::default(),
            scroll_to: None,
            selection: Selection::default(),
            size: SizeState::Unknown,
            dest: String::new(),
            skip_existing: true,
            transfers: 4,
            copy: CopyState::Idle,
            errors: Vec::new(),
            control: Control::default(),
            tx,
            rx,
        }
    }

    fn is_copying(&self) -> bool {
        matches!(self.copy, CopyState::Running { .. })
    }

    fn resort(&mut self) {
        let key = self.sort;
        for node in self.nodes.values_mut() {
            if let NodeState::Loaded(entries) = node {
                entries.sort_by(|a, b| compare_entries(key, a, b));
            }
        }
    }

    fn refresh(&mut self) {
        self.nodes.clear();
        self.index_control.cancel();
        self.index_run += 1;
        self.index.clear();
        self.index_state = IndexState::Idle;
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::LoginDone(Ok(())) => {
                self.logged_in = true;
                self.login = LoginState::Idle;
                self.refresh();
            }
            Msg::LoginDone(Err(e)) => {
                self.login = if e == "Cancelado" { LoginState::Idle } else { LoginState::Failed(e) };
            }
            Msg::Listed(path, Ok(mut entries)) => {
                let key = self.sort;
                entries.sort_by(|a, b| compare_entries(key, a, b));
                self.nodes.insert(path, NodeState::Loaded(entries));
            }
            Msg::Listed(path, Err(e)) => {
                self.nodes.insert(path, NodeState::Failed(e));
            }
            Msg::IndexBatch(run, batch) => {
                if run == self.index_run {
                    self.index.extend(batch);
                }
            }
            Msg::IndexDone(run, result) => {
                if run == self.index_run {
                    self.index_state = match result {
                        Ok(note) => IndexState::Done(note),
                        Err(e) if e == "Cancelado" => IndexState::Idle,
                        Err(e) => IndexState::Failed(e),
                    };
                }
            }
            Msg::Size(Ok((files, bytes))) => self.size = SizeState::Done { files, bytes },
            Msg::Size(Err(e)) => self.size = SizeState::Failed(e),
            Msg::Copy(CopyEvent::Start { index, total, name }) => {
                self.copy = CopyState::Running { index, total, name, progress: Progress::default() };
            }
            Msg::Copy(CopyEvent::Stats(p)) => {
                if let CopyState::Running { progress, .. } = &mut self.copy {
                    *progress = p;
                }
            }
            Msg::Copy(CopyEvent::Error(e)) => {
                if self.errors.len() < MAX_ERRORS {
                    self.errors.push(e);
                }
            }
            Msg::Copy(CopyEvent::Finished { cancelled, failed }) => {
                self.copy = CopyState::Finished(if cancelled {
                    "Copia cancelada. Lo ya copiado se queda en el destino.".to_string()
                } else if failed.is_empty() {
                    "Copia terminada sin errores.".to_string()
                } else {
                    format!("Copia terminada con errores en: {}", failed.join(", "))
                });
            }
        }
    }

    fn start_login(&mut self) {
        let Some(rclone) = self.rclone.clone() else { return };
        self.login = LoginState::Running;
        self.control.reset();
        let (conf, ctl, tx, ctx) = (self.conf.clone(), self.control.clone(), self.tx.clone(), self.ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(Msg::LoginDone(engine::login(&rclone, &conf, &ctl)));
            ctx.request_repaint();
        });
    }

    fn logout(&mut self) {
        let _ = std::fs::remove_file(&self.conf);
        self.logged_in = false;
        self.refresh();
        self.expanded.clear();
        self.selection.clear();
        self.query.clear();
        self.size = SizeState::Unknown;
        self.copy = CopyState::Idle;
    }

    fn ensure_loaded(&mut self, path: &str) {
        if self.nodes.contains_key(path) {
            return;
        }
        let Some(rclone) = self.rclone.clone() else { return };
        self.nodes.insert(path.to_string(), NodeState::Loading);
        let (conf, tx, ctx, path) = (self.conf.clone(), self.tx.clone(), self.ctx.clone(), path.to_string());
        thread::spawn(move || {
            let result = engine::list_entries(&rclone, &conf, &path);
            let _ = tx.send(Msg::Listed(path, result));
            ctx.request_repaint();
        });
    }

    fn ensure_index(&mut self) {
        if !matches!(self.index_state, IndexState::Idle) {
            return;
        }
        let Some(rclone) = self.rclone.clone() else { return };
        self.index_run += 1;
        self.index.clear();
        self.index_state = IndexState::Running;
        self.index_control = Control::default();
        let run = self.index_run;
        let (conf, ctl, tx, ctx) = (self.conf.clone(), self.index_control.clone(), self.tx.clone(), self.ctx.clone());
        thread::spawn(move || {
            let result = engine::index_dirs(&rclone, &conf, &ctl, &|batch| {
                let _ = tx.send(Msg::IndexBatch(run, batch));
                ctx.request_repaint();
            });
            let _ = tx.send(Msg::IndexDone(run, result));
            ctx.request_repaint();
        });
    }

    fn start_size(&mut self, plan: Vec<PlanItem>) {
        let Some(rclone) = self.rclone.clone() else { return };
        self.size = SizeState::Running;
        let (conf, tx, ctx) = (self.conf.clone(), self.tx.clone(), self.ctx.clone());
        thread::spawn(move || {
            let _ = tx.send(Msg::Size(engine::selection_size(&rclone, &conf, &plan, &Control::default())));
            ctx.request_repaint();
        });
    }

    fn start_copy(&mut self) {
        let Some(rclone) = self.rclone.clone() else { return };
        let dest = PathBuf::from(self.dest.trim());
        if !dest.is_dir() {
            self.copy = CopyState::Finished(format!("La carpeta de destino no existe: {}", dest.display()));
            return;
        }
        let plan = self.selection.plan();
        self.errors.clear();
        self.control.reset();
        self.copy = CopyState::Running { index: 0, total: plan.len(), name: String::new(), progress: Progress::default() };
        let (conf, ctl, tx, ctx) = (self.conf.clone(), self.control.clone(), self.tx.clone(), self.ctx.clone());
        let job = CopyJob { plan, dest, skip_existing: self.skip_existing, transfers: self.transfers };
        thread::spawn(move || {
            engine::run_copy(&rclone, &conf, &job, &ctl, &|event| {
                let _ = tx.send(Msg::Copy(event));
                ctx.request_repaint();
            });
        });
    }

    fn reveal(&mut self, path: &str) {
        self.query.clear();
        let mut ancestor = String::new();
        for part in path.split('/') {
            if !ancestor.is_empty() {
                ancestor.push('/');
            }
            ancestor.push_str(part);
            self.expanded.insert(ancestor.clone());
        }
        self.scroll_to = Some(path.to_string());
    }

    fn apply(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Toggle(path) => {
                    if !self.expanded.remove(&path) {
                        self.expanded.insert(path);
                    }
                }
                Action::Select { path, is_dir, on } => {
                    self.selection.set(&path, is_dir, on);
                    self.size = SizeState::Unknown;
                }
                Action::Retry(path) => {
                    self.nodes.remove(&path);
                }
                Action::Reveal(path) => self.reveal(&path),
            }
        }
    }

    fn remove_from_selection(&mut self, item: &PlanItem) {
        match item {
            PlanItem::Folder { src, .. } => self.selection.set(src, true, false),
            PlanItem::Files { src_dir, files, .. } => {
                for file in files {
                    let path = if src_dir.is_empty() { file.clone() } else { format!("{src_dir}/{file}") };
                    self.selection.set(&path, false, false);
                }
            }
        }
        self.size = SizeState::Unknown;
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let copying = self.is_copying();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(icon(ICON_CLOUD, 22.0).color(ACCENT));
            ui.label(egui::RichText::new("Copiar de OneDrive").font(semibold(15.5)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.logged_in {
                    if button(ui, ICON_LOGOUT, "Cerrar sesión", !copying).clicked() {
                        self.logout();
                    }
                    ui.add_space(4.0);
                    ui.weak("Sesión iniciada");
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, OK_GREEN);
                } else {
                    ui.weak("Sin sesión");
                }
            });
        });
        ui.add_space(8.0);
    }

    fn missing_rclone(&mut self, ui: &mut egui::Ui) {
        centered(ui, |ui| {
            card(ui, ICON_ERROR, "No encuentro rclone", |ui| {
                ui.label("Esta aplicación usa rclone para hablar con OneDrive. Instálalo y pulsa «Volver a comprobar»:");
                ui.add_space(4.0);
                ui.monospace("macOS:    brew install rclone");
                ui.monospace("Windows:  winget install Rclone.Rclone");
                ui.add_space(4.0);
                ui.weak("También puedes copiar el ejecutable de rclone junto a esta aplicación, o indicarlo a mano.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, ICON_REFRESH, "Volver a comprobar", true).clicked() {
                        self.rclone = engine::find_rclone();
                    }
                    if button(ui, ICON_FOLDER_OPEN, "Elegir rclone…", true).clicked()
                        && let Some(path) = rfd::FileDialog::new().pick_file()
                    {
                        self.rclone = Some(path);
                    }
                });
            });
        });
    }

    fn login_screen(&mut self, ui: &mut egui::Ui) {
        centered(ui, |ui| {
            card(ui, ICON_CLOUD, "Inicia sesión en OneDrive", |ui| {
                ui.label("Se abrirá el navegador para que autorices el acceso con tu cuenta de Microsoft.");
                ui.weak("La aplicación solo pide permiso de lectura: no puede modificar ni borrar nada en OneDrive.");
                ui.add_space(12.0);
                match &self.login {
                    LoginState::Running => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Esperando a que termines en el navegador…");
                        });
                        if button(ui, ICON_CLOSE, "Cancelar", true).clicked() {
                            self.control.cancel();
                        }
                    }
                    state => {
                        if let LoginState::Failed(e) = state {
                            ui.colored_label(ui.visuals().error_fg_color, format!("No se pudo iniciar sesión: {e}"));
                            ui.add_space(4.0);
                        }
                        if primary_button(ui, ICON_LOGIN, "Iniciar sesión", true).clicked() {
                            self.start_login();
                        }
                    }
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading("Carpetas y ficheros");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, ICON_REFRESH, "Actualizar", true).clicked() {
                    self.refresh();
                }
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(icon(ICON_SEARCH, 18.0)).on_hover_text("Buscar");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !self.query.is_empty() && icon_button(ui, ICON_CLOSE, "Borrar la búsqueda", true).clicked() {
                    self.query.clear();
                }
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Buscar carpeta en todo OneDrive…")
                        .margin(egui::Margin::symmetric(8, 5))
                        .desired_width(ui.available_width()),
                );
            });
        });
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(icon(ICON_SORT, 18.0)).on_hover_text("Ordenar por");
            let before = self.sort;
            let combo = egui::ComboBox::from_id_salt("sort").selected_text(self.sort.label()).show_ui(ui, |ui| {
                for key in SortKey::ALL {
                    ui.selectable_value(&mut self.sort, key, key.label());
                }
            });
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, "Ordenar por"));
            if self.sort != before {
                self.resort();
            }
        });
        ui.add_space(2.0);
    }

    fn index_status(&mut self, ui: &mut egui::Ui, results: usize) {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        match &self.index_state {
            IndexState::Running => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.weak(format!("Indexando carpetas… {} encontradas · {results} resultados", self.index.len()));
                });
            }
            IndexState::Done(note) => {
                ui.weak(format!("{results} resultados de {} carpetas indexadas", self.index.len()));
                if let Some(note) = note {
                    ui.weak(note);
                }
            }
            IndexState::Failed(e) => {
                ui.colored_label(ui.visuals().error_fg_color, format!("No se pudo indexar: {e}"));
                if icon_button(ui, ICON_REFRESH, "Reintentar", true).clicked() {
                    self.index_state = IndexState::Idle;
                }
            }
            IndexState::Idle => {}
        }
    }

    fn tree_rows<'a>(&'a self, to_load: &mut Vec<String>) -> Vec<Row<'a>> {
        let mut rows = Vec::new();
        self.push_dir("", 0, &mut rows, to_load);
        rows
    }

    fn push_dir<'a>(&'a self, path: &str, depth: usize, rows: &mut Vec<Row<'a>>, to_load: &mut Vec<String>) {
        match self.nodes.get(path) {
            None => {
                to_load.push(path.to_string());
                rows.push(Row::Loading(depth));
            }
            Some(NodeState::Loading) => rows.push(Row::Loading(depth)),
            Some(NodeState::Failed(message)) => {
                rows.push(Row::Failed { depth, path: path.to_string(), message: message.clone() });
            }
            Some(NodeState::Loaded(entries)) if entries.is_empty() => rows.push(Row::Empty(depth)),
            Some(NodeState::Loaded(entries)) => {
                for entry in entries {
                    rows.push(Row::Entry { depth, entry });
                    if entry.is_dir && self.expanded.contains(&entry.path) {
                        self.push_dir(&entry.path, depth + 1, rows, to_load);
                    }
                }
            }
        }
    }

    fn search_rows(&self) -> Vec<Row<'_>> {
        let query = text::fold(&self.query);
        let mut items: Vec<&IndexItem> = self.index.iter().filter(|i| text::matches_all_words(&i.folded_path, &query)).collect();
        items.sort_by(|a, b| compare_index(self.sort, a, b));
        items.into_iter().map(Row::Match).collect()
    }

    /// Check box, icon and name in one widget, so clicking the name also selects. The name is the part that
    /// gets truncated, and it is also the accessible name of the check box.
    fn check_box(&self, ui: &mut egui::Ui, path: &str, is_dir: bool, label: &str, actions: &mut Vec<Action>) {
        let check = self.selection.check(path);
        let mut on = check == Check::On;
        let symbol = if is_dir { icon(ICON_FOLDER, 18.0).color(FOLDER) } else { icon(ICON_DRAFT, 18.0).color(ui.visuals().weak_text_color()) };
        let name = egui::RichText::new(label).atom_shrink(true);
        let response = ui.add(egui::Checkbox::new(&mut on, (symbol, name)).indeterminate(check == Check::Partial));
        let enabled = ui.is_enabled();
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, label));
        if response.changed() {
            actions.push(Action::Select { path: path.to_string(), is_dir, on });
        }
    }

    /// Draws one row of the tree (or of the search results) with a fixed height, so `show_rows` can virtualise
    /// the list. Names are truncated to the panel width; dates and sizes go in right-aligned columns that are
    /// hidden when the panel gets too narrow.
    fn draw_row(&self, ui: &mut egui::Ui, row: &Row<'_>, actions: &mut Vec<Action>) {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_HEIGHT), egui::Sense::hover());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if matches!(row, Row::Entry { .. } | Row::Match(_)) && ui.rect_contains_pointer(rect) {
            ui.painter().rect_filled(rect, 4.0, ui.visuals().widgets.hovered.weak_bg_fill.gamma_multiply(0.6));
        }
        let mut row_ui = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(4.0, 0.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut row_ui;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let (show_date, show_size) = (rect.width() >= 300.0, rect.width() >= 400.0);
        match row {
            Row::Loading(depth) => {
                ui.add_space(*depth as f32 * INDENT + ARROW);
                ui.spinner();
                ui.weak("Cargando…");
            }
            Row::Empty(depth) => {
                ui.add_space(*depth as f32 * INDENT + ARROW);
                ui.weak("(vacía)");
            }
            Row::Failed { depth, path, message } => {
                ui.add_space(*depth as f32 * INDENT + ARROW);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, ICON_REFRESH, "Reintentar", true).clicked() {
                        actions.push(Action::Retry(path.clone()));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.colored_label(ui.visuals().error_fg_color, message);
                    });
                });
            }
            Row::Entry { depth, entry } => {
                ui.add_space(*depth as f32 * INDENT);
                if entry.is_dir {
                    let open = self.expanded.contains(&entry.path);
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(ARROW, ARROW), egui::Sense::click());
                    let chevron = if open { ICON_EXPAND_MORE } else { ICON_CHEVRON_RIGHT };
                    let color = if response.hovered() { ui.visuals().strong_text_color() } else { ui.visuals().weak_text_color() };
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, chevron.codepoint, egui::FontId::new(20.0, chevron.font_family()), color);
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.clicked() {
                        actions.push(Action::Toggle(entry.path.clone()));
                    }
                } else {
                    ui.add_space(ARROW + ui.spacing().item_spacing.x);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if show_size {
                        column(ui, SIZE_COLUMN, entry.size.map(human_bytes).unwrap_or_default());
                    }
                    if show_date {
                        column(ui, DATE_COLUMN, entry.modified.map(text::format_date).unwrap_or_default());
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        self.check_box(ui, &entry.path, entry.is_dir, &entry.name, actions);
                    });
                });
            }
            Row::Match(item) => {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, ICON_MY_LOCATION, "Mostrar en el árbol", true).clicked() {
                        actions.push(Action::Reveal(item.path.clone()));
                    }
                    if show_date {
                        column(ui, DATE_COLUMN, item.modified.map(text::format_date).unwrap_or_default());
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        self.check_box(ui, &item.path, true, &item.name, actions);
                        let parent = item.parent();
                        ui.weak(if parent.is_empty() { "raíz" } else { parent }).on_hover_text(&item.path);
                    });
                });
            }
        }
    }

    fn tree_panel(&mut self, ui: &mut egui::Ui) {
        self.toolbar(ui);
        let searching = !self.query.trim().is_empty();
        if searching {
            self.ensure_index();
            let results = self.search_rows().len();
            self.index_status(ui, results);
        }
        ui.separator();

        let wanted = self.scroll_to.clone();
        let (mut actions, mut to_load) = (Vec::new(), Vec::new());
        let (found, still_loading) = {
            let rows = if searching { self.search_rows() } else { self.tree_rows(&mut to_load) };
            let found = wanted.as_ref().and_then(|w| rows.iter().position(|r| matches!(r, Row::Entry { entry, .. } if &entry.path == w)));
            let still_loading = rows.iter().any(|r| matches!(r, Row::Loading(_)));
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if let Some(index) = found {
                    area = area.vertical_scroll_offset((index as f32 * ROW_HEIGHT - 40.0).max(0.0));
                }
                area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    for row in &rows[range] {
                        self.draw_row(ui, row, &mut actions);
                    }
                });
            });
            (found, still_loading)
        };
        if found.is_some() || (wanted.is_some() && !still_loading) {
            self.scroll_to = None;
        }
        for path in to_load {
            self.ensure_loaded(&path);
        }
        self.apply(actions);
    }

    fn selection_card(&mut self, ui: &mut egui::Ui, plan: &[PlanItem]) {
        let mut remove = Vec::new();
        card(ui, ICON_CHECKLIST, "Selección", |ui| {
            if plan.is_empty() {
                ui.weak("Marca carpetas o ficheros en la lista. Al marcar una carpeta se incluye todo lo que contiene; puedes desmarcar lo que no quieras.");
            } else {
                egui::ScrollArea::vertical().id_salt("plan").max_height(160.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for item in plan {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if icon_button(ui, ICON_CLOSE, "Quitar", true).clicked() {
                                    remove.push(item.clone());
                                }
                                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let symbol = match item {
                                        PlanItem::Folder { .. } => icon(ICON_FOLDER, 18.0).color(FOLDER),
                                        PlanItem::Files { .. } => icon(ICON_DRAFT, 18.0).color(ui.visuals().weak_text_color()),
                                    };
                                    ui.label(symbol);
                                    ui.add(egui::Label::new(describe(item)).truncate());
                                });
                            });
                        });
                    }
                });
            }
            ui.add_space(6.0);
            let calculating = matches!(self.size, SizeState::Running);
            ui.horizontal_wrapped(|ui| {
                if button(ui, ICON_CALCULATE, "Calcular tamaño", !plan.is_empty() && !calculating).clicked() {
                    self.start_size(plan.to_vec());
                }
                match &self.size {
                    SizeState::Unknown => {}
                    SizeState::Running => {
                        ui.spinner();
                        ui.weak("Calculando…");
                    }
                    SizeState::Done { files, bytes } => {
                        ui.label(egui::RichText::new(format!("{files} ficheros · {}", human_bytes(*bytes))).font(semibold(13.5)));
                    }
                    SizeState::Failed(e) => {
                        ui.colored_label(ui.visuals().error_fg_color, e);
                    }
                }
            });
        });
        for item in remove {
            self.remove_from_selection(&item);
        }
    }

    fn destination_card(&mut self, ui: &mut egui::Ui, plan: &[PlanItem]) {
        let copying = self.is_copying();
        card(ui, ICON_FOLDER_OPEN, "Destino", |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if button(ui, ICON_FOLDER_OPEN, "Elegir…", true).clicked()
                        && let Some(dir) = rfd::FileDialog::new().pick_folder()
                    {
                        self.dest = dir.display().to_string();
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dest)
                            .hint_text("Carpeta donde copiar")
                            .margin(egui::Margin::symmetric(8, 5))
                            .desired_width(ui.available_width()),
                    );
                });
            });
            ui.add_space(2.0);
            ui.checkbox(&mut self.skip_existing, "No sobrescribir los ficheros que ya existan en el destino");
            ui.horizontal(|ui| {
                let label = ui.label("Descargas simultáneas");
                ui.add(egui::DragValue::new(&mut self.transfers).range(1..=16)).labelled_by(label.id).on_hover_text(
                    "4 por defecto. Más no siempre acelera: OneDrive limita el ritmo por cuenta.",
                );
            });
            ui.weak("Cada carpeta se copia dentro del destino, con su mismo nombre. Nunca se borra nada.");
            ui.add_space(10.0);
            let can_copy = !copying && !plan.is_empty() && !self.dest.trim().is_empty();
            ui.horizontal(|ui| {
                if primary_button(ui, ICON_DOWNLOAD, "Copiar", can_copy).clicked() {
                    self.start_copy();
                }
                if copying && button(ui, ICON_STOP, "Cancelar", true).clicked() {
                    self.control.cancel();
                }
            });
        });
    }

    fn progress_card(&self, ui: &mut egui::Ui) {
        match &self.copy {
            CopyState::Idle => {}
            CopyState::Finished(summary) => {
                card(ui, ICON_CHECK_CIRCLE, "Resultado", |ui| {
                    ui.label(summary);
                });
            }
            CopyState::Running { index, total, name, progress } => {
                card(ui, ICON_DOWNLOADING, "Copiando", |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                    ui.label(format!("Elemento {} de {}: {}", index + 1, total, name));
                    let fraction = if progress.total_bytes > 0 { progress.bytes as f32 / progress.total_bytes as f32 } else { 0.0 };
                    let fraction = fraction.clamp(0.0, 1.0);
                    ui.add(egui::ProgressBar::new(fraction).fill(ACCENT).desired_height(8.0).corner_radius(egui::CornerRadius::same(4)));
                    let eta = progress.eta.map(|s| format!(" · quedan {}", human_eta(s))).unwrap_or_default();
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{:.0} %", fraction * 100.0)).font(semibold(13.5)));
                        ui.label(format!(
                            "{} de {} · {}/s{}",
                            human_bytes(progress.bytes),
                            human_bytes(progress.total_bytes),
                            human_bytes(progress.speed as u64),
                            eta
                        ));
                    });
                    ui.label(format!("Ficheros: {} de {}", progress.files_done, progress.files_total));
                    for current in &progress.current {
                        ui.weak(current).on_hover_text(current);
                    }
                });
            }
        }
    }

    fn errors_card(&self, ui: &mut egui::Ui) {
        if self.errors.is_empty() {
            return;
        }
        let color = ui.visuals().error_fg_color;
        card(ui, ICON_ERROR, &format!("Errores ({})", self.errors.len()), |ui| {
            egui::ScrollArea::vertical().id_salt("errors").max_height(180.0).auto_shrink([false, true]).show(ui, |ui| {
                for e in &self.errors {
                    ui.colored_label(color, e);
                }
            });
        });
    }

    fn copy_panel(&mut self, ui: &mut egui::Ui) {
        let plan = self.selection.plan();
        egui::ScrollArea::vertical().id_salt("copy").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            self.selection_card(ui, &plan);
            ui.add_space(CARD_GAP);
            self.destination_card(ui, &plan);
            if !matches!(self.copy, CopyState::Idle) {
                ui.add_space(CARD_GAP);
                self.progress_card(ui);
            }
            if !self.errors.is_empty() {
                ui.add_space(CARD_GAP);
                self.errors_card(ui);
            }
            ui.add_space(4.0);
        });
    }
}

impl App {
    fn pump(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            self.handle(msg);
        }
    }

    fn show(&mut self, ui: &mut egui::Ui) {
        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        if self.rclone.is_none() {
            egui::CentralPanel::default_margins().show(ui, |ui| self.missing_rclone(ui));
        } else if !self.logged_in {
            egui::CentralPanel::default_margins().show(ui, |ui| self.login_screen(ui));
        } else {
            let total = ui.available_width();
            let max = (total - COPY_MIN).max(TREE_MIN);
            egui::Panel::left("tree")
                .resizable(true)
                .default_size((total * 0.5).clamp(TREE_MIN, 560.0))
                .size_range(TREE_MIN..=max)
                .show(ui, |ui| self.tree_panel(ui));
            egui::CentralPanel::default_margins().show(ui, |ui| self.copy_panel(ui));
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.pump();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}

#[cfg(test)]
mod tests {
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;

    fn entry(parent: &str, name: &str, is_dir: bool, size: Option<u64>, modified: i64) -> Entry {
        Entry::new(parent, name, is_dir, size, Some(modified))
    }

    fn app() -> App {
        let conf = std::env::temp_dir().join("onedrive-copier-ui-tests.conf");
        let mut app = App::with(egui::Context::default(), Some(PathBuf::from("/bin/true")), conf);
        app.logged_in = true;
        app.nodes.insert(
            String::new(),
            NodeState::Loaded(vec![
                entry("", "Imágenes", true, None, 100),
                entry("", "Documentos", true, None, 300),
                entry("", "notas.txt", false, Some(2048), 200),
            ]),
        );
        app.nodes.insert(
            "Imágenes".to_string(),
            NodeState::Loaded(vec![entry("Imágenes", "2015", true, None, 10), entry("Imágenes", "foto.jpg", false, Some(5_000_000), 20)]),
        );
        app.nodes.insert("Imágenes/2015".to_string(), NodeState::Loaded(Vec::new()));
        app.nodes.insert("Documentos".to_string(), NodeState::Failed("sin permiso".to_string()));
        app.resort();
        app
    }

    fn names(app: &App) -> Vec<String> {
        app.tree_rows(&mut Vec::new())
            .iter()
            .map(|row| match row {
                Row::Entry { depth, entry } => format!("{}{}", "  ".repeat(*depth), entry.name),
                Row::Loading(d) => format!("{}...", "  ".repeat(*d)),
                Row::Empty(d) => format!("{}(vacía)", "  ".repeat(*d)),
                Row::Failed { depth, message, .. } => format!("{}!{message}", "  ".repeat(*depth)),
                Row::Match(item) => item.path.clone(),
            })
            .collect()
    }

    fn harness(app: App) -> Harness<'static, App> {
        Harness::builder().with_size(egui::vec2(1100.0, 700.0)).with_context_setup(setup_style).build_ui_state(
            |ui, app: &mut App| {
                app.pump();
                app.show(ui);
            },
            app,
        )
    }

    #[test]
    fn tree_lists_folders_before_files_and_nests_expanded_ones() {
        let mut app = app();
        assert_eq!(names(&app), ["Documentos", "Imágenes", "notas.txt"]);
        app.expanded.insert("Imágenes".to_string());
        app.expanded.insert("Documentos".to_string());
        app.expanded.insert("Imágenes/2015".to_string());
        assert_eq!(
            names(&app),
            ["Documentos", "  !sin permiso", "Imágenes", "  2015", "    (vacía)", "  foto.jpg", "notas.txt"]
        );
    }

    #[test]
    fn expanding_an_unloaded_folder_asks_to_load_it() {
        let mut app = app();
        app.expanded.insert("Imágenes/2015".to_string());
        app.nodes.remove("Imágenes/2015");
        app.expanded.insert("Imágenes".to_string());
        let mut to_load = Vec::new();
        let rows = app.tree_rows(&mut to_load);
        assert_eq!(to_load, ["Imágenes/2015"]);
        assert!(rows.iter().any(|r| matches!(r, Row::Loading(2))));
    }

    #[test]
    fn changing_the_sort_reorders_every_loaded_folder() {
        let mut app = app();
        app.sort = SortKey::DateAsc;
        app.resort();
        assert_eq!(names(&app), ["Imágenes", "Documentos", "notas.txt"]);
        app.sort = SortKey::NameDesc;
        app.resort();
        assert_eq!(names(&app), ["Imágenes", "Documentos", "notas.txt"]);
        app.sort = SortKey::NameAsc;
        app.resort();
        assert_eq!(names(&app), ["Documentos", "Imágenes", "notas.txt"]);
    }

    #[test]
    fn search_matches_any_word_order_ignoring_accents_and_sorts_results() {
        let mut app = app();
        app.index = vec![
            IndexItem::new("Imágenes/2015/Toledo RAW", Some(5)),
            IndexItem::new("Imágenes/2015/Toledo", Some(9)),
            IndexItem::new("Imágenes/2016/Ojén", Some(1)),
        ];
        app.query = "RAW toledo".to_string();
        let found = |app: &App| app.search_rows().iter().filter_map(|r| if let Row::Match(i) = r { Some(i.name.clone()) } else { None }).collect::<Vec<_>>();
        assert_eq!(found(&app), ["Toledo RAW"]);
        app.query = "imagenes TOLEDO".to_string();
        assert_eq!(found(&app), ["Toledo", "Toledo RAW"]);
        app.sort = SortKey::DateAsc;
        assert_eq!(found(&app), ["Toledo RAW", "Toledo"]);
        app.query = "ojen".to_string();
        assert_eq!(found(&app), ["Ojén"]);
    }

    #[test]
    fn reveal_expands_every_ancestor_and_clears_the_search() {
        let mut app = app();
        app.query = "algo".to_string();
        app.reveal("A/B/C");
        assert!(app.query.is_empty());
        for path in ["A", "A/B", "A/B/C"] {
            assert!(app.expanded.contains(path), "{path}");
        }
        assert_eq!(app.scroll_to.as_deref(), Some("A/B/C"));
    }

    #[test]
    fn clicking_a_folder_checkbox_selects_everything_inside_and_a_child_makes_it_partial() {
        let mut app = app();
        app.expanded.insert("Imágenes".to_string());
        let mut harness = harness(app);
        harness.run();

        harness.get_by_label("Imágenes").click();
        harness.run();
        let selection = &harness.state().selection;
        assert_eq!(selection.check("Imágenes"), Check::On);
        assert_eq!(selection.check("Imágenes/foto.jpg"), Check::On);
        assert_eq!(selection.check("Imágenes/2015"), Check::On);
        assert_eq!(selection.check("Documentos"), Check::Off);

        harness.get_by_label("foto.jpg").click();
        harness.run();
        let selection = &harness.state().selection;
        assert_eq!(selection.check("Imágenes"), Check::Partial);
        assert_eq!(selection.check("Imágenes/foto.jpg"), Check::Off);
        assert_eq!(selection.check("Imágenes/2015"), Check::On);
        assert_eq!(
            selection.plan(),
            vec![PlanItem::Folder { src: "Imágenes".into(), dest: "Imágenes".into(), excludes: vec!["foto.jpg".into()] }]
        );

        harness.get_by_label("Imágenes").click();
        harness.run();
        assert_eq!(harness.state().selection.check("Imágenes"), Check::On);
        harness.get_by_label("Imágenes").click();
        harness.run();
        assert!(harness.state().selection.is_empty());
    }

    #[test]
    fn selecting_a_loose_file_shows_it_in_the_selection_panel_and_it_can_be_removed() {
        let mut harness = harness(app());
        harness.run();
        harness.get_by_label("notas.txt").click();
        harness.run();
        assert_eq!(harness.state().selection.plan().len(), 1);
        harness.get_by_label_contains("1 fichero(s) de la raíz").hover();
        harness.get_by_label("Quitar").click();
        harness.run();
        assert!(harness.state().selection.is_empty());
    }

    #[test]
    fn every_screen_state_draws_without_panicking() {
        let mut app = app();
        app.query = "imag".to_string();
        app.index = vec![IndexItem::new("Imágenes/2015", Some(5))];
        app.index_state = IndexState::Done(Some("Algunas carpetas no se pudieron listar: X".to_string()));
        app.selection.set("Imágenes", true, true);
        app.size = SizeState::Done { files: 3, bytes: 4_000_000 };
        app.copy = CopyState::Running {
            index: 0,
            total: 2,
            name: "Imágenes".to_string(),
            progress: Progress { bytes: 5, total_bytes: 10, speed: 1e6, eta: Some(90), files_done: 1, files_total: 2, current: vec!["a.jpg".to_string()] },
        };
        app.errors.push("x/y.jpg: Failed to copy".to_string());
        let mut screen = harness(app);
        screen.run_steps(3);
        screen.get_by_label("Quitar");
        screen.get_by_label_contains("Elemento 1 de 2");

        let mut missing = App::with(egui::Context::default(), None, std::env::temp_dir().join("onedrive-copier-ui-tests-2.conf"));
        missing.logged_in = false;
        let mut screen = harness(missing);
        screen.run_steps(2);
        screen.get_by_label("No encuentro rclone");

        let conf = std::env::temp_dir().join("onedrive-copier-ui-tests-3.conf");
        let mut logged_out = App::with(egui::Context::default(), Some(PathBuf::from("/bin/true")), conf);
        logged_out.logged_in = false;
        logged_out.login = LoginState::Failed("rechazado".to_string());
        let mut screen = harness(logged_out);
        screen.run_steps(2);
        screen.get_by_label_contains("rechazado");
    }

    /// A busy, realistic state: long names, nested folders, a partial selection, a copy in progress and errors.
    fn busy_app() -> App {
        let mut app = app();
        app.nodes.insert(
            String::new(),
            NodeState::Loaded(vec![
                entry("", "Imágenes", true, None, 1_700_000_000),
                entry("", "Documentos", true, None, 1_690_000_000),
                entry("", "Proyectos de la empresa con un nombre bastante largo 2019-2024", true, None, 1_650_000_000),
                entry("", "Música", true, None, 1_600_000_000),
                entry("", "notas de la reunión trimestral con el equipo de producto.txt", false, Some(2048), 1_710_000_000),
                entry("", "presupuesto.xlsx", false, Some(184_000), 1_705_000_000),
            ]),
        );
        app.nodes.insert(
            "Imágenes".to_string(),
            NodeState::Loaded(vec![
                entry("Imágenes", "2015", true, None, 1_420_000_000),
                entry("Imágenes", "2016", true, None, 1_450_000_000),
                entry("Imágenes", "Vacaciones en la costa de Asturias y Cantabria (verano)", true, None, 1_500_000_000),
                entry("Imágenes", "IMG_20230715_183422_HDR_panorámica_final_editada.jpg", false, Some(5_400_000), 1_689_000_000),
                entry("Imágenes", "foto.jpg", false, Some(5_000_000), 1_680_000_000),
            ]),
        );
        app.nodes.insert("Imágenes/2015".to_string(), NodeState::Loaded(Vec::new()));
        app.nodes.insert("Imágenes/2016".to_string(), NodeState::Loading);
        app.resort();
        app.expanded.extend(["Imágenes", "Imágenes/2015", "Imágenes/2016", "Documentos"].map(String::from));
        app.selection.set("Imágenes", true, true);
        app.selection.set("Imágenes/foto.jpg", false, false);
        app.selection.set("Proyectos de la empresa con un nombre bastante largo 2019-2024", true, true);
        app.selection.set("notas de la reunión trimestral con el equipo de producto.txt", false, true);
        app.size = SizeState::Done { files: 1234, bytes: 48_300_000_000 };
        app.dest = "/home/usuario/Copias de seguridad/OneDrive/2024-11-28".to_string();
        app.copy = CopyState::Running {
            index: 1,
            total: 3,
            name: "Proyectos de la empresa con un nombre bastante largo 2019-2024".to_string(),
            progress: Progress {
                bytes: 12_400_000_000,
                total_bytes: 31_000_000_000,
                speed: 4_300_000.0,
                eta: Some(4321),
                files_done: 412,
                files_total: 980,
                current: vec![
                    "Proyectos de la empresa con un nombre bastante largo 2019-2024/Cliente A/entregables/vídeo_final_4K.mov".to_string(),
                    "Proyectos de la empresa con un nombre bastante largo 2019-2024/Cliente B/fotos/IMG_0001.CR2".to_string(),
                ],
            },
        };
        for i in 0..4 {
            app.errors.push(format!(
                "Proyectos de la empresa con un nombre bastante largo 2019-2024/Cliente C/archivo_{i}.pdf: Failed to copy: couldn't open file: 403 Forbidden"
            ));
        }
        app
    }

    /// Renders the app at several window sizes into `$SCREENSHOT_DIR` (default `target/screenshots`).
    /// Needs a GPU or a software Vulkan driver (lavapipe): `cargo test --release screenshots -- --ignored`.
    #[test]
    #[ignore]
    fn screenshots() {
        let dir = std::env::var("SCREENSHOT_DIR").map_or_else(|_| PathBuf::from("target/screenshots"), PathBuf::from);
        std::fs::create_dir_all(&dir).unwrap();
        let shots: [(&str, egui::Theme, [f32; 2]); 5] = [
            ("login-1000x600", egui::Theme::Dark, [1000.0, 600.0]),
            ("normal-1280x800", egui::Theme::Dark, [1280.0, 800.0]),
            ("light-1280x800", egui::Theme::Light, [1280.0, 800.0]),
            ("medium-1000x600", egui::Theme::Dark, [1000.0, 600.0]),
            ("min-760x480", egui::Theme::Dark, [760.0, 480.0]),
        ];
        for (name, theme, size) in shots {
            let mut harness = Harness::builder().with_size(egui::Vec2::from(size)).with_theme(theme).with_context_setup(setup_style).wgpu().build_ui_state(
                |ui, app: &mut App| {
                    app.pump();
                    app.show(ui);
                },
                if name.starts_with("login") {
                    let mut app = busy_app();
                    app.logged_in = false;
                    app
                } else {
                    busy_app()
                },
            );
            harness.run_steps(4);
            let path = dir.join(format!("{name}.png"));
            harness.render().unwrap().save(&path).unwrap();
            println!("{}", path.display());
        }
    }
}
