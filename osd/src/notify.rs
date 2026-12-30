// `kolos-osd notifications`: the org.freedesktop.Notifications service, shown like the volume pill: a
// translucent card at the top centre of the focused output that fades out after a moment. A new
// notification replaces the one on screen. It is a layer-shell surface, not a window, so Hyprland's
// window rules never resize it (without a notification service Brave falls back to drawing its own
// popup windows, which float-by-default stretches over the whole screen).
//
// Left click: invoke the notification's default action and focus the sending app.
// Right or middle click: dismiss.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_dispatch2, delegate_registry,
    output::{OutputHandler, OutputState},
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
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
    protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};
use zbus::zvariant::Value;

use crate::font::{self, Font};
use crate::{
    fill_rrect, BG_ALPHA, BORDER_ALPHA, COLOR_BG, COLOR_BORDER, COLOR_FG, COLOR_PCT, FADE, FRAME,
    MARGIN_TOP,
};

const BUS_NAME: &str = "org.freedesktop.Notifications";
const BUS_PATH: &str = "/org/freedesktop/Notifications";

// Logical sizes; multiplied by the output scale when drawing.
const WIDTH: u32 = 380;
const PAD_X: u32 = 22;
const PAD_Y: u32 = 12;
const RADIUS: f32 = 28.0;
const SUMMARY_SIZE: f32 = 15.0;
const BODY_SIZE: f32 = 14.0;
const SUMMARY_LINE: u32 = 21;
const BODY_LINE: u32 = 19;
const BODY_LINES: usize = 3;

/// Every notification goes away by itself, whatever timeout or urgency the sender asked for.
const SHOW_FOR: Duration = Duration::from_secs(3);

// NotificationClosed reasons from the specification.
const EXPIRED: u32 = 1;
const DISMISSED: u32 = 2;
const CLOSED_BY_CALL: u32 = 3;

struct Note {
    id: u32,
    /// The `desktop-entry` hint: the window class to focus on click.
    entry: String,
    summary: String,
    body: String,
    has_default: bool,
    hide_at: Instant,
}

enum Event {
    Show(Note),
    Close(u32),
}

struct Server {
    tx: Sender<Event>,
    wake: UnixStream,
    next_id: u32,
}

impl Server {
    fn send(&mut self, event: Event) {
        if self.tx.send(event).is_ok() {
            let _ = self.wake.write_all(&[0]);
        }
    }
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Server {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &mut self,
        _app_name: &str,
        replaces_id: u32,
        _app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, Value<'_>>,
        _expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            self.next_id = self.next_id.wrapping_add(1).max(1);
            self.next_id
        };
        let entry = match hints.get("desktop-entry") {
            Some(Value::Str(s)) => s.to_string(),
            _ => String::new(),
        };
        self.send(Event::Show(Note {
            id,
            entry,
            summary: summary.to_string(),
            body: body.to_string(),
            // Actions come as (key, label) pairs.
            has_default: actions.iter().step_by(2).any(|a| *a == "default"),
            hide_at: Instant::now() + SHOW_FOR,
        }));
        id
    }

    fn close_notification(&mut self, id: u32) {
        self.send(Event::Close(id));
    }

    /// Chromium-based browsers only use a server that has both "actions" and "body".
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["actions", "body"]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("kolos-osd", "kolos", env!("CARGO_PKG_VERSION"), "1.2")
    }
}

pub fn run() {
    let (tx, rx) = channel();
    let (mut wake_rx, wake_tx) = UnixStream::pair().expect("cannot create wake pipe");
    wake_rx.set_nonblocking(true).unwrap();

    let bus = zbus::blocking::connection::Builder::session()
        .and_then(|b| b.serve_at(BUS_PATH, Server { tx, wake: wake_tx, next_id: 0 }))
        .and_then(|b| b.name(BUS_NAME))
        .and_then(|b| b.build());
    let bus = match bus {
        Ok(bus) => bus,
        Err(e) => {
            eprintln!("kolos-osd: cannot own {BUS_NAME} (another notification daemon?): {e}");
            std::process::exit(1);
        }
    };

    let conn = Connection::connect_to_env().expect("no wayland connection");
    let (globals, mut event_queue) = registry_queue_init(&conn).unwrap();
    let qh = event_queue.handle();

    let shm = Shm::bind(&globals, &qh).expect("wl_shm missing");
    let pool = SlotPool::new((WIDTH * 200 * 4) as usize, &shm).expect("failed to create shm pool");

    let mut state = Stack {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh).expect("wl_compositor missing"),
        layer_shell: LayerShell::bind(&globals, &qh).expect("wlr-layer-shell missing"),
        shm,
        pool,
        bus,
        pointer: None,
        layer: None,
        configured: false,
        height: 0,
        scale: 1,
        summary_font: Font::load_style(SUMMARY_SIZE, Some("Bold")),
        body_font: Font::load(BODY_SIZE),
        note: None,
        card: Card::default(),
        opacity: 1.0,
    };
    let _ = event_queue.roundtrip(&mut state);

    loop {
        if event_queue.dispatch_pending(&mut state).is_err() || event_queue.flush().is_err() {
            break;
        }
        let Some(guard) = event_queue.prepare_read() else { continue };
        let mut fds = [
            libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
            libc::pollfd { fd: wake_rx.as_raw_fd(), events: libc::POLLIN, revents: 0 },
        ];
        let timeout = state.timeout_ms();
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, timeout) };
        if n > 0 && fds[0].revents != 0 {
            // Real errors (compositor gone) surface from dispatch_pending below.
            let _ = guard.read();
        } else {
            drop(guard);
        }
        if event_queue.dispatch_pending(&mut state).is_err() {
            break;
        }

        let mut buf = [0u8; 64];
        while matches!(wake_rx.read(&mut buf), Ok(n) if n > 0) {}
        while let Ok(event) = rx.try_recv() {
            match event {
                Event::Show(note) => state.show(note, &qh),
                Event::Close(id) => state.close(id, CLOSED_BY_CALL),
            }
        }
        state.tick();
    }
}

/// Text of the notification on screen, already wrapped.
#[derive(Default)]
struct Card {
    summary: Vec<String>,
    body: Vec<String>,
}

/// Word wrap into at most `max` lines of `width` pixels, ending in an ellipsis if text is left over.
fn wrap(font: &Font, text: &str, width: u32, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.lines() {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if font.measure(&joined) <= width {
                line = joined;
                continue;
            }
            if !line.is_empty() {
                lines.push(std::mem::take(&mut line));
            }
            // A word wider than the card (a URL) is split by characters.
            for c in word.chars() {
                line.push(c);
                if font.measure(&line) > width {
                    line.pop();
                    lines.push(std::mem::take(&mut line));
                    line.push(c);
                }
            }
            if lines.len() > max {
                break;
            }
        }
        if !line.is_empty() {
            lines.push(line);
        }
        if lines.len() > max {
            break;
        }
    }
    if lines.len() > max {
        lines.truncate(max);
        if let Some(last) = lines.last_mut() {
            last.push('…');
            while font.measure(last) > width && last.chars().count() > 1 {
                last.pop(); // the ellipsis
                last.pop();
                last.push('…');
            }
        }
    }
    lines
}

/// Bring the sending app's window forward; the class comes from the `desktop-entry` hint.
fn focus_app(entry: &str) {
    let safe = !entry.is_empty() && entry.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    if safe {
        let dispatch = format!("hl.dsp.focus({{ window = \"class:{entry}\" }})");
        let _ = Command::new("hyprctl").args(["dispatch", &dispatch]).status();
    }
}

struct Stack {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    pool: SlotPool,
    bus: zbus::blocking::Connection,
    pointer: Option<wl_pointer::WlPointer>,
    layer: Option<LayerSurface>,
    configured: bool,
    height: u32,
    scale: u32,
    summary_font: Font,
    body_font: Font,
    note: Option<Note>,
    card: Card,
    opacity: f32,
}

impl Stack {
    fn emit<B>(&self, signal: &str, body: &B)
    where
        B: serde::Serialize + zbus::zvariant::DynamicType,
    {
        let _ = self.bus.emit_signal(None::<&str>, BUS_PATH, BUS_NAME, signal, body);
    }

    fn show(&mut self, note: Note, qh: &QueueHandle<Self>) {
        if let Some(old) = self.note.as_ref().map(|n| n.id).filter(|id| *id != note.id) {
            self.emit("NotificationClosed", &(old, EXPIRED));
        }
        // Wrap at 1x; draw() scales the font and the positions together.
        self.summary_font.set_size(SUMMARY_SIZE);
        self.body_font.set_size(BODY_SIZE);
        let width = WIDTH - 2 * PAD_X;
        let summary = wrap(&self.summary_font, &note.summary, width, 1);
        let body = wrap(&self.body_font, &note.body, width, BODY_LINES);
        let height = 2 * PAD_Y + summary.len() as u32 * SUMMARY_LINE + body.len() as u32 * BODY_LINE;
        self.card = Card { summary, body };
        self.note = Some(note);
        self.opacity = 1.0;

        if let Some(layer) = &self.layer {
            if height != self.height {
                self.height = height;
                layer.set_size(WIDTH, height);
                layer.commit(); // the configure that answers this draws
            } else {
                self.draw();
            }
            return;
        }

        self.scale = self
            .output_state
            .outputs()
            .filter_map(|o| self.output_state.info(&o).map(|i| i.scale_factor))
            .max()
            .unwrap_or(1)
            .max(1) as u32;
        self.height = height;
        self.open_surface(qh);
    }

    fn open_surface(&mut self, qh: &QueueHandle<Self>) {
        let surface = self.compositor.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("kolos-notifications"),
            None,
        );
        layer.set_anchor(Anchor::TOP);
        layer.set_margin(MARGIN_TOP, 0, 0, 0);
        layer.set_size(WIDTH, self.height);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.commit();
        self.layer = Some(layer);
        self.configured = false;
    }

    fn close(&mut self, id: u32, reason: u32) {
        if self.note.as_ref().is_some_and(|n| n.id == id) {
            self.note = None;
            self.layer = None; // dropping destroys the layer surface
            self.configured = false;
            self.emit("NotificationClosed", &(id, reason));
        }
    }

    /// How long poll() may sleep before the next fade frame or hide.
    fn timeout_ms(&self) -> i32 {
        let Some(note) = &self.note else { return -1 };
        let fade_start = note.hide_at - FADE;
        let now = Instant::now();
        if now >= fade_start {
            FRAME.as_millis() as i32
        } else {
            (fade_start - now).as_millis() as i32 + 1
        }
    }

    fn tick(&mut self) {
        let Some((id, hide_at)) = self.note.as_ref().map(|n| (n.id, n.hide_at)) else { return };
        let now = Instant::now();
        if now >= hide_at {
            self.close(id, EXPIRED);
        } else if now >= hide_at - FADE {
            self.opacity = (hide_at - now).as_secs_f32() / FADE.as_secs_f32();
            self.draw();
        }
    }

    fn draw(&mut self) {
        let Some(layer) = &self.layer else { return };
        if !self.configured {
            return;
        }
        let scale = self.scale;
        let s = scale as f32;
        let (width, height) = (WIDTH * scale, self.height * scale);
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
        self.summary_font.set_size(SUMMARY_SIZE * s);
        self.body_font.set_size(BODY_SIZE * s);

        // The volume pill's look; a single line comes out as a pill, more lines as a rounded card.
        let (w, h) = (width as f32, height as f32);
        let r = (RADIUS * s).min(h / 2.0);
        fill_rrect(pixels, width, 0.0, 0.0, w, h, r, COLOR_BORDER, BORDER_ALPHA);
        fill_rrect(pixels, width, s, s, w - 2.0 * s, h - 2.0 * s, r - s, COLOR_BG, BG_ALPHA);

        let mut top = PAD_Y;
        for (lines, text_font, line_height, color) in [
            (&self.card.summary, &self.summary_font, SUMMARY_LINE, COLOR_FG),
            (&self.card.body, &self.body_font, BODY_LINE, COLOR_PCT),
        ] {
            for line in lines {
                let x = width.saturating_sub(text_font.measure(line)) / 2;
                text_font.render(
                    line,
                    color,
                    font::Canvas { pixels: &mut *pixels, width, height },
                    x,
                    top * scale,
                );
                top += line_height;
            }
        }

        if self.opacity < 1.0 {
            let o = (self.opacity.clamp(0.0, 1.0) * 256.0) as u32;
            for p in pixels.iter_mut() {
                let ch = |shift: u32| (((*p >> shift) & 0xff) * o / 256) << shift;
                *p = ch(24) | ch(16) | ch(8) | ch(0);
            }
        }

        let surface = layer.wl_surface();
        surface.set_buffer_scale(scale as i32);
        surface.damage_buffer(0, 0, width as i32, height as i32);
        if buffer.attach_to(surface).is_ok() {
            layer.commit();
        }
    }
}

impl PointerHandler for Stack {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            let PointerEventKind::Release { button, .. } = event.kind else { continue };
            let Some(note) = &self.note else { continue };
            let id = note.id;
            const BTN_LEFT: u32 = 0x110;
            if button == BTN_LEFT {
                if note.has_default {
                    self.emit("ActionInvoked", &(id, "default"));
                }
                focus_app(&note.entry);
            }
            self.close(id, DISMISSED);
        }
    }
}

impl SeatHandler for Stack {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl CompositorHandler for Stack {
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

impl OutputHandler for Stack {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for Stack {
    fn closed(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &LayerSurface) {
        // The output went away: open a new surface on the focused one.
        self.layer = None;
        self.configured = false;
        if self.note.is_some() {
            self.open_surface(qh);
        }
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

impl ShmHandler for Stack {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(Stack);
delegate_dispatch2!(Stack);

impl ProvidesRegistryState for Stack {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}
