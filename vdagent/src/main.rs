//! kolos-vdagent: shares the clipboard between a SPICE VM (UTM, virt-manager,
//! plain QEMU with `-spice`) and its host, without GTK or X11.
//!
//! It replaces spice-vdagent's clipboard and pointer parts (see `pointer.rs`
//! for why the pointer is not optional). It speaks the SPICE agent
//! protocol (`protocol.rs`) straight on the virtio port, with no
//! spice-vdagentd system daemon in between, and reads/sets the Wayland
//! clipboard through `ext-data-control-v1`, the protocol clipboard managers
//! use, so it needs no window or keyboard focus.
//!
//! Host copies: the client sends CLIPBOARD_GRAB with the types it has. We
//! publish a data source offering those types. Data is fetched only when a
//! guest app pastes (CLIPBOARD_REQUEST, then the CLIPBOARD reply), and kept
//! until the host clipboard changes again.
//!
//! Guest copies: the compositor sends a new selection. We announce its types
//! with CLIPBOARD_GRAB, and read the data from the offer only when the host
//! asks for it.

mod pointer;
mod protocol;

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use calloop::channel::{Channel, Event as ChannelEvent, Sender};
use calloop::generic::Generic;
use calloop::timer::{TimeoutAction, Timer};
use calloop::{EventLoop, Interest, LoopHandle, LoopSignal, Mode, PostAction, RegistrationToken};
use calloop_wayland_source::WaylandSource;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output::WlOutput, wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

use protocol::{Decoder, Message, ctype, msg};

const PORT_PATH: &str = "/dev/virtio-ports/com.redhat.spice.0";
/// How often to look again while no SPICE client is attached to the port.
const IDLE_RETRY: Duration = Duration::from_secs(1);
/// Offered on our own sources, so we can tell our selection from a guest app's.
const MARKER_MIME: &str = "application/x-kolos-vdagent";

const TEXT_MIMES: &[&str] = &[
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "STRING",
    "TEXT",
];

/// Wayland MIME types for one SPICE clipboard type, most preferred first.
fn mimes_for(ty: u32) -> &'static [&'static str] {
    match ty {
        ctype::UTF8_TEXT => TEXT_MIMES,
        ctype::IMAGE_PNG => &["image/png"],
        ctype::IMAGE_BMP => &["image/bmp"],
        ctype::IMAGE_TIFF => &["image/tiff"],
        ctype::IMAGE_JPG => &["image/jpeg"],
        _ => &[],
    }
}

fn type_for(mime: &str) -> Option<u32> {
    [
        ctype::UTF8_TEXT,
        ctype::IMAGE_PNG,
        ctype::IMAGE_BMP,
        ctype::IMAGE_TIFF,
        ctype::IMAGE_JPG,
    ]
    .into_iter()
    .find(|&ty| mimes_for(ty).contains(&mime))
}

/// The host's clipboard, as published to guest apps.
#[derive(Default)]
struct HostClipboard {
    source: Option<ExtDataControlSourceV1>,
    /// Data fetched since the last grab, by SPICE type.
    cache: HashMap<u32, Arc<Vec<u8>>>,
    /// Paste targets waiting for a CLIPBOARD reply, by SPICE type.
    waiting: HashMap<u32, Vec<OwnedFd>>,
}

/// The guest's clipboard, as announced to the host.
struct GuestClipboard {
    offer: ExtDataControlOfferV1,
    mimes: Vec<String>,
}

struct State {
    handle: LoopHandle<'static, State>,
    signal: LoopSignal,
    conn: Connection,
    qh: QueueHandle<State>,
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,

    port: File,
    port_token: Option<RegistrationToken>,
    /// A SPICE client is attached (the last read returned data, not EOF).
    host_connected: bool,
    decoder: Decoder,
    /// Guest clipboard data read off a pipe, back from the reader thread.
    guest_data: Sender<(u32, Vec<u8>)>,

    host: HostClipboard,
    guest: Option<GuestClipboard>,
    /// Always set once running; an Option only because wl_output events
    /// need `State` to exist first.
    pointer: Option<pointer::Pointer>,
}

impl State {
    // ---- port ----

    fn send(&mut self, kind: u32, data: &[u8]) {
        let bytes = protocol::encode(kind, data);
        if let Err(err) = write_all_nonblocking(&self.port, &bytes) {
            log::debug!("write to port failed (no client attached?): {err}");
        }
    }

    fn on_port_readable(&mut self) -> PostAction {
        let mut buf = vec![0u8; 64 * 1024];
        let mut messages = Vec::new();
        loop {
            match (&self.port).read(&mut buf) {
                Ok(0) => {
                    // No SPICE client attached: the port reports hangup until
                    // one is, so stop polling it and look again later.
                    if self.host_connected {
                        log::info!("SPICE client detached");
                        self.host_connected = false;
                        self.decoder.reset();
                        self.drop_host_clipboard();
                        if let Some(p) = &mut self.pointer {
                            p.release_all();
                        }
                    }
                    let token = self.port_token.expect("port source registered");
                    self.handle
                        .insert_source(Timer::from_duration(IDLE_RETRY), move |_, _, state| {
                            let _ = state.handle.enable(&token);
                            TimeoutAction::Drop
                        })
                        .expect("insert timer");
                    break;
                }
                Ok(n) => {
                    if !self.host_connected {
                        log::info!("SPICE client attached");
                        self.host_connected = true;
                        self.send(msg::ANNOUNCE_CAPABILITIES, &protocol::announce_capabilities(true));
                        // Tell the new client about a guest selection made while
                        // nobody was attached.
                        self.announce_guest_selection();
                    }
                    messages.extend(self.decoder.feed(&buf[..n]));
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => break,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                Err(err) => {
                    log::error!("reading {PORT_PATH}: {err}");
                    self.signal.stop();
                    return PostAction::Remove;
                }
            }
        }
        for m in messages {
            self.on_message(m);
        }
        let _ = self.conn.flush();
        if self.host_connected { PostAction::Continue } else { PostAction::Disable }
    }

    fn on_message(&mut self, m: Message) {
        if m.kind != msg::MOUSE_STATE {
            log::debug!("<- port {} type {} ({} bytes)", m.port, m.kind, m.data.len());
        }
        match m.kind {
            msg::MOUSE_STATE => {
                if let Some(p) = &mut self.pointer {
                    p.on_mouse_state(&m.data, &self.qh);
                }
                return; // dozens a second; keep the debug log readable
            }
            msg::ANNOUNCE_CAPABILITIES => {
                if m.data.len() >= 4 && m.data[0] != 0 {
                    self.send(msg::ANNOUNCE_CAPABILITIES, &protocol::announce_capabilities(false));
                }
            }
            msg::CLIPBOARD_GRAB => self.on_host_grab(protocol::u32_list(&m.data)),
            msg::CLIPBOARD_REQUEST if m.data.len() >= 4 => {
                self.on_host_request(protocol::u32_list(&m.data[..4])[0])
            }
            msg::CLIPBOARD if m.data.len() >= 4 => {
                let ty = protocol::u32_list(&m.data[..4])[0];
                self.on_host_data(ty, m.data[4..].to_vec());
            }
            msg::CLIPBOARD_RELEASE => self.drop_host_clipboard(),
            msg::CLIENT_DISCONNECTED => {
                log::info!("SPICE client disconnected");
                self.drop_host_clipboard();
                if let Some(p) = &mut self.pointer {
                    p.release_all();
                }
            }
            _ => {}
        }
    }

    // ---- host -> guest ----

    fn on_host_grab(&mut self, types: Vec<u32>) {
        log::info!("host clipboard changed: types {types:?}");
        self.reset_host_state();
        let source = self.manager.create_data_source(&self.qh, ());
        for &ty in &types {
            for mime in mimes_for(ty) {
                source.offer(mime.to_string());
            }
        }
        source.offer(MARKER_MIME.to_string());
        self.device.set_selection(Some(&source));
        if let Some(old) = self.host.source.replace(source) {
            old.destroy();
        }
        // The host owns the clipboard now.
        if let Some(guest) = self.guest.take() {
            guest.offer.destroy();
        }
    }

    /// A guest app pastes from our source.
    fn on_source_send(&mut self, mime: &str, fd: OwnedFd) {
        let Some(ty) = type_for(mime) else {
            return; // the marker, or something we never offered
        };
        if let Some(data) = self.host.cache.get(&ty) {
            write_in_background(fd, data.clone());
            return;
        }
        let waiting = self.host.waiting.entry(ty).or_default();
        waiting.push(fd);
        if waiting.len() == 1 {
            self.send(msg::CLIPBOARD_REQUEST, &ty.to_le_bytes());
        }
    }

    fn on_host_data(&mut self, ty: u32, mut data: Vec<u8>) {
        if ty == ctype::UTF8_TEXT && data.last() == Some(&0) {
            data.pop();
        }
        let data = Arc::new(data);
        if ty == ctype::NONE {
            // The host had nothing after all: fail every waiting paste.
            self.host.waiting.clear();
            return;
        }
        for fd in self.host.waiting.remove(&ty).unwrap_or_default() {
            write_in_background(fd, data.clone());
        }
        self.host.cache.insert(ty, data);
    }

    /// Clears cached data and fails pending pastes; keeps the source.
    fn reset_host_state(&mut self) {
        self.host.cache.clear();
        self.host.waiting.clear();
    }

    /// The host's clipboard is gone: stop offering it to guest apps.
    fn drop_host_clipboard(&mut self) {
        self.reset_host_state();
        if let Some(source) = self.host.source.take() {
            self.device.set_selection(None);
            source.destroy();
        }
    }

    // ---- guest -> host ----

    fn on_guest_selection(&mut self, offer: Option<ExtDataControlOfferV1>) {
        let mimes: Vec<String> = offer
            .as_ref()
            .map(|o| o.data::<Mutex<Vec<String>>>().unwrap().lock().unwrap().clone())
            .unwrap_or_default();
        if mimes.iter().any(|m| m == MARKER_MIME) {
            // Our own source echoed back.
            offer.unwrap().destroy();
            return;
        }
        if let Some(old) = self.guest.take() {
            old.offer.destroy();
        }
        // A guest app took the clipboard over from the host's.
        if let Some(source) = self.host.source.take() {
            source.destroy();
            self.reset_host_state();
        }
        match offer {
            Some(offer) => {
                self.guest = Some(GuestClipboard { offer, mimes });
                self.announce_guest_selection();
            }
            None => {
                if self.host_connected {
                    self.send(msg::CLIPBOARD_RELEASE, &[]);
                }
            }
        }
    }

    fn guest_types(&self) -> Vec<u32> {
        let Some(guest) = &self.guest else { return Vec::new() };
        let mut types: Vec<u32> = guest.mimes.iter().filter_map(|m| type_for(m)).collect();
        types.sort_unstable();
        types.dedup();
        types
    }

    fn announce_guest_selection(&mut self) {
        let types = self.guest_types();
        if !self.host_connected || types.is_empty() {
            return;
        }
        log::info!("guest clipboard changed: types {types:?}");
        let data: Vec<u8> = types.iter().flat_map(|t| t.to_le_bytes()).collect();
        self.send(msg::CLIPBOARD_GRAB, &data);
    }

    fn on_host_request(&mut self, ty: u32) {
        let mime = self.guest.as_ref().and_then(|g| {
            mimes_for(ty)
                .iter()
                .find(|want| g.mimes.iter().any(|m| m == *want))
                .map(|m| (g.offer.clone(), m.to_string()))
        });
        let Some((offer, mime)) = mime else {
            self.send(msg::CLIPBOARD, &ctype::NONE.to_le_bytes());
            return;
        };
        let (read_end, write_end) = match pipe() {
            Ok(p) => p,
            Err(err) => {
                log::error!("pipe: {err}");
                self.send(msg::CLIPBOARD, &ctype::NONE.to_le_bytes());
                return;
            }
        };
        offer.receive(mime, write_end.as_fd());
        let _ = self.conn.flush();
        drop(write_end); // the app now holds the only write end
        let tx = self.guest_data.clone();
        std::thread::spawn(move || {
            let mut data = Vec::new();
            if let Err(err) = File::from(read_end).read_to_end(&mut data) {
                log::warn!("reading guest clipboard: {err}");
            }
            let _ = tx.send((ty, data));
        });
    }

    fn on_guest_data(&mut self, ty: u32, data: Vec<u8>) {
        let mut out = Vec::with_capacity(4 + data.len());
        out.extend_from_slice(&ty.to_le_bytes());
        out.extend_from_slice(&data);
        self.send(msg::CLIPBOARD, &out);
    }
}

fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}

/// Hands clipboard data to a pasting app without blocking the event loop.
fn write_in_background(fd: OwnedFd, data: Arc<Vec<u8>>) {
    std::thread::spawn(move || {
        if let Err(err) = File::from(fd).write_all(&data) {
            log::debug!("paste target went away: {err}");
        }
    });
}

/// The port is non-blocking (for reading); wait for room when it's full.
fn write_all_nonblocking(port: &File, mut bytes: &[u8]) -> io::Result<()> {
    while !bytes.is_empty() {
        match (&*port).write(bytes) {
            Ok(n) => bytes = &bytes[n..],
            Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
            Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                let mut pfd = libc::pollfd { fd: port.as_raw_fd(), events: libc::POLLOUT, revents: 0 };
                if unsafe { libc::poll(&mut pfd, 1, 5000) } <= 0 {
                    return Err(io::Error::new(io::ErrorKind::TimedOut, "port stayed full"));
                }
            }
            Err(err) => return Err(err),
        }
    }
    Ok(())
}

// ---- Wayland plumbing ----

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlSeat, ()> for State {
    fn event(_: &mut Self, _: &WlSeat, _: <WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtDataControlManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ExtDataControlManagerV1, _: <ExtDataControlManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtDataControlDeviceV1, ()> for State {
    fn event(state: &mut Self, _: &ExtDataControlDeviceV1, event: ext_data_control_device_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ext_data_control_device_v1::Event::Selection { id } => state.on_guest_selection(id),
            // Primary selection (middle-click paste) isn't shared.
            ext_data_control_device_v1::Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
            ext_data_control_device_v1::Event::Finished => {
                log::error!("data control device finished (seat gone?)");
                state.signal.stop();
            }
            _ => {}
        }
    }

    event_created_child!(State, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, Mutex::new(Vec::new())),
    ]);
}

impl Dispatch<ExtDataControlOfferV1, Mutex<Vec<String>>> for State {
    fn event(_: &mut Self, _: &ExtDataControlOfferV1, event: ext_data_control_offer_v1::Event, mimes: &Mutex<Vec<String>>, _: &Connection, _: &QueueHandle<Self>) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            mimes.lock().unwrap().push(mime_type);
        }
    }
}

impl Dispatch<ExtDataControlSourceV1, ()> for State {
    fn event(state: &mut Self, source: &ExtDataControlSourceV1, event: ext_data_control_source_v1::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ext_data_control_source_v1::Event::Send { mime_type, fd } => {
                if state.host.source.as_ref() == Some(source) {
                    state.on_source_send(&mime_type, fd);
                }
            }
            ext_data_control_source_v1::Event::Cancelled => {
                if state.host.source.as_ref() == Some(source) {
                    state.host.source = None;
                    state.reset_host_state();
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    if std::env::args().any(|a| a == "--version") {
        println!("kolos-vdagent {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if !std::path::Path::new(PORT_PATH).exists() {
        // Not a SPICE VM (real hardware, or a VM without the agent channel):
        // nothing to do, and not an error, so autostart can run us everywhere.
        log::info!("{PORT_PATH} not present, not a SPICE guest; exiting");
        return;
    }
    let port = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
        .open(PORT_PATH)
    {
        Ok(f) => f,
        Err(err) => {
            match err.raw_os_error() {
                Some(libc::EACCES) => log::error!(
                    "{PORT_PATH}: {err}. Install 70-kolos-vdagent.rules (udev, uaccess) and log in again."
                ),
                Some(libc::EBUSY) => log::error!(
                    "{PORT_PATH}: {err}. Another agent has it: kolos-vdagent already running, or spice-vdagentd (systemctl stop spice-vdagentd.socket spice-vdagentd)."
                ),
                _ => log::error!("{PORT_PATH}: {err}"),
            }
            std::process::exit(1);
        }
    };

    let conn = Connection::connect_to_env().unwrap_or_else(|err| {
        log::error!("connecting to Wayland: {err}");
        std::process::exit(1);
    });
    let (globals, queue) = registry_queue_init::<State>(&conn).expect("Wayland registry");
    let qh = queue.handle();
    let seat: WlSeat = globals.bind(&qh, 1..=9, ()).expect("no wl_seat");
    let manager: ExtDataControlManagerV1 = globals.bind(&qh, 1..=1, ()).unwrap_or_else(|_| {
        log::error!("compositor lacks ext-data-control-v1");
        std::process::exit(1);
    });
    let device = manager.get_data_device(&seat, &qh, ());
    // Required, not optional: with an agent attached, the SPICE server sends
    // the pointer to us instead of the tablet, so without it the pointer freezes.
    let vpointer: ZwlrVirtualPointerManagerV1 = globals.bind(&qh, 1..=2, ()).unwrap_or_else(|_| {
        log::error!("compositor lacks wlr-virtual-pointer; refusing to start (the pointer would freeze)");
        std::process::exit(1);
    });
    let outputs: Vec<WlOutput> = globals.contents().with_list(|list| {
        list.iter()
            .filter(|g| g.interface == "wl_output")
            .map(|g| globals.registry().bind(g.name, g.version.min(4), &qh, ()))
            .collect()
    });
    let pointer = pointer::Pointer::new(vpointer, seat.clone(), outputs);

    let mut event_loop: EventLoop<'static, State> = EventLoop::try_new().expect("event loop");
    let handle = event_loop.handle();
    WaylandSource::new(conn.clone(), queue).insert(handle.clone()).expect("insert Wayland source");

    let (guest_tx, guest_rx): (Sender<(u32, Vec<u8>)>, Channel<(u32, Vec<u8>)>) = calloop::channel::channel();
    handle
        .insert_source(guest_rx, |event, _, state: &mut State| {
            if let ChannelEvent::Msg((ty, data)) = event {
                state.on_guest_data(ty, data);
            }
        })
        .expect("insert channel");

    let poll_fd = port.try_clone().expect("dup port fd");
    let port_token = handle
        .insert_source(Generic::new(poll_fd, Interest::READ, Mode::Level), |_, _, state: &mut State| {
            Ok(state.on_port_readable())
        })
        .expect("insert port source");

    let mut state = State {
        handle,
        signal: event_loop.get_signal(),
        conn,
        qh,
        manager,
        device,
        port,
        port_token: Some(port_token),
        host_connected: false,
        decoder: Decoder::default(),
        guest_data: guest_tx,
        host: HostClipboard::default(),
        guest: None,
        pointer: Some(pointer),
    };
    log::info!("listening on {PORT_PATH}");
    event_loop.run(None, &mut state, |_| {}).expect("event loop");
}
