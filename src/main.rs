mod capture;
mod hwcodec;
mod theme;

use std::net::IpAddr;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use capture::{CaptureConfig, PortalPipeWireProbe, WaylandCapturer};
use hwcodec::VaapiCapabilities;

use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use rustbeam::{AudioOutputTarget, DeviceInfo, PairingUri, SecurityMode};
use rustbeam_net::web_share::WebShareServer;
use theme::{ClientTheme, PairingSession, QrMatrix};

const ACCENTS: [[u8; 3]; 5] = [
    [224, 79, 38],
    [0, 122, 255],
    [108, 92, 231],
    [0, 184, 148],
    [232, 93, 117],
];

const OBSIDIAN_BG: Color32 = Color32::from_rgb(11, 13, 18);
const APP_ICON_PNG: &[u8] = include_bytes!("../packaging/linux/rustbeam-cast-256.png");

type DiscoveryResult = Result<Vec<(DeviceInfo, IpAddr)>, String>;
type DiscoveryReceiver = Receiver<DiscoveryResult>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Share,
    Receive,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SplitLayout {
    OneUp,
    TwoUp,
    Grid2x2,
    FocusStrip,
}

impl SplitLayout {
    const ALL: [Self; 4] = [Self::OneUp, Self::TwoUp, Self::Grid2x2, Self::FocusStrip];

    fn label(self) -> &'static str {
        match self {
            Self::OneUp => "1-Up",
            Self::TwoUp => "2-Up",
            Self::Grid2x2 => "2×2",
            Self::FocusStrip => "Focus+Strip",
        }
    }

    fn slot_count(self) -> usize {
        match self {
            Self::OneUp => 1,
            Self::TwoUp => 2,
            Self::Grid2x2 | Self::FocusStrip => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StreamProfile {
    Speed,
    #[default]
    Auto,
    Quality,
    HighRefresh,
}

impl StreamProfile {
    const ALL: [Self; 4] = [Self::Speed, Self::Auto, Self::Quality, Self::HighRefresh];

    fn label(self) -> &'static str {
        match self {
            Self::Speed => "Speed",
            Self::Auto => "Auto",
            Self::Quality => "Quality",
            Self::HighRefresh => "120 fps",
        }
    }

    /// Returns `(max_width, fps, bitrate_mbps)`.
    fn preset(self) -> (u32, u32, u32) {
        match self {
            Self::Speed => (1920, 60, 12),
            Self::Auto => (3840, 60, 25),
            Self::Quality => (3840, 60, 40),
            Self::HighRefresh => (1920, 120, 24),
        }
    }

    fn summary(self) -> String {
        let (max_width, fps, bitrate_mbps) = self.preset();
        let res = if max_width >= 3840 { "4K" } else { "1080p" };
        format!("{res}{fps} · {bitrate_mbps} Mbps")
    }
}

struct ReceiverEntry {
    info: DeviceInfo,
    address: IpAddr,
}

struct VectorBeamApp {
    theme: ClientTheme,
    view: View,
    split_layout: SplitLayout,
    focused_slot: usize,
    slot_order: [usize; 4],
    security_mode: SecurityMode,
    audio_target: AudioOutputTarget,
    stream_profile: StreamProfile,
    pairing: Option<PairingSession>,
    pairing_error: Option<String>,
    manual_uri_input: String,
    manual_uri_status: Option<Result<String, String>>,
    receivers: Vec<ReceiverEntry>,
    discovery: Option<DiscoveryReceiver>,
    scanning: bool,
    scan_error: Option<String>,
    extend_display: bool,
    capturer: Box<dyn WaylandCapturer>,
    capture_probe: PortalPipeWireProbe,
    hwcodec_caps: VaapiCapabilities,
    capture_config: CaptureConfig,
    capture_error: Option<String>,
    captured_frames: u64,
    web_share: Option<WebShareState>,
    web_share_error: Option<String>,
    show_licenses: bool,
}

struct WebShareState {
    _runtime: tokio::runtime::Runtime,
    server: WebShareServer,
    pin: String,
}

impl VectorBeamApp {
    fn new(_creation_context: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self {
            theme: ClientTheme::load_from_default_path(),
            view: View::Receive,
            split_layout: SplitLayout::OneUp,
            focused_slot: 0,
            slot_order: [0, 1, 2, 3],
            security_mode: SecurityMode::QuantumSafe,
            audio_target: AudioOutputTarget::ReceiverOnly,
            stream_profile: StreamProfile::default(),
            pairing: None,
            pairing_error: None,
            manual_uri_input: String::new(),
            manual_uri_status: None,
            receivers: Vec::new(),
            discovery: None,
            scanning: false,
            scan_error: None,
            extend_display: false,
            capturer: capture::create_capturer(),
            capture_probe: capture::probe_portal_pipewire(),
            hwcodec_caps: VaapiCapabilities::probe(),
            capture_config: CaptureConfig::default(),
            capture_error: None,
            captured_frames: 0,
            web_share: None,
            web_share_error: None,
            show_licenses: false,
        };
        app.apply_stream_profile();
        app.create_pairing_session();
        app
    }

    fn apply_stream_profile(&mut self) {
        let (max_width, fps, _bitrate_mbps) = self.stream_profile.preset();
        self.capture_config.width = max_width;
        self.capture_config.height = if max_width >= 3840 { 2160 } else { 1080 };
        self.capture_config.fps = fps;
    }

    fn create_pairing_session(&mut self) {
        match PairingSession::generate("127.0.0.1", 4242, "rustbeam-cast") {
            Ok(session) => {
                self.pairing = Some(session);
                self.pairing_error = None;
            }
            Err(error) => {
                self.pairing = None;
                self.pairing_error = Some(error);
            }
        }
    }

    fn save_theme(&self) {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        let path = std::path::PathBuf::from(home).join(".config/vectorbeam/theme.toml");
        if let (Ok(contents), Some(parent)) = (self.theme.to_toml(), path.parent()) {
            if std::fs::create_dir_all(parent).is_ok() {
                let _ = std::fs::write(path, contents);
            }
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        let accent = Color32::from_rgb(
            self.theme.accent_rgb[0],
            self.theme.accent_rgb[1],
            self.theme.accent_rgb[2],
        );
        let radius = self.theme.corner_radius.clamp(0.0, 32.0) as u8;
        let mut visuals = if self.theme.dark_mode {
            let mut dark = egui::Visuals::dark();
            dark.panel_fill = OBSIDIAN_BG;
            dark.window_fill = Color32::from_rgb(18, 21, 28);
            dark.extreme_bg_color = Color32::from_rgb(7, 9, 13);
            dark.faint_bg_color = Color32::from_rgb(16, 19, 26);
            dark
        } else {
            egui::Visuals::light()
        };
        visuals.selection.bg_fill = accent;
        visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        visuals.widgets.active.bg_fill = accent;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
        visuals.widgets.noninteractive.corner_radius = CornerRadius::same(radius);
        visuals.widgets.inactive.corner_radius = CornerRadius::same(radius);
        visuals.widgets.hovered.corner_radius = CornerRadius::same(radius);
        visuals.widgets.active.corner_radius = CornerRadius::same(radius);
        visuals.window_corner_radius = CornerRadius::same(radius);
        ctx.set_visuals(visuals);
    }

    fn begin_scan(&mut self, ctx: &egui::Context) {
        if self.scanning {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        self.discovery = Some(receiver);
        self.scanning = true;
        self.scan_error = None;
        std::thread::spawn(move || {
            let result = rustbeam_net::mdns::discover_devices(Duration::from_millis(800))
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        ctx.request_repaint();
    }

    fn poll_discovery(&mut self, ctx: &egui::Context) {
        let Some(receiver) = &self.discovery else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(devices)) => {
                self.receivers = devices
                    .into_iter()
                    .map(|(info, address)| ReceiverEntry { info, address })
                    .collect();
                self.scanning = false;
                self.discovery = None;
            }
            Ok(Err(error)) => {
                self.scan_error = Some(error);
                self.scanning = false;
                self.discovery = None;
            }
            Err(TryRecvError::Disconnected) => {
                self.scan_error = Some("LAN discovery stopped unexpectedly.".to_owned());
                self.scanning = false;
                self.discovery = None;
            }
            Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(80)),
        }
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(egui::RichText::new("RustBeam Cast").strong().size(22.0));
            ui.add_space(24.0);
            ui.selectable_value(&mut self.view, View::Share, "Share");
            ui.selectable_value(&mut self.view, View::Receive, "Receive");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let swatch = Color32::from_rgb(
                    self.theme.accent_rgb[0],
                    self.theme.accent_rgb[1],
                    self.theme.accent_rgb[2],
                );
                if ui
                    .add(
                        egui::Button::new("●")
                            .fill(swatch)
                            .min_size(Vec2::splat(28.0)),
                    )
                    .on_hover_text("Change accent color")
                    .clicked()
                {
                    let next = ACCENTS
                        .iter()
                        .position(|accent| *accent == self.theme.accent_rgb)
                        .map_or(0, |index| (index + 1) % ACCENTS.len());
                    self.theme.accent_rgb = ACCENTS[next];
                    self.save_theme();
                }
                let mode_label = if self.theme.dark_mode {
                    "☾ Dark"
                } else {
                    "☀ Light"
                };
                if ui.button(mode_label).clicked() {
                    self.theme.dark_mode = !self.theme.dark_mode;
                    self.save_theme();
                }
                ui.label("Theme");
            });
        });
    }

    fn security_selector(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let mut encrypted = self.security_mode != SecurityMode::Unencrypted;
            if ui
                .checkbox(&mut encrypted, "Encryption (Quantum-Safe)")
                .changed()
            {
                self.security_mode = if encrypted {
                    SecurityMode::QuantumSafe
                } else {
                    SecurityMode::Unencrypted
                };
            }
        });
    }

    fn audio_selector(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("AUDIO OUTPUT").small().strong());
            ui.add_space(8.0);
            ui.selectable_value(
                &mut self.audio_target,
                AudioOutputTarget::ReceiverOnly,
                "TV / Receiver",
            );
            ui.selectable_value(
                &mut self.audio_target,
                AudioOutputTarget::SenderOnly,
                "This PC",
            );
            ui.selectable_value(&mut self.audio_target, AudioOutputTarget::Muted, "Muted");
        });
    }

    fn receive_view(&mut self, ui: &mut egui::Ui) {
        let accent = Color32::from_rgb(
            self.theme.accent_rgb[0],
            self.theme.accent_rgb[1],
            self.theme.accent_rgb[2],
        );
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_max_width(280.0);
                ui.heading("Receive a screen");
                ui.label("Scan this code from your iPhone or computer to connect.");
                ui.add_space(14.0);
                if let Some(error) = &self.pairing_error {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        format!("Could not create pairing session: {error}"),
                    );
                } else if let Some(pairing) = &self.pairing {
                    qr_canvas(ui, &pairing.qr, 220.0);
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("PAIRING PIN").small().strong());
                    ui.label(
                        egui::RichText::new(format_pin(pairing.pin.as_str()))
                            .size(30.0)
                            .strong()
                            .monospace(),
                    );
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&pairing.uri_string).monospace().small());
                }
                ui.add_space(8.0);
                if ui.button("↻  Generate new code").clicked() {
                    self.create_pairing_session();
                }
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("SPLIT LAYOUT").small().strong());
                    ui.add_space(8.0);
                    for layout in SplitLayout::ALL {
                        if ui
                            .selectable_label(self.split_layout == layout, layout.label())
                            .clicked()
                        {
                            self.split_layout = layout;
                            if !self.slot_order[..layout.slot_count()].contains(&self.focused_slot)
                            {
                                self.focused_slot = self.slot_order[0];
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(format!("Focus: Slot {}", self.focused_slot + 1))
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
                ui.add_space(8.0);
                self.render_receive_stage(ui, accent);
            });
        });
    }

    fn render_receive_stage(&mut self, ui: &mut egui::Ui, accent: Color32) {
        let stage_size = Vec2::new(ui.available_width().max(360.0), 420.0);
        let gap = 8.0;
        let qr = self.pairing.as_ref().map(|p| &p.qr);
        let formatted_pin = self
            .pairing
            .as_ref()
            .map(|p| format_pin(p.pin.as_str()))
            .unwrap_or_else(|| "--- ---".to_owned());

        let mut clicked_pos: Option<usize> = None;

        egui::Frame::group(ui.style())
            .inner_margin(egui::Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_size(stage_size);
                match self.split_layout {
                    SplitLayout::OneUp => {
                        let slot_id = self.slot_order[0];
                        let size = Vec2::new(
                            (stage_size.x - 20.0).max(200.0),
                            (stage_size.y - 20.0).max(200.0),
                        );
                        if receive_tile(
                            ui,
                            slot_id,
                            size,
                            self.focused_slot == slot_id,
                            accent,
                            qr,
                            &formatted_pin,
                            "READY TO CONNECT",
                            true,
                        )
                        .clicked()
                        {
                            clicked_pos = Some(0);
                        }
                    }
                    SplitLayout::TwoUp => {
                        let tile_w = ((stage_size.x - 20.0 - gap) / 2.0).max(120.0);
                        let tile_h = (stage_size.y - 20.0).max(180.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for pos in 0..2 {
                                let slot_id = self.slot_order[pos];
                                if receive_tile(
                                    ui,
                                    slot_id,
                                    Vec2::new(tile_w, tile_h),
                                    self.focused_slot == slot_id,
                                    accent,
                                    qr,
                                    &formatted_pin,
                                    "WAITING FOR STREAM",
                                    true,
                                )
                                .clicked()
                                {
                                    clicked_pos = Some(pos);
                                }
                            }
                        });
                    }
                    SplitLayout::Grid2x2 => {
                        let tile_w = ((stage_size.x - 20.0 - gap) / 2.0).max(120.0);
                        let tile_h = ((stage_size.y - 20.0 - gap) / 2.0).max(120.0);
                        ui.spacing_mut().item_spacing.y = gap;
                        for row in 0..2 {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for col in 0..2 {
                                    let pos = row * 2 + col;
                                    let slot_id = self.slot_order[pos];
                                    if receive_tile(
                                        ui,
                                        slot_id,
                                        Vec2::new(tile_w, tile_h),
                                        self.focused_slot == slot_id,
                                        accent,
                                        qr,
                                        &formatted_pin,
                                        "READY",
                                        false,
                                    )
                                    .clicked()
                                    {
                                        clicked_pos = Some(pos);
                                    }
                                }
                            });
                        }
                    }
                    SplitLayout::FocusStrip => {
                        let inner_w = (stage_size.x - 20.0).max(200.0);
                        let inner_h = (stage_size.y - 20.0).max(200.0);
                        let main_h = (inner_h - gap) * 0.68;
                        let strip_h = (inner_h - gap) * 0.32;
                        let strip_w = ((inner_w - gap * 2.0) / 3.0).max(80.0);
                        ui.spacing_mut().item_spacing.y = gap;

                        let main_slot = self.slot_order[0];
                        if receive_tile(
                            ui,
                            main_slot,
                            Vec2::new(inner_w, main_h),
                            true,
                            accent,
                            qr,
                            &formatted_pin,
                            "FOCUS · READY TO RECEIVE",
                            true,
                        )
                        .clicked()
                        {
                            clicked_pos = Some(0);
                        }
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for pos in 1..4 {
                                let slot_id = self.slot_order[pos];
                                if receive_tile(
                                    ui,
                                    slot_id,
                                    Vec2::new(strip_w, strip_h),
                                    self.focused_slot == slot_id,
                                    accent,
                                    qr,
                                    &formatted_pin,
                                    "SWAP",
                                    false,
                                )
                                .clicked()
                                {
                                    clicked_pos = Some(pos);
                                }
                            }
                        });
                    }
                }
            });

        if let Some(pos) = clicked_pos {
            let slot_id = self.slot_order[pos];
            if self.split_layout == SplitLayout::FocusStrip && pos > 0 {
                self.slot_order.swap(0, pos);
                self.focused_slot = self.slot_order[0];
            } else {
                self.focused_slot = slot_id;
            }
        }
    }

    fn share_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.add_space(18.0);
        ui.heading("Share to a receiver");
        ui.label("Find a RustBeam Cast display on your local network.");
        ui.add_space(14.0);
        let scan_label = if self.scanning {
            "Scanning your network…"
        } else {
            "Scan LAN (mDNS)"
        };
        if ui
            .add_enabled(!self.scanning, egui::Button::new(scan_label))
            .clicked()
        {
            self.begin_scan(ctx);
        }
        ui.add_space(8.0);
        if let Some(error) = &self.scan_error {
            ui.colored_label(Color32::LIGHT_RED, format!("Discovery failed: {error}"));
        }
        if self.receivers.is_empty() {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_width(500.0);
                ui.label(if self.scanning {
                    "Looking for nearby receivers…"
                } else {
                    "No receivers found yet. Make sure a RustBeam Cast receiver is on the same network."
                });
            });
        } else {
            for receiver in &self.receivers {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("▣");
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(&receiver.info.name).strong());
                            ui.label(format!(
                                "{} · {}:{}",
                                receiver.info.id, receiver.address, receiver.info.port
                            ));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(format!(
                                "{} × {}",
                                receiver.info.capabilities.max_width,
                                receiver.info.capabilities.max_height
                            ));
                        });
                    });
                });
                ui.add_space(6.0);
            }
        }
        ui.add_space(14.0);
        self.manual_pairing_controls(ui);
        ui.add_space(14.0);
        self.stream_mode_selector(ui);
        ui.add_space(14.0);
        ui.checkbox(&mut self.extend_display, "Extend as 2nd Display");
        ui.label("When enabled, your desktop can use the receiver as an extended workspace.");
        ui.add_space(14.0);
        self.capture_controls(ui);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let label = if self.web_share.is_some() {
                "Stop Browser Link"
            } else {
                "Start Browser Link (No App Needed)"
            };
            if ui.button(label).clicked() {
                if self.web_share.is_some() {
                    self.web_share = None;
                    self.web_share_error = None;
                    if self.capturer.is_running() {
                        self.stop_capture();
                    }
                } else {
                    self.start_web_share();
                    if self.web_share.is_some() && !self.capturer.is_running() {
                        self.start_capture();
                    }
                }
            }
        });
        if let Some(web) = &self.web_share {
            ui.label(
                egui::RichText::new(format!("Open {} · PIN {}", web.server.url(), web.pin))
                    .monospace()
                    .small(),
            );
            if self.capturer.is_running() {
                ui.label(
                    egui::RichText::new(format!(
                        "Streaming captured frames to Browser Link ({} frames)",
                        self.captured_frames
                    ))
                    .small(),
                );
            }
        } else if let Some(err) = &self.web_share_error {
            ui.colored_label(Color32::LIGHT_RED, err);
        }
    }

    fn manual_pairing_controls(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(500.0);
            ui.label(egui::RichText::new("MANUAL PAIRING URI").small().strong());
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let text_edit = egui::TextEdit::singleline(&mut self.manual_uri_input)
                    .hint_text("vb://pair?v=1&h=...&p=4242&id=...&pin=123456&pk=...")
                    .desired_width(360.0);
                if ui.add(text_edit).changed() {
                    self.manual_uri_status = None;
                }
                if ui.button("Paste").clicked() {
                    if let Some(text) = read_clipboard_text() {
                        self.manual_uri_input = text;
                        self.manual_uri_status = None;
                    } else {
                        self.manual_uri_status = Some(Err(
                            "Clipboard unavailable — paste directly with Ctrl+V / Cmd+V."
                                .to_owned(),
                        ));
                    }
                }
                if ui.button("Pair").clicked() {
                    let trimmed = self.manual_uri_input.trim();
                    self.manual_uri_status = Some(match PairingUri::parse(trimmed) {
                        Ok(parsed) => Ok(format!(
                            "Parsed {} ({}:{}) · PIN {}",
                            parsed.receiver_id,
                            parsed.host,
                            parsed.port,
                            format_pin(parsed.pin.as_str())
                        )),
                        Err(error) => Err(format!("Invalid pairing URI: {error}")),
                    });
                }
            });
            if let Some(status) = &self.manual_uri_status {
                ui.add_space(4.0);
                match status {
                    Ok(message) => {
                        ui.colored_label(Color32::from_rgb(0, 184, 148), message);
                    }
                    Err(error) => {
                        ui.colored_label(Color32::LIGHT_RED, error);
                    }
                }
            }
        });
    }

    fn stream_mode_selector(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(500.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("STREAM MODE").small().strong());
                ui.add_space(8.0);
                for profile in StreamProfile::ALL {
                    if ui
                        .selectable_label(self.stream_profile == profile, profile.label())
                        .clicked()
                        && self.stream_profile != profile
                    {
                        self.stream_profile = profile;
                        self.apply_stream_profile();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(self.stream_profile.summary())
                            .small()
                            .monospace()
                            .color(ui.visuals().weak_text_color()),
                    );
                });
            });
        });
    }

    fn capture_controls(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_min_width(500.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("SCREEN CAPTURE").small().strong());
                ui.add_space(8.0);
                ui.label(self.capturer.backend_name());
                let support_badge = if self.capturer.is_supported() {
                    "Wayland ready"
                } else {
                    "Stub mode"
                };
                ui.label(
                    egui::RichText::new(format!("({support_badge})"))
                        .small()
                        .color(ui.visuals().weak_text_color()),
                );
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let capturing = self.capturer.is_running();
                let button_label = if capturing {
                    "Stop Screen Capture"
                } else {
                    "Start Screen Capture"
                };
                if ui.button(button_label).clicked() {
                    if capturing {
                        self.stop_capture();
                    } else {
                        self.start_capture();
                    }
                }
                ui.add_enabled(
                    !capturing,
                    egui::Checkbox::new(&mut self.capture_config.include_cursor, "Include cursor"),
                );
                let status_text = if capturing {
                    format!("Capturing · {} frames", self.captured_frames)
                } else {
                    "Idle".to_owned()
                };
                ui.label(egui::RichText::new(status_text).small());
            });
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!(
                    "Target: {} ({}×{}@{} fps) · Portal/PipeWire: {} · VA-API: {}",
                    self.stream_profile.summary(),
                    self.capture_config.width,
                    self.capture_config.height,
                    self.capture_config.fps,
                    self.capture_probe.summary(),
                    self.hwcodec_caps.summary()
                ))
                .small()
                .color(ui.visuals().weak_text_color()),
            );
            if let Some(error) = &self.capture_error {
                ui.colored_label(Color32::LIGHT_RED, error);
            }
        });
    }

    fn start_capture(&mut self) {
        self.apply_stream_profile();
        self.capture_config.extend_display = self.extend_display;
        match self.capturer.start(self.capture_config.clone()) {
            Ok(()) => {
                self.captured_frames = 0;
                self.capture_error = None;
            }
            Err(error) => {
                self.capture_error = Some(error.to_string());
            }
        }
    }

    fn stop_capture(&mut self) {
        if let Err(error) = self.capturer.stop() {
            self.capture_error = Some(error.to_string());
        } else {
            self.capture_error = None;
        }
    }

    fn poll_capture(&mut self, ctx: &egui::Context) {
        if !self.capturer.is_running() {
            return;
        }
        match self.capturer.next_frame() {
            Ok(Some(frame)) => {
                self.captured_frames = self.captured_frames.saturating_add(1);
                if let Some(web) = &self.web_share {
                    web.server
                        .push_video_frame(&frame.data, frame.timestamp_us, frame.keyframe);
                }
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            Ok(None) => {
                ctx.request_repaint_after(Duration::from_millis(33));
            }
            Err(error) => {
                self.capture_error = Some(error.to_string());
                let _ = self.capturer.stop();
            }
        }
    }

    fn start_web_share(&mut self) {
        let pin = rustbeam::PinCode::generate().as_str().to_owned();
        let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            self.web_share_error = Some("Could not start async runtime.".to_owned());
            return;
        };
        match runtime.block_on(WebShareServer::start("0.0.0.0", 8080, pin.clone())) {
            Ok(server) => {
                self.web_share = Some(WebShareState {
                    _runtime: runtime,
                    server,
                    pin,
                });
                self.web_share_error = None;
            }
            Err(error) => {
                self.web_share_error = Some(format!("Browser Link failed: {error}"));
            }
        }
    }
}

impl eframe::App for VectorBeamApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_discovery(ctx);
        self.poll_capture(ctx);
        self.apply_theme(ctx);

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            egui::Frame::default()
                .inner_margin(egui::Margin::symmetric(20, 12))
                .show(ui, |ui| {
                    self.header(ui);
                });
        });

        egui::TopBottomPanel::bottom("footer_bar").show(ctx, |ui| {
            egui::Frame::default()
                .inner_margin(egui::Margin::symmetric(20, 6))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new("RustBeam Cast · Open Source")
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Licenses")
                                            .small()
                                            .color(ui.visuals().weak_text_color()),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text("View open source licenses")
                                .clicked()
                            {
                                self.show_licenses = true;
                            }
                        });
                    });
                });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Frame::default()
                    .inner_margin(egui::Margin::symmetric(24, 18))
                    .show(ui, |ui| {
                        self.security_selector(ui);
                        self.audio_selector(ui);
                        ui.add_space(12.0);
                        ui.separator();
                        match self.view {
                            View::Receive => self.receive_view(ui),
                            View::Share => self.share_view(ui, ctx),
                        }
                    });
            });
        });

        if self.show_licenses {
            let mut open = self.show_licenses;
            egui::Window::new("Open Source Licenses")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(480.0)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.label("RustBeam Cast builds on the following open-source projects:");
                    ui.add_space(10.0);
                    egui::ScrollArea::vertical()
                        .max_height(280.0)
                        .show(ui, |ui| {
                            for (name, license, note) in [
                                (
                                    "RustBeam (core protocol)",
                                    "MPL-2.0",
                                    "Wireless display protocol, pairing & crypto",
                                ),
                                (
                                    "RustBeam Cast (desktop client)",
                                    "MIT",
                                    "Desktop UI, Wayland capture & receiver",
                                ),
                                ("eframe / egui", "MIT OR Apache-2.0", "Immediate-mode GUI"),
                                ("qrcode", "MIT OR Apache-2.0", "QR code matrix generation"),
                                ("serde", "MIT OR Apache-2.0", "Serialization framework"),
                                ("tokio", "MIT", "Async runtime"),
                                ("toml", "MIT OR Apache-2.0", "Theme configuration format"),
                                (
                                    "ashpd",
                                    "MIT",
                                    "XDG Desktop Portal / PipeWire integration (Linux)",
                                ),
                            ] {
                                egui::Frame::group(ui.style()).show(ui, |ui| {
                                    ui.set_min_width(420.0);
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(name).strong());
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(license)
                                                        .small()
                                                        .monospace()
                                                        .color(ui.visuals().weak_text_color()),
                                                );
                                            },
                                        );
                                    });
                                    ui.label(
                                        egui::RichText::new(note)
                                            .small()
                                            .color(ui.visuals().weak_text_color()),
                                    );
                                });
                                ui.add_space(4.0);
                            }
                        });
                });
            self.show_licenses = open;
        }
    }
}

fn format_pin(pin: &str) -> String {
    if pin.len() == 6 && pin.chars().all(|c| c.is_ascii_digit()) {
        format!("{} {}", &pin[..3], &pin[3..])
    } else {
        pin.to_owned()
    }
}

#[allow(clippy::too_many_arguments)]
fn receive_tile(
    ui: &mut egui::Ui,
    slot_id: usize,
    size: Vec2,
    is_focused: bool,
    accent: Color32,
    qr: Option<&QrMatrix>,
    formatted_pin: &str,
    status_label: &str,
    show_title: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let painter = ui.painter_at(rect);
    let radius = CornerRadius::same(8);
    let bg = if ui.visuals().dark_mode {
        Color32::from_rgb(16, 19, 27)
    } else {
        ui.visuals().faint_bg_color
    };
    let border_color = if is_focused {
        accent
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_stroke.color
    } else {
        ui.visuals().widgets.noninteractive.bg_stroke.color
    };
    let border_width = if is_focused { 2.0_f32 } else { 1.0_f32 };

    painter.rect_filled(rect, radius, bg);
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(border_width, border_color),
        egui::StrokeKind::Inside,
    );

    let badge_text = if is_focused {
        format!("SLOT {} · FOCUS", slot_id + 1)
    } else {
        format!("SLOT {}", slot_id + 1)
    };
    let badge_bg = if is_focused {
        accent
    } else {
        Color32::from_black_alpha(120)
    };
    let badge_rect = egui::Rect::from_min_size(
        rect.min + Vec2::new(10.0, 10.0),
        Vec2::new(if is_focused { 108.0 } else { 58.0 }, 20.0),
    );
    painter.rect_filled(badge_rect, CornerRadius::same(4), badge_bg);
    painter.text(
        badge_rect.center(),
        egui::Align2::CENTER_CENTER,
        badge_text,
        egui::FontId::proportional(11.0),
        Color32::WHITE,
    );

    let content_rect = rect.shrink2(Vec2::new(12.0, 34.0));
    let mut child_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(content_rect)
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    let qr_side = (content_rect.height() - if show_title { 66.0 } else { 42.0 })
        .min(content_rect.width() - 16.0)
        .clamp(48.0, 168.0);
    if let Some(matrix) = qr {
        if qr_side >= 52.0 {
            qr_canvas(&mut child_ui, matrix, qr_side);
            child_ui.add_space(6.0);
        }
    }
    child_ui.label(
        egui::RichText::new(formatted_pin)
            .monospace()
            .strong()
            .size(if show_title { 16.0 } else { 13.0 }),
    );
    if show_title {
        child_ui.label(
            egui::RichText::new("Ready to receive")
                .small()
                .color(ui.visuals().text_color()),
        );
    }
    child_ui.label(
        egui::RichText::new(status_label)
            .small()
            .color(ui.visuals().weak_text_color()),
    );

    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn qr_canvas(ui: &mut egui::Ui, qr: &QrMatrix, side: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(6), Color32::WHITE);

    let quiet_zone = 4.0;
    let module_size = side / (qr.size as f32 + quiet_zone * 2.0);
    let start = rect.min + Vec2::splat(module_size * quiet_zone);
    for y in 0..qr.size {
        for x in 0..qr.size {
            if qr.modules[y * qr.size + x] {
                let top_left = start + Vec2::new(x as f32 * module_size, y as f32 * module_size);
                let module_rect = egui::Rect::from_min_size(top_left, Vec2::splat(module_size));
                painter.rect_filled(module_rect, CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}

fn read_clipboard_text() -> Option<String> {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbpaste", &[])]
    } else {
        &[
            ("wl-paste", &["--no-newline"]),
            ("xclip", &["-o", "-selection", "clipboard"]),
            ("xsel", &["-ob"]),
        ]
    };
    for (cmd, args) in candidates {
        if let Ok(output) = std::process::Command::new(cmd).args(*args).output() {
            if output.status.success() {
                if let Ok(text) = String::from_utf8(output.stdout) {
                    let trimmed = text.trim().to_owned();
                    if !trimmed.is_empty() {
                        return Some(trimmed);
                    }
                }
            }
        }
    }
    None
}

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RustBeam Cast")
        .with_inner_size([1040.0, 760.0])
        .with_min_inner_size([720.0, 560.0]);
    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON_PNG) {
        viewport = viewport.with_icon(std::sync::Arc::new(icon));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "RustBeam Cast",
        options,
        Box::new(|creation_context| Ok(Box::new(VectorBeamApp::new(creation_context)))),
    )
}

#[cfg(test)]
mod tests {
    use super::StreamProfile;

    #[test]
    fn stream_profile_presets_and_labels() {
        assert_eq!(StreamProfile::default(), StreamProfile::Auto);

        assert_eq!(StreamProfile::Speed.label(), "Speed");
        assert_eq!(StreamProfile::Speed.preset(), (1920, 60, 12));
        assert_eq!(StreamProfile::Speed.summary(), "1080p60 · 12 Mbps");

        assert_eq!(StreamProfile::Auto.label(), "Auto");
        assert_eq!(StreamProfile::Auto.preset(), (3840, 60, 25));
        assert_eq!(StreamProfile::Auto.summary(), "4K60 · 25 Mbps");

        assert_eq!(StreamProfile::Quality.label(), "Quality");
        assert_eq!(StreamProfile::Quality.preset(), (3840, 60, 40));
        assert_eq!(StreamProfile::Quality.summary(), "4K60 · 40 Mbps");

        assert_eq!(StreamProfile::HighRefresh.label(), "120 fps");
        assert_eq!(StreamProfile::HighRefresh.preset(), (1920, 120, 24));
        assert_eq!(StreamProfile::HighRefresh.summary(), "1080p120 · 24 Mbps");
    }
}
