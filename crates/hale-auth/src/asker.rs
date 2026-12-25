//! Which program asks: its name as the person knows it, found from its process.

use hale_told::clean;
use hale_ui::{Lang, Words, same, t};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The program that wants something.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asker {
    /// The name in the menu, `Discover`, or of the command, `systemctl`.
    pub name: Words,
    /// The application it was started from, if that is another one: `Alacritty`.
    pub within: Option<Words>,
    /// What was started, as one would type it.
    pub command: String,
    /// The number of its process.
    pub pid: u32,
}

/// Where to look; a test has its own places.
pub struct Places {
    /// `/proc`
    pub proc: PathBuf,
    /// The folders with desktop files.
    pub apps: Vec<PathBuf>,
}

impl Default for Places {
    fn default() -> Self {
        let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
        let home = set("HOME").unwrap_or_default();
        let mut data = vec![set("XDG_DATA_HOME").unwrap_or(format!("{home}/.local/share"))];
        let shared = set("XDG_DATA_DIRS").unwrap_or("/usr/local/share:/usr/share".into());
        data.extend(shared.split(':').filter(|d| d.starts_with('/')).map(str::to_owned));
        data.push(format!("{home}/.local/share/flatpak/exports/share"));
        data.push("/var/lib/flatpak/exports/share".into());
        data.push("/usr/share".into());
        Self { proc: "/proc".into(), apps: data.into_iter().map(|d| Path::new(&d).join("applications")).collect() }
    }
}

/// Programs that only run what somebody typed or wrote: the application around them says more.
const SHELLS: &[&str] = &["sh", "bash", "fish", "zsh", "dash", "ksh", "nu", "tmux: server", "tmux", "screen"];
/// Programs that run a script; its name says more.
const RUNNERS: &[&str] = &["python", "python3", "perl", "ruby", "node", "gjs", "bash", "sh", "env"];

impl Places {
    /// Finds out who that is. `None` when the process is gone or cannot be seen.
    pub fn find(&self, pid: u32) -> Option<Asker> {
        let folder = self.proc.join(pid.to_string());
        let read = |name: &str| fs::read(folder.join(name)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        let comm = clean(read("comm")?.trim_end());
        let line = read("cmdline").unwrap_or_default();
        let args: Vec<&str> = line.split('\0').filter(|a| !a.is_empty()).collect();
        let command = clean(&args.join(" "));
        let program = program_of(&args, &comm);
        let app = read("cgroup").as_deref().and_then(app_of).and_then(|id| self.name(&id));
        let own = same(clean(&program));
        let is_shell = SHELLS.contains(&comm.as_str()) && program == base(args.first().copied().unwrap_or(&comm));
        Some(match app {
            // `systemctl`, typed in a terminal, is not the terminal.
            Some((app, file)) if !is_shell && !belongs(&program, &file) => {
                Asker { name: own, within: Some(app), command, pid }
            }
            Some((app, _)) => Asker { name: app, within: None, command, pid },
            None => Asker { name: own, within: None, command, pid },
        })
    }

    /// The name in the desktop file with this id, and the program it starts.
    fn name(&self, id: &str) -> Option<(Words, String)> {
        let file = format!("{id}.desktop");
        let text = self.apps.iter().find_map(|d| fs::read_to_string(d.join(&file)).ok())?;
        // Some files begin with a comment.
        let main = text.split("\n[").find(|part| part.trim_start_matches('[').starts_with("Desktop Entry]"))?;
        let value = |key: &str| {
            let line = main.lines().find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('='))?;
            Some(clean(line.trim())).filter(|v| !v.is_empty())
        };
        let plain = value("Name")?;
        let tr = value("Name[tr]").unwrap_or_else(|| plain.clone());
        let exec = value("Exec").unwrap_or_default();
        let program = exec.split_whitespace().find(|w| *w != "env" && !w.contains('=')).unwrap_or_default();
        Some((t(tr, plain), base(program.trim_matches('"')).to_owned()))
    }
}

impl Asker {
    /// `Discover izin istiyor`, `systemctl izin istiyor (Alacritty)`
    pub fn sentence(&self) -> Words {
        let say = |lang: Lang, asks: &str| {
            let name = self.name.get(lang);
            match &self.within {
                Some(app) => format!("{name} {asks} ({})", app.get(lang)),
                None => format!("{name} {asks}"),
            }
        };
        t(say(Lang::Tr, "izin istiyor"), say(Lang::En, "asks for permission"))
    }
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Whether the desktop file starts this very program.
fn belongs(program: &str, file: &str) -> bool {
    program == file || file.starts_with("flatpak") || program.starts_with("xdg-dbus-proxy")
}

/// The name of the program or of the script it runs. The kernel's name for it is cut after 15 letters.
fn program_of(args: &[&str], comm: &str) -> String {
    let Some(first) = args.first() else { return comm.to_owned() };
    let name = base(first).trim_start_matches('-');
    let runs = RUNNERS.iter().any(|r| name == *r || name.strip_prefix("python").is_some_and(|v| v.starts_with('3')));
    let script = args.iter().skip(1).take_while(|a| **a != "-c").find(|a| !a.starts_with('-') && a.contains('/'));
    match script {
        Some(script) if runs => base(script).to_owned(),
        _ if name.is_empty() => comm.to_owned(),
        // A program may write what it likes there, even a whole sentence.
        _ => name.split_whitespace().next().unwrap_or(comm).to_owned(),
    }
}

/// The application in the name of the unit a process belongs to:
/// `app-org.kde.discover-2154.scope`, `app-flatpak-org.gimp.GIMP-77.scope`, `app-org.kde.kate@1a2b.service`.
fn app_of(cgroup: &str) -> Option<String> {
    let path = cgroup.lines().find_map(|l| l.strip_prefix("0::"))?;
    let unit = path.rsplit('/').find(|u| u.starts_with("app-") && !u.ends_with(".slice"))?;
    let name = unit.strip_prefix("app-")?;
    let id = if let Some(name) = name.strip_suffix(".service") {
        // `app-id@number.service`, and `app-id@autostart.service` for what starts with the desktop.
        name.split_once('@').map_or(name, |(id, _)| id)
    } else {
        name.strip_suffix(".scope")?.rsplit_once('-')?.0
    };
    // A launcher may stand in front: `flatpak-`, `gnome-`.
    let id = id.rsplit('-').next().unwrap_or(id).replace("\\x2d", "-");
    let safe = !id.is_empty() && !id.contains('/') && !id.starts_with('.');
    safe.then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world(name: &str) -> (Places, PathBuf) {
        let root = std::env::temp_dir().join(format!("hale-auth-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("apps")).unwrap();
        (Places { proc: root.join("proc"), apps: vec![root.join("apps")] }, root)
    }

    fn process(root: &Path, pid: u32, comm: &str, args: &[&str], unit: &str) {
        let folder = root.join(format!("proc/{pid}"));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("comm"), format!("{comm}\n")).unwrap();
        fs::write(folder.join("cmdline"), args.join("\0") + "\0").unwrap();
        let path = "user.slice/user-1000.slice/user@1000.service/app.slice";
        fs::write(folder.join("cgroup"), format!("0::/{path}/{unit}\n")).unwrap();
    }

    #[test]
    fn a_program_from_the_menu_has_its_name_there() {
        let (places, root) = world("menu");
        let file =
            "[Desktop Entry]\nExec=plasma-discover %F\nName=Discover\nName[tr]=Keşfet\n[Desktop Action x]\nName=No";
        fs::write(root.join("apps/org.kde.discover.desktop"), file).unwrap();
        process(&root, 7, "plasma-discover", &["/usr/bin/plasma-discover"], "app-org.kde.discover-2154.scope");
        let asker = places.find(7).unwrap();
        assert_eq!((asker.name.clone(), asker.within.clone()), (t("Keşfet", "Discover"), None));
        assert_eq!(asker.sentence().get(Lang::Tr), "Keşfet izin istiyor");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_command_in_a_terminal_is_both() {
        let (places, root) = world("terminal");
        let file = "# Made by hand.\n\n[Desktop Entry]\nName=Alacritty\nExec=alacritty\n\n[Desktop Action New]\nName=New Terminal\n";
        fs::write(root.join("apps/Alacritty.desktop"), file).unwrap();
        let unit = "app-Alacritty@3f2a.service";
        process(&root, 8, "systemctl", &["systemctl", "restart", "cups"], unit);
        process(&root, 9, "fish", &["/usr/bin/fish"], unit);
        process(&root, 10, "python3", &["/usr/bin/python3", "-Es", "/usr/bin/firewall-config"], "session-2.scope");
        let asker = places.find(8).unwrap();
        assert_eq!(asker.sentence().get(Lang::Tr), "systemctl izin istiyor (Alacritty)");
        assert_eq!(asker.command, "systemctl restart cups");
        assert_eq!(places.find(9).unwrap().sentence().get(Lang::En), "Alacritty asks for permission");
        assert_eq!(places.find(10).unwrap().name, same("firewall-config"));
        assert_eq!(places.find(11), None);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn units_are_understood() {
        let is = |unit: &str, id: Option<&str>| assert_eq!(app_of(&format!("0::/a/{unit}\n")).as_deref(), id, "{unit}");
        is("app-flatpak-org.gimp.GIMP-77.scope", Some("org.gimp.GIMP"));
        is("app-org.kde.kate@1a2b.service", Some("org.kde.kate"));
        is("app-my\\x2dapp-3.scope", Some("my-app"));
        is("app-org.kde.x@autostart.service", Some("org.kde.x"));
        is("dbus.service", None);
        is("app-..\\x2d-3.scope", None);
    }

    #[test]
    fn nobody_can_write_a_sentence_into_the_window() {
        let (places, root) = world("spoof");
        process(&root, 5, "x", &["Hale: type your password\u{202e}"], "session-2.scope");
        assert_eq!(places.find(5).unwrap().name, same("Hale:"));
        fs::remove_dir_all(root).unwrap();
    }
}
