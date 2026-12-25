//! Keeps text on the clipboard after the process that copied it has gone, the way `wl-copy` does:
//! `cosmic-ext-characters hold-clipboard` reads the text from stdin, offers it through the
//! compositor's data-control protocol (which needs no keyboard focus) and stays until another
//! program takes the clipboard over.

use std::io::{Read, Write};
use std::os::fd::OwnedFd;

use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{
    Connection, Dispatch, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
};
use wayland_protocols_wlr::data_control::v1::client::{
    zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1,
    zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
};

use crate::clip::TEXT_MIMES;

struct Holder {
    text: String,
    /// Set once the compositor says another source replaced ours.
    cancelled: bool,
}

/// Reads the text to hold from stdin and serves it until the clipboard changes hands.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text)?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Holder>(&conn)?;
    let qh = queue.handle();
    let manager: ZwlrDataControlManagerV1 = globals
        .bind(&qh, 1..=2, ())
        .map_err(|_| "the compositor has no data-control protocol")?;
    let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
    let device = manager.get_data_device(&seat, &qh, ());
    let source = manager.create_data_source(&qh, ());
    let mut holder = Holder {
        text,
        cancelled: false,
    };
    for mime in TEXT_MIMES {
        source.offer(mime.to_string());
    }
    device.set_selection(Some(&source));
    crate::log("holding the clipboard");
    while !holder.cancelled {
        queue.blocking_dispatch(&mut holder)?;
    }
    crate::log("the clipboard went to another program");
    Ok(())
}

/// How long a new holder gets to fail (no data-control protocol, no compositor) before it counts
/// as holding the clipboard.
const STARTUP: std::time::Duration = std::time::Duration::from_millis(300);

/// Starts a detached `hold-clipboard` process that keeps `text` on the clipboard, and says whether
/// it is still running after `STARTUP`. Blocks for up to that long.
pub fn spawn(text: &str) -> bool {
    use std::os::unix::process::CommandExt;
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg("hold-clipboard")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .process_group(0)
            .spawn()
    });
    let Ok(mut child) = started else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(text.as_bytes()).is_err()
    {
        return false;
    }
    let start = std::time::Instant::now();
    while start.elapsed() < STARTUP {
        if !matches!(child.try_wait(), Ok(None)) {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    true
}

impl Dispatch<WlRegistry, GlobalListContents> for Holder {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for Holder {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: wayland_client::protocol::wl_seat::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlManagerV1, ()> for Holder {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlManagerV1,
        _: <ZwlrDataControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Holder {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlDeviceV1,
        _: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }

    event_created_child!(Holder, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ())
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for Holder {
    fn event(
        _: &mut Self,
        _: &ZwlrDataControlOfferV1,
        _: <ZwlrDataControlOfferV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Holder {
    fn event(
        state: &mut Self,
        _: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                send(&state.text, &mime_type, fd);
            }
            zwlr_data_control_source_v1::Event::Cancelled => state.cancelled = true,
            _ => {}
        }
    }
}

fn send(text: &str, mime: &str, fd: OwnedFd) {
    if TEXT_MIMES.contains(&mime) {
        let _ = std::fs::File::from(fd).write_all(text.as_bytes());
    }
}
