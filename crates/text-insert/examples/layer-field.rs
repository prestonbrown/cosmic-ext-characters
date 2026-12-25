//! `layer-field OUTFILE`: a launcher for the insert check. A layer surface that holds the keyboard,
//! with a text field that takes text from input methods and writes what it got to OUTFILE. It
//! enables its field again each time the keyboard comes back.

use std::io::{self, Write};
use std::os::fd::AsFd;
use std::path::PathBuf;

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer, wl_compositor::WlCompositor, wl_registry::WlRegistry, wl_seat::WlSeat,
    wl_shm, wl_shm::WlShm, wl_shm_pool::WlShmPool, wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};

const WIDTH: i32 = 300;
const HEIGHT: i32 = 60;

struct Field {
    out: PathBuf,
    text: String,
    pending: String,
    surface: WlSurface,
    buffer: WlBuffer,
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for Field {
    fn event(
        field: &mut Self,
        layer: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure { serial, .. } => {
                layer.ack_configure(serial);
                field.surface.attach(Some(&field.buffer), 0, 0);
                field.surface.commit();
            }
            zwlr_layer_surface_v1::Event::Closed => std::process::exit(0),
            _ => {}
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for Field {
    fn event(
        field: &mut Self,
        input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                input.enable();
                input.commit();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                input.disable();
                input.commit();
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                field.pending = text.unwrap_or_default();
            }
            zwp_text_input_v3::Event::Done { .. } => {
                field.text.push_str(&std::mem::take(&mut field.pending));
                let _ = std::fs::write(&field.out, &field.text);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Field {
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

delegate_noop!(Field: ignore WlCompositor);
delegate_noop!(Field: ignore WlSurface);
delegate_noop!(Field: ignore WlSeat);
delegate_noop!(Field: ignore WlShm);
delegate_noop!(Field: ignore WlShmPool);
delegate_noop!(Field: ignore WlBuffer);
delegate_noop!(Field: ignore ZwlrLayerShellV1);
delegate_noop!(Field: ignore ZwpTextInputManagerV3);

/// A blank buffer of the surface's size, in an unnamed file.
fn blank(shm: &WlShm, qh: &QueueHandle<Field>) -> io::Result<WlBuffer> {
    let size = WIDTH * HEIGHT * 4;
    let dir = std::env::var_os("XDG_RUNTIME_DIR").ok_or(io::ErrorKind::NotFound)?;
    let path = PathBuf::from(dir).join(format!("layer-field-{}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    std::fs::remove_file(&path)?;
    file.write_all(&vec![0x80; size as usize])?;
    let pool = shm.create_pool(file.as_fd(), size, qh, ());
    let buffer = pool.create_buffer(
        0,
        WIDTH,
        HEIGHT,
        WIDTH * 4,
        wl_shm::Format::Argb8888,
        qh,
        (),
    );
    pool.destroy();
    Ok(buffer)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .ok_or("usage: layer-field OUTFILE")?,
    );
    std::fs::write(&out, "")?;
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Field>(&conn)?;
    let qh = queue.handle();
    let compositor: WlCompositor = globals.bind(&qh, 1..=4, ())?;
    let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
    let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
    let shell: ZwlrLayerShellV1 = globals.bind(&qh, 1..=4, ())?;
    let inputs: ZwpTextInputManagerV3 = globals.bind(&qh, 1..=1, ())?;
    let _input = inputs.get_text_input(&seat, &qh, ());
    let surface = compositor.create_surface(&qh, ());
    let layer = shell.get_layer_surface(
        &surface,
        None,
        Layer::Overlay,
        "insert-field".into(),
        &qh,
        (),
    );
    layer.set_size(WIDTH as u32, HEIGHT as u32);
    layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
    surface.commit();
    let mut field = Field {
        out,
        text: String::new(),
        pending: String::new(),
        buffer: blank(&shm, &qh)?,
        surface,
    };
    loop {
        queue.blocking_dispatch(&mut field)?;
    }
}
