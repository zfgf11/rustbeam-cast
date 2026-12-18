mod capture;
mod hwcodec;
mod theme;

use std::net::IpAddr;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use capture::{CaptureConfig, PortalPipeWireProbe, WaylandCapturer};
use hwcodec::VaapiCapabilities;

use eframe::egui::{self, Color32, CornerRadius, Stroke, Vec2};
use rustbeam::{AudioOutputTarget, DeviceInfo, SecurityMode};
use rustbeam_net::web_share::WebShareServer;
use theme::{ClientTheme, PairingSession, QrMatrix};

const ACCENTS: [[u8; 3]; 4] = [[0, 122, 255], [108, 92, 231], [0, 184, 148], [232, 93, 117]];

type DiscoveryResult = Result<Vec<(DeviceInfo, IpAddr)>, String>;
type DiscoveryReceiver = Receiver<DiscoveryResult>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Share,
    Receive,
}

struct ReceiverEntry {
    info: DeviceInfo,
    address: IpAddr,
}

struct VectorBeamApp {
    theme: ClientTheme,
    view: View,
    security_mode: SecurityMode,
    audio_target: AudioOutputTarget,
    pairing: Option<PairingSession>,
    pairing_error: Option<String>,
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
            security_mode: SecurityMode::QuantumSafe,
            audio_target: AudioOutputTarget::ReceiverOnly,
            pairing: None,
            pairing_error: None,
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
        };
        app.create_pairing_session();
        app
    }

    fn create_pairing_session(&mut self) {
        match PairingSession::generate("127.0.0.1", 4242, "vectorbeam-client") {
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
            egui::Visuals::dark()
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
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.heading("Receive a screen");
                ui.label("Scan this code from your iPhone or computer to connect.");
                ui.add_space(14.0);
                if let Some(error) = &self.pairing_error {
                    ui.colored_label(
                        Color32::LIGHT_RED,
                        format!("Could not create pairing session: {error}"),
                    );
                } else if let Some(pairing) = &self.pairing {
                    qr_canvas(ui, &pairing.qr);
                    ui.add_space(12.0);
                    ui.label("PAIRING PIN");
                    ui.label(
                        egui::RichText::new(pairing.pin.as_str())
                            .size(30.0)
                            .strong(),
                    );
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&pairing.uri_string).monospace().small());
                }
                if ui.button("↻  Generate new code").clicked() {
                    self.create_pairing_session();
                }
            });
            ui.add_space(28.0);
            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_min_size(Vec2::new(330.0, 410.0));
                    ui.vertical_centered(|ui| {
                        ui.add_space(110.0);
                        ui.label(
                            egui::RichText::new("▣")
                                .size(46.0)
                                .color(ui.visuals().weak_text_color()),
                        );
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new("Receiver preview").strong().size(18.0));
                        ui.label("Your connected screen will appear here");
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new("READY TO CONNECT")
                                .small()
                                .color(ui.visuals().weak_text_color()),
                        );
                    });
                });
        });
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
                    "Portal/PipeWire: {} · VA-API: {}",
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

        egui::CentralPanel::default().show(ctx, |ui| {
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
    }
}

fn qr_canvas(ui: &mut egui::Ui, qr: &QrMatrix) {
    let side = 240.0;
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

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("RustBeam Cast")
            .with_inner_size([960.0, 720.0])
            .with_min_inner_size([720.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "RustBeam Cast",
        options,
        Box::new(|creation_context| Ok(Box::new(VectorBeamApp::new(creation_context)))),
    )
}
