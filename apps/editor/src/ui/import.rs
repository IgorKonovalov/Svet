//! Zero-dependency `egui` `.vox` file browser modal and metadata preview (Plan 0170 Phase 3,
//! ADR-0125): lets the user navigate directories, filter `.vox` files, inspect model dimensions,
//! placements and referenced palette rows via `svet_assets::VoxFile::parse`, optionally copy into
//! `assets/structures/`, and emit `import\t<path>[\tcopy]` without reloading the world.

use std::path::{Path, PathBuf};
use svet_assets::VoxFile;
use svet_assets::vox::VoxMaterialKind;

/// Whether `path` has a `.vox` extension (ASCII case-insensitive).
pub fn is_vox_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("vox"))
}

/// Formats the `svet-inspect` live-import line for `path`, optionally requesting a project copy.
pub fn import_command(path: &Path, copy: bool) -> String {
    let p = path.to_string_lossy();
    if copy {
        format!("import\t{p}\tcopy")
    } else {
        format!("import\t{p}")
    }
}

/// Parsed preview metadata for one `.vox` file shown inside [`ImportModal`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxPreview {
    pub path: PathBuf,
    pub models: usize,
    pub placements: usize,
    pub size: [u32; 3],
    pub voxels: usize,
    pub palette_used: usize,
    pub emissive_rows: usize,
    pub glass_rows: usize,
}

/// Reads and parses `path` into [`VoxPreview`].
pub fn inspect_vox(path: &Path) -> Result<VoxPreview, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file = VoxFile::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let placements = file.placements().len();
    let mut used = [false; 256];
    let mut voxels = 0usize;
    let mut max_size = [0u32; 3];
    for m in &file.models {
        voxels += m.voxels.len();
        for (dst, &src) in max_size.iter_mut().zip(&m.size) {
            *dst = (*dst).max(src);
        }
        for &[_, _, _, idx] in &m.voxels {
            if idx != 0 {
                used[usize::from(idx)] = true;
            }
        }
    }
    let mut palette_used = 0usize;
    let mut emissive_rows = 0usize;
    let mut glass_rows = 0usize;
    for idx in 1..=255u8 {
        if !used[usize::from(idx)] {
            continue;
        }
        palette_used += 1;
        match file.materials[usize::from(idx)].kind {
            VoxMaterialKind::Emit { .. } => emissive_rows += 1,
            VoxMaterialKind::Glass { .. } | VoxMaterialKind::Media { .. } => glass_rows += 1,
            VoxMaterialKind::Diffuse | VoxMaterialKind::Metal { .. } => {}
        }
    }
    Ok(VoxPreview {
        path: path.to_path_buf(),
        models: file.models.len(),
        placements,
        size: max_size,
        voxels,
        palette_used,
        emissive_rows,
        glass_rows,
    })
}

#[derive(Clone, Debug)]
struct DirEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
}

/// State of the in-editor `File -> Import .vox...` modal dialog.
#[derive(Debug, Default)]
pub struct ImportModal {
    pub open: bool,
    pub dir: PathBuf,
    pub path_input: String,
    pub search: String,
    pub selected: Option<PathBuf>,
    pub copy_to_project: bool,
    preview: Option<(PathBuf, Result<VoxPreview, String>)>,
    entries_dir: Option<PathBuf>,
    entries: Vec<DirEntry>,
    dir_err: Option<String>,
}

impl ImportModal {
    /// Opens the modal in the project's structures folder (falling back to `assets/` or cwd).
    pub fn open_default(&mut self) {
        self.open = true;
        if self.dir.as_os_str().is_empty() {
            let start = default_start_dir();
            self.navigate(start);
        } else {
            self.refresh_entries();
        }
    }

    /// Changes the modal's active directory and refreshes its listing.
    pub fn navigate(&mut self, dir: PathBuf) {
        self.dir = dir;
        self.path_input = self.dir.to_string_lossy().into_owned();
        self.entries_dir = None;
        self.refresh_entries();
    }

    /// Selects a `.vox` file path and populates its cached preview metadata.
    pub fn select_path(&mut self, path: PathBuf) {
        let same = self
            .preview
            .as_ref()
            .is_some_and(|(cached, _)| *cached == path);
        if !same {
            let res = inspect_vox(&path);
            self.preview = Some((path.clone(), res));
        }
        self.selected = Some(path);
    }

    /// The cached preview metadata for the currently selected `.vox` file, if any.
    pub fn preview(&self) -> Option<&Result<VoxPreview, String>> {
        self.preview.as_ref().map(|(_, res)| res)
    }

    /// Confirms the currently selected `.vox` file, closes the modal, and returns its protocol line.
    pub fn confirm_line(&mut self) -> Option<String> {
        let path = self.selected.as_ref()?;
        if !is_vox_path(path) {
            return None;
        }
        let line = import_command(path, self.copy_to_project);
        self.open = false;
        Some(line)
    }

    fn refresh_entries(&mut self) {
        self.entries.clear();
        self.dir_err = None;
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for entry in rd.flatten() {
                    let path = entry.path();
                    let is_dir = path.is_dir();
                    if !is_dir && !is_vox_path(&path) {
                        continue;
                    }
                    let name = entry.file_name().to_string_lossy().into_owned();
                    self.entries.push(DirEntry { name, path, is_dir });
                }
                self.entries
                    .sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
                self.entries_dir = Some(self.dir.clone());
            }
            Err(e) => {
                self.dir_err = Some(format!("{}: {e}", self.dir.display()));
                self.entries_dir = Some(self.dir.clone());
            }
        }
    }

    /// Draws the modal window when open; returns `Some("import\t<path>[\tcopy]")` on confirm.
    pub fn draw(&mut self, ctx: &egui::Context) -> Option<String> {
        if !self.open {
            return None;
        }
        if self.entries_dir.as_ref() != Some(&self.dir) {
            self.refresh_entries();
        }
        let mut open = self.open;
        let mut close_clicked = false;
        let mut confirmed: Option<String> = None;
        let mut nav_to: Option<PathBuf> = None;
        let mut pick_file: Option<PathBuf> = None;
        let mut double_pick: Option<PathBuf> = None;

        egui::Window::new("Import .vox...")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(560.0, 420.0))
            .show(ctx, |ui| {
                // Quick roots and Up button.
                ui.horizontal(|ui| {
                    if ui.button("Up").clicked()
                        && let Some(parent) = self.dir.parent()
                    {
                        nav_to = Some(parent.to_path_buf());
                    }
                    for (label, rel) in [
                        ("Structures", "assets/structures"),
                        ("Assets", "assets"),
                        ("Project", "."),
                    ] {
                        let p = PathBuf::from(rel);
                        if p.is_dir() && ui.small_button(label).clicked() {
                            nav_to = Some(p.canonicalize().unwrap_or(p));
                        }
                    }
                    if ui.small_button("Refresh").clicked() {
                        self.entries_dir = None;
                    }
                });

                // Editable directory path + Go.
                ui.horizontal(|ui| {
                    ui.label("Folder:");
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.path_input)
                            .desired_width(ui.available_width() - 48.0),
                    );
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (enter || ui.button("Go").clicked()) && !self.path_input.trim().is_empty() {
                        let p = PathBuf::from(self.path_input.trim());
                        if p.is_dir() {
                            nav_to = Some(p);
                        } else if p.is_file() && is_vox_path(&p) {
                            pick_file = Some(p);
                        }
                    }
                });

                // Filename filter.
                ui.horizontal(|ui| {
                    ui.label("Filter:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search)
                            .hint_text("filter .vox files")
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.separator();

                // Main split: directory listing on left, .vox metadata preview on right.
                let query = self.search.trim().to_ascii_lowercase();
                ui.columns(2, |cols| {
                    cols[0].strong("Files");
                    if let Some(err) = &self.dir_err {
                        cols[0].colored_label(egui::Color32::YELLOW, err);
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("import_vox_list")
                        .max_height(240.0)
                        .show(&mut cols[0], |ui| {
                            for entry in &self.entries {
                                if !entry.is_dir
                                    && !query.is_empty()
                                    && !entry.name.to_ascii_lowercase().contains(&query)
                                {
                                    continue;
                                }
                                let label = if entry.is_dir {
                                    format!("[dir] {}", entry.name)
                                } else {
                                    entry.name.clone()
                                };
                                let selected = self.selected.as_ref() == Some(&entry.path);
                                let resp = ui.selectable_label(selected, label);
                                if resp.clicked() {
                                    if entry.is_dir {
                                        nav_to = Some(entry.path.clone());
                                    } else {
                                        pick_file = Some(entry.path.clone());
                                    }
                                }
                                if resp.double_clicked() && !entry.is_dir {
                                    double_pick = Some(entry.path.clone());
                                }
                            }
                        });

                    cols[1].strong("Preview");
                    self.draw_preview(&mut cols[1]);
                });

                ui.separator();
                ui.checkbox(
                    &mut self.copy_to_project,
                    "Copy to project assets/structures/",
                );

                ui.horizontal(|ui| {
                    let can_import = self.selected.as_ref().is_some_and(|p| is_vox_path(p))
                        && self.preview().is_none_or(Result::is_ok);
                    if ui
                        .add_enabled(can_import, egui::Button::new("Import"))
                        .clicked()
                        && let Some(path) = self.selected.as_ref()
                    {
                        confirmed = Some(import_command(path, self.copy_to_project));
                    }
                    if ui.button("Cancel").clicked() {
                        close_clicked = true;
                    }
                });
            });

        if let Some(dir) = nav_to {
            self.navigate(dir);
        }
        if let Some(path) = pick_file {
            self.select_path(path);
        }
        if let Some(path) = double_pick {
            self.select_path(path.clone());
            if self.preview().is_none_or(Result::is_ok) {
                confirmed = Some(import_command(&path, self.copy_to_project));
            }
        }
        if confirmed.is_some() || close_clicked {
            open = false;
        }
        self.open = open;
        confirmed
    }

    fn draw_preview(&self, ui: &mut egui::Ui) {
        match self.preview() {
            Some(Ok(meta)) => {
                let name = meta
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.monospace(name);
                ui.label(format!(
                    "Dimensions: {} x {} x {} voxels",
                    meta.size[0], meta.size[1], meta.size[2]
                ));
                ui.label(format!(
                    "Models: {}  |  Placements: {}",
                    meta.models, meta.placements
                ));
                ui.label(format!("Voxels: {}", meta.voxels));
                ui.label(format!("Palette rows used: {}", meta.palette_used));
                if meta.emissive_rows > 0 || meta.glass_rows > 0 {
                    ui.label(format!(
                        "MATL: {} emissive, {} glass/media",
                        meta.emissive_rows, meta.glass_rows
                    ));
                }
            }
            Some(Err(err)) => {
                ui.colored_label(egui::Color32::YELLOW, err);
            }
            None => {
                ui.weak("Select a .vox file to inspect dimensions & palette.");
            }
        }
    }
}

fn default_start_dir() -> PathBuf {
    for rel in ["assets/structures", "assets"] {
        let p = PathBuf::from(rel);
        if p.is_dir() {
            return p.canonicalize().unwrap_or(p);
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
