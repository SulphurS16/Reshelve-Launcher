//! Every key and controller button of a game, in the port's own file. Some ports have a line for each
//! control with all of its inputs, one has a line for each input with what it does. Everything else in the
//! file stays as it is.

use std::io;
use std::path::Path;

use crate::catalog::{Control, KeyNames, Keys, KeysKind, Port, Row};
use crate::files::write_whole;
use crate::pc_settings;
use crate::words::{fill, say};

/// What a control is given to: a key or mouse button, or a button of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Keys,
    Pad,
}

/// The inputs of a control, each as the file writes it.
pub type Inputs = Vec<String>;

/// Every control's keys and its controller's buttons, in the entry's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bound {
    pub keys: Vec<Inputs>,
    pub pad: Vec<Inputs>,
}

fn split(text: &str) -> Inputs {
    text.split(',').map(str::trim).filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("none")).map(str::to_owned).collect()
}

/// What a control comes with.
fn usual(c: &Control, hand: Hand) -> Inputs {
    split(if hand == Hand::Keys { &c.keys } else { &c.pad })
}

fn line_of(k: &Keys, c: &Control, hand: Hand) -> String {
    (if hand == Hand::Keys { &k.keys } else { &k.buttons }).replace("{}", &c.id)
}

/// The lines a new file has to have from the start: without one of its own, a control whose buttons are others
/// than those it comes with is what an earlier version of the port had.
pub fn said_first(k: &Keys) -> impl Iterator<Item = (String, String)> {
    k.controls.iter().filter(|c| c.unsaid.is_some()).map(|c| (line_of(k, c, Hand::Pad), written(k, &usual(c, Hand::Pad))))
}

/// The buttons every control has in one of a controller's layouts.
fn laid_out(k: &Keys, row: &Row, layout: &str) -> Vec<Inputs> {
    let given = row.sets.get(layout);
    k.controls.iter().map(|c| given.and_then(|g| g.get(&c.id)).map_or_else(|| usual(c, Hand::Pad), |b| split(b))).collect()
}

/// The layout the controller's buttons are in. Nothing where they are a mix of the player's own.
pub fn layout(port: &Port, player: &Path, row: &Row) -> String {
    let Some(k) = &port.keys else { return String::new() };
    let now = read(port, player).pad;
    row.choices.iter().map(|c| &c.0).find(|l| laid_out(k, row, l) == now).cloned().unwrap_or_default()
}

/// Gives the controller's buttons as a layout has them.
pub fn lay_out(port: &Port, player: &Path, row: &Row, layout: &str) -> io::Result<()> {
    let k = port.keys.as_ref().ok_or(io::ErrorKind::NotFound)?;
    if !row.sets.contains_key(layout) {
        return Ok(());
    }
    change(port, k, &player.join(&k.file), Hand::Pad, &read(port, player).pad, &laid_out(k, row, layout))
}

/// Writes the lines of those that are something else now.
fn change(port: &Port, k: &Keys, path: &Path, hand: Hand, before: &[Inputs], now: &[Inputs]) -> io::Result<()> {
    let lines: Vec<(String, String)> = (0..now.len()).filter(|n| now[*n] != before[*n]).map(|n| (line_of(k, &k.controls[n], hand), written(k, &now[n]))).collect();
    pc_settings::put(port, path, &lines.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>())
}

/// Whether a control can have an input of this kind at all.
pub fn takes(k: &Keys, at: usize, hand: Hand) -> bool {
    let c = &k.controls[at];
    match (hand, k.kind) {
        (Hand::Keys, KeysKind::Controls) => !c.keys.is_empty(),
        // Only the left stick's press has no key of its own there.
        (Hand::Keys, KeysKind::Inputs) => !c.keys.is_empty() || c.pad.is_empty(),
        (Hand::Pad, _) => !c.pad.is_empty(),
    }
}

/// A line of a file by inputs, `Shift+Mouse1 = r2       # strong attack`.
fn by_input(line: &str) -> Option<(&str, &str)> {
    let body = line.split('#').next().unwrap_or("").trim();
    body.split_once('=').map(|(a, b)| (a.trim(), b.trim())).filter(|(a, b)| !a.is_empty() && !b.is_empty())
}

/// Reads them all. Without a file, or where it doesn't say anything of a control, they are as they come.
pub fn read(port: &Port, player: &Path) -> Bound {
    let Some(k) = &port.keys else { return Bound::default() };
    let path = player.join(&k.file);
    match k.kind {
        KeysKind::Controls => {
            let of = |hand: Hand| {
                let said = pc_settings::lines(port, &path, &k.controls.iter().map(|c| line_of(k, c, hand)).collect::<Vec<_>>());
                let unsaid = |c: &Control| c.unsaid.as_ref().filter(|_| hand == Hand::Pad && said.is_some()).map_or_else(|| usual(c, hand), |b| split(b));
                k.controls.iter().enumerate().map(|(n, c)| said.as_ref().and_then(|s| s[n].as_ref()).map_or_else(|| unsaid(c), |v| split(v))).collect()
            };
            Bound { keys: of(Hand::Keys), pad: of(Hand::Pad) }
        }
        KeysKind::Inputs => {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lines: Vec<(&str, &str)> = text.lines().filter_map(by_input).filter(|(_, c)| k.controls.iter().any(|o| o.id.eq_ignore_ascii_case(c))).collect();
            let is_pad = |i: &str| k.pad.iter().any(|(n, _)| n.eq_ignore_ascii_case(i));
            let (any_keys, any_pad) = (lines.iter().any(|(i, _)| !is_pad(i)), lines.iter().any(|(i, _)| is_pad(i)));
            let of = |hand: Hand, any: bool| {
                let one = |c: &Control| lines.iter().filter(|(i, t)| is_pad(i) == (hand == Hand::Pad) && t.eq_ignore_ascii_case(&c.id)).map(|(i, _)| (*i).to_owned()).collect::<Inputs>();
                k.controls.iter().map(|c| if any { one(c) } else { usual(c, hand) }).collect()
            };
            Bound { keys: of(Hand::Keys, any_keys), pad: of(Hand::Pad, any_pad) }
        }
    }
}

/// Gives a control one input instead of those it had, or with `slot` only instead of its first or its second
/// one. Whatever else had that input loses it, so that no input does two things. None: the control has none
/// any more.
pub fn give(port: &Port, player: &Path, at: usize, hand: Hand, slot: Option<usize>, input: Option<&str>) -> io::Result<()> {
    let k = port.keys.as_ref().ok_or(io::ErrorKind::NotFound)?;
    let mut now = read(port, player);
    let all = if hand == Hand::Keys { &mut now.keys } else { &mut now.pad };
    let before = all.clone();
    if let Some(i) = input {
        for inputs in all.iter_mut() {
            inputs.retain(|o| !o.eq_ignore_ascii_case(i));
        }
        match slot {
            Some(n) if n < all[at].len() && all[at].len() == before[at].len() => all[at][n] = i.to_owned(),
            Some(_) => all[at].push(i.to_owned()),
            None => all[at] = vec![i.to_owned()],
        }
        // A controller's button that did something else goes to where this one came from, so that nothing
        // is left without a button.
        if hand == Hand::Pad
            && let Some(robbed) = (0..all.len()).find(|n| *n != at && all[*n].is_empty() && !before[*n].is_empty())
        {
            all[robbed] = before[at].iter().filter(|o| !o.eq_ignore_ascii_case(i)).cloned().collect();
        }
    } else if let Some(n) = slot {
        if n < all[at].len() {
            all[at].remove(n);
        }
    } else {
        all[at].clear();
    }
    let path = player.join(&k.file);
    match k.kind {
        KeysKind::Controls => change(port, k, &path, hand, &before, all),
        KeysKind::Inputs => write_whole(&path, by_inputs(k, &std::fs::read_to_string(&path).unwrap_or_default(), &now, hand).as_bytes()),
    }
}

/// A control's inputs in one line. A file that needs a word for none gets it.
fn written(k: &Keys, inputs: &Inputs) -> String {
    if inputs.is_empty() && k.names == KeyNames::Sotc { "none".into() } else { inputs.join(", ") }
}

/// The file by inputs, with everything before its first input as it was.
fn by_inputs(k: &Keys, text: &str, now: &Bound, changed: Hand) -> String {
    let is = |i: &str| k.pad.iter().any(|(n, _)| n.eq_ignore_ascii_case(i));
    let known = |l: &str| by_input(l).is_some_and(|(_, c)| k.controls.iter().any(|o| o.id.eq_ignore_ascii_case(c)));
    let text = if text.trim().is_empty() { k.head.trim_start() } else { text };
    let mut out: String = text.lines().take_while(|l| !known(l)).flat_map(|l| [l, "\n"]).collect();
    // A remark behind an input stays with it.
    let remark = |input: &str, control: &str| text.lines().find(|l| by_input(l).is_some_and(|(i, c)| i.eq_ignore_ascii_case(input) && c.eq_ignore_ascii_case(control))).and_then(|l| l.find('#').map(|at| l[at..].trim_end().to_owned()));
    let mut put = |input: &str, control: &str| {
        let line = format!("{input} = {control}");
        out.push_str(&match remark(input, control) {
            Some(r) => format!("{line:<24}{r}\n"),
            None => format!("{line}\n"),
        });
    };
    for (c, inputs) in k.controls.iter().zip(&now.keys) {
        inputs.iter().for_each(|i| put(i, &c.id));
    }
    let had = text.lines().filter_map(by_input).any(|(i, _)| is(i));
    if had || changed == Hand::Pad {
        for (c, inputs) in k.controls.iter().zip(&now.pad) {
            inputs.iter().for_each(|i| put(i, &c.id));
        }
    }
    out
}

/// All of them as they come.
pub fn reset(port: &Port, player: &Path) -> io::Result<()> {
    let k = port.keys.as_ref().ok_or(io::ErrorKind::NotFound)?;
    let path = player.join(&k.file);
    if !path.is_file() {
        return Ok(());
    }
    match k.kind {
        KeysKind::Controls => {
            let names: Vec<String> = [Hand::Keys, Hand::Pad].iter().flat_map(|h| k.controls.iter().map(|c| line_of(k, c, *h))).collect();
            pc_settings::take(port, &path, &names.iter().map(String::as_str).collect::<Vec<_>>())?;
            let first: Vec<(String, String)> = said_first(k).collect();
            if first.is_empty() { Ok(()) } else { pc_settings::put(port, &path, &first.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect::<Vec<_>>()) }
        }
        KeysKind::Inputs => {
            let of = |h| k.controls.iter().map(|c| usual(c, h)).collect();
            let as_they_come = Bound { keys: of(Hand::Keys), pad: of(Hand::Pad) };
            let text: String = std::fs::read_to_string(&path)?.lines().filter(|l| !by_input(l).is_some_and(|(i, _)| k.pad.iter().any(|(n, _)| n.eq_ignore_ascii_case(i)))).flat_map(|l| [l, "\n"]).collect();
            write_whole(&path, by_inputs(k, &text, &as_they_come, Hand::Keys).as_bytes())
        }
    }
}

/// A key as the launcher's window knows it: its code in Windows, by which games name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Letter(char),
    /// F1 to F24.
    Function(u8),
    Named(&'static str),
    /// 0 to 9 on the number pad.
    Pad(u8),
    Mouse(u8),
    WheelUp,
    WheelDown,
}

/// The names of keys as the three kinds of files have them, and what the player reads. An empty one isn't
/// known there.
const NAMES: [(&str, &str, &str, &str); 36] = [
    // The launcher's own name, Regaliant's, SOTC's and TLG's, Second Son's.
    ("Space", "Space", "Space", "Space"),
    ("Enter", "Enter", "Enter", "Enter"),
    ("Esc", "Esc", "Escape", "Escape"),
    ("Tab", "Tab", "Tab", "Tab"),
    ("Backspace", "Backspace", "Backspace", "Backspace"),
    ("Up Arrow", "Up", "Up", "Up"),
    ("Down Arrow", "Down", "Down", "Down"),
    ("Left Arrow", "Left", "Left", "Left"),
    ("Right Arrow", "Right", "Right", "Right"),
    ("Shift", "Shift", "Shift", "Shift"),
    ("Ctrl", "Ctrl", "Ctrl", "Ctrl"),
    ("Alt", "Alt", "Alt", "Alt"),
    ("Left Shift", "LShift", "LShift", "LeftShift"),
    ("Right Shift", "RShift", "RShift", "RightShift"),
    ("Left Ctrl", "LCtrl", "LCtrl", "LeftCtrl"),
    ("Right Ctrl", "RCtrl", "RCtrl", "RightCtrl"),
    ("Left Alt", "LAlt", "LAlt", "LeftAlt"),
    ("Right Alt", "RAlt", "RAlt", "RightAlt"),
    ("Insert", "Insert", "Insert", "Insert"),
    ("Delete", "Delete", "Delete", "Delete"),
    ("Home", "Home", "Home", "Home"),
    ("End", "End", "End", "End"),
    ("Page Up", "PageUp", "PageUp", "PageUp"),
    ("Page Down", "PageDown", "PageDown", "PageDown"),
    ("Caps Lock", "CapsLock", "CapsLock", "CapsLock"),
    ("-", "Minus", "Minus", "Minus"),
    ("=", "Equals", "Equals", "Equals"),
    ("[", "LBracket", "LBracket", "LeftBracket"),
    ("]", "RBracket", "RBracket", "RightBracket"),
    (";", "Semicolon", "Semicolon", "Semicolon"),
    ("'", "Quote", "Quote", "Quote"),
    (",", "Comma", "Comma", "Comma"),
    (".", "Period", "Period", "Period"),
    ("/", "Slash", "Slash", "Slash"),
    ("\\", "Backslash", "Backslash", "Backslash"),
    ("`", "Grave", "Grave", "Grave"),
];

fn column(names: KeyNames, row: &(&'static str, &'static str, &'static str, &'static str)) -> &'static str {
    match names {
        KeyNames::Regaliant => row.1,
        KeyNames::Sotc => row.2,
        KeyNames::Iss => row.3,
    }
}

/// What a file calls a key. None where its game doesn't take it.
pub fn name(names: KeyNames, key: Key) -> Option<String> {
    Some(match key {
        Key::Letter(c) => c.to_ascii_uppercase().to_string(),
        Key::Function(n) => format!("F{n}"),
        Key::Pad(n) => format!("Numpad{n}"),
        Key::Named(n) => column(names, NAMES.iter().find(|r| r.0 == n)?).to_owned(),
        Key::Mouse(n) if names == KeyNames::Sotc && n <= 3 => ["MouseLeft", "MouseRight", "MouseMiddle"].get(usize::from(n).checked_sub(1)?)?.to_string(),
        Key::Mouse(n) => format!("Mouse{n}"),
        Key::WheelUp => "WheelUp".into(),
        Key::WheelDown => "WheelDown".into(),
    })
}

/// Whether the file takes an input together with Shift, Ctrl or Alt.
pub fn with_modifiers(names: KeyNames) -> bool {
    names != KeyNames::Sotc
}

/// An input of a file as the player reads it. `sign` says what stands on a key on the player's own keyboard,
/// for files that name keys by their place.
pub fn called(k: &Keys, input: &str, sign: &dyn Fn(char) -> Option<char>) -> String {
    if let Some((_, n)) = k.pad.iter().find(|(n, _)| n.eq_ignore_ascii_case(input)) {
        return say(n);
    }
    if let Some((m, rest)) = ["Shift+", "Ctrl+", "Alt+"].iter().find_map(|m| input.get(..m.len()).filter(|s| s.eq_ignore_ascii_case(m)).map(|_| (&m[..m.len() - 1], &input[m.len()..]))) {
        return format!("{}+{}", say(m), called(k, rest, sign));
    }
    let low = input.to_ascii_lowercase();
    let mouse = match low.as_str() {
        "mouse1" | "mouseleft" => Some("Left Mouse Button"),
        "mouse2" | "mouseright" => Some("Right Mouse Button"),
        "mouse3" | "mousemiddle" => Some("Middle Mouse Button"),
        "mouse4" => Some("Mouse Button 4"),
        "mouse5" => Some("Mouse Button 5"),
        "wheelup" => Some("Wheel Up"),
        "wheeldown" => Some("Wheel Down"),
        _ => None,
    };
    if let Some(m) = mouse {
        return say(m);
    }
    if let Some(n) = low.strip_prefix("numpad") {
        return fill("Numpad {}", &[&input[input.len() - n.len()..]]);
    }
    let mut letters = input.chars();
    if let (Some(c), None) = (letters.next(), letters.next()) {
        let own = Some(c).filter(|_| k.names == KeyNames::Iss).and_then(sign);
        return own.unwrap_or(c).to_uppercase().to_string();
    }
    NAMES.iter().find(|r| column(k.names, r).eq_ignore_ascii_case(input)).map_or_else(|| input.to_owned(), |r| say(r.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str) -> Port {
        crate::catalog::load().into_iter().find(|p| p.id == id).unwrap()
    }

    fn at(p: &Port, id: &str) -> usize {
        p.keys.as_ref().unwrap().controls.iter().position(|c| c.id == id).unwrap()
    }

    #[test]
    fn an_input_does_one_thing_only() {
        let dir = std::env::temp_dir().join(format!("launcher-keys-{}", std::process::id()));
        for (id, jump, other, key) in [("iss", "jump", "melee", "F"), ("sotc", "cross", "square", "F"), ("tlg", "triangle", "square", "F")] {
            _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let p = port(id);
            let (jump, other) = (at(&p, jump), at(&p, other));
            assert!(read(&p, &dir).keys[other].contains(&key.to_owned()), "{id}");
            give(&p, &dir, jump, Hand::Keys, None, Some(key)).unwrap();
            let now = read(&p, &dir);
            assert_eq!(now.keys[jump], [key], "{id}");
            assert!(!now.keys[other].contains(&key.to_owned()), "{id}");
            // A button changes places with the one that had it.
            let (a, b) = (read(&p, &dir).pad[jump][0].clone(), read(&p, &dir).pad[other][0].clone());
            give(&p, &dir, jump, Hand::Pad, None, Some(&b)).unwrap();
            let now = read(&p, &dir);
            assert_eq!((&now.pad[jump], &now.pad[other]), (&vec![b], &vec![a]), "{id}");
            // A second key beside the first, another one instead of the first, and only one of them gone.
            give(&p, &dir, jump, Hand::Keys, Some(1), Some("J")).unwrap();
            assert_eq!(read(&p, &dir).keys[jump], [key, "J"], "{id}");
            give(&p, &dir, jump, Hand::Keys, Some(0), Some("K")).unwrap();
            assert_eq!(read(&p, &dir).keys[jump], ["K", "J"], "{id}");
            give(&p, &dir, jump, Hand::Keys, Some(0), None).unwrap();
            assert_eq!(read(&p, &dir).keys[jump], ["J"], "{id}");
            give(&p, &dir, jump, Hand::Keys, None, None).unwrap();
            assert!(read(&p, &dir).keys[jump].is_empty(), "{id}");
            reset(&p, &dir).unwrap();
            assert_eq!(read(&p, &dir), read(&p, &dir.join("nowhere")), "{id}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The Last Guardian since 0.9.0: who has a file without a word about the buttons has played before and keeps
    /// those of the PS4. A new player has others, which the first line written must not take away.
    #[test]
    fn a_new_file_keeps_the_buttons_it_comes_with() {
        let dir = std::env::temp_dir().join(format!("launcher-layout-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = port("tlg");
        let (row, jump, crouch) = (p.row("Controller Layout").unwrap(), at(&p, "triangle"), at(&p, "cross"));
        let now = || (layout(&p, &dir, row), read(&p, &dir).pad[jump].clone(), read(&p, &dir).pad[crouch].clone());
        let is = |l: &str, a: &str, b: &str| (l.to_owned(), vec![a.to_owned()], vec![b.to_owned()]);
        assert_eq!(now(), is("modern", "A", "B"));
        pc_settings::write(&p, &dir, "mouse_sensitivity_x", "1.5").unwrap();
        assert_eq!(now(), is("modern", "A", "B"));
        assert!(std::fs::read_to_string(dir.join("input.txt")).unwrap().contains("pad_triangle = A"));
        reset(&p, &dir).unwrap();
        assert_eq!(now(), is("modern", "A", "B"));
        // An earlier version's file, which has no word about them.
        std::fs::write(dir.join("input.txt"), "ls_up = W\nmouse_sensitivity_x = 1.5\n").unwrap();
        assert_eq!(now(), is("ps4", "Y", "A"));
        give(&p, &dir, jump, Hand::Keys, None, Some("J")).unwrap();
        assert_eq!(now(), is("ps4", "Y", "A"));
        // From one to the other, and a mix of the player's own.
        pc_settings::write(&p, &dir, row.id(), "modern").unwrap();
        assert_eq!(now(), is("modern", "A", "B"));
        give(&p, &dir, jump, Hand::Pad, None, Some("RB")).unwrap();
        assert_eq!(layout(&p, &dir, row), "");
        pc_settings::write(&p, &dir, row.id(), "ps4").unwrap();
        assert_eq!(now(), is("ps4", "Y", "A"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_by_inputs_stays_whole() {
        let dir = std::env::temp_dir().join(format!("launcher-inputs-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = port("regaliant");
        let (roll, attack, strong) = (at(&p, "circle"), at(&p, "r1"), at(&p, "r2"));
        // Without a file the first change writes all of them.
        give(&p, &dir, roll, Hand::Keys, None, Some("X")).unwrap();
        let file = dir.join("controls.txt");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# The keys and buttons") && text.contains("mouse_look = 1\n") && text.contains("X = circle\n") && text.contains("W = ls_up\n") && !text.contains("Space = circle") && !text.contains("PadA"), "{text}");
        // What the player wrote stays, with the remarks.
        std::fs::write(&file, "# mine\nmouse_look = 0\n\nMouse1 = r1             # attack\nShift+Mouse1 = r2\nW = ls_up\n").unwrap();
        give(&p, &dir, strong, Hand::Keys, None, Some("Mouse1")).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "# mine\nmouse_look = 0\n\nW = ls_up\nMouse1 = r2\n");
        assert!(read(&p, &dir).keys[attack].is_empty());
        give(&p, &dir, attack, Hand::Pad, None, Some("PadA")).unwrap();
        let now = read(&p, &dir);
        assert_eq!((now.pad[attack].clone(), now.pad[at(&p, "cross")].clone(), now.pad[strong].clone()), (vec!["PadA".to_owned()], vec!["PadRB".to_owned()], vec!["PadRT".to_owned()]));
        reset(&p, &dir).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# mine\nmouse_look = 0\n\n") && text.contains("Space = circle\n") && !text.contains("Pad"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keys_have_names_players_read() {
        let (iss, des, sotc) = (port("iss"), port("regaliant"), port("sotc"));
        let none = |_: char| None;
        let of = |p: &Port, i: &str| called(p.keys.as_ref().unwrap(), i, &none);
        assert_eq!([of(&iss, "Shift+Mouse2"), of(&iss, "LeftCtrl"), of(&des, "LAlt"), of(&sotc, "MouseLeft"), of(&sotc, "DpadUp"), of(&des, "PadMenu"), of(&iss, "Numpad7")], ["Shift+Right Mouse Button", "Left Ctrl", "Left Alt", "Left Mouse Button", "D-pad Up", "Menu", "Numpad 7"].map(String::from));
        assert_eq!(called(iss.keys.as_ref().unwrap(), "W", &|c| (c == 'W').then_some('z')), "Z");
        assert_eq!([name(KeyNames::Sotc, Key::Mouse(1)), name(KeyNames::Iss, Key::Named("Left Shift")), name(KeyNames::Regaliant, Key::Named("Esc")), name(KeyNames::Iss, Key::Letter('q'))], ["MouseLeft", "LeftShift", "Esc", "Q"].map(|s| Some(s.to_owned())));
        // Every key an entry names is known.
        for p in crate::catalog::load() {
            let k = p.keys.as_ref().unwrap();
            for c in &k.controls {
                for i in split(&c.keys) {
                    let bare = i.rsplit('+').next().unwrap();
                    let known = bare.len() == 1 || bare.starts_with("Mouse") || bare.starts_with("Wheel") || bare.starts_with('F') && bare[1..].parse::<u8>().is_ok() || NAMES.iter().any(|r| column(k.names, r) == bare);
                    assert!(known, "{}: {i}", p.id);
                }
            }
        }
    }
}
