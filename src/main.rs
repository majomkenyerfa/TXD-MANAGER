mod batch;
mod txd;
mod workspace;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, Color32, CornerRadius, RichText, Sense, Stroke, Vec2};

use txd::{ImageRgba, Texture, Txd};

const CANVAS: Color32 = Color32::from_rgb(15, 15, 17);
const RAIL: Color32 = Color32::from_rgb(22, 22, 24);
const RAISED: Color32 = Color32::from_rgb(30, 30, 33);
const NIGHT: Color32 = Color32::from_rgb(8, 8, 10);
const INK: Color32 = Color32::WHITE;
const MUTED: Color32 = Color32::from_rgb(142, 142, 147);
const BEAM: Color32 = Color32::from_rgb(66, 137, 253);
const DANGER: Color32 = Color32::from_rgb(255, 69, 58);

fn main() -> eframe::Result {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([980.0, 640.0])
            .with_title("TXD Manager"),
        ..Default::default()
    };
    eframe::run_native(
        "TXD Manager",
        native_options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

struct App {
    doc: Option<Txd>,
    selected: Option<usize>,
    search: String,
    edit_for: Option<usize>,
    edit_w: u32,
    edit_h: u32,
    aspect: f32,
    lock_aspect: bool,
    bilinear: bool,
    format_index: usize,
    with_mips: bool,
    show_checker: bool,
    show_3d: bool,
    view_box: bool,
    yaw: f32,
    pitch: f32,
    tools_open: bool,
    log_open: bool,
    batch_mode: usize,
    export_layout: usize,
    batch_platform: u32,
    batch_in: String,
    batch_out: String,
    job_running: bool,
    job_slot: Arc<Mutex<Option<batch::BatchReport>>>,
    log: Vec<String>,
    logged_status: String,
    status: String,
    preview_mip: usize,
    zoom: f32,
    fit_zoom: bool,
    preview: Option<egui::TextureHandle>,
    preview_key: Option<(usize, usize, u64)>,
    thumbs: Vec<Option<egui::TextureHandle>>,
    thumb_key: u64,
    doc_generation: u64,
    quit_dialog: bool,
    force_close: bool,
    session: workspace::Session,
    restore_selected: Option<String>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_theme(&cc.egui_ctx);
        let session = workspace::Session::load();
        let launched = workspace::launch_file(std::env::args_os().skip(1));
        let restore_file = session.file.clone().filter(|path| path.is_file());
        let restore_selected = if launched.is_some() { None } else { session.selected.clone() };
        let mut app = Self {
            doc: None,
            selected: None,
            search: String::new(),
            edit_for: None,
            edit_w: 1,
            edit_h: 1,
            aspect: 1.0,
            lock_aspect: true,
            bilinear: true,
            format_index: 0,
            with_mips: true,
            show_checker: true,
            show_3d: false,
            view_box: false,
            yaw: 0.6,
            pitch: 0.35,
            tools_open: false,
            log_open: false,
            batch_mode: 0,
            export_layout: 2,
            batch_platform: 9,
            batch_in: String::new(),
            batch_out: String::new(),
            job_running: false,
            job_slot: Arc::new(Mutex::new(None)),
            log: Vec::new(),
            logged_status: String::new(),
            status: "Drop a .txd here, or open one.".into(),
            preview_mip: 0,
            zoom: 1.0,
            fit_zoom: true,
            preview: None,
            preview_key: None,
            thumbs: Vec::new(),
            thumb_key: 0,
            doc_generation: 0,
            quit_dialog: false,
            force_close: false,
            session,
            restore_selected,
        };
        if let Some(path) = launched {
            app.open_path(&path);
        } else if let Some(path) = restore_file {
            app.open_path(&path);
        }
        app
    }

    fn bump(&mut self) {
        self.doc_generation = self.doc_generation.wrapping_add(1);
        self.preview = None;
        self.preview_key = None;
        self.thumbs.clear();
        self.thumb_key = 0;
    }

    fn open_path(&mut self, path: &Path) -> bool {
        match std::fs::read(path) {
            Ok(bytes) => match Txd::load(&bytes) {
                Ok(mut doc) => {
                    doc.path = Some(path.to_path_buf());
                    let count = doc.textures.len();
                    let mut selected = if count == 0 { None } else { Some(0) };
                    if let Some(name) = self.restore_selected.take() {
                        selected = doc
                            .textures
                            .iter()
                            .position(|texture| texture.name == name)
                            .or(selected);
                    }
                    self.doc = Some(doc);
                    self.selected = selected;
                    self.preview_mip = 0;
                    self.fit_zoom = true;
                    self.search.clear();
                    self.bump();
                    self.remember_open(path);
                    self.status = format!("Opened {} · {count} textures", path.display());
                    true
                }
                Err(err) => {
                    self.status = err;
                    false
                }
            },
            Err(err) => {
                self.status = format!("Could not read {}: {err}", path.display());
                false
            }
        }
    }

    fn save_to(&mut self, path: &Path) {
        let saved = {
            let Some(doc) = &mut self.doc else {
                return;
            };
            match doc.save() {
                Ok(bytes) => match std::fs::write(path, bytes) {
                    Ok(()) => {
                        doc.path = Some(path.to_path_buf());
                        doc.dirty = false;
                        Ok(())
                    }
                    Err(err) => Err(format!("Could not write {}: {err}", path.display())),
                },
                Err(err) => Err(err),
            }
        };
        match saved {
            Ok(()) => {
                self.remember_open(path);
                self.status = format!("Saved {}", path.display());
            }
            Err(err) => self.status = err,
        }
    }

    fn save(&mut self) {
        let Some(path) = self.doc.as_ref().and_then(|doc| doc.path.clone()) else {
            self.save_as();
            return;
        };
        self.save_to(&path);
    }

    fn save_as(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self
            .doc
            .as_ref()
            .and_then(|doc| doc.path.as_ref())
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("textures.txd");
        let Some(path) = self.dialog().set_file_name(name).add_filter("TXD", &["txd"]).save_file() else {
            return;
        };
        self.save_to(&ensure_ext(path, "txd"));
    }

    fn new_doc(&mut self) {
        self.doc = Some(Txd::empty());
        self.selected = None;
        self.preview_mip = 0;
        self.search.clear();
        self.bump();
        self.session.file = None;
        self.session.selected = None;
        self.persist();
        self.status = "New dictionary. Add a PNG to put the first texture in it.".into();
    }

    fn add_image(&mut self, path: &Path) -> bool {
        if self.doc.is_none() {
            self.new_doc();
        }
        let image = match ImageRgba::from_path(path) {
            Ok(image) => image,
            Err(err) => {
                self.status = err;
                return false;
            }
        };
        let mut name = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("texture")
            .to_string();
        name.truncate(31);
        let doc = self.doc.as_mut().unwrap();
        name = unique_name(&doc.textures, &name);
        let mut texture = Texture {
            name: name.clone(),
            mask_name: String::new(),
            name_dirty: true,
            mask_dirty: false,
            pixels_dirty: true,
            version: doc.version,
            platform: 9,
            extension: Vec::new(),
            raw_body: None,
            parsed: None,
        };
        if let Err(err) = texture.replace_rgba(image) {
            self.status = err;
            return false;
        }
        doc.textures.push(texture);
        doc.dirty = true;
        self.selected = Some(doc.textures.len() - 1);
        self.preview_mip = 0;
        self.fit_zoom = true;
        self.bump();
        self.status = format!("Added {name} as uncompressed 32-bit");
        true
    }

    fn replace_selected(&mut self, path: &Path) -> bool {
        let Some(index) = self.selected else {
            self.status = "Select a texture to replace.".into();
            return false;
        };
        let image = match ImageRgba::from_path(path) {
            Ok(image) => image,
            Err(err) => {
                self.status = err;
                return false;
            }
        };
        let Some(doc) = &mut self.doc else {
            return false;
        };
        let Some(texture) = doc.textures.get_mut(index) else {
            return false;
        };
        let name = texture.name.clone();
        if let Err(err) = texture.replace_rgba(image) {
            self.status = err;
            return false;
        }
        doc.dirty = true;
        self.preview_mip = 0;
        self.fit_zoom = true;
        self.bump();
        self.status = format!("Replaced {name} with 32-bit pixels and a generated mip chain");
        true
    }

    fn export_selected(&mut self) {
        let Some(doc) = &self.doc else {
            return;
        };
        let Some(index) = self.selected else {
            self.status = "Select a texture to export.".into();
            return;
        };
        let Some(texture) = doc.textures.get(index) else {
            return;
        };
        let image = match texture.decode_mip(0) {
            Ok(image) => image,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let name = format!("{}.png", safe_file_name(&texture.name));
        drop(image);
        let Some(path) = self.dialog().set_file_name(&name).add_filter("PNG", &["png"]).save_file() else {
            return;
        };
        let path = ensure_ext(path, "png");
        self.note_folder(&path);
        self.export_png_to(&path);
    }

    fn export_png_to(&mut self, path: &Path) {
        let Some(doc) = &self.doc else {
            return;
        };
        let Some(index) = self.selected else {
            self.status = "Select a texture to export.".into();
            return;
        };
        let Some(texture) = doc.textures.get(index) else {
            return;
        };
        let image = match texture.decode_mip(0) {
            Ok(image) => image,
            Err(err) => {
                self.status = err;
                return;
            }
        };
        let path = ensure_ext(path.to_path_buf(), "png");
        match image.save_png(&path) {
            Ok(()) => self.status = format!("Exported {}", path.display()),
            Err(err) => self.status = err,
        }
    }

    fn export_all(&mut self) {
        let Some(doc) = &self.doc else {
            return;
        };
        if doc.textures.is_empty() {
            self.status = "This dictionary has no textures.".into();
            return;
        }
        let Some(dir) = self.dialog().pick_folder() else {
            return;
        };
        self.note_folder(&dir);
        self.export_all_to(&dir);
    }

    fn export_all_to(&mut self, dir: &Path) {
        let Some(doc) = &self.doc else {
            return;
        };
        let mut written = 0usize;
        let mut failed = 0usize;
        let mut used = Vec::new();
        for texture in &doc.textures {
            let image = match texture.decode_mip(0) {
                Ok(image) => image,
                Err(_) => {
                    failed += 1;
                    continue;
                }
            };
            let mut name = safe_file_name(&texture.name);
            let mut candidate = name.clone();
            let mut n = 2;
            while used.iter().any(|existing: &String| existing == &candidate) {
                candidate = format!("{name}_{n}");
                n += 1;
            }
            name = candidate;
            used.push(name.clone());
            match image.save_png(&dir.join(format!("{name}.png"))) {
                Ok(()) => written += 1,
                Err(_) => failed += 1,
            }
        }
        self.status = format!("Exported {written} PNG files to {} · {failed} skipped", dir.display());
    }

    fn remove_selected(&mut self) {
        let Some(index) = self.selected else {
            return;
        };
        let Some(doc) = &mut self.doc else {
            return;
        };
        if index >= doc.textures.len() {
            return;
        }
        let name = doc.textures.remove(index).name;
        doc.dirty = true;
        if doc.textures.is_empty() {
            self.selected = None;
        } else if index >= doc.textures.len() {
            self.selected = Some(doc.textures.len() - 1);
        }
        self.preview_mip = 0;
        self.bump();
        self.status = format!("Removed {name}. Save to write it out.");
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested())
            && self.doc.as_ref().is_some_and(|doc| doc.dirty)
            && !self.force_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.quit_dialog = true;
        }

        let open = ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        let save = ctx.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::S));
        let delete = ctx.input(|input| input.key_pressed(egui::Key::Delete));
        let log_key = ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F7));
        if open {
            self.pick_open();
        }
        if save {
            self.save();
        }
        if delete {
            self.remove_selected();
        }
        if log_key {
            self.log_open = !self.log_open;
        }

        let dropped: Vec<Arc<dyn egui::DroppedFile + Send + Sync>> =
            ctx.input(|input| input.raw.dropped_files.clone());
        for file in dropped {
            self.take_drop(file.path());
        }
    }

    fn take_drop(&mut self, path: &Path) {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "txd" => {
                let _ = self.open_path(path);
            }
            "png" | "jpg" | "jpeg" => {
                if self.selected.is_some() && self.doc.is_some() {
                    let _ = self.replace_selected(path);
                } else {
                    let _ = self.add_image(path);
                }
            }
            _ => self.status = format!("Unsupported drop: {}", path.display()),
        }
    }

    fn pick_open(&mut self) {
        let Some(path) = self.dialog().add_filter("TXD", &["txd"]).pick_file() else {
            return;
        };
        let _ = self.open_path(&path);
    }

    fn pick_add(&mut self) {
        let Some(path) = self.dialog().add_filter("Image", &["png", "jpg", "jpeg"]).pick_file() else {
            return;
        };
        self.note_folder(&path);
        let _ = self.add_image(&path);
    }

    fn pick_replace(&mut self) {
        if self.selected.is_none() || self.doc.is_none() {
            self.status = "Select a texture to replace.".into();
            return;
        }
        let Some(path) = self.dialog().add_filter("Image", &["png", "jpg", "jpeg"]).pick_file() else {
            return;
        };
        self.note_folder(&path);
        let _ = self.replace_selected(&path);
    }

    fn visible(&self) -> Vec<usize> {
        let Some(doc) = &self.doc else {
            return Vec::new();
        };
        let query = self.search.trim().to_ascii_lowercase();
        doc.textures
            .iter()
            .enumerate()
            .filter(|(_, texture)| {
                query.is_empty() || texture.name.to_ascii_lowercase().contains(&query)
            })
            .map(|(index, _)| index)
            .collect()
    }

    fn ensure_thumbs(&mut self, ctx: &egui::Context) {
        if self.thumb_key == self.doc_generation {
            return;
        }
        let Some(doc) = &self.doc else {
            self.thumbs.clear();
            return;
        };
        let mut thumbs = Vec::with_capacity(doc.textures.len());
        for (index, texture) in doc.textures.iter().enumerate() {
            let handle = texture.decode_mip(0).ok().map(|image| {
                let thumb = image.fit_inside(72);
                ctx.load_texture(
                    format!("thumb-{index}-{}", self.doc_generation),
                    egui::ColorImage::from_rgba_unmultiplied(
                        [thumb.width as usize, thumb.height as usize],
                        &thumb.pixels,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
            thumbs.push(handle);
        }
        self.thumbs = thumbs;
        self.thumb_key = self.doc_generation;
    }

    fn ensure_preview(&mut self, ctx: &egui::Context) {
        let key = self.selected.map(|index| (index, self.preview_mip, self.doc_generation));
        if key == self.preview_key {
            return;
        }
        self.preview_key = key;
        self.preview = None;
        let Some((index, mip, generation)) = key else {
            return;
        };
        let Some(texture) = self.doc.as_ref().and_then(|doc| doc.textures.get(index)) else {
            return;
        };
        let Ok(image) = texture.decode_mip(mip) else {
            return;
        };
        let image = image.fit_inside(2048);
        self.preview = Some(ctx.load_texture(
            format!("preview-{index}-{mip}-{generation}"),
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width as usize, image.height as usize],
                &image.pixels,
            ),
            egui::TextureOptions::NEAREST,
        ));
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        CANVAS.to_normalized_gamma_f32()
    }

    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        self.persist();
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_job();
        self.sync_log();
        if self.job_running {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.handle_input(&ctx);
        self.ensure_thumbs(&ctx);
        self.ensure_preview(&ctx);

        let title = match &self.doc {
            Some(doc) => {
                let name = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or("untitled.txd");
                format!("{name}{} — TXD Manager", if doc.dirty { " •" } else { "" })
            }
            None => "TXD Manager".into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        egui::Panel::left("library")
            .exact_size(272.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(RAIL).inner_margin(egui::Margin::symmetric(18, 16)))
            .show(ui, |ui| {
                self.library(ui, &ctx);
            });

        egui::Panel::right("inspector")
            .exact_size(380.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(RAIL).inner_margin(egui::Margin::symmetric(22, 20)))
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.inspector(ui));
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CANVAS).inner_margin(egui::Margin::symmetric(28, 24)))
            .show(ui, |ui| {
                self.stage(ui);
            });

        self.quit_modal(&ctx);
        self.tools_window(&ctx);
        self.log_window(&ctx);
    }
}

impl App {
    fn selected_name(&self) -> Option<String> {
        let index = self.selected?;
        self.doc.as_ref()?.textures.get(index).map(|texture| texture.name.clone())
    }

    fn dialog(&self) -> rfd::FileDialog {
        let mut dialog = rfd::FileDialog::new();
        if self.session.folder.is_dir() {
            dialog = dialog.set_directory(&self.session.folder);
        }
        dialog
    }

    fn note_folder(&mut self, path: &Path) {
        let folder = if path.is_dir() {
            path.to_path_buf()
        } else {
            path.parent().unwrap_or(path).to_path_buf()
        };
        if folder.is_dir() {
            self.session.folder = folder;
            let _ = self.session.save();
        }
    }

    fn remember_open(&mut self, path: &Path) {
        self.session.remember_file(path, self.selected_name());
        let _ = self.session.save();
    }

    fn persist(&mut self) {
        if let Some(path) = self.doc.as_ref().and_then(|doc| doc.path.clone()) {
            self.session.file = Some(path);
        }
        self.session.touch_selection(self.selected_name());
        if let Err(err) = self.session.save() {
            self.status = err;
        }
    }


    fn library(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.horizontal(|ui| {
            for (color, command) in [
                (Color32::from_rgb(255, 95, 87), Some(egui::ViewportCommand::Close)),
                (Color32::from_rgb(254, 188, 46), Some(egui::ViewportCommand::Minimized(true))),
                (Color32::from_rgb(40, 200, 64), None),
            ] {
                let (rect, response) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::click());
                ui.painter().circle_filled(rect.center(), 6.0, color);
                if response.clicked() {
                    if let Some(command) = command {
                        ctx.send_viewport_cmd(command);
                    }
                }
                ui.add_space(2.0);
            }
        });
        ui.add_space(22.0);
        ui.label(RichText::new("TXD").size(22.0).color(INK).family(egui::FontFamily::Name("display".into())));
        ui.label(RichText::new("Manager").size(12.0).color(MUTED));
        ui.add_space(16.0);
        pill_edit(ui, &mut self.search, "Search");
        ui.add_space(18.0);

        let indices = self.visible();
        if self.doc.is_none() {
            ui.label(RichText::new("No dictionary open.").color(MUTED));
            return;
        }
        if indices.is_empty() {
            ui.label(RichText::new("Nothing matches that search.").color(MUTED));
            return;
        }

        egui::ScrollArea::vertical().id_salt("library").show(ui, |ui| {
            for index in indices {
                let selected = self.selected == Some(index);
                let name = self.doc.as_ref().unwrap().textures[index].name.clone();
                let label = self.doc.as_ref().unwrap().textures[index].format_label();
                let size = self.doc.as_ref().unwrap().textures[index]
                    .parsed
                    .as_ref()
                    .map(|parsed| format!("{}×{}", parsed.width, parsed.height))
                    .unwrap_or_else(|| "raw".into());
                let response = texture_row(
                    ui,
                    selected,
                    index,
                    &name,
                    &format!("{size}  {label}"),
                    self.thumbs.get(index).and_then(|thumb| thumb.as_ref()),
                );
                if response.clicked() {
                    if self.selected != Some(index) {
                        self.preview_mip = 0;
                        self.fit_zoom = true;
                    }
                    self.selected = Some(index);
                    self.session.touch_selection(self.selected_name());
                }
            }
        });
    }

    fn stage(&mut self, ui: &mut egui::Ui) {
        let (card, _) = ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.0)), Sense::hover());
        ui.painter().rect_filled(card, CornerRadius::same(22), NIGHT);
        let mut canvas = ui.new_child(egui::UiBuilder::new().max_rect(card));
        self.preview_pane(&mut canvas);
        ui.painter().rect_stroke(
            card,
            CornerRadius::same(22),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
            egui::StrokeKind::Inside,
        );
    }

    fn document_head(&mut self, ui: &mut egui::Ui) {
        let (eyebrow, title) = match &self.doc {
            Some(doc) => {
                let name = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .and_then(|name| name.to_str())
                    .unwrap_or("Untitled");
                (format!("Dictionary · {}", doc.textures.len()), format!("{name}{}", if doc.dirty { " •" } else { "" }))
            }
            None => ("Dictionary".into(), "Nothing open".into()),
        };
        ui.label(RichText::new(eyebrow).size(13.0).color(MUTED));
        ui.label(RichText::new(title).size(26.0).color(INK).family(egui::FontFamily::Name("display".into())));
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            if pill(ui, "New", Pill::Quiet) {
                self.new_doc();
            }
            if pill(ui, "Open", Pill::Quiet) {
                self.pick_open();
            }
            if pill(ui, "Save", Pill::Solid) {
                self.save();
            }
            if pill(ui, "Save as", Pill::Quiet) {
                self.save_as();
            }
            if pill(ui, "Add image", Pill::Quiet) {
                self.pick_add();
            }
            if pill(ui, "Replace", Pill::Quiet) {
                self.pick_replace();
            }
            if pill(ui, "Export PNG", Pill::Quiet) {
                self.export_selected();
            }
            if pill(ui, "Export all", Pill::Quiet) {
                self.export_all();
            }
            if pill(ui, "Remove", Pill::Danger) {
                self.remove_selected();
            }
            if pill(ui, "Batch", Pill::Quiet) {
                self.tools_open = true;
            }
            if pill(ui, "Log", Pill::Quiet) {
                self.log_open = !self.log_open;
            }
        });
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(&self.status).size(12.0).color(MUTED)).truncate());
        ui.add_space(8.0);
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        self.document_head(ui);
        let Some(index) = self.selected else {
            ui.label(RichText::new("Select a texture to see its header, or drop a PNG to add one.").color(MUTED));
            return;
        };
        {
        let Some(doc) = &mut self.doc else {
            return;
        };
        let Some(texture) = doc.textures.get_mut(index) else {
            return;
        };

        let editable = texture.platform == 8 || texture.platform == 9;
        ui.label(RichText::new("Texture").size(13.0).color(MUTED));
        ui.label(RichText::new(&texture.name).size(22.0).color(INK).family(egui::FontFamily::Name("display".into())));
        ui.add_space(16.0);
        ui.label(RichText::new("Name").size(12.0).color(MUTED));
        let mut name = texture.name.clone();
        let name_edit = pill_edit_limit(ui, &mut name, "name", 31);
        if name_edit.changed() && editable {
            texture.name = name;
            texture.name_dirty = true;
            doc.dirty = true;
        }
        ui.add_space(10.0);
        ui.label(RichText::new("Mask").size(12.0).color(MUTED));
        let mut mask = texture.mask_name.clone();
        let mask_edit = pill_edit_limit(ui, &mut mask, "optional", 31);
        if mask_edit.changed() && editable {
            texture.mask_name = mask;
            texture.mask_dirty = true;
            doc.dirty = true;
        }

        ui.add_space(12.0);
        let format = texture.format_label();
        let pixels_dirty = texture.pixels_dirty;
        let platform_id = texture.platform;
        if let Some(parsed) = texture.parsed.as_ref() {
            let width = parsed.width;
            let height = parsed.height;
            let depth = parsed.depth;
            let mips = parsed.mips.len();
            let has_alpha = parsed.has_alpha;
            let filter_flags = parsed.filter_flags;
            let compressed_flag = parsed.compressed_flag;
            let warning = parsed.warning.clone();
            meta_line(ui, "Size", &format!("{width} × {height}"));
            meta_line(ui, "Format", &format);
            meta_line(ui, "Depth", &format!("{depth} bit"));
            meta_line(ui, "Mips", &mips.to_string());
            meta_line(ui, "Alpha", if has_alpha { "yes" } else { "no" });
            meta_line(ui, "Platform", &txd::platform_name(platform_id));
            meta_line(ui, "Filter", &format!("0x{filter_flags:04X}"));
            if compressed_flag {
                meta_line(ui, "Storage", "extended");
            }
            if !txd::is_power_of_two(width) || !txd::is_power_of_two(height) {
                ui.add_space(8.0);
                ui.label(RichText::new("Size is not a power of two. GTA usually wants 32, 64, 128…").color(BEAM).size(12.0));
            }
            if let Some(warning) = warning {
                ui.add_space(8.0);
                ui.label(RichText::new(warning).color(DANGER).size(12.0));
            }
            if pixels_dirty {
                ui.add_space(8.0);
                ui.label(RichText::new("Saving rewrites this texture in the format you picked.").color(MUTED).size(12.0));
            }
        } else {
            meta_line(ui, "Platform", &txd::platform_name(platform_id));
            ui.add_space(8.0);
            ui.label(RichText::new("This texture is not a PC D3D8/D3D9 native texture. It stays byte-for-byte intact when you save.").color(MUTED).size(12.0));
        }
        }
        self.edit_tools(ui, index);
    }

    fn edit_tools(&mut self, ui: &mut egui::Ui, index: usize) {
        let editable = self
            .doc
            .as_ref()
            .and_then(|doc| doc.textures.get(index))
            .is_some_and(|texture| texture.parsed.is_some() && (texture.platform == 8 || texture.platform == 9));
        if !editable {
            ui.label(RichText::new("This texture stays byte-for-byte intact.").color(MUTED));
            return;
        }
        if self.edit_for != Some(index) {
            let texture = &self.doc.as_ref().unwrap().textures[index];
            let parsed = texture.parsed.as_ref().unwrap();
            self.edit_w = parsed.width;
            self.edit_h = parsed.height;
            self.aspect = parsed.width as f32 / parsed.height.max(1) as f32;
            self.format_index = txd::PixelFormat::ALL
                .iter()
                .position(|format| *format == texture.pixel_format())
                .unwrap_or(0);
            self.with_mips = parsed.mips.len() > 1;
            self.edit_for = Some(index);
        }

        let mip_count = self.doc.as_ref().unwrap().textures[index]
            .parsed
            .as_ref()
            .map(|parsed| parsed.mips.len())
            .unwrap_or(0);

        section_head(ui, "Size");
        setting_row(ui, "Dimensions", "Width and height, in pixels.", |ui| {
            if pill(ui, "Resize", Pill::Quiet) {
                let width = self.edit_w;
                let height = self.edit_h;
                let bilinear = self.bilinear;
                self.edit_texture(index, move |texture| texture.resize(width, height, bilinear), "Resized");
            }
            let mut height = self.edit_h;
            if number_field(ui, &mut height).changed() {
                self.edit_h = height;
                if self.lock_aspect && self.aspect > 0.0 {
                    self.edit_w = ((height as f32 * self.aspect).round() as u32).clamp(1, 4096);
                }
            }
            ui.label(RichText::new("H").size(12.0).color(MUTED));
            let mut width = self.edit_w;
            if number_field(ui, &mut width).changed() {
                self.edit_w = width;
                if self.lock_aspect && self.aspect > 0.0 {
                    self.edit_h = ((width as f32 / self.aspect).round() as u32).clamp(1, 4096);
                }
            }
            ui.label(RichText::new("W").size(12.0).color(MUTED));
        });
        setting_row(ui, "Lock aspect", "Keep the current proportions while you edit the size.", |ui| {
            toggle(ui, &mut self.lock_aspect);
        });
        setting_row(ui, "Bilinear", "Smooth the pixels while resizing. Off keeps them hard.", |ui| {
            toggle(ui, &mut self.bilinear);
        });

        section_head(ui, "Format");
        let format_labels: Vec<&'static str> = txd::PixelFormat::ALL.iter().map(|format| format.label()).collect();
        setting_row(ui, "Pixel format", "Applied when you convert this texture.", |ui| {
            if pill(ui, "Apply", Pill::Solid) {
                let format = txd::PixelFormat::ALL[self.format_index];
                let mipmaps = self.with_mips;
                self.edit_texture(
                    index,
                    move |texture| {
                        let image = texture.decode_mip(0)?;
                        texture.reencode(image, format, mipmaps)
                    },
                    &format!("Converted to {}", format.label()),
                );
            }
            if let Some(picked) = choice_pill(ui, "pixel-format", format_labels[self.format_index], &format_labels) {
                self.format_index = picked;
            }
        });
        setting_row(ui, "Generate mipmaps", "Build the smaller levels as part of the conversion.", |ui| {
            toggle(ui, &mut self.with_mips);
        });
        if mip_count > 1 {
            setting_row(ui, "Preview mip", "Which level the card above is showing.", |ui| {
                let mut mip = self.preview_mip.min(mip_count.saturating_sub(1));
                ui.label(RichText::new(mip.to_string()).size(12.0).color(MUTED));
                if thin_slider(ui, &mut mip, mip_count - 1) {
                    self.preview_mip = mip;
                    self.fit_zoom = true;
                }
            });
        }
        setting_row(ui, "Mipmaps", "Write them now, or keep only the top level.", |ui| {
            if pill(ui, "Clear", Pill::Quiet) {
                self.edit_texture(index, |texture| texture.clear_mipmaps(), "Cleared mipmaps");
                self.with_mips = false;
            }
            if pill(ui, "Make", Pill::Quiet) {
                self.edit_texture(index, |texture| texture.generate_mipmaps(), "Generated mipmaps");
                self.with_mips = true;
            }
        });
        setting_row(ui, "Whole dictionary", "Convert every texture to the format above.", |ui| {
            if pill(ui, "Apply to all", Pill::Quiet) {
                self.convert_all();
            }
        });

        section_head(ui, "Sampling");
        let (filter, u_addr, v_addr) = self.doc.as_ref().unwrap().textures[index].render_modes();
        let filters = ["point", "linear", "point mip point", "linear mip point", "point mip linear", "linear mip linear"];
        let addresses = ["wrap", "mirror", "clamp", "border"];
        let filter_index = filters.iter().position(|name| *name == filter_name(filter)).unwrap_or(1);
        let u_index = addresses.iter().position(|name| *name == address_name(u_addr)).unwrap_or(0);
        let v_index = addresses.iter().position(|name| *name == address_name(v_addr)).unwrap_or(0);
        let mut next_filter = filter;
        let mut next_u = u_addr;
        let mut next_v = v_addr;
        setting_row(ui, "Filter", "How the texture is sampled, including its mip chain.", |ui| {
            if let Some(picked) = choice_pill(ui, "filter-mode", filters[filter_index], &filters) {
                next_filter = (picked as u8) + 1;
            }
        });
        setting_row(ui, "U address", "What happens past the left and right edge.", |ui| {
            if let Some(picked) = choice_pill(ui, "u-address", addresses[u_index], &addresses) {
                next_u = (picked as u8) + 1;
            }
        });
        setting_row(ui, "V address", "What happens past the top and bottom edge.", |ui| {
            if let Some(picked) = choice_pill(ui, "v-address", addresses[v_index], &addresses) {
                next_v = (picked as u8) + 1;
            }
        });
        if next_filter != filter || next_u != u_addr || next_v != v_addr {
            if let Some(texture) = self.doc.as_mut().and_then(|doc| doc.textures.get_mut(index)) {
                texture.set_render(next_filter, next_u, next_v);
            }
            if let Some(doc) = &mut self.doc {
                doc.dirty = true;
            }
            self.status = format!(
                "Sampling set to {}, U {}, V {}",
                filter_name(next_filter),
                address_name(next_u),
                address_name(next_v)
            );
        }
        let platform = self.doc.as_ref().unwrap().textures[index].platform;
        let platform_index = if platform == 8 { 0 } else { 1 };
        let platforms = ["Direct3D 8", "Direct3D 9"];
        setting_row(ui, "Platform", "Direct3D 8 is GTA III and Vice City. Direct3D 9 is San Andreas.", |ui| {
            if let Some(picked) = choice_pill(ui, "platform", platforms[platform_index], &platforms) {
                if picked != platform_index {
                    let id = if picked == 0 { 8 } else { 9 };
                    self.edit_texture(
                        index,
                        move |texture| texture.set_platform(id),
                        if id == 8 { "Moved to Direct3D 8" } else { "Moved to Direct3D 9" },
                    );
                }
            }
        });
    }

    fn edit_texture(&mut self, index: usize, op: impl FnOnce(&mut txd::Texture) -> Result<(), String>, ok: &str) {
        let result = self
            .doc
            .as_mut()
            .and_then(|doc| doc.textures.get_mut(index))
            .map(op);
        match result {
            Some(Ok(())) => {
                if let Some(doc) = &mut self.doc {
                    doc.dirty = true;
                }
                self.preview_mip = 0;
                self.fit_zoom = true;
                self.bump();
                self.edit_for = None;
                self.status = ok.to_string();
            }
            Some(Err(err)) => self.status = err,
            None => self.status = "No texture selected.".into(),
        }
    }

    fn convert_all(&mut self) {
        let format = txd::PixelFormat::ALL[self.format_index];
        let mipmaps = self.with_mips;
        let Some(doc) = &mut self.doc else {
            return;
        };
        let mut done = 0usize;
        let mut skipped = 0usize;
        for texture in &mut doc.textures {
            if texture.platform != 8 && texture.platform != 9 {
                skipped += 1;
                continue;
            }
            let image = match texture.decode_mip(0) {
                Ok(image) => image,
                Err(_) => {
                    skipped += 1;
                    continue;
                }
            };
            if texture.reencode(image, format, mipmaps).is_ok() {
                done += 1;
            } else {
                skipped += 1;
            }
        }
        doc.dirty = true;
        self.preview_mip = 0;
        self.fit_zoom = true;
        self.bump();
        self.edit_for = None;
        self.status = format!("Converted {done} textures to {} · {skipped} skipped", format.label());
    }

    fn poll_job(&mut self) {
        if !self.job_running {
            return;
        }
        let report = self.job_slot.lock().ok().and_then(|mut slot| slot.take());
        if let Some(report) = report {
            self.job_running = false;
            self.log.extend(report.lines);
            self.status = report.summary;
        }
    }

    fn sync_log(&mut self) {
        if self.status != self.logged_status {
            self.log.push(self.status.clone());
            if self.log.len() > 500 {
                let extra = self.log.len() - 500;
                self.log.drain(0..extra);
            }
            self.logged_status = self.status.clone();
        }
    }

    fn run_batch(&mut self) {
        if self.job_running {
            self.status = "A batch job is already running.".into();
            return;
        }
        let input = PathBuf::from(self.batch_in.trim());
        let output = PathBuf::from(self.batch_out.trim());
        if input.as_os_str().is_empty() || output.as_os_str().is_empty() {
            self.status = "Pick an input folder and an output folder.".into();
            return;
        }
        if !input.is_dir() {
            self.status = format!("{} is not a folder", input.display());
            return;
        }
        let mode = self.batch_mode;
        let layout = match self.export_layout {
            0 => batch::ExportLayout::Flat,
            1 => batch::ExportLayout::Prefixed,
            _ => batch::ExportLayout::Folders,
        };
        let format = txd::PixelFormat::ALL[self.format_index];
        let mipmaps = self.with_mips;
        let platform = self.batch_platform;
        let slot = Arc::clone(&self.job_slot);
        self.job_running = true;
        self.status = "Batch job started…".into();
        std::thread::spawn(move || {
            let report = match mode {
                1 => batch::mass_convert(
                    &input,
                    &output,
                    format,
                    mipmaps,
                    if platform == 0 { None } else { Some(platform) },
                ),
                2 => batch::mass_build(&input, &output, format, mipmaps, if platform == 8 { 8 } else { 9 }),
                _ => batch::mass_export(&input, &output, layout),
            };
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(report);
            }
        });
    }

    fn tools_window(&mut self, ctx: &egui::Context) {
        if !self.tools_open {
            return;
        }
        let mut open = self.tools_open;
        egui::Window::new("Batch")
            .open(&mut open)
            .resizable(true)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.label(RichText::new("Walk a folder. Export writes PNG files, convert rewrites TXDs, build makes one TXD per folder of images.").color(MUTED).size(12.0));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.batch_mode, 0, "Export");
                    ui.selectable_value(&mut self.batch_mode, 1, "Convert");
                    ui.selectable_value(&mut self.batch_mode, 2, "Build");
                });
                ui.add_space(8.0);
                if folder_row(ui, "Input", &mut self.batch_in) {
                    if let Some(path) = self.dialog().pick_folder() {
                        self.note_folder(&path);
                        self.batch_in = path.display().to_string();
                    }
                }
                if folder_row(ui, "Output", &mut self.batch_out) {
                    if let Some(path) = self.dialog().pick_folder() {
                        self.note_folder(&path);
                        self.batch_out = path.display().to_string();
                    }
                }
                ui.add_space(6.0);
                if self.batch_mode == 0 {
                    ui.label(RichText::new("PNG layout").size(12.0).color(MUTED));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.export_layout, 0, "Flat");
                        ui.selectable_value(&mut self.export_layout, 1, "TXD name");
                        ui.selectable_value(&mut self.export_layout, 2, "Folders");
                    });
                } else {
                    ui.label(RichText::new("Format").size(12.0).color(MUTED));
                    let selected = txd::PixelFormat::ALL[self.format_index].label();
                    egui::ComboBox::from_id_salt("batch-format")
                        .selected_text(selected)
                        .show_ui(ui, |ui| {
                            for (choice, format) in txd::PixelFormat::ALL.iter().enumerate() {
                                ui.selectable_value(&mut self.format_index, choice, format.label());
                            }
                        });
                    ui.checkbox(&mut self.with_mips, "Generate mipmaps");
                    ui.label(RichText::new("Platform").size(12.0).color(MUTED));
                    ui.horizontal(|ui| {
                        if self.batch_mode == 1 {
                            ui.selectable_value(&mut self.batch_platform, 0, "Keep");
                        }
                        ui.selectable_value(&mut self.batch_platform, 8, "D3D8");
                        ui.selectable_value(&mut self.batch_platform, 9, "D3D9");
                    });
                }
                ui.add_space(10.0);
                ui.add_enabled_ui(!self.job_running, |ui| {
                    if ui.button(if self.job_running { "Working…" } else { "Run" }).clicked() {
                        self.run_batch();
                    }
                });
            });
        self.tools_open = open;
    }

    fn log_window(&mut self, ctx: &egui::Context) {
        if !self.log_open {
            return;
        }
        let mut open = self.log_open;
        egui::Window::new("Log")
            .open(&mut open)
            .default_size([520.0, 260.0])
            .resizable(true)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("F7 toggles this window.").color(MUTED).size(12.0));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Clear").clicked() {
                            self.log.clear();
                            self.logged_status.clear();
                        }
                    });
                });
                egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                    for line in &self.log {
                        let color = if line.starts_with("error") { DANGER } else { MUTED };
                        ui.label(RichText::new(line).monospace().size(12.0).color(color));
                    }
                });
            });
        self.log_open = open;
    }

    fn preview_pane(&mut self, ui: &mut egui::Ui) {
        let Some(index) = self.selected else {
            empty_state(ui, self.doc.is_some());
            return;
        };
        let (width, height) = self
            .doc
            .as_ref()
            .and_then(|doc| doc.textures.get(index))
            .and_then(|texture| texture.parsed.as_ref())
            .map(|parsed| txd_mip_label(parsed.width, parsed.height, self.preview_mip))
            .unwrap_or((0, 0));
        let caption = self
            .doc
            .as_ref()
            .and_then(|doc| doc.textures.get(index))
            .map(|texture| texture.name.clone())
            .unwrap_or_default();
        let detail = self
            .doc
            .as_ref()
            .and_then(|doc| doc.textures.get(index))
            .map(|texture| {
                if width > 0 {
                    format!("{width}×{height}   {}", texture.format_label())
                } else {
                    texture.format_label()
                }
            })
            .unwrap_or_default();

        let (area, response) = ui.allocate_exact_size(ui.available_size().max(Vec2::splat(1.0)), Sense::click_and_drag());
        ui.shrink_clip_rect(area);
        let Some(texture_handle) = self.preview.clone() else {
            ui.painter().text(
                area.center(),
                egui::Align2::CENTER_CENTER,
                "No preview for this texture.",
                egui::FontId::proportional(16.0),
                MUTED,
            );
            return;
        };
        let image_size = texture_handle.size_vec2();
        if self.show_3d {
            if response.dragged() {
                let delta = response.drag_delta();
                self.yaw += delta.x * 0.01;
                self.pitch = (self.pitch + delta.y * 0.01).clamp(-1.2, 1.2);
            }
            if response.hovered() {
                let scroll = ui.input(|input| input.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    self.zoom = (self.zoom * (1.0 + scroll * 0.001)).clamp(0.2, 4.0);
                }
            }
            if self.show_checker {
                paint_checker(ui, area);
            }
            paint_textured_mesh(
                ui,
                area,
                &texture_handle,
                self.yaw,
                self.pitch,
                180.0 * self.zoom.max(0.2),
                self.view_box,
            );
        } else {
            let mut zoom = self.zoom;
            let mut fit_zoom = self.fit_zoom;
            if response.hovered() {
                let scroll = ui.input(|input| input.smooth_scroll_delta.y);
                if scroll != 0.0 {
                    zoom = (zoom * (1.0 + scroll * 0.001)).clamp(0.1, 8.0);
                    fit_zoom = false;
                }
            }
            if fit_zoom {
                let sx = (area.width() - 28.0) / image_size.x;
                let sy = (area.height() - 28.0) / image_size.y;
                zoom = sx.min(sy).clamp(0.05, 16.0);
            }
            let size = image_size * zoom;
            let rect = egui::Rect::from_center_size(area.center(), size);
            if self.show_checker {
                paint_checker(ui, rect);
            }
            egui::Image::from_texture((texture_handle.id(), image_size))
                .fit_to_exact_size(size)
                .paint_at(ui, rect);
            self.zoom = zoom;
            self.fit_zoom = fit_zoom;
        }

        let scrim = egui::Rect::from_min_max(egui::pos2(area.left(), area.bottom() - 78.0), area.right_bottom());
        for step in 0..8 {
            let slice = egui::Rect::from_min_size(
                egui::pos2(scrim.left(), scrim.top() + step as f32 * scrim.height() / 8.0),
                Vec2::new(scrim.width(), scrim.height() / 8.0 + 0.5),
            );
            ui.painter().rect_filled(slice, CornerRadius::ZERO, Color32::from_black_alpha(18 + step * 16));
        }
        ui.painter().text(
            area.left_bottom() + Vec2::new(18.0, -36.0),
            egui::Align2::LEFT_BOTTOM,
            caption,
            egui::FontId::new(16.0, egui::FontFamily::Name("display".into())),
            INK,
        );
        ui.painter().text(
            area.left_bottom() + Vec2::new(18.0, -16.0),
            egui::Align2::LEFT_BOTTOM,
            detail,
            egui::FontId::proportional(12.0),
            MUTED,
        );

        let bar = egui::Rect::from_min_size(area.left_top() + Vec2::new(12.0, 12.0), Vec2::new((area.width() - 24.0).max(1.0), 34.0));
        let mut bar_ui = ui.new_child(egui::UiBuilder::new().max_rect(bar));
        bar_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if toggle_pill(ui, "Checker", self.show_checker) {
                self.show_checker = !self.show_checker;
            }
            if toggle_pill(ui, "Box", self.view_box) {
                self.view_box = !self.view_box;
            }
            if toggle_pill(ui, "3D", self.show_3d) {
                self.show_3d = !self.show_3d;
            }
            if pill(ui, "Fit", Pill::Quiet) {
                self.fit_zoom = true;
            }
        });
    }

    fn quit_modal(&mut self, ctx: &egui::Context) {
        if !self.quit_dialog {
            return;
        }
        let mut open = true;
        egui::Window::new("Unsaved changes")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("This dictionary has unsaved edits.");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        self.save();
                        if self.doc.as_ref().is_some_and(|doc| !doc.dirty) {
                            self.force_close = true;
                            self.quit_dialog = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    if ui.button("Don't save").clicked() {
                        self.force_close = true;
                        self.quit_dialog = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Cancel").clicked() {
                        self.quit_dialog = false;
                    }
                });
            });
        if !open {
            self.quit_dialog = false;
        }
    }
}

fn txd_mip_label(width: u32, height: u32, level: usize) -> (u32, u32) {
    let mut w = width;
    let mut h = height;
    for _ in 0..level {
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    (w, h)
}

fn texture_row(
    ui: &mut egui::Ui,
    selected: bool,
    number: usize,
    name: &str,
    meta: &str,
    thumb: Option<&egui::TextureHandle>,
) -> egui::Response {
    ui.add_space(2.0);
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::click());
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(10),
            Color32::from_rgba_unmultiplied(255, 255, 255, if selected { 18 } else { 8 }),
        );
    }
    if selected {
        let bar = egui::Rect::from_center_size(egui::pos2(rect.right() - 1.5, rect.center().y), Vec2::new(3.0, 16.0));
        ui.painter().rect_filled(bar, CornerRadius::same(2), BEAM);
    }
    ui.painter().text(
        rect.left_center() + Vec2::new(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        format!("{:02}", number + 1),
        egui::FontId::monospace(11.0),
        if selected { INK } else { Color32::from_rgb(86, 86, 91) },
    );
    let thumb_rect = egui::Rect::from_center_size(rect.left_center() + Vec2::new(46.0, 0.0), Vec2::splat(28.0));
    ui.painter().rect_filled(thumb_rect, CornerRadius::same(8), NIGHT);
    if let Some(thumb) = thumb {
        egui::Image::from_texture((thumb.id(), thumb.size_vec2()))
            .fit_to_exact_size(thumb_rect.size())
            .corner_radius(CornerRadius::same(8))
            .paint_at(ui, thumb_rect);
    }
    let text_x = thumb_rect.right() + 10.0;
    let text_clip = egui::Rect::from_min_max(egui::pos2(text_x, rect.top()), rect.right_bottom());
    let painter = ui.painter().with_clip_rect(text_clip);
    painter.text(
        egui::pos2(text_x, rect.center().y - 8.0),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(13.0),
        if selected || response.hovered() { INK } else { MUTED },
    );
    painter.text(
        egui::pos2(text_x, rect.center().y + 9.0),
        egui::Align2::LEFT_CENTER,
        meta,
        egui::FontId::proportional(11.0),
        Color32::from_rgb(86, 86, 91),
    );
    response
}

fn empty_state(ui: &mut egui::Ui, has_doc: bool) {
    ui.centered_and_justified(|ui| {
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("TXD")
                    .size(42.0)
                    .color(INK)
                    .family(egui::FontFamily::Name("display".into())),
            );
            let (beam, _) = ui.allocate_exact_size(Vec2::new(72.0, 2.0), Sense::hover());
            paint_spectrum(ui.painter(), beam);
            ui.add_space(6.0);
            if has_doc {
                ui.label(RichText::new("Add a PNG, or pick a texture from the library.").size(16.0).color(INK));
            } else {
                ui.label(RichText::new("Open a GTA III, Vice City, or San Andreas texture dictionary.").size(16.0).color(INK));
                ui.add_space(4.0);
                ui.label(RichText::new("PNG and JPEG can be dropped in to build a new one.").color(MUTED));
            }
        });
    });
}

fn folder_row(ui: &mut egui::Ui, label: &str, path: &mut String) -> bool {
    let mut browse = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(MUTED));
        ui.add(egui::TextEdit::singleline(path).desired_width(ui.available_width() - 88.0).hint_text("folder"));
        if ui.button("Browse").clicked() {
            browse = true;
        }
    });
    browse
}

fn paint_textured_mesh(
    ui: &egui::Ui,
    rect: egui::Rect,
    texture: &egui::TextureHandle,
    yaw: f32,
    pitch: f32,
    scale: f32,
    cube: bool,
) {
    let aspect = texture.size_vec2().x / texture.size_vec2().y.max(1.0);
    let (hx, hy) = if aspect >= 1.0 {
        (0.9, 0.9 / aspect)
    } else {
        (0.9 * aspect, 0.9)
    };
    let quads: Vec<([[f32; 3]; 4], [[f32; 2]; 4])> = if cube {
        let s = 0.55;
        vec![
            quad([s, s, s], [-s, s, s], [-s, -s, s], [s, -s, s]),
            quad([-s, s, -s], [s, s, -s], [s, -s, -s], [-s, -s, -s]),
            quad([-s, s, s], [s, s, s], [s, s, -s], [-s, s, -s]),
            quad([-s, -s, -s], [s, -s, -s], [s, -s, s], [-s, -s, s]),
            quad([-s, s, -s], [-s, s, s], [-s, -s, s], [-s, -s, -s]),
            quad([s, s, s], [s, s, -s], [s, -s, -s], [s, -s, s]),
        ]
    } else {
        vec![quad(
            [-hx, hy, 0.0],
            [hx, hy, 0.0],
            [hx, -hy, 0.0],
            [-hx, -hy, 0.0],
        )]
    };
    let mut ordered: Vec<(f32, [egui::Pos2; 4], [[f32; 2]; 4])> = quads
        .into_iter()
        .map(|(corners, uvs)| {
            let projected: Vec<(egui::Pos2, f32)> = corners.iter().map(|corner| project(*corner, yaw, pitch, rect.center(), scale)).collect();
            let depth = projected.iter().map(|(_, z)| *z).sum::<f32>() / 4.0;
            let points = [
                projected[0].0,
                projected[1].0,
                projected[2].0,
                projected[3].0,
            ];
            (depth, points, uvs)
        })
        .collect();
    ordered.sort_by(|left, right| right.0.partial_cmp(&left.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut mesh = egui::Mesh::with_texture(texture.id());
    for (_, points, uvs) in ordered {
        let base = mesh.vertices.len() as u32;
        for (point, uv) in points.iter().zip(uvs) {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: *point,
                uv: egui::pos2(uv[0], uv[1]),
                color: Color32::WHITE,
            });
        }
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> ([[f32; 3]; 4], [[f32; 2]; 4]) {
    (
        [a, b, c, d],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    )
}

fn project(point: [f32; 3], yaw: f32, pitch: f32, center: egui::Pos2, scale: f32) -> (egui::Pos2, f32) {
    let (sy, cy) = yaw.sin_cos();
    let x = point[0] * cy + point[2] * sy;
    let z = -point[0] * sy + point[2] * cy;
    let (sp, cp) = pitch.sin_cos();
    let y = point[1] * cp - z * sp;
    let z = point[1] * sp + z * cp;
    let perspective = 3.2 / (3.2 + z);
    (
        egui::pos2(
            center.x + x * scale * perspective,
            center.y - y * scale * perspective,
        ),
        z,
    )
}

fn filter_name(mode: u8) -> &'static str {
    match mode {
        1 => "point",
        2 => "linear",
        3 => "point mip point",
        4 => "linear mip point",
        5 => "point mip linear",
        6 => "linear mip linear",
        _ => "linear",
    }
}

fn address_name(mode: u8) -> &'static str {
    match mode {
        1 => "wrap",
        2 => "mirror",
        3 => "clamp",
        4 => "border",
        _ => "wrap",
    }
}

fn section_head(ui: &mut egui::Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(20.0).color(INK).family(egui::FontFamily::Name("display".into())));
    ui.add_space(4.0);
}

fn setting_row(ui: &mut egui::Ui, title: &str, detail: &str, control: impl FnOnce(&mut egui::Ui)) {
    let width = ui.available_width();
    ui.add_space(8.0);
    if width < 540.0 {
        ui.label(RichText::new(title).size(14.0).color(INK));
        ui.label(RichText::new(detail).size(12.0).color(MUTED));
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), control);
        ui.add_space(8.0);
    } else {
        ui.horizontal(|ui| {
            let text_w = (width - 280.0).max(180.0);
            ui.vertical(|ui| {
                ui.set_width(text_w);
                ui.label(RichText::new(title).size(14.0).color(INK));
                ui.label(RichText::new(detail).size(12.0).color(MUTED));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), control);
        });
    }
    let (line, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    ui.painter().hline(
        line.x_range(),
        line.center().y,
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
    );
}

fn toggle(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(48.0, 28.0), Sense::click());
    let track = if *on {
        BEAM
    } else {
        Color32::from_rgb(58, 58, 64)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(14), track);
    let knob_r = 10.0;
    let knob_x = if *on { rect.right() - knob_r - 4.0 } else { rect.left() + knob_r + 4.0 };
    let knob = egui::pos2(knob_x, rect.center().y);
    ui.painter().circle_filled(knob + Vec2::new(0.0, 1.0), knob_r, Color32::from_black_alpha(70));
    ui.painter().circle_filled(knob, knob_r, Color32::WHITE);
    if response.clicked() {
        *on = !*on;
        true
    } else {
        false
    }
}

fn number_field(ui: &mut egui::Ui, value: &mut u32) -> egui::Response {
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_fill = Color32::from_rgb(5, 5, 6);
        ui.visuals_mut().widgets.hovered.bg_fill = Color32::from_rgb(20, 20, 24);
        ui.visuals_mut().widgets.active.bg_fill = Color32::from_rgb(5, 5, 6);
        ui.visuals_mut().widgets.active.fg_stroke = Stroke::new(1.0, INK);
        ui.visuals_mut().widgets.inactive.fg_stroke = Stroke::new(1.0, INK);
        ui.visuals_mut().widgets.inactive.corner_radius = CornerRadius::same(14);
        ui.visuals_mut().widgets.hovered.corner_radius = CornerRadius::same(14);
        ui.visuals_mut().widgets.active.corner_radius = CornerRadius::same(14);
        ui.add(egui::DragValue::new(value).range(1..=4096).speed(0.5))
    })
    .inner
}

fn thin_slider(ui: &mut egui::Ui, value: &mut usize, max: usize) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(148.0, 28.0), Sense::click_and_drag());
    let track = egui::Rect::from_center_size(rect.center(), Vec2::new(rect.width(), 3.0));
    ui.painter().rect_filled(track, CornerRadius::same(2), Color32::from_rgba_unmultiplied(255, 255, 255, 36));
    let t = if max == 0 { 0.0 } else { *value as f32 / max as f32 };
    let fill = egui::Rect::from_min_size(track.left_top(), Vec2::new((track.width() * t).max(3.0), track.height()));
    ui.painter().rect_filled(fill, CornerRadius::same(2), Color32::WHITE);
    ui.painter().circle_filled(egui::pos2(track.left() + track.width() * t, track.center().y), 7.0, Color32::WHITE);
    if let Some(pointer) = response.interact_pointer_pos() {
        if response.dragged() || response.clicked() {
            let next = (((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0) * max as f32).round() as usize;
            if next != *value {
                *value = next.min(max);
                return true;
            }
        }
    }
    false
}

fn choice_pill(ui: &mut egui::Ui, salt: &str, current: &str, options: &[&str]) -> Option<usize> {
    ui.push_id(salt, |ui| choice_pill_inner(ui, current, options)).inner
}

fn choice_pill_inner(ui: &mut egui::Ui, current: &str, options: &[&str]) -> Option<usize> {
    let text_w = current.chars().count() as f32 * 7.1;
    let width = (text_w + 34.0).clamp(96.0, 220.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::click());
    let fill = if response.hovered() {
        Color32::from_rgba_unmultiplied(255, 255, 255, 28)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 14)
    };
    ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
    ui.painter().text(
        rect.left_center() + Vec2::new(14.0, 0.0),
        egui::Align2::LEFT_CENTER,
        current,
        egui::FontId::proportional(12.0),
        INK,
    );
    ui.painter().text(
        rect.right_center() - Vec2::new(12.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        "▾",
        egui::FontId::proportional(12.0),
        MUTED,
    );
    let mut picked = None;
    egui::Popup::menu(&response)
        .gap(6.0)
        .frame(
            egui::Frame::popup(ui.style())
                .fill(RAISED)
                .corner_radius(CornerRadius::same(14))
                .inner_margin(8),
        )
        .show(|ui| {
            ui.set_min_width(rect.width());
            for (index, option) in options.iter().enumerate() {
                if ui.selectable_label(*option == current, *option).clicked() {
                    picked = Some(index);
                }
            }
        });
    picked
}

fn meta_line(ui: &mut egui::Ui, key: &str, value: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        egui::Align2::LEFT_CENTER,
        key,
        egui::FontId::proportional(13.0),
        MUTED,
    );
    ui.painter().text(
        rect.right_center() - Vec2::new(2.0, 0.0),
        egui::Align2::RIGHT_CENTER,
        value,
        egui::FontId::proportional(13.0),
        INK,
    );
    ui.painter().line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16)),
    );
}

enum Pill {
    Solid,
    Quiet,
    Danger,
}

fn pill(ui: &mut egui::Ui, label: &str, tone: Pill) -> bool {
    let (fill, ink) = match tone {
        Pill::Solid => (Color32::WHITE, Color32::BLACK),
        Pill::Quiet => (Color32::from_rgba_unmultiplied(255, 255, 255, 14), INK),
        Pill::Danger => (Color32::from_rgba_unmultiplied(255, 69, 58, 36), DANGER),
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(ink))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(17))
            .min_size(Vec2::new(0.0, 34.0)),
    )
    .clicked()
}

fn toggle_pill(ui: &mut egui::Ui, label: &str, on: bool) -> bool {
    pill(ui, label, if on { Pill::Solid } else { Pill::Quiet })
}

fn pill_edit(ui: &mut egui::Ui, text: &mut String, hint: &str) -> egui::Response {
    pill_edit_limit(ui, text, hint, usize::MAX)
}

fn pill_edit_limit(ui: &mut egui::Ui, text: &mut String, hint: &str, limit: usize) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 32.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(16),
        Color32::from_rgba_unmultiplied(255, 255, 255, 14),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(14.0, 6.0));
    let mut edit = egui::TextEdit::singleline(text)
        .hint_text(hint)
        .frame(egui::Frame::NONE)
        .align(egui::Align2::LEFT_CENTER)
        .desired_width(inner.width());
    if limit < 10_000 {
        edit = edit.char_limit(limit);
    }
    let response = ui.put(inner, edit);
    if response.has_focus() {
        let beam = egui::Rect::from_min_size(
            egui::pos2(rect.left() + rect.height() * 0.35, rect.bottom() - 2.0),
            Vec2::new((rect.width() - rect.height()) * 0.72, 2.0),
        );
        paint_spectrum(ui.painter(), beam);
    }
    response
}

fn paint_spectrum(painter: &egui::Painter, rect: egui::Rect) {
    const STOPS: [Color32; 5] = [
        Color32::from_rgb(255, 90, 60),
        Color32::from_rgb(255, 207, 107),
        Color32::from_rgb(216, 251, 255),
        Color32::from_rgb(79, 134, 255),
        Color32::from_rgb(163, 93, 255),
    ];
    let steps = 48;
    let width = rect.width() / steps as f32;
    for step in 0..steps {
        let t = step as f32 / (steps - 1) as f32;
        let scaled = t * (STOPS.len() - 1) as f32;
        let index = scaled.floor() as usize;
        let next = (index + 1).min(STOPS.len() - 1);
        let mix = scaled - index as f32;
        let color = Color32::from_rgb(
            lerp_u8(STOPS[index].r(), STOPS[next].r(), mix),
            lerp_u8(STOPS[index].g(), STOPS[next].g(), mix),
            lerp_u8(STOPS[index].b(), STOPS[next].b(), mix),
        );
        let slice = egui::Rect::from_min_size(egui::pos2(rect.left() + step as f32 * width, rect.top()), Vec2::new(width + 0.6, rect.height()));
        painter.rect_filled(slice, CornerRadius::ZERO, color);
    }
}

fn lerp_u8(from: u8, to: u8, t: f32) -> u8 {
    (from as f32 + (to as f32 - from as f32) * t).round() as u8
}

fn paint_checker(ui: &egui::Ui, rect: egui::Rect) {
    let cell = 10.0;
    let mut y = rect.top();
    let mut row = 0;
    while y < rect.bottom() {
        let mut x = rect.left();
        let mut col = 0;
        while x < rect.right() {
            let color = if (row + col) % 2 == 0 {
                Color32::from_rgb(22, 22, 24)
            } else {
                Color32::from_rgb(12, 12, 14)
            };
            let cell_rect = egui::Rect::from_min_size(egui::pos2(x, y), Vec2::splat(cell)).intersect(rect);
            if cell_rect.is_positive() {
                ui.painter().rect_filled(cell_rect, CornerRadius::ZERO, color);
            }
            x += cell;
            col += 1;
        }
        y += cell;
        row += 1;
    }
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Geist".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Geist-Regular.otf"))),
    );
    fonts.font_data.insert(
        "Geist Medium".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Geist-Medium.otf"))),
    );
    fonts.font_data.insert(
        "Geist SemiBold".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/Geist-SemiBold.otf"))),
    );
    fonts.font_data.insert(
        "Geist Mono".into(),
        Arc::new(egui::FontData::from_static(include_bytes!("../assets/fonts/GeistMono-Medium.otf"))),
    );
    fonts
        .families
        .get_mut(&egui::FontFamily::Proportional)
        .unwrap()
        .insert(0, "Geist Medium".into());
    fonts
        .families
        .get_mut(&egui::FontFamily::Monospace)
        .unwrap()
        .insert(0, "Geist Mono".into());
    fonts.families.insert(
        egui::FontFamily::Name("display".into()),
        vec!["Geist SemiBold".into()],
    );
    ctx.set_fonts(fonts);
}

fn apply_theme(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = RAIL;
    visuals.window_fill = RAIL;
    visuals.extreme_bg_color = NIGHT;
    visuals.faint_bg_color = RAISED;
    visuals.code_bg_color = NIGHT;
    visuals.override_text_color = Some(INK);
    visuals.weak_text_color = Some(MUTED);
    visuals.hyperlink_color = BEAM;
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(66, 137, 253, 48);
    visuals.selection.stroke = Stroke::new(1.0, BEAM);
    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 16));
    visuals.window_shadow = egui::epaint::Shadow {
        offset: [0, 18],
        blur: 40,
        spread: 0,
        color: Color32::from_black_alpha(140),
    };
    let radius = CornerRadius::same(6);
    for widget in [
        &mut visuals.widgets.noninteractive,
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = radius;
        widget.bg_stroke = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 14));
    }
    visuals.widgets.noninteractive.bg_stroke = Stroke::NONE;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.inactive.bg_fill = RAISED;
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 12);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, MUTED);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(42, 42, 46);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgba_unmultiplied(255, 255, 255, 22);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, INK);
    visuals.widgets.active.bg_fill = Color32::WHITE;
    visuals.widgets.active.weak_bg_fill = Color32::WHITE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::BLACK);
    visuals.widgets.open.bg_fill = RAISED;
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, INK);
    ctx.set_visuals(visuals);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(12.0, 7.0);
        style.spacing.window_margin = egui::Margin::same(14);
        style.spacing.slider_width = 120.0;
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 4.0,
            floating_width: 3.0,
            floating_allocated_width: 6.0,
            foreground_color: false,
            dormant_handle_opacity: 0.35,
            active_handle_opacity: 0.55,
            interact_handle_opacity: 0.8,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..egui::style::ScrollStyle::solid()
        };
    });
}

fn unique_name(textures: &[Texture], base: &str) -> String {
    if !textures.iter().any(|texture| texture.name == base) {
        return base.to_string();
    }
    for n in 2..10_000 {
        let candidate = {
            let suffix = format!("_{n}");
            let keep = 31usize.saturating_sub(suffix.len());
            format!("{}{suffix}", &base[..base.len().min(keep)])
        };
        if !textures.iter().any(|texture| texture.name == candidate) {
            return candidate;
        }
    }
    base.to_string()
}

fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() {
        "texture".to_string()
    } else {
        trimmed.to_string()
    }
}

fn ensure_ext(path: PathBuf, ext: &str) -> PathBuf {
    if path
        .extension()
        .and_then(|current| current.to_str())
        .is_some_and(|current| current.eq_ignore_ascii_case(ext))
    {
        path
    } else {
        let mut name = path.file_name().unwrap_or_default().to_os_string();
        name.push(".");
        name.push(ext);
        path.with_file_name(name)
    }
}
