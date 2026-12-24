//! Stands in for the system service in tests: offers requests to the approval screen, answers like the
//! real one and writes down everything it hears.
//!
//! fake-haled SOCKET FIFO    then, in the fifo, one command per line:
//!     pending [ITEMS]       the requests that are waiting now, as JSON
//!     lock UID / unlock     keeps the requests back until the password of this person was right
//!     show                  asks for the screen
//!     mute / speak          hears but does not answer any more

use serde_json::{Value, json};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    process::Command,
    sync::{Arc, Mutex},
    thread,
};

#[derive(Default)]
struct World {
    pending: Vec<Value>,
    screens: Vec<UnixStream>,
    mute: bool,
    locked: Option<u32>,
}

impl World {
    fn tell(&mut self, line: &Value) {
        self.screens.retain_mut(|s| writeln!(s, "{line}").is_ok());
    }

    fn announce(&mut self) {
        let line = match self.locked {
            Some(uid) => json!({"ev": "pending", "items": [], "locked": {"uid": uid, "count": self.pending.len()}}),
            None => json!({"ev": "pending", "items": self.pending}),
        };
        self.tell(&line);
    }

    fn answer(&mut self, order: &Value) {
        if order["op"] == "reveal" {
            self.locked = self.locked.filter(|uid| order["uid"] != *uid);
            return self.announce();
        }
        let good = |p: &Value| p["id"] == order["id"] && (order["op"] == "refuse" || p["hash"] == order["hash"]);
        let ok = self.pending.iter().any(good);
        let text = match (ok, order["op"] == "approve") {
            (true, true) => json!({"tr": "Onayladın, yapılıyor.", "en": "Approved, working on it."}),
            (true, false) => json!({"tr": "Tamam, hiçbir şey değişmedi.", "en": "All right, nothing was changed."}),
            _ => json!({"tr": "Bu istek artık beklemiyor.", "en": "This request is not waiting any more."}),
        };
        if ok {
            self.pending.retain(|p| p["id"] != order["id"]);
        }
        self.tell(&json!({"ev": "result", "id": order["id"], "ok": ok, "text": text}));
        self.announce();
    }
}

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [socket, fifo] = args.as_slice() else {
        return Err(io::Error::other("usage: fake-haled SOCKET FIFO"));
    };
    let _ = (fs::remove_file(socket), fs::remove_file(fifo));
    if !Command::new("mkfifo").arg(fifo).status()?.success() {
        return Err(io::Error::other("no fifo"));
    }
    let world = Arc::new(Mutex::new(World::default()));
    let listener = UnixListener::bind(socket)?;
    let shared = world.clone();
    thread::spawn(move || {
        for (number, stream) in listener.incoming().flatten().enumerate() {
            let world = shared.clone();
            thread::spawn(move || serve(number, stream, &world));
        }
    });
    println!("ready");
    // Open for both directions, so that it never ends.
    let commands = fs::OpenOptions::new().read(true).write(true).open(fifo)?;
    for line in BufReader::new(commands).lines() {
        let line = line?;
        let mut world = world.lock().unwrap();
        match line.split_once(' ').unwrap_or((&line, "")) {
            ("pending", items) => {
                world.pending = serde_json::from_str(items).unwrap_or_default();
                world.announce();
            }
            ("lock", uid) => {
                world.locked = uid.parse().ok();
                world.announce();
            }
            ("unlock", _) => {
                world.locked = None;
                world.announce();
            }
            ("show", _) => world.tell(&json!({"ev": "show"})),
            ("mute", _) => world.mute = true,
            ("speak", _) => world.mute = false,
            other => println!("what is {other:?}?"),
        }
    }
    Ok(())
}

fn serve(number: usize, stream: UnixStream, world: &Mutex<World>) {
    let Ok(lines) = stream.try_clone() else { return };
    println!("{number} came");
    for line in BufReader::new(lines).lines().map_while(Result::ok) {
        println!("{number} {line}");
        let order: Value = serde_json::from_str(&line).unwrap_or_default();
        let mut world = world.lock().unwrap();
        if order["op"] == "subscribe" {
            world.screens.extend(stream.try_clone());
            world.announce();
        } else if !world.mute {
            world.answer(&order);
        }
    }
    println!("{number} left");
}
