//! Pointer input from the SPICE client.
//!
//! While an agent is attached, the SPICE server stops moving the VM's virtual
//! tablet and sends every pointer update to the agent instead, as
//! VD_AGENT_MOUSE_STATE (absolute position in the display's pixels, plus a
//! button mask). spice-vdagent replays those through a uinput tablet; we use
//! a Wayland virtual pointer (`wlr-virtual-pointer`), which needs no root and
//! no /dev/uinput access. Without this the pointer freezes as soon as the
//! agent connects.

use std::collections::HashMap;
use std::time::Instant;

use wayland_client::protocol::wl_output::{self, WlOutput};
use wayland_client::protocol::wl_pointer::{Axis, AxisSource, ButtonState};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
    zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

use crate::State;

// VD_AGENT_*BUTTON_MASK
const LEFT: u32 = 1 << 1;
const MIDDLE: u32 = 1 << 2;
const RIGHT: u32 = 1 << 3;
const WHEEL_UP: u32 = 1 << 4;
const WHEEL_DOWN: u32 = 1 << 5;
const SIDE: u32 = 1 << 6;
const EXTRA: u32 = 1 << 7;

// linux/input-event-codes.h
const BUTTONS: [(u32, u32); 5] = [
    (LEFT, 0x110),   // BTN_LEFT
    (RIGHT, 0x111),  // BTN_RIGHT
    (MIDDLE, 0x112), // BTN_MIDDLE
    (SIDE, 0x113),   // BTN_SIDE
    (EXTRA, 0x114),  // BTN_EXTRA
];

/// One wheel notch, in the same units libinput reports for a mouse wheel.
const WHEEL_STEP: f64 = 15.0;

pub struct Pointer {
    manager: ZwlrVirtualPointerManagerV1,
    seat: WlSeat,
    /// wl_outputs in registry order, which follows the virtio-gpu scanouts,
    /// i.e. SPICE display ids.
    outputs: Vec<WlOutput>,
    /// Current mode of each output, in pixels.
    sizes: HashMap<u32, (u32, u32)>,
    /// One virtual pointer per SPICE display.
    devices: HashMap<u8, ZwlrVirtualPointerV1>,
    buttons: u32,
    start: Instant,
}

impl Pointer {
    pub fn new(manager: ZwlrVirtualPointerManagerV1, seat: WlSeat, outputs: Vec<WlOutput>) -> Self {
        Pointer {
            manager,
            seat,
            outputs,
            sizes: HashMap::new(),
            devices: HashMap::new(),
            buttons: 0,
            start: Instant::now(),
        }
    }

    /// `VDAgentMouseState { x: u32, y: u32, buttons: u32, display_id: u8 }`.
    pub fn on_mouse_state(&mut self, data: &[u8], qh: &QueueHandle<State>) {
        if data.len() < 13 {
            return;
        }
        let word = |i: usize| u32::from_le_bytes(data[i * 4..i * 4 + 4].try_into().unwrap());
        let (x, y, buttons, display) = (word(0), word(1), word(2), data[12]);

        let output = self.outputs.get(display as usize).or(self.outputs.first()).cloned();
        let Some(output) = output else { return };
        let Some(&(width, height)) = self.sizes.get(&output_key(&output)) else {
            return; // mode not known yet
        };
        let device = self.devices.entry(display).or_insert_with(|| {
            if self.manager.version() >= 2 {
                self.manager.create_virtual_pointer_with_output(Some(&self.seat), Some(&output), qh, ())
            } else {
                self.manager.create_virtual_pointer(Some(&self.seat), qh, ())
            }
        });
        let time = self.start.elapsed().as_millis() as u32;

        device.motion_absolute(time, x.min(width - 1), y.min(height - 1), width, height);
        let changed = buttons ^ self.buttons;
        for (mask, code) in BUTTONS {
            if changed & mask != 0 {
                let state = if buttons & mask != 0 { ButtonState::Pressed } else { ButtonState::Released };
                device.button(time, code, state);
            }
        }
        // The wheel comes as a button pressed then released: scroll once, on press.
        let pressed = changed & buttons;
        for (mask, notches) in [(WHEEL_UP, -1), (WHEEL_DOWN, 1)] {
            if pressed & mask != 0 {
                device.axis_source(AxisSource::Wheel);
                device.axis_discrete(time, Axis::VerticalScroll, WHEEL_STEP * notches as f64, notches);
            }
        }
        device.frame();
        self.buttons = buttons;
    }

    /// Release held buttons, e.g. when the client detaches mid-drag.
    pub fn release_all(&mut self) {
        if self.buttons == 0 {
            return;
        }
        let time = self.start.elapsed().as_millis() as u32;
        for device in self.devices.values() {
            for (mask, code) in BUTTONS {
                if self.buttons & mask != 0 {
                    device.button(time, code, ButtonState::Released);
                }
            }
            device.frame();
        }
        self.buttons = 0;
    }
}

fn output_key(output: &WlOutput) -> u32 {
    output.id().protocol_id()
}

impl Dispatch<WlOutput, ()> for State {
    fn event(state: &mut Self, output: &WlOutput, event: wl_output::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_output::Event::Mode { flags: WEnum::Value(flags), width, height, .. } = event
            && flags.contains(wl_output::Mode::Current)
            && width > 0
            && height > 0
        {
            if let Some(pointer) = &mut state.pointer {
                pointer.sizes.insert(output_key(output), (width as u32, height as u32));
            }
        }
    }
}

impl Dispatch<ZwlrVirtualPointerManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerManagerV1, _: <ZwlrVirtualPointerManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrVirtualPointerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrVirtualPointerV1, _: <ZwlrVirtualPointerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
