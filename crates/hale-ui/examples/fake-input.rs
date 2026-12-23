//! Types and moves the mouse inside a KWin that was started with KWIN_WAYLAND_NO_PERMISSION_CHECKS=1.
//! For the tests of the Wayland back end; see tests/wayland.
//!
//! fake-input [down KEY | up KEY | tap KEY | move X Y | click | wait MS]...    (KEY: number of the evdev code)

use std::{env, io, time::Duration};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry::{self, WlRegistry},
};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;

const BTN_LEFT: u32 = 0x110;

struct Nothing;

impl Dispatch<WlRegistry, GlobalListContents> for Nothing {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Nothing: OrgKdeKwinFakeInput);

fn main() -> io::Result<()> {
    let connection = Connection::connect_to_env().map_err(io::Error::other)?;
    let (globals, mut queue) = registry_queue_init::<Nothing>(&connection).map_err(io::Error::other)?;
    let input: OrgKdeKwinFakeInput = globals.bind(&queue.handle(), 4..=4, ()).map_err(io::Error::other)?;
    input.authenticate("hale-ui".to_owned(), "tests".to_owned());
    let mut words = env::args().skip(1);
    let number = |word: Option<String>| -> io::Result<f64> {
        word.and_then(|w| w.parse().ok()).ok_or_else(|| io::Error::other("a number is missing"))
    };
    while let Some(what) = words.next() {
        match what.as_str() {
            "down" => input.keyboard_key(number(words.next())? as u32, 1),
            "up" => input.keyboard_key(number(words.next())? as u32, 0),
            "tap" => {
                let key = number(words.next())? as u32;
                input.keyboard_key(key, 1);
                input.keyboard_key(key, 0);
            }
            "move" => input.pointer_motion_absolute(number(words.next())?, number(words.next())?),
            "click" => {
                input.button(BTN_LEFT, 1);
                input.button(BTN_LEFT, 0);
            }
            "wait" => {
                queue.roundtrip(&mut Nothing).map_err(io::Error::other)?;
                std::thread::sleep(Duration::from_millis(number(words.next())? as u64));
            }
            other => return Err(io::Error::other(format!("what is {other:?}?"))),
        }
    }
    queue.roundtrip(&mut Nothing).map_err(io::Error::other)?;
    Ok(())
}
