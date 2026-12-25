//! What the compositor says, put into the panel's state.

use super::*;

impl Dispatch<ZwpInputMethodV2, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodV2,
        event: zwp_input_method_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.left |= matches!(event, zwp_input_method_v2::Event::Deactivate);
        match &event {
            zwp_input_method_v2::Event::SurroundingText {
                text,
                cursor,
                anchor,
            } => {
                let mut hasher = DefaultHasher::new();
                (text, cursor, anchor).hash(&mut hasher);
                state.pending.text = hasher.finish();
            }
            zwp_input_method_v2::Event::Activate => state.pending.activations += 1,
            zwp_input_method_v2::Event::TextChangeCause {
                cause: WEnum::Value(ChangeCause::Other),
            } => state.pending.others += 1,
            zwp_input_method_v2::Event::Done => state.field = state.pending.clone(),
            _ => {}
        }
        state.method.event(&event);
    }
}

impl Dispatch<ZwpInputPopupSurfaceV2, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &ZwpInputPopupSurfaceV2,
        event: zwp_input_popup_surface_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let zwp_input_popup_surface_v2::Event::TextInputRectangle {
            x,
            y,
            width,
            height,
        } = event
        {
            state.cursor = Some((x, y, width, height));
        }
    }
}

impl Dispatch<ZwpInputMethodKeyboardGrabV2, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &ZwpInputMethodKeyboardGrabV2,
        event: zwp_input_method_keyboard_grab_v2::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_input_method_keyboard_grab_v2::Event as Grab;
        match event {
            Grab::Keymap { fd, size, .. } => state.keyboard.set_keymap(fd, size),
            Grab::RepeatInfo { rate, delay } => state.keyboard.set_repeat(rate, delay),
            Grab::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                state
                    .keyboard
                    .set_modifiers(mods_depressed, mods_latched, mods_locked, group);
                let mods = state.keyboard.modifiers();
                state
                    .news
                    .push(Event::Key(keyboard::Event::ModifiersChanged(mods)));
            }
            Grab::Key {
                key,
                time,
                state: WEnum::Value(KeyState::Pressed),
                ..
            } => {
                state.last_key = Some((key, time));
                if let Some(event) = state.keyboard.press(key, Instant::now()) {
                    state.news.push(Event::Key(event));
                }
            }
            Grab::Key { key, time, .. } => {
                if state.keyboard.release(key) {
                    state.release_in_app(key, time);
                }
                state.last_key = Some((key, time));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let point = |x: f64, y: f64| Point::new(x as f32, y as f32);
        match event {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(shape) = &state.shape {
                    shape.set_shape(serial, Shape::Default);
                }
                state.at = Some(point(surface_x, surface_y));
                let opening = |at: Instant| at.elapsed() < OPENING;
                state.resting = state.drawn.is_none_or(opening);
                if !state.resting {
                    state.news.push(Event::Pointer(state.at));
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                let at = Some(point(surface_x, surface_y));
                if state.resting && state.at == at {
                    return;
                }
                state.resting = false;
                state.at = at;
                // Only the last place in a round matters.
                if let Some(Event::Pointer(at)) = state.news.last_mut() {
                    *at = state.at;
                } else {
                    state.news.push(Event::Pointer(state.at));
                }
            }
            wl_pointer::Event::Leave { .. } => {
                state.at = None;
                state.resting = false;
                state.news.push(Event::Pointer(None));
            }
            wl_pointer::Event::Button {
                button,
                state: pressed,
                ..
            } => {
                state.wake_pointer();
                state.button(
                    button,
                    pressed == WEnum::Value(wl_pointer::ButtonState::Pressed),
                );
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                state.wake_pointer();
                let y = -(value / NOTCH) as f32;
                state.news.push(Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y },
                }));
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.scale = f64::from(scale) / 120.0;
        }
    }
}

impl Dispatch<WlSurface, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &WlSurface,
        event: wl_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::Enter { output } = event {
            state.on = Some(output);
        }
    }
}

impl Dispatch<WlOutput, ()> for Wire {
    fn event(
        state: &mut Self,
        proxy: &WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_output::{Mode, Transform};
        let Some(output) = state.outputs.iter_mut().find(|o| o.proxy == *proxy) else {
            return;
        };
        match event {
            wl_output::Event::Geometry { transform, .. } => {
                output.turned = matches!(
                    transform,
                    WEnum::Value(
                        Transform::_90
                            | Transform::_270
                            | Transform::Flipped90
                            | Transform::Flipped270
                    )
                );
            }
            wl_output::Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(Mode::Current) => output.size = (width, height),
            wl_output::Event::Scale { factor } => output.scale = factor.max(1),
            _ => {}
        }
    }
}

impl Dispatch<WlBuffer, usize> for Wire {
    fn event(
        state: &mut Self,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        id: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_buffer::Event::Release = event
            && let Some(b) = state.buffers.get_mut(*id)
            && b.proxy == *buffer
        {
            b.busy = false;
        }
    }
}

impl Dispatch<WlCallback, ()> for Wire {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event {
            state.drawing = false;
            if !std::mem::replace(&mut state.shown, true) {
                state.news.push(Event::Shown);
            }
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Wire {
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

delegate_noop!(Wire: ignore WlSeat);
delegate_noop!(Wire: ignore WlShm);
delegate_noop!(Wire: WlCompositor);
delegate_noop!(Wire: WlShmPool);
delegate_noop!(Wire: WpViewporter);
delegate_noop!(Wire: WpViewport);
delegate_noop!(Wire: WpFractionalScaleManagerV1);
delegate_noop!(Wire: WpCursorShapeManagerV1);
delegate_noop!(Wire: WpCursorShapeDeviceV1);
delegate_noop!(Wire: ZwpInputMethodManagerV2);
delegate_noop!(Wire: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Wire: ZwpVirtualKeyboardV1);
