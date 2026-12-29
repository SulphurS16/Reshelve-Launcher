//! Controllers, through SDL, which knows more of them than anything else and is the same on every system.
//! Only that part of SDL is in the program. It runs on a thread of its own, and only while the launcher is in
//! front: a controller belongs to the game while one runs.

use std::ffi::CStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use sdl3_sys::everything as sdl;

/// A button by its place, as on an Xbox controller. The stick on the left counts as the four directions too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    /// A, or a cross.
    South,
    /// B, or a circle.
    East,
    /// X, or a square.
    West,
    /// Y, or a triangle.
    North,
    LeftShoulder,
    RightShoulder,
    LeftTrigger,
    RightTrigger,
    Start,
    Back,
}

/// What the buttons are called on the controller in hand.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Family {
    #[default]
    Xbox,
    PlayStation,
    Switch,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// A button was pressed, or is held long enough to count again.
    Pressed(Button),
    /// The right stick, up and down from -1 to 1, since the last time.
    Scroll(f32),
    /// Another controller is in use.
    Family(Family),
}

/// Held directions count again after this long, and then this often.
const FIRST: Duration = Duration::from_millis(380);
const AGAIN: Duration = Duration::from_millis(105);
/// How far a stick or a trigger has to go.
const HALF: i16 = 17_000;
const DEAD: i16 = 7_000;

const BUTTONS: [(sdl::SDL_GamepadButton, Button); 12] = [
    (sdl::SDL_GAMEPAD_BUTTON_DPAD_UP, Button::Up),
    (sdl::SDL_GAMEPAD_BUTTON_DPAD_DOWN, Button::Down),
    (sdl::SDL_GAMEPAD_BUTTON_DPAD_LEFT, Button::Left),
    (sdl::SDL_GAMEPAD_BUTTON_DPAD_RIGHT, Button::Right),
    (sdl::SDL_GAMEPAD_BUTTON_SOUTH, Button::South),
    (sdl::SDL_GAMEPAD_BUTTON_EAST, Button::East),
    (sdl::SDL_GAMEPAD_BUTTON_WEST, Button::West),
    (sdl::SDL_GAMEPAD_BUTTON_NORTH, Button::North),
    (sdl::SDL_GAMEPAD_BUTTON_LEFT_SHOULDER, Button::LeftShoulder),
    (sdl::SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER, Button::RightShoulder),
    (sdl::SDL_GAMEPAD_BUTTON_START, Button::Start),
    (sdl::SDL_GAMEPAD_BUTTON_BACK, Button::Back),
];

/// The controllers. Events come while it is awake.
pub struct Pads {
    events: Receiver<Event>,
    awake: Arc<AtomicBool>,
    made_up: Arc<Mutex<Vec<Button>>>,
}

impl Pads {
    /// Starts looking for controllers. `wake` is called when something has happened. `only_made_up`: a test run
    /// has a controller of its own, and the real ones aren't touched.
    pub fn start(only_made_up: bool, wake: impl Fn() + Send + 'static) -> Pads {
        let (give, events) = channel();
        let (awake, made_up) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::new())));
        let (a, m) = (awake.clone(), made_up.clone());
        std::thread::spawn(move || {
            let mut hand = Hand { give, wake: Box::new(wake), made_up: m, only_made_up, open: Vec::new(), held: Vec::new(), family: None, virtual_one: None };
            loop {
                while !a.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(100));
                }
                if !hand.begin() {
                    return;
                }
                while a.load(Ordering::Relaxed) {
                    if !hand.look() {
                        return hand.end();
                    }
                    // Often enough for a short press, and seldom while there is no controller at all.
                    std::thread::sleep(Duration::from_millis(if hand.open.is_empty() { 60 } else { 8 }));
                }
                hand.end();
            }
        });
        Pads { events, awake, made_up }
    }

    /// Whether the launcher is in front and no game runs. Otherwise the controllers are let go.
    pub fn set_awake(&self, on: bool) {
        self.awake.store(on, Ordering::Relaxed);
    }

    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }

    /// Presses a button of the test run's own controller.
    pub fn press(&self, b: Button) {
        self.made_up.lock().unwrap().push(b);
    }
}

struct Hand {
    give: Sender<Event>,
    wake: Box<dyn Fn() + Send>,
    made_up: Arc<Mutex<Vec<Button>>>,
    only_made_up: bool,
    open: Vec<*mut sdl::SDL_Gamepad>,
    held: Vec<(Button, Instant)>,
    family: Option<Family>,
    /// The test run's own controller, and the button on it that is let go next.
    virtual_one: Option<(sdl::SDL_JoystickID, *mut sdl::SDL_Joystick, Option<Button>)>,
}

fn why() -> String {
    unsafe { CStr::from_ptr(sdl::SDL_GetError()) }.to_string_lossy().into_owned()
}

impl Hand {
    fn begin(&mut self) -> bool {
        // SDL has no window here, so it can't tell that the launcher is in front.
        unsafe {
            sdl::SDL_SetHint(sdl::SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
            sdl::SDL_SetHint(sdl::SDL_HINT_NO_SIGNAL_HANDLERS, c"1".as_ptr());
            if self.only_made_up {
                for h in [sdl::SDL_HINT_JOYSTICK_HIDAPI, sdl::SDL_HINT_XINPUT_ENABLED, sdl::SDL_HINT_JOYSTICK_RAWINPUT, sdl::SDL_HINT_JOYSTICK_DIRECTINPUT, sdl::SDL_HINT_JOYSTICK_WGI, sdl::SDL_HINT_JOYSTICK_GAMEINPUT] {
                    sdl::SDL_SetHint(h, c"0".as_ptr());
                }
            }
            if !sdl::SDL_Init(sdl::SDL_INIT_GAMEPAD) {
                eprintln!("no controllers: {}", why());
                return false;
            }
        }
        if self.only_made_up {
            self.attach();
        }
        true
    }

    /// A controller that only this program sees.
    fn attach(&mut self) {
        unsafe {
            let mut about: sdl::SDL_VirtualJoystickDesc = std::mem::zeroed();
            about.version = size_of::<sdl::SDL_VirtualJoystickDesc>() as u32;
            about.r#type = sdl::SDL_JOYSTICK_TYPE_GAMEPAD.0 as u16;
            about.naxes = sdl::SDL_GAMEPAD_AXIS_COUNT.0 as u16;
            about.nbuttons = sdl::SDL_GAMEPAD_BUTTON_COUNT.0 as u16;
            about.name = c"Made up".as_ptr();
            let id = sdl::SDL_AttachVirtualJoystick(&about);
            if id.0 == 0 {
                eprintln!("no made up controller: {}", why());
                return;
            }
            self.virtual_one = Some((id, sdl::SDL_OpenJoystick(id), None));
        }
    }

    /// Looks at every controller once. False when nobody listens any more.
    fn look(&mut self) -> bool {
        self.play_made_up();
        unsafe { sdl::SDL_UpdateGamepads() };
        self.find();
        let (mut now, mut scroll, mut family) = (Vec::new(), 0.0f32, None);
        for g in self.open.iter().copied() {
            let before = now.len();
            for (b, name) in BUTTONS {
                if unsafe { sdl::SDL_GetGamepadButton(g, b) } {
                    now.push(name);
                }
            }
            let axis = |a| unsafe { sdl::SDL_GetGamepadAxis(g, a) };
            let (x, y) = (axis(sdl::SDL_GAMEPAD_AXIS_LEFTX), axis(sdl::SDL_GAMEPAD_AXIS_LEFTY));
            // The direction the stick goes most.
            if x.unsigned_abs().max(y.unsigned_abs()) > HALF.unsigned_abs() {
                now.push(match x.unsigned_abs() > y.unsigned_abs() {
                    true if x > 0 => Button::Right,
                    true => Button::Left,
                    false if y > 0 => Button::Down,
                    false => Button::Up,
                });
            }
            for (a, name) in [(sdl::SDL_GAMEPAD_AXIS_LEFT_TRIGGER, Button::LeftTrigger), (sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER, Button::RightTrigger)] {
                if axis(a) > HALF {
                    now.push(name);
                }
            }
            let right = axis(sdl::SDL_GAMEPAD_AXIS_RIGHTY);
            if right.unsigned_abs() > DEAD.unsigned_abs() {
                scroll = f32::from(right) / 32768.0;
            }
            if now.len() > before {
                family = Some(match unsafe { sdl::SDL_GetGamepadType(g) } {
                    sdl::SDL_GAMEPAD_TYPE_PS3 | sdl::SDL_GAMEPAD_TYPE_PS4 | sdl::SDL_GAMEPAD_TYPE_PS5 => Family::PlayStation,
                    sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_PRO | sdl::SDL_GAMEPAD_TYPE_NINTENDO_SWITCH_JOYCON_PAIR => Family::Switch,
                    _ => Family::Xbox,
                });
            }
        }
        now.dedup();
        let mut news = Vec::new();
        if family.is_some() && family != self.family {
            self.family = family;
            news.extend(family.map(Event::Family));
        }
        self.held.retain(|(b, _)| now.contains(b));
        for b in now {
            match self.held.iter_mut().find(|(h, _)| *h == b) {
                None => {
                    self.held.push((b, Instant::now() + FIRST));
                    news.push(Event::Pressed(b));
                }
                Some((_, next)) if matches!(b, Button::Up | Button::Down | Button::Left | Button::Right) && Instant::now() >= *next => {
                    *next = Instant::now() + AGAIN;
                    news.push(Event::Pressed(b));
                }
                Some(_) => {}
            }
        }
        if scroll != 0.0 {
            news.push(Event::Scroll(scroll));
        }
        let any = !news.is_empty();
        let heard = news.into_iter().all(|n| self.give.send(n).is_ok());
        if any {
            (self.wake)();
        }
        heard
    }

    /// Opens the controllers that have come, and forgets those that are gone.
    fn find(&mut self) {
        unsafe {
            self.open.retain(|g| {
                let there = sdl::SDL_GamepadConnected(*g);
                if !there {
                    sdl::SDL_CloseGamepad(*g);
                }
                there
            });
            let mut n = 0;
            let all = sdl::SDL_GetGamepads(&mut n);
            for i in 0..usize::try_from(n).unwrap_or(0).min(8) {
                let id = *all.add(i);
                if !self.open.iter().any(|g| sdl::SDL_GetGamepadID(*g) == id) {
                    let g = sdl::SDL_OpenGamepad(id);
                    if !g.is_null() {
                        self.open.push(g);
                    }
                }
            }
            sdl::SDL_free(all.cast());
        }
    }

    /// Presses and lets go what a test run asks for, one after the other.
    fn play_made_up(&mut self) {
        let Some((_, stick, down)) = &mut self.virtual_one else { return };
        let set = |b: Button, on: bool| unsafe {
            // A trigger is an axis from one end to the other.
            let trigger = match b {
                Button::LeftTrigger => Some(sdl::SDL_GAMEPAD_AXIS_LEFT_TRIGGER),
                Button::RightTrigger => Some(sdl::SDL_GAMEPAD_AXIS_RIGHT_TRIGGER),
                _ => None,
            };
            if let Some(a) = trigger {
                sdl::SDL_SetJoystickVirtualAxis(*stick, a.0, if on { i16::MAX } else { i16::MIN });
            } else if let Some((n, _)) = BUTTONS.iter().find(|(_, name)| *name == b) {
                sdl::SDL_SetJoystickVirtualButton(*stick, n.0, on);
            }
        };
        if let Some(b) = down.take() {
            return set(b, false);
        }
        let mut wanted = self.made_up.lock().unwrap();
        if wanted.is_empty() {
            return;
        }
        let b = wanted.remove(0);
        set(b, true);
        *down = Some(b);
    }

    fn end(&mut self) {
        self.held.clear();
        unsafe {
            for g in self.open.drain(..) {
                sdl::SDL_CloseGamepad(g);
            }
            if let Some((id, stick, _)) = self.virtual_one.take() {
                sdl::SDL_CloseJoystick(stick);
                sdl::SDL_DetachVirtualJoystick(id);
            }
            sdl::SDL_QuitSubSystem(sdl::SDL_INIT_GAMEPAD);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_made_up_controller_is_heard_while_it_is_awake() {
        let pads = Pads::start(true, || {});
        let wait = |long: u64| {
            std::thread::sleep(Duration::from_millis(long));
            pads.events().collect::<Vec<_>>()
        };
        pads.press(Button::South);
        assert!(wait(300).is_empty(), "asleep, it says nothing");
        pads.set_awake(true);
        assert_eq!(wait(1500), [Event::Family(Family::Xbox), Event::Pressed(Button::South)]);
        for b in [Button::Down, Button::Down, Button::RightShoulder] {
            pads.press(b);
        }
        assert_eq!(wait(400), [Event::Pressed(Button::Down), Event::Pressed(Button::Down), Event::Pressed(Button::RightShoulder)]);
        // Let go and taken up again, as after a game.
        pads.set_awake(false);
        wait(200);
        pads.set_awake(true);
        pads.press(Button::East);
        assert_eq!(wait(1500), [Event::Pressed(Button::East)]);
    }
}
