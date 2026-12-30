//! NativeActivity controller bridge. winit 0.30 treats joystick motion as a
//! touchscreen move and gilrs has no Android backend. Feed the same Bevy input
//! systems as desktop, without changing touch, TV remote or keyboard input.
use bevy::prelude::*;

pub(super) fn install(_app: &mut App) {
    #[cfg(target_os = "android")]
    {
        bridge::install(_app);
        _app.add_systems(First, native::collect);
    }
}

#[cfg(any(target_os = "android", test))]
mod bridge {
    use super::*;
    use bevy::input::{
        gamepad::{
            GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent,
            RawGamepadButtonChangedEvent, RawGamepadEvent,
        },
        InputSystem,
    };
    use std::collections::{HashMap, HashSet};

    pub(super) fn install(app: &mut App) {
        app.init_resource::<Frame>()
            .add_systems(PreUpdate, dispatch.before(InputSystem));
    }

    // android/keycodes.h. Phone Back (4) and TV D-pad centre (23) stay
    // in winit so remapping a gamepad never changes those controls.
    pub(super) fn button(code: i32) -> Option<GamepadButton> {
        use GamepadButton::*;
        Some(match code {
            19 => DPadUp,
            20 => DPadDown,
            21 => DPadLeft,
            22 => DPadRight,
            96 => South,
            97 => East,
            99 => West,
            100 => North,
            102 => LeftTrigger,
            103 => RightTrigger,
            104 => LeftTrigger2,
            105 => RightTrigger2,
            106 => LeftThumb,
            107 => RightThumb,
            108 => Start,
            109 => Select,
            _ => return None,
        })
    }

    pub(super) enum Sample {
        Button(GamepadButton, bool),
        Motion(Motion),
        Cancel,
    }

    const ANALOG_BUTTONS: [GamepadButton; 6] = [
        GamepadButton::DPadLeft,
        GamepadButton::DPadRight,
        GamepadButton::DPadUp,
        GamepadButton::DPadDown,
        GamepadButton::LeftTrigger2,
        GamepadButton::RightTrigger2,
    ];

    #[derive(Default)]
    pub(super) struct Motion {
        sticks: [f32; 4],
        buttons: [f32; 6],
    }

    impl Motion {
        // android/input.h AXIS_X/Y, Z/RZ, HAT_X/Y, LTRIGGER/RTRIGGER. Android
        // points down on positive Y. Older pads expose BRAKE/GAS instead.
        pub(super) fn read(axis: impl Fn(i32) -> f32) -> Self {
            let unit = |id| {
                let v = axis(id);
                if v.is_finite() {
                    v.clamp(-1., 1.)
                } else {
                    0.
                }
            };
            let (x, y) = (unit(15), unit(16));
            Self {
                sticks: [unit(0), -unit(1), unit(11), -unit(14)],
                buttons: [
                    (-x).max(0.),
                    x.max(0.),
                    (-y).max(0.),
                    y.max(0.),
                    unit(17).max(unit(23)).max(0.),
                    unit(18).max(unit(22)).max(0.),
                ],
            }
        }
    }

    #[derive(Resource, Default)]
    pub(super) struct Frame {
        pub devices: Option<Vec<i32>>,
        pub pending: Vec<(i32, Sample)>,
        pub reset: bool,
    }

    struct Pad {
        entity: Entity,
        keys: HashSet<GamepadButton>,
        analog: [f32; 6],
    }

    impl Pad {
        fn process(&mut self, sample: Sample, events: &mut EventWriter<RawGamepadEvent>) {
            match sample {
                Sample::Button(key, down) => {
                    // A trigger or hat can report *both* a key and an axis.
                    // Merge the two so one press only produces one action.
                    if down {
                        self.keys.insert(key);
                    } else {
                        self.keys.remove(&key);
                    }
                    let value = if down {
                        1.
                    } else {
                        ANALOG_BUTTONS
                            .iter()
                            .position(|&b| b == key)
                            .map_or(0., |i| self.analog[i])
                    };
                    events.send(RawGamepadButtonChangedEvent::new(self.entity, key, value).into());
                }
                Sample::Motion(m) => {
                    use GamepadAxis::*;
                    let axes = [LeftStickX, LeftStickY, RightStickX, RightStickY];
                    for (axis, value) in axes.into_iter().zip(m.sticks) {
                        events
                            .send(RawGamepadAxisChangedEvent::new(self.entity, axis, value).into());
                    }
                    self.analog = m.buttons;
                    for (key, value) in ANALOG_BUTTONS.into_iter().zip(m.buttons) {
                        if !self.keys.contains(&key) {
                            events.send(
                                RawGamepadButtonChangedEvent::new(self.entity, key, value).into(),
                            );
                        }
                    }
                }
                Sample::Cancel => {
                    for key in self.keys.drain() {
                        events.send(RawGamepadButtonChangedEvent::new(self.entity, key, 0.).into());
                    }
                    self.process(Sample::Motion(Motion::default()), events);
                }
            }
        }
    }

    fn dispatch(
        mut commands: Commands,
        mut pads: Local<HashMap<i32, Pad>>,
        mut retired: Local<Vec<Entity>>,
        mut frame: ResMut<Frame>,
        mut connections: EventWriter<GamepadConnectionEvent>,
        mut events: EventWriter<RawGamepadEvent>,
    ) {
        // Bevy removes the Gamepad component on disconnect. Android allocates
        // new device IDs on reconnect, so also retire old entities next frame.
        for entity in retired.drain(..) {
            if let Some(mut old) = commands.get_entity(entity) {
                old.despawn();
            }
        }
        let mut notify = |entity, connection| {
            let event = GamepadConnectionEvent::new(entity, connection);
            connections.send(event.clone());
            events.send(event.into());
        };
        let devices = frame.devices.take();
        if let Some(ids) = &devices {
            // A release or cancel can already be queued when Android reports
            // a disconnect. Never reconnect a retired pad from stale input.
            frame
                .pending
                .retain(|(id, _)| !pads.contains_key(id) || ids.contains(id));
            pads.retain(|id, pad| {
                let connected = ids.contains(id);
                if !connected {
                    notify(pad.entity, GamepadConnection::Disconnected);
                    retired.push(pad.entity);
                }
                connected
            });
        }
        // The first event may arrive before Android's next device inventory.
        for &id in devices
            .iter()
            .flatten()
            .chain(frame.pending.iter().map(|p| &p.0))
        {
            pads.entry(id).or_insert_with(|| {
                let entity = commands.spawn_empty().id();
                notify(
                    entity,
                    GamepadConnection::Connected {
                        name: format!("Android gamepad {id}"),
                        vendor_id: None,
                        product_id: None,
                    },
                );
                Pad {
                    entity,
                    keys: HashSet::new(),
                    analog: [0.; 6],
                }
            });
        }
        if std::mem::take(&mut frame.reset) {
            for pad in pads.values_mut() {
                pad.process(Sample::Cancel, &mut events);
            }
        }
        for (id, sample) in frame.pending.drain(..) {
            if let Some(pad) = pads.get_mut(&id) {
                pad.process(sample, &mut events);
            }
        }
    }
}

#[cfg(target_os = "android")]
mod native {
    use super::{bridge::*, *};
    use jni::{
        objects::{JIntArray, JValue},
        JNIEnv, JavaVM,
    };
    use ndk_sys as ffi;
    use std::{
        sync::{LazyLock, Mutex},
        time::{Duration, Instant},
    };

    static QUEUE: LazyLock<Mutex<Frame>> = LazyLock::new(Mutex::default);

    fn is_pad(source: u32) -> bool {
        [ffi::AINPUT_SOURCE_GAMEPAD, ffi::AINPUT_SOURCE_JOYSTICK]
            .iter()
            .any(|mask| source & mask == *mask)
    }

    unsafe extern "C" {
        fn __real_AInputQueue_getEvent(
            queue: *mut ffi::AInputQueue,
            out: *mut *mut ffi::AInputEvent,
        ) -> i32;
    }

    // SAFETY: only called with a live, unconsumed NDK event. Read scalar
    // values before returning ownership to the queue. No native pointers
    // escape this function.
    unsafe fn decode(event: *mut ffi::AInputEvent) -> Option<(i32, Sample)> {
        let id = unsafe { ffi::AInputEvent_getDeviceId(event) };
        let source = unsafe { ffi::AInputEvent_getSource(event) } as u32;
        let known = is_pad(source);
        let sample = match unsafe { ffi::AInputEvent_getType(event) } as u32 {
            ffi::AINPUT_EVENT_TYPE_MOTION if known => {
                let action = unsafe { ffi::AMotionEvent_getAction(event) } as u32
                    & ffi::AMOTION_EVENT_ACTION_MASK;
                if action == ffi::AMOTION_EVENT_ACTION_CANCEL
                    || unsafe { ffi::AMotionEvent_getPointerCount(event) } == 0
                {
                    Sample::Cancel
                } else {
                    Sample::Motion(Motion::read(|axis| unsafe {
                        ffi::AMotionEvent_getAxisValue(event, axis, 0)
                    }))
                }
            }
            ffi::AINPUT_EVENT_TYPE_KEY => {
                let code = unsafe { ffi::AKeyEvent_getKeyCode(event) };
                let key = button(code)?;
                // Some controllers send D-pad codes from SOURCE_DPAD. Keep
                // ordinary TV remote D-pads in winit's existing key path.
                if !known && code <= 22 && !QUEUE.lock().ok()?.devices.as_ref()?.contains(&id) {
                    return None;
                }
                let down = match unsafe { ffi::AKeyEvent_getAction(event) } as u32 {
                    ffi::AKEY_EVENT_ACTION_DOWN => true,
                    ffi::AKEY_EVENT_ACTION_UP => false,
                    _ => return None,
                };
                Sample::Button(key, down)
            }
            _ => return None,
        };
        Some((id, sample))
    }

    // SAFETY: linked in place of AInputQueue_getEvent for this Android
    // library only (see build.rs). The original function initializes out
    // on success. Leave all non-gamepad events untouched for android-activity.
    // Each consumed event must be finished exactly once unless the system
    // took it back for pre-dispatch.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn __wrap_AInputQueue_getEvent(
        queue: *mut ffi::AInputQueue,
        out: *mut *mut ffi::AInputEvent,
    ) -> i32 {
        loop {
            let status = unsafe { __real_AInputQueue_getEvent(queue, out) };
            if status != 0 {
                return status;
            }
            let event = unsafe { *out };
            let Some(packet) = (unsafe { decode(event) }) else {
                return status;
            };
            if unsafe { ffi::AInputQueue_preDispatchEvent(queue, event) } == 0 {
                if let Ok(mut queue) = QUEUE.lock() {
                    if queue.pending.len() >= 256 {
                        queue.pending.clear();
                        queue.reset = true;
                    }
                    queue.pending.push(packet);
                }
                unsafe { ffi::AInputQueue_finishEvent(queue, event, 1) };
            }
            unsafe { *out = std::ptr::null_mut() };
        }
    }

    // Android's input queue has no connection events. Enumerate on startup
    // and at low frequency. The JNI local frame frees all temporary handles,
    // including on an error while plugging or unplugging a device.
    fn enumerate(env: &mut JNIEnv) -> jni::errors::Result<Vec<i32>> {
        let cls = env.find_class("android/view/InputDevice")?;
        let ids = JIntArray::from(
            env.call_static_method(&cls, "getDeviceIds", "()[I", &[])?
                .l()?,
        );
        let mut list = vec![0; env.get_array_length(&ids)? as usize];
        env.get_int_array_region(&ids, 0, &mut list)?;
        let mut connected = Vec::new();
        for id in list {
            let dev = env
                .call_static_method(
                    &cls,
                    "getDevice",
                    "(I)Landroid/view/InputDevice;",
                    &[JValue::Int(id)],
                )?
                .l()?;
            if dev.is_null() {
                continue;
            }
            if is_pad(env.call_method(&dev, "getSources", "()I", &[])?.i()? as u32) {
                connected.push(id);
            }
            env.delete_local_ref(dev)?;
        }
        Ok(connected)
    }

    fn device_ids() -> Option<Vec<i32>> {
        let app = bevy::window::ANDROID_APP.get()?;
        // SAFETY: NativeActivity owns this process's VM for the app lifetime.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
        let mut env = vm.attach_current_thread().ok()?;
        if env.exception_check().ok()? {
            return None;
        }
        let result = env.with_local_frame(16, enumerate);
        if result.is_err() && env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result.ok()
    }

    pub(super) fn collect(
        mut frame: ResMut<Frame>,
        mut last_scan: Local<Option<Instant>>,
        windows: Query<&Window>,
    ) {
        let focused = windows.iter().any(|w| w.focused);
        if focused && last_scan.is_none_or(|t| t.elapsed() >= Duration::from_millis(750)) {
            *last_scan = Some(Instant::now());
            frame.devices = device_ids();
        }
        if let Ok(mut queue) = QUEUE.lock() {
            if frame.devices.is_some() {
                queue.devices.clone_from(&frame.devices);
            }
            std::mem::swap(&mut frame.pending, &mut queue.pending);
            frame.reset = std::mem::take(&mut queue.reset);
        }
        if !focused {
            *last_scan = None;
            frame.pending.clear();
            frame.reset = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{bridge, bridge::*, *};
    use GamepadButton::*;

    fn harness() -> App {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin);
        bridge::install(&mut app);
        app
    }

    fn step(app: &mut App, samples: Vec<Sample>) -> &Gamepad {
        app.world_mut()
            .resource_mut::<Frame>()
            .pending
            .extend(samples.into_iter().map(|s| (42, s)));
        app.update();
        let world = app.world_mut();
        world.query::<&Gamepad>().single(world)
    }

    #[test]
    fn first_report_delivers_both_sticks_hat_and_triggers() {
        let mut app = harness();
        let axes = Motion::read(|n| match n {
            0 | 1 => -1.,
            11 | 14 | 15 | 17 | 22 => 1.,
            16 => -1.,
            _ => 0.,
        });
        let pad = step(&mut app, vec![Sample::Motion(axes)]);
        assert_eq!(pad.left_stick(), Vec2::new(-1., 1.));
        assert_eq!(pad.right_stick(), Vec2::new(1., -1.));
        for b in [DPadUp, DPadRight, LeftTrigger2, RightTrigger2] {
            assert!(pad.just_pressed(b));
        }
        assert!(!pad.pressed(DPadDown));
        assert_eq!(button(4), None);
        assert_eq!(button(23), None);
        assert_eq!(button(24), None);
        assert_eq!(button(96), Some(South));
        assert_eq!(button(97), Some(East));
    }

    #[test]
    fn duplicated_key_and_axis_reports_activate_once_and_release() {
        let mut app = harness();
        let held = Sample::Motion(Motion::read(|n| if n == 23 { 1. } else { 0. }));
        let key = button(104).unwrap();
        assert!(step(&mut app, vec![held]).just_pressed(key));
        let pad = step(
            &mut app,
            vec![Sample::Button(key, true), Sample::Button(key, false)],
        );
        assert!(pad.pressed(key));
        assert!(!pad.just_pressed(key));
        assert!(step(&mut app, vec![Sample::Motion(Motion::default())]).just_released(key));
        assert!(step(&mut app, vec![Sample::Button(key, true)]).just_pressed(key));
        assert!(step(&mut app, vec![Sample::Motion(Motion::default())]).pressed(key));
        assert!(step(&mut app, vec![Sample::Cancel]).just_released(key));
    }

    #[test]
    fn hotplug_and_focus_loss_do_not_leave_held_inputs() {
        let mut app = harness();
        app.world_mut().resource_mut::<Frame>().devices = Some(vec![42]);
        assert_eq!(step(&mut app, vec![]).left_stick(), Vec2::ZERO);
        step(
            &mut app,
            vec![
                Sample::Button(South, true),
                Sample::Motion(Motion::read(|_| 1.)),
            ],
        );
        app.world_mut().resource_mut::<Frame>().reset = true;
        let pad = step(&mut app, vec![]);
        assert!(pad.just_released(South));
        assert_eq!(pad.right_stick(), Vec2::ZERO);
        {
            let mut frame = app.world_mut().resource_mut::<Frame>();
            frame.devices = Some(vec![]);
            frame.pending.push((42, Sample::Button(South, false)));
        }
        app.update();
        let world = app.world_mut();
        assert_eq!(world.query::<&Gamepad>().iter(world).count(), 0);
        assert!(step(&mut app, vec![Sample::Button(South, true)]).just_pressed(South));
    }
}
