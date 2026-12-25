//! `hold-seat`: stands in for another input method (fcitx5, ibus) by holding the seat until it
//! is stopped, for the end-to-end checks. Prints "ready" once it holds it.

use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_input_method_v2::client::{
    zwp_input_method_manager_v2::ZwpInputMethodManagerV2, zwp_input_method_v2::ZwpInputMethodV2,
};

struct State;

impl Dispatch<WlRegistry, GlobalListContents> for State {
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
delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: ignore ZwpInputMethodV2);
delegate_noop!(State: ignore ZwpInputMethodManagerV2);

fn main() {
    let conn = Connection::connect_to_env().expect("a compositor");
    let (globals, mut queue) = registry_queue_init::<State>(&conn).expect("globals");
    let qh = queue.handle();
    let manager: ZwpInputMethodManagerV2 = globals.bind(&qh, 1..=1, ()).expect("input method");
    let seat: WlSeat = globals.bind(&qh, 1..=1, ()).expect("a seat");
    let _method = manager.get_input_method(&seat, &qh, ());
    queue.roundtrip(&mut State).expect("roundtrip");
    println!("ready");
    loop {
        queue.blocking_dispatch(&mut State).expect("dispatch");
    }
}
