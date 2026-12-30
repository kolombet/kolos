// macOS-style on-screen display for brightness/volume: a translucent rounded pill at the top
// centre of the focused output with an icon, a level bar and the percentage. Drawn without any GUI
// toolkit, like keys/ (kolos-keys), and shares its text rendering with askpass/.
//
//   kolos-osd <brightness|volume|power> <percent>
//   kolos-osd notifications    (the desktop notification service, see notify.rs)
//
// `power` shows the Pocknix power profile: 33 = Powersave, 66 = Balanced, 100 = Performance, with
// the profile's name in place of the percentage (see ~/.config/hypr/perf-profile.sh).
//
// The first call stays running as a daemon listening on $XDG_RUNTIME_DIR/kolos-osd.sock; later
// calls just send it the new value and exit, so a held key/D-pad updates the same pill instead of
// stacking new ones. Called from ~/.config/hypr/toast.sh (via brightness.sh / volume.sh).

#[path = "../../askpass/src/font.rs"]
mod font;
mod notify;

use std::os::fd::AsRawFd;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface},
    Connection, QueueHandle,
};

use font::Font;

// Logical sizes; multiplied by the output scale when drawing.
const WIDTH: u32 = 300;
const HEIGHT: u32 = 56;
const MARGIN_TOP: i32 = 40;
const PAD_X: f32 = 22.0;
const GAP: f32 = 14.0;
const BAR_HEIGHT: f32 = 6.0;
const ICON_SIZE: f32 = 22.0;
const TEXT_SIZE: f32 = 15.0;
// JetBrains Mono's ascent-to-descent height relative to its em size (1020 + 300 over 1000),
// used to centre text vertically since font.rs positions by top-left.
const LINE_RATIO: f32 = 1.32;

const SHOW_FOR: Duration = Duration::from_millis(1500);
const FADE: Duration = Duration::from_millis(250);
const FRAME: Duration = Duration::from_millis(16);

const COLOR_BG: (u8, u8, u8) = (28, 28, 30);
const BG_ALPHA: f32 = 0.82;
const COLOR_BORDER: (u8, u8, u8) = (255, 255, 255);
const BORDER_ALPHA: f32 = 0.08;
const COLOR_FG: (u8, u8, u8) = (255, 255, 255);
const TRACK_ALPHA: f32 = 0.20;
const COLOR_PCT: (u8, u8, u8) = (220, 220, 220);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Brightness,
    Volume,
    Power,
}

#[derive(Clone, Copy)]
struct Value {
    kind: Kind,
    pct: u32,
}

impl Value {
    fn parse(msg: &str) -> Option<Self> {
        let mut it = msg.split_whitespace();
        let kind = match it.next()? {
            "brightness" => Kind::Brightness,
            "volume" => Kind::Volume,
            "power" => Kind::Power,
            _ => return None,
        };
        let pct = it.next()?.parse::<u32>().ok()?.min(100);
        Some(Self { kind, pct })
    }

    /// Nerd Font (Material Design) glyph for the kind and level.
    fn icon(self) -> &'static str {
        match (self.kind, self.pct) {
            (Kind::Brightness, 0..=33) => "\u{f00de}",  // 󰃞
            (Kind::Brightness, 34..=66) => "\u{f00df}", // 󰃟
            (Kind::Brightness, _) => "\u{f00e0}",       // 󰃠
            (Kind::Volume, 0) => "\u{f075f}",           // 󰝟
            (Kind::Volume, 1..=33) => "\u{f057f}",      // 󰕿
            (Kind::Volume, 34..=66) => "\u{f0580}",     // 󰖀
            (Kind::Volume, _) => "\u{f057e}",           // 󰕾
            (Kind::Power, 0..=33) => "\u{f0f86}",       // 󰾆 speedometer-slow
            (Kind::Power, 34..=66) => "\u{f0f85}",      // 󰾅 speedometer-medium
            (Kind::Power, _) => "\u{f04c5}",            // 󰓅 speedometer
        }
    }

    /// Right-hand label: the percentage, or the profile name for `power`.
    fn label(self) -> String {
        match (self.kind, self.pct) {
            (Kind::Power, 0..=33) => "Powersave".into(),
            (Kind::Power, 34..=66) => "Balanced".into(),
            (Kind::Power, _) => "Performance".into(),
            _ => format!("{}%", self.pct),
        }
    }

    /// Widest label of the kind, so the bar never jumps between values.
    fn label_room(self) -> &'static str {
        if self.kind == Kind::Power { "Performance" } else { "100%" }
    }
}

fn socket_path() -> PathBuf {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(dir).join("kolos-osd.sock")
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let msg = args.join(" ");
    if msg == "notifications" {
        return notify::run();
    }
    let Some(first) = Value::parse(&msg) else {
        eprintln!("usage: kolos-osd <brightness|volume|power> <percent> | notifications");
        std::process::exit(2);
    };

    // Hand the value to a running daemon if there is one.
    let path = socket_path();
    if let Ok(client) = UnixDatagram::unbound() {
        if client.send_to(msg.as_bytes(), &path).is_ok() {
            return;
        }
    }

    // Otherwise become the daemon.
    let _ = std::fs::remove_file(&path);
    let sock = UnixDatagram::bind(&path).expect("cannot bind kolos-osd socket");
    sock.set_nonblocking(true).unwrap();

    let conn = Connection::connect_to_env().expect("no wayland connection");
    let (globals, mut event_queue) = registry_queue_init(&conn).unwrap();
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh).expect("wl_compositor missing");
    let layer_shell = LayerShell::bind(&globals, &qh).expect("wlr-layer-shell missing");
    let shm = Shm::bind(&globals, &qh).expect("wl_shm missing");
    let pool = SlotPool::new((WIDTH * HEIGHT * 4) as usize, &shm).expect("failed to create shm pool");

    let mut state = Osd {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        layer_shell,
        shm,
        pool,
        layer: None,
        configured: false,
        scale: 1,
        icon_font: Font::load(ICON_SIZE),
        text_font: Font::load_style(TEXT_SIZE, Some("Bold")),
        value: first,
        hide_at: Instant::now(),
        opacity: 1.0,
    };
    // Learn the outputs (and their scale) before the first draw, so it isn't blurry.
    let _ = event_queue.roundtrip(&mut state);
    state.show(first, &qh);

    loop {
        if event_queue.dispatch_pending(&mut state).is_err() || event_queue.flush().is_err() {
            break;
        }
        let Some(guard) = event_queue.prepare_read() else { continue };
        let mut fds = [
            libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: sock.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let timeout = state.timeout_ms();
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if n > 0 && fds[0].revents != 0 {
            if guard.read().is_err() {
                // Real errors (compositor gone) surface from dispatch_pending above.
            }
        } else {
            drop(guard);
        }
        if event_queue.dispatch_pending(&mut state).is_err() {
            break;
        }

        let mut buf = [0u8; 64];
        let mut latest = None;
        while let Ok(len) = sock.recv(&mut buf) {
            if let Some(v) = std::str::from_utf8(&buf[..len]).ok().and_then(Value::parse) {
                latest = Some(v);
            }
        }
        if let Some(v) = latest {
            state.show(v, &qh);
        }
        state.tick();
    }
    let _ = std::fs::remove_file(&path);
}

struct Osd {
    registry_state: RegistryState,
    output_state: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    layer: Option<LayerSurface>,
    configured: bool,
    scale: u32,
    icon_font: Font,
    text_font: Font,
    value: Value,
    hide_at: Instant,
    opacity: f32,
}

impl Osd {
    fn show(&mut self, value: Value, qh: &QueueHandle<Self>) {
        self.value = value;
        self.hide_at = Instant::now() + SHOW_FOR;
        self.opacity = 1.0;
        if self.layer.is_some() {
            self.draw();
            return;
        }
        // Best guess until the surface enters an output and reports its real scale.
        self.scale = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o).map(|i| i.scale_factor))
            .max()
            .unwrap_or(1)
            .max(1) as u32;

        let surface = self.compositor.create_surface(qh);
        // No output given: the compositor puts it on the focused one.
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("kolos-osd"),
            None,
        );
        layer.set_anchor(Anchor::TOP);
        layer.set_margin(MARGIN_TOP, 0, 0, 0);
        layer.set_size(WIDTH, HEIGHT);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Empty input region: clicks fall through to whatever is underneath.
        if let Ok(region) = Region::new(&self.compositor) {
            layer.wl_surface().set_input_region(Some(region.wl_region()));
        }
        layer.commit();
        self.layer = Some(layer);
        self.configured = false;
    }

    fn hide(&mut self) {
        self.layer = None; // dropping destroys the layer surface
        self.configured = false;
    }

    /// How long poll() may sleep before the next fade frame or hide.
    fn timeout_ms(&self) -> i32 {
        if self.layer.is_none() {
            return -1;
        }
        let now = Instant::now();
        let fade_start = self.hide_at - FADE;
        if now >= fade_start {
            FRAME.as_millis() as i32
        } else {
            (fade_start - now).as_millis() as i32 + 1
        }
    }

    fn tick(&mut self) {
        if self.layer.is_none() {
            return;
        }
        let now = Instant::now();
        if now >= self.hide_at {
            self.hide();
        } else if now >= self.hide_at - FADE {
            self.opacity = (self.hide_at - now).as_secs_f32() / FADE.as_secs_f32();
            self.draw();
        }
    }

    fn draw(&mut self) {
        let Some(layer) = &self.layer else { return };
        if !self.configured {
            return;
        }
        let s = self.scale as f32;
        let (width, height) = (WIDTH * self.scale, HEIGHT * self.scale);
        let (w, h) = (width as f32, height as f32);
        let Ok((buffer, canvas)) = self.pool.create_buffer(
            width as i32,
            height as i32,
            width as i32 * 4,
            wl_shm::Format::Argb8888,
        ) else {
            return;
        };
        let pixels: &mut [u32] = bytemuck::cast_slice_mut(canvas);
        pixels.fill(0);

        // Pill with a faint 1px border.
        fill_rrect(pixels, width, 0.0, 0.0, w, h, h / 2.0, COLOR_BORDER, BORDER_ALPHA);
        fill_rrect(pixels, width, s, s, w - 2.0 * s, h - 2.0 * s, h / 2.0 - s, COLOR_BG, BG_ALPHA);
        // The border pass leaves BORDER_ALPHA underneath the fill; make the inside exactly BG.
        // (Cheap enough to just accept: 0.08 white under 0.82 dark is barely visible.)

        // Icon on the left.
        self.icon_font.set_size(ICON_SIZE * s);
        let icon = self.value.icon();
        let icon_w = self.icon_font.measure(icon) as f32;
        let icon_y = ((h - ICON_SIZE * s * LINE_RATIO) / 2.0).max(0.0);
        let x = PAD_X * s;
        self.icon_font.render(
            icon,
            COLOR_FG,
            font::Canvas { pixels: &mut *pixels, width, height },
            x as u32,
            icon_y as u32,
        );

        // Percentage (or profile name) on the right, right-aligned in room for the widest one so the bar never jumps.
        self.text_font.set_size(TEXT_SIZE * s);
        let pct = self.value.label();
        let pct_room = self.text_font.measure(self.value.label_room()) as f32;
        let pct_w = self.text_font.measure(&pct) as f32;
        let text_y = ((h - TEXT_SIZE * s * LINE_RATIO) / 2.0).max(0.0);
        self.text_font.render(
            &pct,
            COLOR_PCT,
            font::Canvas { pixels: &mut *pixels, width, height },
            (w - PAD_X * s - pct_w) as u32,
            text_y as u32,
        );

        // Level bar in between.
        let bar_x0 = x + icon_w + GAP * s;
        let bar_x1 = w - PAD_X * s - pct_room - GAP * s;
        let bar_h = BAR_HEIGHT * s;
        let bar_y = (h - bar_h) / 2.0;
        let bar_w = (bar_x1 - bar_x0).max(0.0);
        fill_rrect(pixels, width, bar_x0, bar_y, bar_w, bar_h, bar_h / 2.0, COLOR_FG, TRACK_ALPHA);
        let filled = bar_w * self.value.pct as f32 / 100.0;
        if filled > 0.0 {
            fill_rrect(pixels, width, bar_x0, bar_y, filled.max(bar_h), bar_h, bar_h / 2.0, COLOR_FG, 1.0);
        }

        if self.opacity < 1.0 {
            let o = (self.opacity.clamp(0.0, 1.0) * 256.0) as u32;
            for p in pixels.iter_mut() {
                let ch = |shift: u32| (((*p >> shift) & 0xff) * o / 256) << shift;
                *p = ch(24) | ch(16) | ch(8) | ch(0);
            }
        }

        let surface = layer.wl_surface();
        surface.set_buffer_scale(self.scale as i32);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        if buffer.attach_to(surface).is_ok() {
            layer.commit();
        }
    }
}

/// Antialiased rounded rectangle, composited "over" the premultiplied Argb8888 `pixels`.
#[allow(clippy::too_many_arguments)]
fn fill_rrect(
    pixels: &mut [u32],
    stride: u32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    let rows = pixels.len() as u32 / stride;
    let (x0, y0) = (x.floor().max(0.0) as u32, y.floor().max(0.0) as u32);
    let x1 = ((x + w).ceil() as u32).min(stride);
    let y1 = ((y + h).ceil() as u32).min(rows);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0);
    for py in y0..y1 {
        for px in x0..x1 {
            // Signed distance from the pixel centre to the rounded rect's edge.
            let qx = ((px as f32 + 0.5) - cx).abs() - (w / 2.0 - r);
            let qy = ((py as f32 + 0.5) - cy).abs() - (h / 2.0 - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov <= 0.0 {
                continue;
            }
            let a = alpha * cov;
            let idx = (py * stride + px) as usize;
            pixels[idx] = over(pixels[idx], color, a);
        }
    }
}

/// Premultiplied "over": `color` at opacity `a` on top of `dst`.
fn over(dst: u32, color: (u8, u8, u8), a: f32) -> u32 {
    let inv = 1.0 - a;
    let ch = |src: f32, shift: u32| {
        let d = ((dst >> shift) & 0xff) as f32;
        ((src * a + d * inv).round().clamp(0.0, 255.0) as u32) << shift
    };
    ch(255.0, 24) | ch(color.0 as f32, 16) | ch(color.1 as f32, 8) | ch(color.2 as f32, 0)
}

impl CompositorHandler for Osd {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let scale = factor.max(1) as u32;
        if scale != self.scale {
            self.scale = scale;
            self.draw();
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Osd {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for Osd {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.hide();
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.configured = true;
        self.draw();
    }
}

impl ShmHandler for Osd {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(Osd);
delegate_dispatch2!(Osd);

impl ProvidesRegistryState for Osd {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState];
}
