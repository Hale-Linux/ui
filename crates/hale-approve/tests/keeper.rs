//! The part that waits, with a made-up system service and small scripts in place of the screen.

use hale_approve::keeper::{Keeper, Setup};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// Another process writes it. What this one has open for writing is open too in whatever another test starts at that
/// moment, and then the system refuses to run it.
fn put_program(path: &Path, text: &str) {
    let put = r#"printf %s "$2" >"$1" && chmod 755 "$1""#;
    assert!(Command::new("sh").args(["-c", put, "sh"]).arg(path).arg(text).status().unwrap().success());
}

struct Rig {
    dir: PathBuf,
    listener: UnixListener,
}

impl Rig {
    /// Starts a keeper whose screen is this script. `$dir` is a folder to leave traces in.
    fn new(name: &str, script: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("hale-approve-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let screen = dir.join("screen");
        put_program(&screen, &format!("#!/bin/sh\ndir={}\n{script}\n", dir.display()));
        let listener = UnixListener::bind(dir.join("sock")).unwrap();
        let (first, silence) = (Duration::from_secs(3), Duration::from_secs(2));
        let setup = Setup { socket: dir.join("sock"), screen, note: dir.join("note"), first, silence };
        thread::spawn(move || Keeper::new(setup).and_then(Keeper::run));
        Self { dir, listener }
    }

    /// The keeper calls and says what it wants.
    fn call(&self) -> UnixStream {
        let (stream, _) = self.listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "{\"op\":\"subscribe\"}\n");
        stream
    }

    fn lines(&self, name: &str) -> Vec<String> {
        fs::read_to_string(self.dir.join(name)).unwrap_or_default().lines().map(str::to_owned).collect()
    }

    fn wait_for(&self, what: &str, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what} never happened");
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn say(stream: &mut UnixStream, line: &str) {
    stream.write_all(line.as_bytes()).unwrap();
    stream.write_all(b"\n").unwrap();
}

#[test]
fn a_show_opens_the_screen_once() {
    let rig =
        Rig::new("once", "echo $$ >> $dir/runs; echo alive; until [ -e $dir/enough ]; do sleep 0.05; echo alive; done");
    let mut haled = rig.call();
    say(&mut haled, &format!("{{\"ev\":\"pending\",\"items\":[{}]}}", vec!["{\"id\":\"x\"}"; 4000].join(",")));
    say(&mut haled, "this is not even JSON");
    thread::sleep(Duration::from_millis(300));
    assert!(rig.lines("runs").is_empty(), "only a wish to show the screen opens it");
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the screen", || rig.lines("runs").len() == 1);
    say(&mut haled, "{\"ev\":\"show\"}");
    thread::sleep(Duration::from_millis(500));
    assert_eq!(rig.lines("runs").len(), 1, "it is open already");
    fs::write(rig.dir.join("enough"), "").unwrap();
    let id = rig.lines("runs")[0].clone();
    rig.wait_for("the end", || !Path::new("/proc").join(&id).exists());
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("a second screen", || rig.lines("runs").len() == 2);
}

#[test]
fn a_show_while_the_screen_closes_is_not_lost() {
    let rig = Rig::new("again", "echo x >> $dir/runs; echo terminal 0; echo leaving; sleep 1");
    let mut haled = rig.call();
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the screen", || rig.lines("runs").len() == 1);
    thread::sleep(Duration::from_millis(300));
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("a second screen", || rig.lines("runs").len() == 2);
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(rig.lines("runs").len(), 2);
}

#[test]
fn a_screen_that_hangs_is_ended() {
    // The shell becomes the sleeping program, so there is only one process to end.
    let rig = Rig::new("hang", "echo $$ >> $dir/runs; echo alive; exec sleep 15");
    let mut haled = rig.call();
    let start = Instant::now();
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the screen", || rig.lines("runs").len() == 1);
    let id = rig.lines("runs")[0].clone();
    assert!(Path::new("/proc").join(&id).exists());
    rig.wait_for("its end", || !Path::new("/proc").join(&id).exists());
    assert!(start.elapsed() >= Duration::from_secs(2), "it got its time");
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the next one", || rig.lines("runs").len() == 2);
}

#[test]
fn a_screen_that_cannot_start_is_survived() {
    let rig = Rig::new("broken", "exit 3");
    fs::remove_file(rig.dir.join("screen")).unwrap();
    let mut haled = rig.call();
    say(&mut haled, "{\"ev\":\"show\"}");
    thread::sleep(Duration::from_millis(200));
    put_program(&rig.dir.join("screen"), &format!("#!/bin/sh\necho x > {}/runs\n", rig.dir.display()));
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the screen", || !rig.lines("runs").is_empty());
}

#[test]
fn the_screen_cannot_be_forced_on_the_person_for_ever() {
    let rig = Rig::new("often", "echo x >> $dir/runs");
    let mut haled = rig.call();
    for _ in 0..40 {
        say(&mut haled, "{\"ev\":\"show\"}");
        thread::sleep(Duration::from_millis(60));
    }
    let runs = rig.lines("runs").len();
    assert!((2..=5).contains(&runs), "{runs} times");
}

#[test]
fn it_calls_again_when_the_line_is_cut() {
    let rig = Rig::new("line", "echo x >> $dir/runs");
    let start = Instant::now();
    for _ in 0..2 {
        drop(rig.call());
    }
    let mut haled = rig.call();
    assert!(start.elapsed() >= Duration::from_secs(2), "it does not hammer at the door");
    say(&mut haled, "{\"ev\":\"show\"}");
    rig.wait_for("the screen", || rig.lines("runs").len() == 1);
}
