//! The settings dialog and the first-run welcome screen.

use std::sync::mpsc;
use std::sync::Arc;

use flashfind_core::cloudfolders::{self, CloudFolder};
use flashfind_core::config::{normalize_excluded_folder, normalize_root, path_is_within, Config};
use flashfind_core::engine::{Engine, Status};
use flashfind_core::filters::{self, Filter};
use flashfind_core::ntfs::FileTableUse;
use flashfind_core::ocr::Recognizer;
use flashfind_core::text::{format_count, format_size};
use eframe::egui::{self, RichText, Ui};

use crate::app::UiState;
use crate::desktop::hotkey::{Hotkey, LauncherHotkey, ModifierChord};
use crate::desktop::{Desktop, HotkeyState, LauncherHotkeyState, Prefs};
use crate::i18n::{self, tr, Language};
use crate::icons::{self, Symbol};
use crate::platform;
use crate::results::format_time;
use crate::theme::{Palette, PaletteChoice, ThemeChoice};
use crate::update::{self, Updater};

/// Runs the native folder dialog without blocking the interface.
#[derive(Default)]
pub struct FolderPicker {
    pending: Option<mpsc::Receiver<Option<String>>>,
}

impl FolderPicker {
    pub fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    /// Ask for a folder in a dialog called `title`, which opens on the
    /// folder `start` if one is given.
    pub fn open(&mut self, ctx: &egui::Context, title: &'static str, start: Option<String>) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("folder-dialog".into())
            .spawn(move || {
                let _ = tx.send(platform::pick_folder(title, start.as_deref()));
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.pending = Some(rx);
        }
    }

    /// The chosen folder, once the dialog has been answered.
    pub fn poll(&mut self) -> Option<String> {
        let rx = self.pending.as_ref()?;
        match rx.try_recv() {
            Ok(choice) => {
                self.pending = None;
                choice
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }
}

/// Non-blocking file picker for local ONNX / GGUF embedding models.
#[derive(Default)]
struct ModelPicker {
    pending: Option<mpsc::Receiver<Option<String>>>,
}

impl ModelPicker {
    fn is_open(&self) -> bool {
        self.pending.is_some()
    }

    fn open(&mut self, ctx: &egui::Context, title: String) {
        if self.pending.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("model-dialog".into())
            .spawn(move || {
                let chosen = rfd::FileDialog::new()
                    .set_title(&title)
                    .add_filter("Modèles (ONNX, GGUF)", &["onnx", "gguf"])
                    .pick_file()
                    .map(|p| p.to_string_lossy().into_owned());
                let _ = tx.send(chosen);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.pending = Some(rx);
        }
    }

    fn poll(&mut self) -> Option<String> {
        let rx = self.pending.as_ref()?;
        match rx.try_recv() {
            Ok(choice) => {
                self.pending = None;
                choice
            }
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.pending = None;
                None
            }
        }
    }
}

/// What the dialog for a folder to index is called, and the one for a
/// folder to leave out.
const CHOOSE_TO_INDEX: &str = "Choose a folder to index";
/// The tick box that goes with adding a folder.
const READ_CONTENTS: &str = "Read file contents";
const READ_CONTENTS_HINT: &str = "Read the text inside the files of the folder, so that they \
     are found by what is in them as well.\n\nWithout this its files are found by name only, \
     and nothing of them is read.";
/// Why the tick box cannot be used, where it cannot.
const NO_CONTENTS_HINT: &str = "No file contents are read at all: \
     Indexing → Index the text inside files is switched off.";

/// The tick box for reading the contents of a folder's files. Where no
/// contents are read at all it shows what the folder is set to, and cannot
/// be changed.
fn read_contents_box(
    ui: &mut Ui,
    read: &mut bool,
    label: &str,
    at_all: bool,
    lang: Language,
) -> egui::Response {
    let response = ui.add_enabled(at_all, egui::Checkbox::new(read, label));
    if at_all {
        response.on_hover_text(tr(
            lang,
            READ_CONTENTS_HINT,
            "Lire le texte à l’intérieur des fichiers du dossier afin de pouvoir \
             les retrouver aussi par leur contenu.\n\nSans cette option, ses fichiers \
             ne sont trouvés que par leur nom, et leur contenu n’est pas lu.",
        ))
    } else {
        response.on_disabled_hover_text(tr(
            lang,
            NO_CONTENTS_HINT,
            "Aucun contenu de fichier n’est lu : \
             Indexation → Indexer le texte à l’intérieur des fichiers est désactivé.",
        ))
    }
}
const CHOOSE_TO_EXCLUDE: &str = "Choose a folder to exclude";

/// How wide the button is that takes a filter off the list.
const REMOVE_WIDTH: f32 = 86.0;

/// The pages of the settings dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Folders,
    Indexing,
    Filters,
    General,
}

impl Page {
    const ALL: [Page; 4] = [Page::General, Page::Folders, Page::Indexing, Page::Filters];

    fn id(self) -> &'static str {
        match self {
            Page::Folders => "Folders",
            Page::Indexing => "Indexing",
            Page::Filters => "Filters",
            Page::General => "General",
        }
    }

    fn label(self, lang: Language) -> &'static str {
        match self {
            Page::Folders => tr(lang, "Folders", "Dossiers"),
            Page::Indexing => tr(lang, "Indexing", "Indexation"),
            Page::Filters => tr(lang, "Filters", "Filtres"),
            Page::General => tr(lang, "General", "Général"),
        }
    }
}

/// The settings that take effect while the dialog is open, as they were
/// when it opened: Cancel puts them back.
struct Before {
    theme: ThemeChoice,
    palette: PaletteChoice,
    language: Language,
    typo_tolerance: bool,
    favor_used: bool,
    remember_searches: bool,
    prefs: Prefs,
    starts_at_login: bool,
    looks_for_updates: bool,
}

/// The parts of the program that the settings are about.
pub struct Program<'a> {
    pub engine: &'a Arc<Engine>,
    pub desktop: &'a Desktop,
    pub updater: &'a Updater,
    /// How many recent searches are remembered.
    pub recent_searches: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordingTarget {
    Window,
    Launcher,
}

pub struct SettingsDialog {
    open: bool,
    page: Page,
    draft: Config,
    excludes: String,
    new_root: String,
    /// Are the contents of the files read in the folder that is added
    /// next?
    new_reads_contents: bool,
    /// A folder to leave out, as far as it is typed.
    new_excluded: String,
    error: Option<String>,
    picker: FolderPicker,
    /// The dialog for a folder to leave out.
    exclude_picker: FolderPicker,
    /// File picker for an optional local ONNX/GGUF embedding model.
    model_picker: ModelPicker,
    /// Start at the top again each time a page opens.
    scroll_to_top: bool,
    before: Option<Before>,
    starts_at_login: bool,
    /// Which shortcut is currently being recorded, if any.
    recording: Option<RecordingTarget>,
    /// Peak modifier chord observed while recording the Quick Launcher shortcut.
    launcher_peak: Option<ModifierChord>,
    /// Whether any non-modifier key was pressed while recording the launcher chord.
    launcher_non_mod: bool,
    /// Why the last key press could not be the shortcut.
    recording_hint: Option<&'static str>,
    /// What this computer has for reading scans; looked for when the
    /// Indexing page is first shown.
    recognizer: Option<Option<Recognizer>>,
    /// A page that the user asked to see in the browser.
    link: Option<String>,
    /// The folders of cloud storage on this computer; looked for when
    /// the dialog opens.
    cloud_folders: Vec<CloudFolder>,
    /// How many files the record of what was opened holds; counted when
    /// the General page is first shown.
    used: Option<usize>,
    /// The user asked for the recent searches to be forgotten.
    forget_searches: bool,
    /// The filters as they are being changed (see
    /// `flashfind_core::filters`).
    filters: Vec<Filter>,
    /// The filters as they were saved, until the window has taken them.
    saved_filters: Option<Vec<Filter>>,
    /// Put the keyboard into the name of the last filter: it was just
    /// added.
    name_new_filter: bool,
}

impl SettingsDialog {
    pub fn new() -> SettingsDialog {
        SettingsDialog {
            open: false,
            page: Page::General,
            draft: Config::default(),
            excludes: String::new(),
            new_root: String::new(),
            new_reads_contents: true,
            new_excluded: String::new(),
            error: None,
            picker: FolderPicker::default(),
            exclude_picker: FolderPicker::default(),
            model_picker: ModelPicker::default(),
            scroll_to_top: false,
            before: None,
            starts_at_login: false,
            recording: None,
            launcher_peak: None,
            launcher_non_mod: false,
            recording_hint: None,
            recognizer: None,
            cloud_folders: Vec::new(),
            link: None,
            used: None,
            forget_searches: false,
            filters: Vec::new(),
            saved_filters: None,
            name_new_filter: false,
        }
    }

    /// The filters that were saved in the dialog, to be taken once.
    pub fn take_filters(&mut self) -> Option<Vec<Filter>> {
        self.saved_filters.take()
    }

    /// Whether the recent searches are to be forgotten, asked for in the
    /// dialog; answered once.
    pub fn take_forget_searches(&mut self) -> bool {
        std::mem::take(&mut self.forget_searches)
    }

    /// A page that was asked for in the dialog, to be opened once.
    pub fn take_link(&mut self) -> Option<String> {
        self.link.take()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Is the dialog waiting for the user to press their new shortcut?
    pub fn is_recording(&self) -> bool {
        self.open && self.recording.is_some()
    }

    /// The shortcut that is in use was pressed while a new one was asked
    /// for: it stays.
    pub fn keep_shortcut(&mut self) {
        self.recording = None;
        self.launcher_peak = None;
        self.launcher_non_mod = false;
        self.recording_hint = None;
    }

    pub fn open(&mut self, engine: &Engine, desktop: &Desktop) {
        self.draft = engine.config();
        self.excludes = self.draft.exclude.join("\n");
        self.new_root.clear();
        self.new_reads_contents = true;
        self.new_excluded.clear();
        self.error = None;
        self.open = true;
        self.page = Page::General;
        self.scroll_to_top = true;
        self.before = None;
        self.starts_at_login = desktop
            .program()
            .is_some_and(|program| program.starts_at_login());
        self.recording = None;
        self.launcher_peak = None;
        self.launcher_non_mod = false;
        self.recording_hint = None;
        self.recognizer = None;
        self.cloud_folders = cloudfolders::folders();
        self.used = None;
        self.filters = filters::load(&engine.paths().filters_file());
        self.name_new_filter = false;
    }

    /// Open on the filters.
    pub fn open_filters(&mut self, engine: &Engine, desktop: &Desktop) {
        self.open(engine, desktop);
        self.page = Page::Filters;
    }

    /// Open on the settings for what is indexed and how: scanned
    /// documents, files that are kept online.
    pub fn open_indexing(&mut self, engine: &Engine, desktop: &Desktop) {
        self.open(engine, desktop);
        self.page = Page::Indexing;
    }

    /// Put back what took effect while the dialog was open.
    fn restore(
        &mut self,
        ctx: &egui::Context,
        desktop: &Desktop,
        updater: &Updater,
        state: &mut UiState,
    ) {
        let Some(before) = self.before.take() else {
            return;
        };
        if updater.view().automatic != before.looks_for_updates {
            updater.set_automatic(before.looks_for_updates);
        }
        if state.theme != before.theme || state.palette != before.palette {
            state.theme = before.theme;
            state.palette = before.palette;
            state.theme.apply(state.palette, ctx);
        }
        if state.language != before.language {
            state.language = before.language;
            desktop.set_language(state.language);
        }
        state.typo_tolerance = before.typo_tolerance;
        state.favor_used = before.favor_used;
        state.remember_searches = before.remember_searches;
        desktop.set_prefs(before.prefs);
        if self.starts_at_login != before.starts_at_login {
            if let Some(program) = desktop.program() {
                if let Err(e) = program.start_at_login(before.starts_at_login) {
                    log::warn!("{e}");
                }
            }
        }
    }

    fn add_root(&mut self, path: &str, lang: Language) {
        match normalize_root(path) {
            Ok(root) if !std::path::Path::new(&root).is_dir() => {
                self.error = Some(match lang {
                    Language::English => format!("{root} is not a folder"),
                    Language::French => format!("{root} n’est pas un dossier"),
                });
            }
            Ok(root) => {
                // Asked for by name, it is indexed: it cannot be left out
                // as well.
                self.draft.excluded_folders.retain(|folder| *folder != root);
                // A folder that is on the list is read as the list says.
                if !self.draft.roots.contains(&root) {
                    self.draft
                        .set_reads_contents(&root, self.new_reads_contents);
                    self.draft.roots.push(root);
                }
                self.new_root.clear();
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{path}: {e}")),
        }
    }

    /// Put a folder on the list of those that are left out.
    fn exclude_folder(&mut self, path: &str) {
        match normalize_excluded_folder(path) {
            Ok(folder) => match self.draft.why_not_excluded(&folder) {
                Some(why) => self.error = Some(why),
                None => {
                    if !self.draft.excluded_folders.contains(&folder) {
                        self.draft.excluded_folders.push(folder);
                    }
                    self.new_excluded.clear();
                    self.error = None;
                }
            },
            Err(e) => self.error = Some(format!("{path}: {e}")),
        }
    }

    /// Show the dialog if it is open. Returns `true` when settings were saved.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        program: &Program,
        status: &Status,
        state: &mut UiState,
        palette: &Palette,
    ) -> bool {
        if !self.open {
            return false;
        }
        let lang = state.language;
        let (engine, desktop, updater) = (program.engine, program.desktop, program.updater);
        if self.before.is_none() {
            self.before = Some(Before {
                theme: state.theme,
                palette: state.palette,
                language: state.language,
                typo_tolerance: state.typo_tolerance,
                favor_used: state.favor_used,
                remember_searches: state.remember_searches,
                prefs: desktop.prefs(),
                starts_at_login: self.starts_at_login,
                looks_for_updates: updater.view().automatic,
            });
        }
        if let Some(path) = self.picker.poll() {
            self.add_root(&path, lang);
        }
        if let Some(path) = self.exclude_picker.poll() {
            self.exclude_folder(&path);
        }
        if let Some(path) = self.model_picker.poll() {
            self.draft.semantic_model_path = path;
        }
        // Before the dialog sees the keys: the shortcut being recorded may
        // well be Escape-like to it.
        let was_recording = self.recording.is_some();
        if was_recording {
            self.record_shortcut(ctx, desktop, lang);
        }
        let read_only = engine.is_read_only();
        let mut saved = false;
        let mut close = false;
        let frame = egui::Frame::popup(&ctx.global_style()).inner_margin(egui::Margin::same(18));
        let response = egui::Modal::new(egui::Id::unique("settings"))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(580.0_f32.min(ctx.content_rect().width() - 72.0));
                ui.heading(tr(lang, "Settings", "Paramètres"));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    for page in Page::ALL {
                        if ui
                            .selectable_label(self.page == page, page.label(lang))
                            .clicked()
                            && self.page != page
                        {
                            self.page = page;
                            self.scroll_to_top = true;
                            self.keep_shortcut();
                        }
                    }
                });
                ui.separator();
                ui.add_space(4.0);
                // The same height for every page, so that the dialog does
                // not jump when the page changes.
                let height = (ctx.content_rect().height() - 250.0).clamp(160.0, 430.0);
                let mut area = egui::ScrollArea::vertical()
                    .id_salt(self.page.id())
                    .min_scrolled_height(height)
                    .max_height(height);
                if std::mem::take(&mut self.scroll_to_top) {
                    area = area.vertical_scroll_offset(0.0);
                }
                area.show(ui, |ui| {
                    ui.set_min_height(height);
                    if read_only && matches!(self.page, Page::Folders | Page::Indexing) {
                        ui.label(
                            RichText::new(tr(
                                lang,
                                "Another running FlashFind owns the index, so indexing \
                                 settings can only be changed there.",
                                "Une autre instance de FlashFind gère l’index : les paramètres \
                                 d’indexation ne peuvent être modifiés que dans celle-ci.",
                            ))
                            .color(palette.warning),
                        );
                        ui.add_space(6.0);
                    }
                    match self.page {
                        Page::Folders => {
                            ui.add_enabled_ui(!read_only, |ui| {
                                self.folders_section(ui, ctx, status, palette, lang);
                                ui.add_space(12.0);
                                self.excluded_section(ui, ctx, palette, lang);
                            });
                            ui.add_space(12.0);
                            index_section(ui, engine, status, palette, lang);
                        }
                        Page::Indexing => {
                            ui.add_enabled_ui(!read_only, |ui| {
                                self.options_section(ui, status, palette, lang);
                                ui.add_space(12.0);
                                self.online_section(ui, status, palette, lang);
                                ui.add_space(12.0);
                                self.scans_section(ui, status, palette, lang);
                                ui.add_space(12.0);
                                self.exclusions_section(ui, palette, lang);
                            });
                        }
                        Page::Filters => self.filters_section(ui, palette, lang),
                        Page::General => {
                            self.search_section(ui, program, state, palette);
                            ui.add_space(12.0);
                            appearance_section(ui, ctx, state, palette);
                            ui.add_space(12.0);
                            language_section(ui, desktop, state);
                            ui.add_space(12.0);
                            self.background_section(ui, desktop, palette, state.language);
                            ui.add_space(12.0);
                            let lang = state.language;
                            section_title(ui, tr(lang, "New versions", "Nouvelles versions"));
                            if let Some(update::ui::Action::Open(url)) =
                                update::ui::settings_section(ui, updater, palette, lang)
                            {
                                self.link = Some(url);
                            }
                            ui.add_space(12.0);
                            section_title(ui, tr(lang, "About", "À propos"));
                            ui.label(
                                RichText::new(tr(
                                    lang,
                                    "Developed by Ait kheddache",
                                    "Développé par Ait kheddache",
                                ))
                                .color(palette.dim),
                            );
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("GitHub :").color(palette.dim));
                                if ui.link("https://github.com/chemce/FlashFind").clicked() {
                                    self.link =
                                        Some("https://github.com/chemce/FlashFind".to_string());
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Email :").color(palette.dim));
                                if ui.link("chemce512@gmail.com").clicked() {
                                    self.link = Some("mailto:chemce512@gmail.com".to_string());
                                }
                            });
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("WhatsApp :").color(palette.dim));
                                if ui.link("+213 557 99 30 68").clicked() {
                                    self.link = Some("https://wa.me/213557993068".to_string());
                                }
                            });
                        }
                    }
                });
                let lang = state.language;
                if let Some(error) = &self.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(error).color(palette.error));
                }
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !read_only,
                            egui::Button::new(tr(lang, "Rescan now", "Réanalyser")),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Check all folders for changes (F5)",
                            "Rechercher les modifications dans tous les dossiers (F5)",
                        ))
                        .clicked()
                    {
                        engine.rescan();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr(lang, "Save", "Enregistrer")).clicked() {
                            // What was typed and not added yet is meant.
                            self.error = None;
                            if !read_only && !self.new_root.trim().is_empty() {
                                let pending = self.new_root.clone();
                                self.add_root(&pending, lang);
                            }
                            if !read_only
                                && self.error.is_none()
                                && !self.new_excluded.trim().is_empty()
                            {
                                let pending = self.new_excluded.clone();
                                self.exclude_folder(&pending);
                            }
                            if self.error.is_none() {
                                // The filters are not about the index.
                                let kept = filters::tidy(self.filters.clone());
                                match filters::save(&engine.paths().filters_file(), &kept) {
                                    Ok(()) => self.saved_filters = Some(kept),
                                    Err(e) => {
                                        self.error = Some(match lang {
                                            Language::English => {
                                                format!("Cannot save the filters: {e}")
                                            }
                                            Language::French => {
                                                format!(
                                                    "Impossible d’enregistrer les filtres : {e}"
                                                )
                                            }
                                        })
                                    }
                                }
                            }
                            if self.error.is_some() {
                                // It is said under the page.
                            } else if read_only {
                                // Only what is not about the index changed.
                                saved = true;
                                close = true;
                            } else {
                                self.draft.exclude = self
                                    .excludes
                                    .lines()
                                    .map(str::trim)
                                    .filter(|line| !line.is_empty())
                                    .map(str::to_string)
                                    .collect();
                                match engine.set_config(self.draft.clone()) {
                                    Ok(()) => {
                                        state.semantic_search = self.draft.semantic_search;
                                        saved = true;
                                        close = true;
                                    }
                                    Err(e) => {
                                        self.error = Some(match lang {
                                            Language::English => {
                                                format!("Cannot save the settings: {e}")
                                            }
                                            Language::French => format!(
                                                "Impossible d’enregistrer les paramètres : {e}"
                                            ),
                                        })
                                    }
                                }
                            }
                        }
                        if ui.button(tr(lang, "Cancel", "Annuler")).clicked() {
                            close = true;
                        }
                    });
                });
            });
        if saved {
            // What took effect on the way stays.
            self.before = None;
        }
        // A key that was recorded as the shortcut, or that ended the
        // recording, is not also a key for the dialog.
        let choosing =
            self.picker.is_open() || self.exclude_picker.is_open() || self.model_picker.is_open();
        let dismissed = response.should_close() && !choosing && !was_recording;
        if close || dismissed {
            self.restore(ctx, desktop, updater, state);
            self.open = false;
            self.keep_shortcut();
        }
        saved
    }

    /// While a shortcut is being recorded: look at the keys.
    fn record_shortcut(&mut self, ctx: &egui::Context, desktop: &Desktop, lang: Language) {
        let Some(target) = self.recording else {
            return;
        };
        let (pressed, current_mods): (Vec<(egui::Key, egui::Modifiers)>, egui::Modifiers) = ctx
            .input_mut(|input| {
                let pressed = input
                    .events
                    .iter()
                    .filter_map(|event| match event {
                        egui::Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } => Some((*key, *modifiers)),
                        _ => None,
                    })
                    .collect();
                let mods = input.modifiers;
                // Nothing else is to act on these keys.
                input.events.retain(|event| {
                    !matches!(event, egui::Event::Key { .. } | egui::Event::Text(_))
                });
                (pressed, mods)
            });
        for (key, modifiers) in pressed {
            if key == egui::Key::Escape && modifiers.is_none() {
                self.keep_shortcut();
                return;
            }
            if target == RecordingTarget::Launcher {
                self.launcher_non_mod = true;
                self.launcher_peak = None;
            }
            match Hotkey::from_press(key, modifiers) {
                Some(hotkey) => {
                    let mut prefs = desktop.prefs();
                    match target {
                        RecordingTarget::Window => prefs.hotkey = hotkey.to_string(),
                        RecordingTarget::Launcher => prefs.launcher_hotkey = hotkey.to_string(),
                    }
                    desktop.set_prefs(prefs);
                    self.keep_shortcut();
                    return;
                }
                None => {
                    self.recording_hint = Some(if cfg!(target_os = "macos") {
                        tr(
                            lang,
                            "Hold Ctrl or Cmd (and Shift or Option, if you like) and press a \
                             letter, a digit, Space or a function key.",
                            "Maintenez Ctrl ou Cmd (et Maj ou Option si vous le souhaitez) puis \
                             appuyez sur une lettre, un chiffre, Espace ou une touche de fonction.",
                        )
                    } else {
                        tr(
                            lang,
                            "Hold Ctrl or Alt (and Shift, if you like) and press a letter, \
                             a digit, Space or a function key.",
                            "Maintenez Ctrl ou Alt (et Maj si vous le souhaitez) puis appuyez \
                             sur une lettre, un chiffre, Espace ou une touche de fonction.",
                        )
                    });
                }
            }
        }
        if target == RecordingTarget::Launcher {
            if let Some(chord) = ModifierChord::from_modifiers(current_mods) {
                if !self.launcher_non_mod {
                    let prev_count = self.launcher_peak.map_or(0, |c| {
                        usize::from(c.ctrl)
                            + usize::from(c.alt)
                            + usize::from(c.shift)
                            + usize::from(c.logo)
                    });
                    let next_count = usize::from(chord.ctrl)
                        + usize::from(chord.alt)
                        + usize::from(chord.shift)
                        + usize::from(chord.logo);
                    if next_count >= prev_count {
                        self.launcher_peak = Some(chord);
                    }
                }
            } else if !current_mods.ctrl
                && !current_mods.alt
                && !current_mods.shift
                && !current_mods.mac_cmd
            {
                if let Some(chord) = self.launcher_peak.take() {
                    let mut prefs = desktop.prefs();
                    prefs.launcher_hotkey = LauncherHotkey::Chord(chord).to_string();
                    desktop.set_prefs(prefs);
                    self.keep_shortcut();
                    return;
                }
                self.launcher_non_mod = false;
            }
        }
    }

    fn background_section(
        &mut self,
        ui: &mut Ui,
        desktop: &Desktop,
        palette: &Palette,
        lang: Language,
    ) {
        section_title(ui, tr(lang, "In the background", "En arrière-plan"));
        let mut prefs = desktop.prefs();
        let mut keep_running = prefs.keep_running && prefs.asked_about_closing;
        if ui
            .checkbox(
                &mut keep_running,
                tr(
                    lang,
                    "Keep running when the window is closed",
                    "Continuer à fonctionner après la fermeture de la fenêtre",
                ),
            )
            .on_hover_text(if cfg!(target_os = "macos") {
                tr(
                    lang,
                    "FlashFind keeps its index up to date and its window comes back at once. \
                     Use Quit in the menu of its icon in the menu bar, or Cmd+Q, to stop it.",
                    "FlashFind maintient son index à jour et sa fenêtre réapparaît instantanément. \
                     Utilisez Quitter dans la barre des menus ou Cmd+Q pour l’arrêter.",
                )
            } else {
                tr(
                    lang,
                    "FlashFind keeps its index up to date and its window comes back at once. \
                     Use Quit in the menu of its icon, or Ctrl+Q, to stop it.",
                    "FlashFind maintient son index à jour et sa fenêtre réapparaît instantanément. \
                     Utilisez Quitter dans le menu de son icône ou Ctrl+Q pour l’arrêter.",
                )
            })
            .changed()
        {
            prefs.keep_running = keep_running;
            // The question about closing has been answered here.
            prefs.asked_about_closing = true;
            desktop.set_prefs(prefs.clone());
        }
        if let Some(program) = desktop.program() {
            let mut starts = self.starts_at_login;
            if ui
                .checkbox(
                    &mut starts,
                    tr(
                        lang,
                        "Start FlashFind when I sign in",
                        "Lancer FlashFind à l’ouverture de session",
                    ),
                )
                .on_hover_text(tr(
                    lang,
                    "It starts without a window and waits in the background.",
                    "Démarre sans fenêtre et reste prêt en arrière-plan.",
                ))
                .changed()
            {
                match program.start_at_login(starts) {
                    Ok(()) => {
                        self.starts_at_login = starts;
                        self.error = None;
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        ui.add_space(6.0);
        let hotkey = desktop.hotkey_state();
        if hotkey == HotkeyState::Unavailable {
            ui.label(
                RichText::new(tr(
                    lang,
                    "This desktop does not let programs listen for a shortcut themselves. \
                     To show and hide FlashFind with a key, add a keyboard shortcut for this \
                     command in your desktop\u{2019}s settings:",
                    "Cet environnement de bureau ne permet pas aux applications d’écouter un \
                     raccourci global. Pour afficher et masquer FlashFind, ajoutez un raccourci \
                     clavier pour cette commande dans les paramètres du bureau :",
                ))
                .color(palette.dim),
            );
            let command = desktop
                .program()
                .map(|program| program.command_line("--toggle"))
                .unwrap_or_else(|| "flashfind --toggle".to_string());
            ui.horizontal(|ui| {
                if ui.button(tr(lang, "Copy", "Copier")).clicked() {
                    ui.ctx().copy_text(command.clone());
                }
                ui.add(egui::Label::new(RichText::new(&command).monospace()).truncate());
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.label(tr(
                lang,
                "Shortcut to show and hide the window:",
                "Raccourci pour afficher et masquer la fenêtre :",
            ));
            if self.recording == Some(RecordingTarget::Window) {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Press the new shortcut\u{2026}",
                        "Appuyez sur le nouveau raccourci\u{2026}",
                    ))
                    .strong(),
                );
                if ui.button(tr(lang, "Cancel", "Annuler")).clicked() {
                    self.keep_shortcut();
                }
            } else {
                let current = match &hotkey {
                    HotkeyState::Active(hotkey) | HotkeyState::Taken(hotkey) => hotkey.to_string(),
                    _ => tr(lang, "none", "aucun").to_string(),
                };
                ui.label(RichText::new(current).strong());
                if ui
                    .button(tr(lang, "Change\u{2026}", "Modifier\u{2026}"))
                    .clicked()
                {
                    self.keep_shortcut();
                    self.recording = Some(RecordingTarget::Window);
                }
                if !prefs.hotkey.trim().is_empty()
                    && ui.button(tr(lang, "Remove", "Supprimer")).clicked()
                {
                    let mut updated = prefs.clone();
                    updated.hotkey.clear();
                    desktop.set_prefs(updated);
                }
            }
        });
        if self.recording == Some(RecordingTarget::Window) {
            let hint = self.recording_hint.unwrap_or(if cfg!(target_os = "macos") {
                tr(
                    lang,
                    "For example Option+Shift+Space or Ctrl+Cmd+F. Esc keeps the current one.",
                    "Par exemple Option+Maj+Espace ou Ctrl+Cmd+F. Échap conserve l’actuel.",
                )
            } else {
                tr(
                    lang,
                    "For example Alt+Shift+Space or Ctrl+Alt+F. Esc keeps the current one.",
                    "Par exemple Alt+Maj+Espace ou Ctrl+Alt+F. Échap conserve l’actuel.",
                )
            });
            ui.label(RichText::new(hint).color(palette.dim).size(12.5));
        } else {
            match &hotkey {
                HotkeyState::Taken(hotkey) => {
                    ui.label(
                        RichText::new(match lang {
                            Language::English => format!(
                                "Another program already uses {hotkey}. Choose a different shortcut."
                            ),
                            Language::French => format!(
                                "Un autre programme utilise déjà {hotkey}. Choisissez un autre raccourci."
                            ),
                        })
                        .color(palette.warning),
                    );
                }
                HotkeyState::Invalid(problem) => {
                    ui.label(RichText::new(problem).color(palette.warning));
                }
                _ => {}
            }
        }

        ui.add_space(6.0);
        let launcher_hotkey = desktop.launcher_hotkey_state();
        let prefs_latest = desktop.prefs();
        ui.horizontal(|ui| {
            ui.label(tr(
                lang,
                "Quick Launcher shortcut (compact mode):",
                "Raccourci du lanceur rapide (mode compact) :",
            ));
            if self.recording == Some(RecordingTarget::Launcher) {
                ui.label(
                    RichText::new(tr(
                        lang,
                        "Hold & release Ctrl+Alt+Shift or press a shortcut\u{2026}",
                        "Maintenez et relâchez Ctrl+Alt+Maj ou tapez un raccourci\u{2026}",
                    ))
                    .strong(),
                );
                if ui.button(tr(lang, "Cancel", "Annuler")).clicked() {
                    self.keep_shortcut();
                }
            } else {
                let current = match &launcher_hotkey {
                    LauncherHotkeyState::Active(hk) | LauncherHotkeyState::Taken(hk) => {
                        hk.to_string()
                    }
                    _ => {
                        if prefs_latest.launcher_hotkey.trim().is_empty() {
                            tr(lang, "none", "aucun").to_string()
                        } else {
                            prefs_latest.launcher_hotkey.clone()
                        }
                    }
                };
                ui.label(RichText::new(current).strong());
                if ui
                    .button(tr(lang, "Change\u{2026}", "Modifier\u{2026}"))
                    .clicked()
                {
                    self.keep_shortcut();
                    self.recording = Some(RecordingTarget::Launcher);
                }
                if prefs_latest.launcher_hotkey != crate::desktop::hotkey::LAUNCHER_DEFAULT
                    && ui.button(tr(lang, "Default", "Par défaut")).clicked()
                {
                    let mut updated = prefs_latest.clone();
                    updated.launcher_hotkey = crate::desktop::hotkey::LAUNCHER_DEFAULT.to_string();
                    desktop.set_prefs(updated);
                }
                if !prefs_latest.launcher_hotkey.trim().is_empty()
                    && ui.button(tr(lang, "Remove", "Supprimer")).clicked()
                {
                    let mut updated = prefs_latest.clone();
                    updated.launcher_hotkey.clear();
                    desktop.set_prefs(updated);
                }
            }
        });
        match &launcher_hotkey {
            LauncherHotkeyState::Taken(hk) => {
                ui.label(
                    RichText::new(match lang {
                        Language::English => format!(
                            "Another program already uses {hk}. Choose a different shortcut."
                        ),
                        Language::French => format!(
                            "Un autre programme utilise déjà {hk}. Choisissez un autre raccourci."
                        ),
                    })
                    .color(palette.warning),
                );
            }
            LauncherHotkeyState::Invalid(problem) => {
                ui.label(RichText::new(problem).color(palette.warning));
            }
            _ => {}
        }
    }

    fn folders_section(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        status: &Status,
        palette: &Palette,
        lang: Language,
    ) {
        section_title(ui, tr(lang, "Indexed folders", "Dossiers indexés"));
        let mut remove = None;
        let mut reading = None;
        let contents_at_all = self.draft.index_contents;
        if self.draft.roots.is_empty() {
            ui.label(
                RichText::new(tr(
                    lang,
                    "No folders yet. Add one below.",
                    "Aucun dossier pour l’instant. Ajoutez-en un ci-dessous.",
                ))
                .color(palette.dim),
            );
        }
        for (i, root) in self.draft.roots.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button(tr(lang, "Remove", "Retirer"))
                    .on_hover_text(tr(
                        lang,
                        "Stop indexing this folder",
                        "Ne plus indexer ce dossier",
                    ))
                    .clicked()
                {
                    remove = Some(i);
                }
                let mut read = !self.draft.names_only.contains(root);
                if read_contents_box(
                    ui,
                    &mut read,
                    tr(lang, "Contents", "Contenu"),
                    contents_at_all,
                    lang,
                )
                .changed()
                {
                    reading = Some((i, read));
                }
                let missing = status.missing_roots.contains(root);
                let text = RichText::new(root).color(if missing {
                    palette.warning
                } else {
                    ui.visuals().text_color()
                });
                let label = ui.add(egui::Label::new(text).truncate());
                if missing {
                    label.on_hover_text(tr(
                        lang,
                        "This folder is not available right now. Its index is kept.",
                        "Ce dossier n’est pas accessible actuellement. Son index est conservé.",
                    ));
                }
            });
        }
        if let Some((i, read)) = reading {
            let root = self.draft.roots[i].clone();
            self.draft.set_reads_contents(&root, read);
        }
        if let Some(i) = remove {
            // What was said of it goes with it.
            let root = self.draft.roots.remove(i);
            self.draft.set_reads_contents(&root, true);
        }
        ui.horizontal(|ui| {
            let browse = ui
                .add_enabled(
                    !self.picker.is_open(),
                    egui::Button::new(tr(lang, "Add folder…", "Ajouter un dossier…")),
                )
                .clicked();
            if browse {
                self.picker.open(
                    ctx,
                    tr(lang, CHOOSE_TO_INDEX, "Choisir un dossier à indexer"),
                    None,
                );
            }
            let add_typed = ui.button(tr(lang, "Add", "Ajouter")).clicked();
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.new_root)
                    .hint_text(tr(lang, "or type a folder path", "ou saisissez un chemin"))
                    .desired_width(f32::INFINITY),
            );
            let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (add_typed || entered) && !self.new_root.trim().is_empty() {
                let path = self.new_root.clone();
                self.add_root(&path, lang);
            }
        });
        // Said before the folder is added, so that nothing of it is read
        // that is not wanted.
        ui.horizontal(|ui| {
            read_contents_box(
                ui,
                &mut self.new_reads_contents,
                tr(lang, READ_CONTENTS, "Lire le contenu des fichiers"),
                contents_at_all,
                lang,
            );
            ui.label(small_note(
                tr(
                    lang,
                    "for the folder you add; without it, its files are found by name only",
                    "pour le dossier ajouté ; sans cela, ses fichiers sont trouvés par nom uniquement",
                ),
                palette.dim,
            ));
        });
        self.cloud_folders_offer(ui, palette, lang);
    }

    /// Cloud storage that none of the indexed folders reaches: on a Mac
    /// it is inside the Library, which is hidden.
    fn cloud_folders_offer(&mut self, ui: &mut Ui, palette: &Palette, lang: Language) {
        let offered: Vec<CloudFolder> = self
            .cloud_folders
            .iter()
            .filter(|folder| {
                folder
                    .path
                    .to_str()
                    .is_some_and(|path| !reaches(&self.draft, path))
            })
            .cloned()
            .collect();
        if offered.is_empty() {
            return;
        }
        ui.add_space(4.0);
        let mut add = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(small_note(
                tr(
                    lang,
                    "Cloud storage on this computer:",
                    "Stockage cloud sur cet ordinateur :",
                ),
                palette.dim,
            ));
            for folder in &offered {
                let path = folder.path.display().to_string();
                if ui
                    .small_button(match lang {
                        Language::English => format!("Add {}", folder.name),
                        Language::French => format!("Ajouter {}", folder.name),
                    })
                    .on_hover_text(match lang {
                        Language::English => format!(
                            "{path}\n\nFiles that are kept online are found by name; \
                             Indexing has a setting for reading their contents as well."
                        ),
                        Language::French => format!(
                            "{path}\n\nLes fichiers conservés en ligne sont trouvés par nom ; \
                             l’onglet Indexation permet aussi de lire leur contenu."
                        ),
                    })
                    .clicked()
                {
                    add = Some(path);
                }
            }
        });
        if let Some(path) = add {
            self.add_root(&path, lang);
        }
    }

    /// The folders that are left out of the index, one by one.
    fn excluded_section(
        &mut self,
        ui: &mut Ui,
        ctx: &egui::Context,
        palette: &Palette,
        lang: Language,
    ) {
        section_title(ui, tr(lang, "Excluded folders", "Dossiers exclus"));
        ui.label(small_note(
            tr(
                lang,
                "Nothing in these folders is indexed, so nothing in them is found.",
                "Rien dans ces dossiers n’est indexé ni retourné dans les résultats.",
            ),
            palette.dim,
        ));
        let mut remove = None;
        for (i, folder) in self.draft.excluded_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .small_button(tr(lang, "Remove", "Retirer"))
                    .on_hover_text(tr(lang, "Index this folder again", "Réindexer ce dossier"))
                    .clicked()
                {
                    remove = Some(i);
                }
                // A folder that no indexed folder holds is on the list for
                // nothing, as things are.
                let indexed = self
                    .draft
                    .roots
                    .iter()
                    .any(|root| path_is_within(folder, root));
                let text = RichText::new(folder).color(if indexed {
                    ui.visuals().text_color()
                } else {
                    palette.faint
                });
                let label = ui.add(egui::Label::new(text).truncate());
                if !indexed {
                    label.on_hover_text(tr(
                        lang,
                        "This folder is in none of the indexed folders.",
                        "Ce dossier ne se trouve dans aucun des dossiers indexés.",
                    ));
                }
            });
        }
        if let Some(i) = remove {
            self.draft.excluded_folders.remove(i);
        }
        ui.horizontal(|ui| {
            let browse = ui
                .add_enabled(
                    !self.exclude_picker.is_open(),
                    egui::Button::new(tr(lang, "Exclude folder…", "Exclure un dossier…")),
                )
                .clicked();
            if browse {
                // Where there is something to leave out.
                let start = self.draft.roots.first().cloned();
                self.exclude_picker.open(
                    ctx,
                    tr(lang, CHOOSE_TO_EXCLUDE, "Choisir un dossier à exclure"),
                    start,
                );
            }
            let exclude_typed = ui.button(tr(lang, "Exclude", "Exclure")).clicked();
            let edit = ui.add(
                egui::TextEdit::singleline(&mut self.new_excluded)
                    .hint_text(tr(lang, "or type a folder path", "ou saisissez un chemin"))
                    .desired_width(f32::INFINITY),
            );
            let entered = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (exclude_typed || entered) && !self.new_excluded.trim().is_empty() {
                let path = self.new_excluded.clone();
                self.exclude_folder(&path);
            }
        });
    }

    fn options_section(&mut self, ui: &mut Ui, status: &Status, palette: &Palette, lang: Language) {
        section_title(ui, tr(lang, "What to index", "Éléments à indexer"));
        ui.checkbox(
            &mut self.draft.index_contents,
            tr(
                lang,
                "Index the text inside files",
                "Indexer le texte à l’intérieur des fichiers",
            ),
        )
        .on_hover_text(tr(
            lang,
            "PDF, Word, Excel, PowerPoint, OpenDocument, RTF, e-books, web pages, \
                 plain text and source code. Without this only names are searchable.",
            "PDF, Word, Excel, PowerPoint, OpenDocument, RTF, livres numériques, pages web, \
                 texte brut et code source. Sans cela, seuls les noms sont indexés.",
        ));
        ui.add_enabled_ui(self.draft.index_contents, |ui| {
            ui.checkbox(
                &mut self.draft.index_unknown_as_text,
                tr(
                    lang,
                    "Also try files of unknown type as plain text",
                    "Essayer aussi de lire les fichiers de type inconnu comme du texte brut",
                ),
            )
            .on_hover_text(tr(
                lang,
                "Files that turn out to be binary are skipped.",
                "Les fichiers binaires sont automatiquement ignorés.",
            ));
            ui.horizontal(|ui| {
                ui.label(tr(
                    lang,
                    "Skip the contents of files larger than",
                    "Ignorer le contenu des fichiers dépassant",
                ));
                ui.add(
                    egui::DragValue::new(&mut self.draft.max_file_size_mb)
                        .range(1..=4096)
                        .suffix(tr(lang, " MB", " Mo")),
                );
            });
        });
        ui.checkbox(
            &mut self.draft.index_hidden,
            tr(
                lang,
                "Include hidden files and folders",
                "Inclure les fichiers et dossiers cachés",
            ),
        );
        ui.checkbox(
            &mut self.draft.watch,
            tr(
                lang,
                "Update the index as files change",
                "Mettre à jour l’index dès que les fichiers changent",
            ),
        )
        .on_hover_text(tr(
            lang,
            "Changes are picked up within seconds while FlashFind is running.",
            "Les modifications sont détectées en quelques secondes tant que FlashFind fonctionne.",
        ));
        ui.checkbox(
            &mut self.draft.rescan_automatically,
            tr(
                lang,
                "Check all folders for changes at every start, and from time to time",
                "Vérifier les modifications dans tous les dossiers à chaque démarrage et périodiquement",
            ),
        )
        .on_hover_text(tr(
            lang,
            "FlashFind goes through every indexed folder when it starts, and now and \
             then while it runs, to find what changed while it was not looking. Only \
             files that are new or have changed are read.\n\n\
             Without this the index is taken as it is until you ask: press F5, or \
             Rescan now below. That suits a large or slow drive, and an index that \
             is carried about with its drive. A folder you add is still indexed \
             right away.",
            "FlashFind parcourt chaque dossier indexé au démarrage, et régulièrement ensuite, \
             pour détecter ce qui a changé entre-temps. Seuls les fichiers nouveaux ou modifiés \
             sont relus.\n\n\
             Sans cette option, l’index reste tel quel jusqu’à ce que vous appuyiez sur F5 ou \
             sur Réanalyser ci-dessous (pratique pour un disque lent ou amovible). Un dossier \
             que vous ajoutez reste toutefois indexé immédiatement.",
        ));
        if !self.draft.rescan_automatically {
            let checked = match (status.last_checked, lang) {
                (Some(secs), Language::English) => format!(
                    "Folders are checked when you ask (F5). Last checked: {}.",
                    format_time(secs.saturating_mul(1_000_000_000))
                ),
                (Some(secs), Language::French) => format!(
                    "Les dossiers sont vérifiés sur demande (F5). Dernière vérification : {}.",
                    format_time(secs.saturating_mul(1_000_000_000))
                ),
                (None, Language::English) => "Folders are checked when you ask (F5).".to_string(),
                (None, Language::French) => {
                    "Les dossiers sont vérifiés sur demande (F5).".to_string()
                }
            };
            ui.label(small_note(&checked, palette.dim));
        }
        if cfg!(windows) {
            self.file_table_option(ui, status, palette, lang);
        }
    }

    /// Windows: taking the list of a drive from its file table.
    fn file_table_option(
        &mut self,
        ui: &mut Ui,
        status: &Status,
        palette: &Palette,
        lang: Language,
    ) {
        ui.checkbox(
            &mut self.draft.ntfs_fast_scan,
            tr(
                lang,
                "List drives from their file table (NTFS)",
                "Lister les disques depuis leur table de fichiers (NTFS)",
            ),
        )
        .on_hover_text(tr(
            lang,
            "Every NTFS drive keeps a table of all its files. Reading that table \
             lists a whole drive in seconds, where going through its folders \
             takes minutes.\n\n\
             Only an administrator may read it. When you add a folder or rescan, \
             Windows therefore asks whether FlashFind may; say no and the folders \
             are gone through as before. Scans that FlashFind starts by itself \
             never ask.",
            "Chaque volume NTFS conserve une table de tous ses fichiers. Lire cette table \
             permet de lister un disque entier en quelques secondes au lieu de plusieurs minutes.\n\n\
             Seul un administrateur peut la lire. Lorsque vous ajoutez un dossier ou lancez une \
             réanalyse, Windows demande donc l’autorisation ; si vous refusez, le parcours classique \
             est utilisé. Les analyses automatiques ne demandent jamais d’élévation.",
        ));
        if !self.draft.ntfs_fast_scan {
            return;
        }
        match &status.file_table {
            FileTableUse::Off => {}
            FileTableUse::Used => {
                ui.label(small_note(
                    tr(
                        lang,
                        "The last scan took its list from the file table.",
                        "La dernière analyse a lu la table des fichiers.",
                    ),
                    palette.faint,
                ));
            }
            FileTableUse::Unavailable(why) => {
                ui.label(small_note(
                    &match lang {
                        Language::English => {
                            format!("The last scan went through the folders: {why}.")
                        }
                        Language::French => {
                            format!("La dernière analyse a parcouru les dossiers : {why}.")
                        }
                    },
                    palette.dim,
                ));
            }
        }
    }

    fn exclusions_section(&mut self, ui: &mut Ui, palette: &Palette, lang: Language) {
        section_title(ui, tr(lang, "What to leave out", "Éléments à ignorer"));
        ui.label(tr(
            lang,
            "Skip files and folders matching (one pattern per line)",
            "Ignorer les fichiers et dossiers correspondants (un motif par ligne)",
        ));
        ui.add(
            egui::TextEdit::multiline(&mut self.excludes)
                .desired_rows(4)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        ui.label(
            RichText::new(tr(
                lang,
                "A name such as node_modules or *.tmp matches anywhere; \
                 a pattern with a slash such as build/output matches that path. \
                 Single folders are left out under Folders.",
                "Un nom comme node_modules ou *.tmp s’applique partout ; \
                 un motif contenant une barre oblique comme build/output cible ce chemin. \
                 Les dossiers individuels s’excluent dans l’onglet Dossiers.",
            ))
            .color(palette.faint)
            .size(12.0),
        );
    }
}

impl SettingsDialog {
    /// Text recognition for scanned documents and pictures.
    /// Files that cloud storage keeps online.
    fn online_section(&mut self, ui: &mut Ui, status: &Status, palette: &Palette, lang: Language) {
        section_title(
            ui,
            tr(lang, "Files kept online", "Fichiers conservés en ligne"),
        );
        let contents = self.draft.index_contents;
        ui.add_enabled_ui(contents, |ui| {
            ui.checkbox(
                &mut self.draft.cloud_read,
                tr(
                    lang,
                    "Read the contents of files that cloud storage keeps online",
                    "Lire le contenu des fichiers conservés en ligne dans le cloud",
                ),
            )
            .on_hover_text(tr(
                lang,
                "OneDrive, Google Drive, iCloud Drive, Dropbox and others can keep \
                 files online to save space on this computer. Such files are always \
                 found by name.\n\n\
                 With this, their contents are searchable too: one file at a time is \
                 fetched, read, and given back to the cloud, so that it takes up no \
                 space here afterwards. What was read stays in the index for as long \
                 as the file does not change. This happens in the background, the \
                 newest files first, and uses the internet connection.",
                "OneDrive, Google Drive, iCloud Drive, Dropbox et d’autres peuvent garder \
                 des fichiers en ligne pour libérer de l’espace sur ce disque. Ces fichiers \
                 sont toujours trouvés par leur nom.\n\n\
                 Avec cette option, leur contenu est aussi indexé : les fichiers sont \
                 téléchargés un par un, lus, puis rendus au cloud afin de ne pas occuper \
                 d’espace local. Ce travail s’effectue en arrière-plan, des fichiers les plus \
                 récents aux plus anciens.",
            ));
        });
        let reads = contents && self.draft.cloud_read;
        ui.add_enabled_ui(reads, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr(
                    lang,
                    "Leave files online that are larger than",
                    "Laisser en ligne les fichiers dépassant",
                ));
                ui.add(
                    egui::DragValue::new(&mut self.draft.cloud_max_file_size_mb)
                        .range(1..=4096)
                        .suffix(tr(lang, " MB", " Mo")),
                )
                .on_hover_text(tr(
                    lang,
                    "Larger files are found by name only.",
                    "Les fichiers plus volumineux sont trouvés uniquement par nom.",
                ));
            });
        });
        let online = &status.online;
        let unread = online.unread + online.scans;
        if online.files == 0 {
            ui.label(small_note(
                tr(
                    lang,
                    "No file in the indexed folders is kept online at the moment.",
                    "Aucun fichier des dossiers indexés n’est actuellement conservé uniquement en ligne.",
                ),
                palette.faint,
            ));
            return;
        }
        let mut line = match lang {
            Language::English => format!("{} files kept online", format_count(online.files as u64)),
            Language::French => format!(
                "{} fichiers conservés en ligne",
                format_count(online.files as u64)
            ),
        };
        if !reads {
            if unread > 0 {
                line.push_str(&match lang {
                    Language::English => format!(
                        "  \u{B7}  {} found by name only",
                        format_count(unread as u64)
                    ),
                    Language::French => format!(
                        "  \u{B7}  {} trouvés par nom uniquement",
                        format_count(unread as u64)
                    ),
                });
            }
        } else {
            if unread > 0 {
                line.push_str(&match lang {
                    Language::English => {
                        format!("  \u{B7}  {} not read yet", format_count(unread as u64))
                    }
                    Language::French => {
                        format!("  \u{B7}  {} pas encore lus", format_count(unread as u64))
                    }
                });
            }
            if online.too_large > 0 {
                line.push_str(&match lang {
                    Language::English => format!(
                        "  \u{B7}  {} larger than the limit",
                        format_count(online.too_large as u64)
                    ),
                    Language::French => format!(
                        "  \u{B7}  {} au-dessus de la limite",
                        format_count(online.too_large as u64)
                    ),
                });
            }
            if online.files_read > 0 {
                line.push_str(&match lang {
                    Language::English => format!(
                        "  \u{B7}  {} fetched since FlashFind started ({})",
                        format_count(online.files_read),
                        format_size(online.bytes_read)
                    ),
                    Language::French => format!(
                        "  \u{B7}  {} lus depuis le démarrage ({})",
                        format_count(online.files_read),
                        format_size(online.bytes_read)
                    ),
                });
            }
        }
        ui.label(small_note(&line, palette.dim));
        if reads && online.scans > 0 && status.ocr.reader.is_none() {
            ui.label(small_note(
                &match lang {
                    Language::English => format!(
                        "{} of them are scans and pictures, which stay online until text \
                         recognition can read them.",
                        format_count(online.scans as u64)
                    ),
                    Language::French => format!(
                        "{} d’entre eux sont des scans ou images, qui restent en ligne tant que \
                         la reconnaissance de texte n’est pas disponible.",
                        format_count(online.scans as u64)
                    ),
                },
                palette.faint,
            ));
        }
        if let Some(problem) = &online.problem {
            ui.label(small_note(problem, palette.warning));
            ui.label(small_note(
                tr(
                    lang,
                    "Save or press F5 in the main window to try again.",
                    "Enregistrez ou appuyez sur F5 dans la fenêtre principale pour réessayer.",
                ),
                palette.faint,
            ));
        }
    }

    fn scans_section(&mut self, ui: &mut Ui, status: &Status, palette: &Palette, lang: Language) {
        section_title(
            ui,
            tr(
                lang,
                "Scanned documents and pictures",
                "Documents numérisés et images",
            ),
        );
        let contents = self.draft.index_contents;
        ui.add_enabled_ui(contents, |ui| {
            ui.checkbox(
                &mut self.draft.ocr,
                tr(
                    lang,
                    "Read the text in scanned documents",
                    "Lire le texte des documents numérisés (OCR)",
                ),
            )
            .on_hover_text(tr(
                lang,
                "Pages of PDF files that are pictures of text \u{2014} scans, faxes, \
                 photographed letters \u{2014} are read by text recognition (OCR). \
                 That takes a few seconds for a page, so it happens in the \
                 background, the newest documents first.",
                "Les pages PDF composées d’images de texte (scans, fax, documents photographiés) \
                 sont analysées par reconnaissance de texte (OCR). Cela prend quelques secondes par \
                 page et s’exécute en arrière-plan, des documents les plus récents aux plus anciens.",
            ));
        });
        let reads = contents && self.draft.ocr;
        ui.add_enabled_ui(reads, |ui| {
            ui.checkbox(
                &mut self.draft.ocr_images,
                tr(
                    lang,
                    "Read pictures as well",
                    "Lire également le texte dans les images",
                ),
            )
            .on_hover_text(tr(
                lang,
                "Photos of documents, screenshots and scans saved as pictures \
                 (JPEG, PNG, TIFF, BMP, GIF, WebP). Pictures without writing \
                 are simply found by name, as before.",
                "Photos de documents, captures d’écran et scans enregistrés en tant qu’images \
                 (JPEG, PNG, TIFF, BMP, GIF, WebP). Les images sans texte restent indexées par nom.",
            ));
        });
        if !reads {
            if status.ocr.waiting > 0 {
                ui.label(small_note(
                    &match lang {
                        Language::English => format!(
                            "{} scanned documents are found by name only.",
                            format_count(status.ocr.waiting as u64)
                        ),
                        Language::French => format!(
                            "{} documents numérisés ne sont trouvés que par nom.",
                            format_count(status.ocr.waiting as u64)
                        ),
                    },
                    palette.faint,
                ));
            }
            return;
        }
        // Looking for the recogniser starts a program: once per opening.
        let recognizer = self.recognizer.get_or_insert_with(Recognizer::detect);
        let Some(recognizer) = recognizer.clone() else {
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "Nothing on this computer can read scans yet.",
                    "Aucun moteur OCR n’est encore disponible sur cet ordinateur.",
                ))
                .color(palette.warning),
            );
            ui.label(small_note(i18n::ocr_how_to_get_one(lang), palette.dim));
            ui.horizontal(|ui| {
                if ui
                    .button(tr(lang, "Look again", "Vérifier à nouveau"))
                    .clicked()
                {
                    self.recognizer = None;
                }
                ui.label(small_note(
                    tr(
                        lang,
                        "Scans are read as soon as it is there.",
                        "Les documents numérisés seront lus dès qu’il sera disponible.",
                    ),
                    palette.faint,
                ));
            });
            return;
        };
        let most = recognizer.max_languages();
        let choices = recognizer.choices();
        // What the configuration asks for, in this recogniser's words.
        let mut chosen: Vec<String> = Vec::new();
        for want in &self.draft.ocr_languages {
            if let Some(code) = recognizer.resolve(want) {
                if !chosen.contains(&code) && chosen.len() < most {
                    chosen.push(code);
                }
            }
        }
        let names = |codes: &[String]| -> String {
            codes
                .iter()
                .map(|code| i18n::ocr_language_name(code, lang))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let selected = if chosen.is_empty() {
            match lang {
                Language::English => format!("Automatic ({})", names(&recognizer.languages(&[]))),
                Language::French => format!("Automatique ({})", names(&recognizer.languages(&[]))),
            }
        } else {
            names(&chosen)
        };
        let before = chosen.clone();
        ui.horizontal(|ui| {
            ui.label(if most == 1 {
                tr(lang, "Language", "Langue")
            } else {
                tr(lang, "Languages", "Langues")
            });
            egui::ComboBox::from_id_salt("ocr-languages")
                .selected_text(selected)
                .width(260.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(chosen.is_empty(), tr(lang, "Automatic", "Automatique"))
                        .on_hover_text(tr(
                            lang,
                            "The languages this computer is set up for.",
                            "Les langues configurées sur cet ordinateur.",
                        ))
                        .clicked()
                    {
                        chosen.clear();
                    }
                    ui.separator();
                    for (code, name) in &choices {
                        let mut on = chosen.contains(code);
                        let full = !on && most > 1 && chosen.len() >= most;
                        let localized_name = i18n::ocr_language_name(code, lang);
                        let display = if localized_name == *name {
                            name.as_str()
                        } else {
                            localized_name.as_str()
                        };
                        let response = ui.add_enabled(!full, egui::Checkbox::new(&mut on, display));
                        if response.changed() {
                            if !on {
                                chosen.retain(|c| c != code);
                            } else if most == 1 {
                                chosen = vec![code.clone()];
                            } else {
                                chosen.push(code.clone());
                            }
                        }
                    }
                });
        });
        if chosen != before {
            self.draft.ocr_languages = chosen;
        }
        if most > 1 {
            ui.label(small_note(
                &match lang {
                    Language::English => format!(
                        "Up to {most} at a time: every further language makes reading slower \
                         and no better. A change applies to what is read from then on."
                    ),
                    Language::French => format!(
                        "Jusqu’à {most} langues simultanément : chaque langue supplémentaire \
                         ralentit la lecture sans l’améliorer. Le changement s’applique aux \
                         prochains fichiers lus."
                    ),
                },
                palette.faint,
            ));
        }
        ui.horizontal(|ui| {
            ui.label(tr(lang, "Read at most", "Lire au maximum"));
            let all_word = tr(lang, "all", "toutes");
            ui.add(
                egui::DragValue::new(&mut self.draft.ocr_max_pages)
                    .range(0..=100_000)
                    .custom_formatter(|n, _| {
                        if n == 0.0 {
                            all_word.to_string()
                        } else {
                            format!("{n:.0}")
                        }
                    })
                    .custom_parser(|text| {
                        let text = text.trim();
                        if text.eq_ignore_ascii_case("all") || text.eq_ignore_ascii_case("toutes") {
                            Some(0.0)
                        } else {
                            text.parse().ok()
                        }
                    }),
            )
            .on_hover_text(tr(
                lang,
                "0 reads every page, however long the document.",
                "0 permet de lire toutes les pages, quelle que soit la longueur du document.",
            ));
            ui.label(tr(
                lang,
                "scanned pages of a document",
                "pages numérisées par document",
            ));
        });
        ui.add_space(2.0);
        let mut line = match lang {
            Language::English => format!("Read by {}", recognizer.name),
            Language::French => format!("Moteur utilisé : {}", recognizer.name),
        };
        if status.ocr.waiting > 0 {
            line.push_str(&match lang {
                Language::English => format!(
                    "  \u{B7}  {} waiting",
                    format_count(status.ocr.waiting as u64)
                ),
                Language::French => format!(
                    "  \u{B7}  {} en attente",
                    format_count(status.ocr.waiting as u64)
                ),
            });
        }
        if status.ocr.pages_read > 0 {
            line.push_str(&match lang {
                Language::English => format!(
                    "  \u{B7}  {} pages read since FlashFind started",
                    format_count(status.ocr.pages_read)
                ),
                Language::French => format!(
                    "  \u{B7}  {} pages lues depuis le démarrage",
                    format_count(status.ocr.pages_read)
                ),
            });
        }
        ui.label(small_note(&line, palette.dim));
    }
}

/// Does one of the indexed folders reach `folder`: is it one of them, or
/// inside one, with nothing hidden on the way?
fn reaches(config: &Config, folder: &str) -> bool {
    config.roots.iter().any(|root| {
        path_is_within(folder, root)
            && (config.index_hidden
                || !folder[root.len()..]
                    .split(std::path::MAIN_SEPARATOR)
                    .any(|part| {
                        part.starts_with('.') || (cfg!(target_os = "macos") && part == "Library")
                    }))
    })
}

fn small_note(text: &str, color: egui::Color32) -> RichText {
    RichText::new(text).color(color).size(12.0)
}

fn section_title(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).strong());
    ui.add_space(2.0);
}

impl SettingsDialog {
    fn search_section(
        &mut self,
        ui: &mut Ui,
        program: &Program,
        state: &mut UiState,
        palette: &Palette,
    ) {
        let lang = state.language;
        section_title(ui, tr(lang, "Search", "Recherche"));
        ui.checkbox(
            &mut state.typo_tolerance,
            tr(
                lang,
                "Try similar words when nothing is found",
                "Essayer des mots proches lorsqu’aucun résultat n’est trouvé",
            ),
        )
        .on_hover_text(tr(
            lang,
            "A search for \u{201C}recieve\u{201D} that finds nothing shows the \
             results for \u{201C}receive\u{201D} instead, and says so. A word that \
             no word in a file begins with is looked for inside words the same \
             way: \u{201C}balance\u{201D} finds \u{201C}AccountBalance\u{201D}. Words \
             in quotes are always searched exactly as typed.",
            "Une recherche de « recieve » qui ne donne rien affiche les résultats pour \
             « receive » et le signale. Un mot ne commençant aucun terme est également \
             recherché à l’intérieur des mots : « balance » trouve « AccountBalance ». \
             Les mots entre guillemets sont toujours recherchés exactement tels quels.",
        ));
        ui.add_space(4.0);
        let engine = program.engine;
        let used = *self.used.get_or_insert_with(|| engine.used_count());
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut state.favor_used,
                tr(
                    lang,
                    "Show files I open often first",
                    "Afficher en premier les fichiers ouverts souvent",
                ),
            )
            .on_hover_text(tr(
                lang,
                "Among results that match equally well, the ones you opened \
                 from here before come first, the more so the more often and \
                 the more recently. For that the program remembers which \
                 files you opened, showed in their folder or copied. \
                 Switching this off forgets them.",
                "À pertinence égale, les fichiers que vous avez ouverts récemment ou souvent \
                 apparaissent en premier. Pour cela, FlashFind mémorise les fichiers ouverts, \
                 affichés ou copiés. Désactiver cette option efface cet historique.",
            ));
            if ui
                .add_enabled(used > 0, egui::Button::new(tr(lang, "Forget", "Effacer")))
                .on_hover_text(tr(
                    lang,
                    "Forget which files were opened, now",
                    "Effacer immédiatement l’historique des fichiers ouverts",
                ))
                .clicked()
            {
                if let Err(e) = engine.forget_uses() {
                    log::warn!("cannot forget what was opened: {e}");
                }
                self.used = Some(engine.used_count());
            }
            ui.label(small_note(
                &remembered(used, "file", "files", "fichier", "fichiers", lang),
                palette.faint,
            ));
        });
        ui.horizontal(|ui| {
            ui.checkbox(
                &mut state.remember_searches,
                tr(
                    lang,
                    "Remember recent searches",
                    "Mémoriser les recherches récentes",
                ),
            )
            .on_hover_text(tr(
                lang,
                "What you searched for is offered again under the search \
                 box (press Up there). Switching this off forgets the \
                 recent searches; the ones you saved stay.",
                "Vos recherches sont reproposées sous la barre de recherche (touche Haut). \
                 Désactiver cette option efface les recherches récentes ; les recherches \
                 enregistrées sont conservées.",
            ));
            // Asked for, and forgotten when the window has seen it: until
            // then the number stands.
            let recent = if self.forget_searches {
                0
            } else {
                program.recent_searches
            };
            if ui
                .add_enabled(recent > 0, egui::Button::new(tr(lang, "Forget", "Effacer")))
                .on_hover_text(tr(
                    lang,
                    "Forget the recent searches, now",
                    "Effacer immédiatement les recherches récentes",
                ))
                .clicked()
            {
                self.forget_searches = true;
            }
            ui.label(small_note(
                &remembered(
                    recent,
                    "search",
                    "searches",
                    "recherche",
                    "recherches",
                    lang,
                ),
                palette.faint,
            ));
        });

        ui.add_space(10.0);
        section_title(
            ui,
            tr(
                lang,
                "Local semantic search (embeddings)",
                "Recherche sémantique locale (embeddings)",
            ),
        );
        ui.checkbox(
            &mut self.draft.semantic_search,
            tr(
                lang,
                "Enable 100% local semantic search by meaning",
                "Activer la recherche sémantique 100 % locale par le sens",
            ),
        )
        .on_hover_text(tr(
            lang,
            "In addition to exact/Tantivy search, finds documents by meaning \
             (for example \"electricity bill\" finds EDF_2026_03.pdf). Runs entirely offline.",
            "En plus de la recherche exacte/Tantivy, retrouve un document par le sens \
             (ex. « facture électricité » trouve EDF_2026_03.pdf). 100 % local et hors ligne.",
        ));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(tr(
                lang,
                "Local ONNX / GGUF model (optional):",
                "Modèle ONNX / GGUF local (optionnel) :",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut self.draft.semantic_model_path)
                    .hint_text(tr(
                        lang,
                        "Leave empty for built-in local embeddings",
                        "Laisser vide pour le moteur sémantique local intégré",
                    ))
                    .desired_width(240.0),
            );
            if ui
                .button(tr(lang, "Browse\u{2026}", "Parcourir\u{2026}"))
                .clicked()
            {
                self.model_picker.open(
                    ui.ctx(),
                    tr(
                        lang,
                        "Choose a local ONNX or GGUF embedding model",
                        "Choisir un modèle d’embeddings local ONNX ou GGUF",
                    )
                    .to_string(),
                );
            }
            if !self.draft.semantic_model_path.is_empty()
                && ui.button(tr(lang, "Clear", "Effacer")).clicked()
            {
                self.draft.semantic_model_path.clear();
            }
        });
        let sem_status = engine.semantic_status();
        let status_line = match lang {
            Language::English => format!(
                "Backend: {} · {} dims · {} vectors indexed",
                sem_status.backend.label(),
                sem_status.dimension,
                format_count(sem_status.vectors as u64),
            ),
            Language::French => format!(
                "Moteur : {} · {} dim. · {} vecteurs indexés",
                sem_status.backend.label(),
                sem_status.dimension,
                format_count(sem_status.vectors as u64),
            ),
        };
        ui.horizontal(|ui| {
            ui.label(small_note(&status_line, palette.dim));
            if sem_status.enabled
                && !engine.is_read_only()
                && ui
                    .small_button(tr(lang, "Rebuild vectors", "Mettre à jour les vecteurs"))
                    .clicked()
            {
                engine.rebuild_semantic();
            }
        });
        if let Some(err) = sem_status.model_error {
            ui.label(small_note(&err, palette.warning));
        }
    }
}

impl SettingsDialog {
    /// The filters: a line for each, with its name and what it lets
    /// through.
    fn filters_section(&mut self, ui: &mut Ui, palette: &Palette, lang: Language) {
        section_title(ui, tr(lang, "Filters", "Filtres"));
        ui.label(small_note(
            tr(
                lang,
                "A filter narrows whatever you search for down to a kind of file, \
                 or to what is in a folder. Choose one from the list next to the \
                 search box.",
                "Un filtre restreint toute recherche à un type de fichier ou au contenu \
                 d’un dossier. Sélectionnez-en un dans la liste à côté de la barre de recherche.",
            ),
            palette.dim,
        ));
        ui.add_space(4.0);
        let arrow = ui.spacing().interact_size.y - 6.0;
        let count = self.filters.len();
        let name_new = std::mem::take(&mut self.name_new_filter);
        let (mut remove, mut up, mut down) = (None, None, None);
        for i in 0..count {
            // The same name twice: only the first of them would stay.
            let twice = !self.filters[i].name.trim().is_empty()
                && filters::find(&self.filters[..i], &self.filters[i].name).is_some();
            let filter = &mut self.filters[i];
            ui.push_id(("filter", i), |ui| {
                ui.horizontal(|ui| {
                    let name = ui.add(
                        egui::TextEdit::singleline(&mut filter.name)
                            .hint_text(tr(lang, "Name", "Nom"))
                            .desired_width(130.0),
                    );
                    if name_new && i + 1 == count {
                        name.request_focus();
                        name.scroll_to_me(None);
                    }
                    // From left to right, so that the Tab key goes from
                    // the name to what the filter lets through.
                    let buttons = REMOVE_WIDTH + 2.0 * arrow + 3.0 * ui.spacing().item_spacing.x;
                    // The size of the whole field, its frame included: a
                    // row that is wider than the page makes the page wider.
                    ui.add_sized(
                        [
                            (ui.available_width() - buttons).max(60.0),
                            ui.spacing().interact_size.y,
                        ],
                        egui::TextEdit::singleline(&mut filter.search)
                            .hint_text(tr(
                                lang,
                                "What it lets through, such as ext:mp4;mkv",
                                "Critères du filtre, ex. ext:mp4;mkv",
                            ))
                            .font(egui::TextStyle::Monospace),
                    );
                    if ui
                        .add_enabled_ui(i > 0, |ui| {
                            icons::symbol_button(ui, Symbol::Up, arrow, false)
                        })
                        .inner
                        .on_hover_text(tr(lang, "Further up in the list", "Monter dans la liste"))
                        .clicked()
                    {
                        up = Some(i);
                    }
                    if ui
                        .add_enabled_ui(i + 1 < count, |ui| {
                            icons::symbol_button(ui, Symbol::Down, arrow, false)
                        })
                        .inner
                        .on_hover_text(tr(
                            lang,
                            "Further down in the list",
                            "Descendre dans la liste",
                        ))
                        .clicked()
                    {
                        down = Some(i);
                    }
                    if ui
                        .add_sized(
                            [REMOVE_WIDTH, ui.spacing().interact_size.y],
                            egui::Button::new(tr(lang, "Remove", "Supprimer")).small(),
                        )
                        .on_hover_text(tr(
                            lang,
                            "Take this filter off the list",
                            "Supprimer ce filtre de la liste",
                        ))
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
                if twice {
                    ui.label(small_note(
                        tr(
                            lang,
                            "Another filter has this name already.",
                            "Un autre filtre porte déjà ce nom.",
                        ),
                        palette.warning,
                    ));
                }
                for problem in filter.problems() {
                    ui.label(small_note(&problem, palette.warning));
                }
            });
        }
        if let Some(i) = remove {
            self.filters.remove(i);
        } else if let Some(i) = up {
            self.filters.swap(i, i - 1);
        } else if let Some(i) = down {
            self.filters.swap(i, i + 1);
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui
                .button(tr(lang, "Add filter", "Ajouter un filtre"))
                .clicked()
            {
                self.filters.push(Filter::default());
                self.name_new_filter = true;
            }
            if ui
                .add_enabled(
                    self.filters != filters::standard(),
                    egui::Button::new(tr(
                        lang,
                        "Restore the standard filters",
                        "Rétablir les filtres par défaut",
                    )),
                )
                .on_hover_text(tr(
                    lang,
                    "The filters FlashFind comes with, and no others",
                    "Rétablir uniquement les filtres fournis avec FlashFind",
                ))
                .clicked()
            {
                self.filters = filters::standard();
            }
        });
        ui.add_space(8.0);
        ui.label(small_note(
            tr(
                lang,
                "What a filter lets through is written like a search, and may be \
                 anything a search may be:",
                "Les critères d’un filtre utilisent exactement la syntaxe de recherche :",
            ),
            palette.dim,
        ));
        egui::Grid::new("filter-examples")
            .num_columns(2)
            .spacing([14.0, 2.0])
            .show(ui, |ui| {
                // Paths as they are written on this system.
                let (in_folder, in_folders) = if cfg!(windows) {
                    (r"in:D:\Video ext:avi", r"in:~\Music;~\Videos")
                } else {
                    ("in:/mnt/video ext:avi", "in:~/Music;~/Videos")
                };
                for (search, meaning) in [
                    (
                        "type:video",
                        tr(
                            lang,
                            "a kind of file: document, image, audio, video, archive, code, …",
                            "un type de fichier : doc, image, audio, video, archive, code, …",
                        ),
                    ),
                    (
                        "type:audio;video",
                        tr(lang, "several kinds", "plusieurs types"),
                    ),
                    (
                        "ext:mp4;mkv",
                        tr(lang, "only these extensions", "uniquement ces extensions"),
                    ),
                    (
                        "ext:sfv;par;par2",
                        tr(
                            lang,
                            "parity and checksum files",
                            "fichiers de parité et sommes de contrôle",
                        ),
                    ),
                    (
                        "type:audio ext:!wav",
                        tr(
                            lang,
                            "a kind, but not this extension",
                            "un type, sauf cette extension",
                        ),
                    ),
                    (
                        "type:image size:>1mb",
                        tr(lang, "pictures larger than 1 MB", "images de plus de 1 Mo"),
                    ),
                    (
                        "type:document modified:30d",
                        tr(
                            lang,
                            "documents changed in the last 30 days",
                            "documents modifiés au cours des 30 derniers jours",
                        ),
                    ),
                    (
                        in_folder,
                        tr(
                            lang,
                            "only what is in this folder, and in the folders in it",
                            "uniquement le contenu de ce dossier et de ses sous-dossiers",
                        ),
                    ),
                    (
                        in_folders,
                        tr(
                            lang,
                            "several folders (~ is your home folder; !~/tmp leaves one out)",
                            "plusieurs dossiers (~ = dossier personnel ; !~/tmp en exclut un)",
                        ),
                    ),
                    (
                        "in:video ext:avi",
                        tr(
                            lang,
                            "what is in any folder with such a name, wherever it is",
                            "contenu de tout dossier portant ce nom, quel que soit son chemin",
                        ),
                    ),
                    ("folder:", tr(lang, "folders only", "dossiers uniquement")),
                ] {
                    ui.label(
                        RichText::new(search)
                            .monospace()
                            .size(12.0)
                            .color(palette.dim),
                    );
                    ui.label(small_note(meaning, palette.faint));
                    ui.end_row();
                }
            });
    }
}

/// "12 files remembered", "none remembered".
fn remembered(
    count: usize,
    one_en: &str,
    many_en: &str,
    one_fr: &str,
    many_fr: &str,
    lang: Language,
) -> String {
    match (count, lang) {
        (0, Language::English) => "none remembered".to_string(),
        (0, Language::French) => "aucun mémorisé".to_string(),
        (1, Language::English) => format!("1 {one_en} remembered"),
        (1, Language::French) => format!("1 {one_fr} mémorisé"),
        (count, Language::English) => format!("{count} {many_en} remembered"),
        (count, Language::French) => format!("{count} {many_fr} mémorisés"),
    }
}

fn paint_swatch(ui: &mut Ui, colors: [egui::Color32; 3]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(30.0, 12.0), egui::Sense::hover());
    let painter = ui.painter();
    let w = rect.width() / 3.0;
    for (i, color) in colors.into_iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            egui::pos2(rect.left() + i as f32 * w, rect.top()),
            egui::vec2(w, rect.height()),
        );
        painter.rect_filled(cell, 2.0, color);
    }
    painter.rect_stroke(
        rect,
        2.0,
        egui::Stroke::new(0.8, ui.visuals().widgets.inactive.bg_stroke.color),
        egui::StrokeKind::Outside,
    );
}

fn appearance_section(ui: &mut Ui, ctx: &egui::Context, state: &mut UiState, palette: &Palette) {
    let lang = state.language;
    section_title(ui, tr(lang, "Themes", "Thèmes"));
    ui.horizontal(|ui| {
        ui.label(tr(lang, "Theme", "Thèmes"));
        let theme = &mut state.theme;
        let active_palette = state.palette;
        egui::ComboBox::from_id_salt("theme")
            .selected_text(theme.label(lang))
            .width(210.0)
            .show_ui(ui, |ui| {
                for choice in ThemeChoice::ALL {
                    let selected = *theme == choice;
                    let clicked = ui
                        .horizontal(|ui| {
                            paint_swatch(ui, choice.preview_colors(active_palette));
                            ui.selectable_label(selected, choice.label(lang)).clicked()
                        })
                        .inner;
                    if clicked {
                        *theme = choice;
                        theme.apply(active_palette, ctx);
                    }
                }
            });
        paint_swatch(ui, state.theme.preview_colors(state.palette));
    });
    ui.label(small_note(state.theme.description(lang), palette.dim));
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(lang, "Colour palette", "Palette de couleurs"));
        for choice in PaletteChoice::ALL {
            let selected = state.palette == choice;
            let colors = state.theme.preview_colors(choice);
            let label = choice.label_for(state.theme, lang);
            let clicked = ui
                .horizontal(|ui| {
                    let response = ui.selectable_label(selected, label);
                    paint_swatch(ui, colors);
                    response.clicked()
                })
                .inner;
            if clicked {
                state.palette = choice;
                state.theme.apply(state.palette, ctx);
            }
        }
    });
}

fn language_section(ui: &mut Ui, desktop: &Desktop, state: &mut UiState) {
    let lang = state.language;
    section_title(ui, tr(lang, "Languages", "Langues"));
    ui.horizontal(|ui| {
        ui.label(tr(lang, "Language", "Langue"));
        let selected = &mut state.language;
        egui::ComboBox::from_id_salt("ui-language")
            .selected_text(selected.label())
            .show_ui(ui, |ui| {
                for choice in Language::ALL {
                    if ui
                        .selectable_value(selected, choice, choice.label())
                        .changed()
                    {
                        desktop.set_language(*selected);
                    }
                }
            });
    });
}

fn index_section(ui: &mut Ui, engine: &Engine, status: &Status, palette: &Palette, lang: Language) {
    section_title(ui, tr(lang, "Index", "Index"));
    ui.label(
        RichText::new(match lang {
            Language::English => format!(
                "{} files and folders \u{B7} contents of {} files \u{B7} {} on disk",
                format_count(status.entries as u64),
                format_count(status.content_indexed as u64),
                format_size(status.index_bytes),
            ),
            Language::French => format!(
                "{} fichiers et dossiers \u{B7} contenu de {} fichiers \u{B7} {} sur le disque",
                format_count(status.entries as u64),
                format_count(status.content_indexed as u64),
                format_size(status.index_bytes),
            ),
        })
        .color(palette.dim),
    );
    if status.ocr.waiting > 0 {
        let what = if status.ocr.reader.is_some() {
            tr(
                lang,
                "are waiting for text recognition",
                "en attente de reconnaissance de texte",
            )
        } else {
            tr(
                lang,
                "are not read yet (see Indexing)",
                "pas encore lus (voir Indexation)",
            )
        };
        ui.label(
            RichText::new(match lang {
                Language::English => format!(
                    "{} scanned documents and pictures {what}",
                    format_count(status.ocr.waiting as u64)
                ),
                Language::French => format!(
                    "{} documents numérisés et images {what}",
                    format_count(status.ocr.waiting as u64)
                ),
            })
            .color(palette.dim),
        );
    }
    ui.add(
        egui::Label::new(
            RichText::new(engine.paths().data_dir.display().to_string())
                .color(palette.faint)
                .size(12.0),
        )
        .truncate(),
    );
}

/// The screen shown until the first folder is added.
pub struct Welcome {
    path: String,
    /// Are the contents of the files read in the folder that is chosen?
    read_contents: bool,
    error: Option<String>,
    picker: FolderPicker,
    suggestions: Vec<(String, String)>,
}

impl Welcome {
    pub fn new() -> Welcome {
        Welcome {
            path: String::new(),
            read_contents: true,
            error: None,
            picker: FolderPicker::default(),
            suggestions: platform::suggested_folders(),
        }
    }

    fn add(&mut self, engine: &Engine, path: &str, lang: Language) {
        match engine.add_root_reading(path, self.read_contents) {
            Ok(_) => {
                self.error = None;
                self.path.clear();
            }
            Err(e) => {
                self.error = Some(match lang {
                    Language::English => format!("Cannot add {path}: {e}"),
                    Language::French => format!("Impossible d’ajouter {path} : {e}"),
                })
            }
        }
    }

    pub fn ui(&mut self, ui: &mut Ui, engine: &Arc<Engine>, palette: &Palette, lang: Language) {
        if let Some(path) = self.picker.poll() {
            self.add(engine, &path, lang);
        }
        let ctx = ui.ctx().clone();
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.16).max(12.0));
            ui.label(
                RichText::new(tr(lang, "Welcome to FlashFind", "Bienvenue dans FlashFind"))
                    .size(28.0)
                    .strong(),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "Find any file in an instant — by its name or by the text inside it.",
                    "Trouvez n’importe quel fichier instantanément — par son nom ou son contenu.",
                ))
                .size(15.0)
                .color(palette.dim),
            );
            ui.add_space(22.0);
            ui.label(tr(
                lang,
                "Choose a folder to index:",
                "Choisissez un dossier à indexer :",
            ));
            ui.add_space(6.0);
            // Before the folders to choose from: choosing one starts the
            // indexing.
            read_contents_box(
                ui,
                &mut self.read_contents,
                tr(lang, READ_CONTENTS, "Lire le contenu des fichiers"),
                engine.config().index_contents,
                lang,
            );
            ui.add_space(6.0);
            let mut chosen: Option<String> = None;
            for (label, path) in &self.suggestions {
                let text = format!(
                    "{}   ·   {path}",
                    platform::suggested_folder_label(label, lang)
                );
                if ui
                    .add(egui::Button::new(text).min_size(egui::vec2(380.0, 34.0)))
                    .clicked()
                {
                    chosen = Some(path.clone());
                }
            }
            if ui
                .add_enabled(
                    !self.picker.is_open(),
                    egui::Button::new(tr(
                        lang,
                        "Choose another folder…",
                        "Choisir un autre dossier…",
                    ))
                    .min_size(egui::vec2(380.0, 34.0)),
                )
                .clicked()
            {
                self.picker.open(
                    &ctx,
                    tr(lang, CHOOSE_TO_INDEX, "Choisir un dossier à indexer"),
                    None,
                );
            }
            ui.add_space(8.0);
            ui.allocate_ui(egui::vec2(380.0, 28.0), |ui| {
                ui.horizontal(|ui| {
                    let add = ui.button(tr(lang, "Add", "Ajouter")).clicked();
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.path)
                            .hint_text(tr(lang, "or type a folder path", "ou saisissez un chemin"))
                            .desired_width(f32::INFINITY),
                    );
                    let entered =
                        edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (add || entered) && !self.path.trim().is_empty() {
                        chosen = Some(self.path.clone());
                    }
                });
            });
            if let Some(path) = chosen {
                self.add(engine, &path, lang);
            }
            if let Some(error) = &self.error {
                ui.add_space(6.0);
                ui.label(RichText::new(error).color(palette.error));
            }
            ui.add_space(18.0);
            ui.label(
                RichText::new(tr(
                    lang,
                    "Reads PDF, Word, Excel, PowerPoint, OpenDocument, RTF, e-books, web pages, \
                     plain text and source code; without their contents, files are found by name.\n\
                     You can add more folders and exclusions later in Settings.",
                    "Lit PDF, Word, Excel, PowerPoint, OpenDocument, RTF, livres numériques, pages web, \
                     texte brut et code source ; sans leur contenu, les fichiers sont trouvés par leur nom.\n\
                     Vous pourrez ajouter d’autres dossiers et exclusions plus tard dans les Paramètres.",
                ))
                .color(palette.faint)
                .size(12.5),
            );
        });
    }
}
