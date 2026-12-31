#![allow(
    unsafe_code,
    reason = "the system offers Accessibility and keyboard events only as C functions"
)]

use std::ffi::{c_int, c_void};
use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::ptr;
use std::thread::sleep;
use std::time::{Duration, Instant};

use core_foundation::array::CFArray;
use core_foundation::base::{CFRelease, CFType, CFTypeID, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::{CFDictionary, CFDictionaryRef};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::NSString;
use viiiv_aivoice2::Failure;

use crate::app::{App, Element, Result, Role, Screen};

const BUNDLE_ID: &str = "jp.ai-j.AIVoice2";
/// Flutter describes its screen only while an assistive app sets this. It breaks the first conversion of a
/// Japanese input method in an empty field meanwhile (flutter/flutter#194199), so it must not stay on
/// unless it was on before.
const ENHANCED: &str = "AXEnhancedUserInterface";
/// The window alone has at most 8, and the smallest dialog of the app more than this.
const MIN_ELEMENTS: usize = 12;
const MAX_ELEMENTS: usize = 5_000;
const OPEN_LIMIT: Duration = Duration::from_secs(5);
const OPEN_ATTEMPT: Duration = Duration::from_millis(1_500);
const POLL: Duration = Duration::from_millis(50);
const SWITCH: Duration = Duration::from_millis(200);
const ANSWER_LIMIT_SECONDS: f32 = 5.0;
const KEY_PAUSE: Duration = Duration::from_millis(20);
/// The app drops what does not fit into one key event.
const UNITS_PER_KEY: usize = 18;
const KEY_A: u16 = 0;
const KEY_RETURN: u16 = 36;
const KEY_COMMAND: u16 = 55;
/// The flag of the command key, and that it is the left one.
const COMMAND: u64 = 0x10_0008;
const GUARD: &str = "guard";

type AxElement = *const c_void;
type Event = *mut c_void;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementCreateApplication(pid: c_int) -> AxElement;
    fn AXUIElementSetMessagingTimeout(element: AxElement, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: AxElement,
        name: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(element: AxElement, name: CFStringRef, value: CFTypeRef)
    -> i32;
    fn AXUIElementPerformAction(element: AxElement, name: CFStringRef) -> i32;
    fn CGSessionCopyCurrentDictionary() -> CFDictionaryRef;
    fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, is_down: bool) -> Event;
    fn CGEventSetFlags(event: Event, flags: u64);
    fn CGEventKeyboardSetUnicodeString(event: Event, length: usize, units: *const u16);
    fn CGEventPostToPid(pid: c_int, event: Event);
}

/// An element of another app.
#[derive(Clone)]
struct Node(CFType);

impl Node {
    fn of_app(pid: c_int) -> Self {
        // SAFETY: the function takes any number and returns a new object, which the wrapper releases.
        let app = unsafe { CFType::wrap_under_create_rule(AXUIElementCreateApplication(pid)) };
        // SAFETY: the element is alive.
        unsafe { AXUIElementSetMessagingTimeout(app.as_CFTypeRef(), ANSWER_LIMIT_SECONDS) };
        Self(app)
    }

    fn get(&self, name: &str) -> Option<CFType> {
        let name = CFString::new(name);
        let mut value = ptr::null();
        // SAFETY: both objects are alive, and `value` is written only on success.
        let status = unsafe {
            AXUIElementCopyAttributeValue(
                self.0.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                &raw mut value,
            )
        };
        // SAFETY: a value that was copied is ours to release.
        (status == 0 && !value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
    }

    fn set(&self, name: &str, value: bool) -> i32 {
        let name = CFString::new(name);
        let value = CFBoolean::from(value);
        // SAFETY: all objects are alive.
        unsafe {
            AXUIElementSetAttributeValue(
                self.0.as_CFTypeRef(),
                name.as_concrete_TypeRef(),
                value.as_CFTypeRef(),
            )
        }
    }

    fn press(&self) -> Result<()> {
        let name = CFString::from_static_string("AXPress");
        // SAFETY: both objects are alive.
        let status =
            unsafe { AXUIElementPerformAction(self.0.as_CFTypeRef(), name.as_concrete_TypeRef()) };
        if status == 0 {
            Ok(())
        } else {
            Err(Failure::UnknownScreen)
        }
    }

    fn text(&self, name: &str) -> String {
        let text = self.get(name).and_then(|it| it.downcast::<CFString>());
        text.map(|it| it.to_string()).unwrap_or_default()
    }

    fn is(&self, name: &str) -> bool {
        self.get(name).is_some_and(|it| is_true(&it))
    }

    fn nodes(&self, name: &str) -> Vec<Self> {
        let Some(list) = self.get(name).and_then(|it| it.downcast::<CFArray>()) else {
            return Vec::new();
        };
        // SAFETY: the items of an array of the system are objects, and each is retained before the array goes.
        let items = list
            .iter()
            .map(|it| unsafe { CFType::wrap_under_get_rule(*it) });
        items.filter_map(Self::of).collect()
    }

    fn node(&self, name: &str) -> Option<Self> {
        self.get(name).and_then(Self::of)
    }

    fn of(value: CFType) -> Option<Self> {
        // SAFETY: the function only returns a number.
        (value.type_of() == unsafe { AXUIElementGetTypeID() }).then_some(Self(value))
    }

    fn element(&self, depth: usize) -> Element {
        let role = match &*self.text("AXRole") {
            "AXButton" => Some(Role::Button),
            "AXTextField" | "AXTextArea" => Some(Role::Field),
            "AXImage" => Some(Role::Image),
            "AXStaticText" => Some(Role::Text),
            "AXSheet" => Some(Role::Sheet),
            _ => None,
        };
        let is_field = role == Some(Role::Field);
        let names: &[&str] = match role {
            Some(Role::Text) => &["AXValue", "AXTitle", "AXDescription"],
            Some(Role::Button | Role::Image) => &["AXTitle", "AXDescription"],
            Some(Role::Field | Role::Sheet) | None => &[],
        };
        let mut labels = names.iter().map(|name| self.text(name));
        let label = labels.find(|it| !it.is_empty()).unwrap_or_default();
        Element {
            role,
            depth,
            // The Host passes on no control characters.
            label: label.replace(char::is_control, " ").trim().to_owned(),
            value: if is_field {
                self.text("AXValue")
            } else {
                String::new()
            },
            is_focused: is_field && self.is("AXFocused"),
        }
    }
}

/// Leaves the description of the screen as it was, however this program ends.
struct Enhanced {
    app: Node,
    /// Such as for VoiceOver.
    was_on: bool,
    /// Another process of this program. It does the same once this one is gone, even if it was killed.
    guard: Child,
}

impl Enhanced {
    fn start(app: Node, pid: c_int) -> io::Result<Self> {
        use std::os::unix::process::CommandExt;

        let was_on = app.is(ENHANCED);
        let guard = Command::new(std::env::current_exe()?)
            .args([GUARD, &pid.to_string(), &was_on.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // What a terminal sends to stop this one must not reach it.
            .process_group(0)
            .spawn()?;
        Ok(Self { app, was_on, guard })
    }

    /// The app may say that it has failed although it has not, so the elements tell.
    fn set(&self, is_on: bool) {
        self.app.set(ENHANCED, is_on);
    }
}

impl Drop for Enhanced {
    fn drop(&mut self) {
        self.set(self.was_on);
        drop(self.guard.stdin.take());
        let _ = self.guard.wait();
    }
}

/// The app to look after and what to leave it with, if this is the other process.
pub(crate) fn guarded(args: &[String]) -> Option<(c_int, bool)> {
    match args {
        [task, pid, was_on] if task == GUARD => Some((pid.parse().ok()?, was_on.parse().ok()?)),
        _ => None,
    }
}

/// Waits until the process that has started this one is gone.
pub(crate) fn guard(pid: c_int, was_on: bool) {
    let _ = io::stdin().read_to_end(&mut Vec::new());
    Node::of_app(pid).set(ENHANCED, was_on);
}

pub(crate) struct Mac {
    pid: c_int,
    app: Node,
    enhanced: Enhanced,
    /// Of the last screen.
    nodes: Vec<Node>,
    deadline: Instant,
}

impl Mac {
    /// Changes nothing in the app if this fails.
    pub(crate) fn open() -> Result<Self> {
        let pid = find_app().ok_or(Failure::NotRunning)?;
        if is_locked() {
            return Err(Failure::Locked);
        }
        // SAFETY: the function takes nothing and returns a number.
        if unsafe { AXIsProcessTrusted() } == 0 {
            return Err(Failure::NotTrusted);
        }
        let app = Node::of_app(pid);
        window(&app)?;
        let enhanced = Enhanced::start(app.clone(), pid).map_err(|_| Failure::File)?;
        enhanced.set(true);
        let mut mac = Self {
            pid,
            app,
            enhanced,
            nodes: Vec::new(),
            deadline: Instant::now() + OPEN_LIMIT,
        };
        while !mac.is_described(OPEN_ATTEMPT)? {
            if Instant::now() >= mac.deadline {
                return Err(Failure::UnknownScreen);
            }
            mac.switch();
        }
        Ok(mac)
    }

    fn is_described(&mut self, limit: Duration) -> Result<bool> {
        let start = Instant::now();
        while start.elapsed() < limit {
            if self.screen()?.elements.len() >= MIN_ELEMENTS {
                return Ok(true);
            }
            sleep(POLL);
        }
        Ok(false)
    }

    fn switch(&self) {
        self.enhanced.set(false);
        sleep(SWITCH);
        self.enhanced.set(true);
    }

    fn at(&self, index: usize) -> Result<&Node> {
        self.nodes.get(index).ok_or(Failure::UnknownScreen)
    }

    /// Goes to the app itself, whichever app is in front.
    fn key(&self, key: u16, is_down: bool, flags: u64, text: &[u16]) -> Result<()> {
        // SAFETY: no source means a new state of the keyboard. The event is checked, used and released here,
        // and the system copies the text.
        unsafe {
            let event = CGEventCreateKeyboardEvent(ptr::null(), key, is_down);
            if event.is_null() {
                return Err(Failure::NotTyped);
            }
            // Otherwise it has the keys that a person holds down.
            CGEventSetFlags(event, flags);
            if !text.is_empty() {
                CGEventKeyboardSetUnicodeString(event, text.len(), text.as_ptr());
            }
            CGEventPostToPid(self.pid, event);
            CFRelease(event);
        }
        sleep(KEY_PAUSE);
        Ok(())
    }
}

impl App for Mac {
    fn screen(&mut self) -> Result<Screen> {
        let window = window(&self.app)?;
        let title = window.text("AXTitle");
        let mut elements = Vec::new();
        self.nodes.clear();
        let mut left = vec![(window, 0)];
        while let Some((node, depth)) = left.pop() {
            if elements.len() == MAX_ELEMENTS {
                return Err(Failure::UnknownScreen);
            }
            let children = node.nodes("AXChildren").into_iter().rev();
            left.extend(children.map(|child| (child, depth + 1)));
            elements.push(node.element(depth));
            self.nodes.push(node);
        }
        Ok(Screen { title, elements })
    }

    fn renew(&mut self) -> Result<()> {
        self.switch();
        self.is_described(OPEN_ATTEMPT).map(|_| ())
    }

    fn press(&mut self, index: usize) -> Result<()> {
        self.at(index)?.press()
    }

    fn focus(&mut self, index: usize) -> Result<()> {
        self.at(index)?.set("AXFocused", true);
        Ok(())
    }

    fn replace_text(&mut self, text: &str) -> Result<()> {
        // The app ignores ⌘A unless the command key itself goes down and up.
        self.key(KEY_COMMAND, true, COMMAND, &[])?;
        self.key(KEY_A, true, COMMAND, &[])?;
        self.key(KEY_A, false, COMMAND, &[])?;
        self.key(KEY_COMMAND, false, 0, &[])?;
        sleep(KEY_PAUSE * 3);
        for units in key_texts(text) {
            self.key(KEY_A, true, 0, &units)?;
            self.key(KEY_A, false, 0, &[])?;
        }
        Ok(())
    }

    fn press_return(&mut self) -> Result<()> {
        self.key(KEY_RETURN, true, 0, &[])?;
        self.key(KEY_RETURN, false, 0, &[])
    }

    fn choose(&mut self, path: &[&str]) -> Result<bool> {
        let Some(mut item) = self.app.node("AXMenuBar") else {
            return Ok(false);
        };
        for title in path {
            let children = item.nodes("AXChildren").into_iter();
            // The items of a menu are in a list of their own.
            let mut items = children.flat_map(|child| {
                if child.text("AXRole") == "AXMenu" {
                    child.nodes("AXChildren")
                } else {
                    vec![child]
                }
            });
            match items.find(|it| it.text("AXTitle") == *title) {
                Some(found) => item = found,
                None => return Ok(false),
            }
        }
        if !item.is("AXEnabled") {
            return Ok(false);
        }
        item.press()?;
        Ok(true)
    }

    fn wait(&mut self, time: Duration) -> Result<()> {
        if Instant::now() + time >= self.deadline {
            return Err(Failure::TimedOut);
        }
        sleep(time);
        Ok(())
    }

    fn allow(&mut self, time: Duration) {
        self.deadline = Instant::now() + time;
    }
}

/// Apps give a truth value as a number too.
fn is_true(value: &CFType) -> bool {
    let number = value.downcast::<CFNumber>().and_then(|it| it.to_i32());
    let boolean = value.downcast::<CFBoolean>().map(Into::into);
    boolean.unwrap_or(number.is_some_and(|it| it != 0))
}

/// Characters stay whole.
fn key_texts(text: &str) -> Vec<Vec<u16>> {
    let mut keys = vec![Vec::new()];
    for character in text.chars() {
        let mut units = [0; 2];
        let units = character.encode_utf16(&mut units);
        if keys
            .last()
            .is_some_and(|it| it.len() + units.len() > UNITS_PER_KEY)
        {
            keys.push(Vec::new());
        }
        if let Some(last) = keys.last_mut() {
            last.extend_from_slice(units);
        }
    }
    keys
}

fn find_app() -> Option<c_int> {
    let id = NSString::from_str(BUNDLE_ID);
    let apps = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
    apps.firstObject().map(|app| app.processIdentifier())
}

fn is_locked() -> bool {
    // SAFETY: the function returns nothing or a dictionary that is ours to release.
    let session = unsafe {
        let session = CGSessionCopyCurrentDictionary();
        (!session.is_null())
            .then(|| CFDictionary::<CFString, CFType>::wrap_under_create_rule(session))
    };
    let key = CFString::from_static_string("CGSSessionScreenIsLocked");
    let locked = session.map(|session| session.find(&key).is_some_and(|it| is_true(&it)));
    // Without a session, nobody is logged in at the screen.
    locked.unwrap_or(true)
}

/// The system tells of no windows on other spaces, nor of any while the screen is locked.
fn window(app: &Node) -> Result<Node> {
    let mut windows = app.nodes("AXWindows").into_iter();
    let window = windows.find(|it| it.text("AXSubrole") == "AXStandardWindow");
    match window {
        Some(window) if !window.is("AXMinimized") && !app.is("AXHidden") => Ok(window),
        _ if is_locked() => Err(Failure::Locked),
        _ if find_app().is_none() => Err(Failure::NotRunning),
        _ => Err(Failure::OutOfSight),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_is_typed_in_parts_without_breaking_characters() {
        let text = "あ".repeat(17) + "😀い";
        let keys = key_texts(&text);
        assert_eq!(keys.iter().map(Vec::len).collect::<Vec<_>>(), [17, 3]);
        assert_eq!(String::from_utf16(&keys.concat()).unwrap(), text);
    }

    /// Changes only what the app tells assistive apps, so it also works while the screen is locked.
    #[test]
    #[ignore = "needs A.I.VOICE2"]
    fn the_real_app_is_left_as_it_was() {
        let pid = find_app().unwrap();
        let app = Node::of_app(pid);
        for was_on in [true, false] {
            app.set(ENHANCED, was_on);
            let enhanced = Enhanced::start(app.clone(), pid).unwrap();
            enhanced.set(!was_on);
            assert_eq!(app.is(ENHANCED), !was_on);
            drop(enhanced);
            assert_eq!(app.is(ENHANCED), was_on);
        }
    }
}
