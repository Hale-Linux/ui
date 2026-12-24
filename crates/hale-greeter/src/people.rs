//! Who has an account on this computer, and who used it last.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// Somebody who can log in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    /// The name of the account.
    pub login: String,
    /// The name people call them by.
    pub name: String,
}

impl Person {
    /// Somebody of whom only the account's name is known.
    pub fn named(login: &str) -> Self {
        Self { login: login.to_owned(), name: login.to_owned() }
    }
}

/// The accounts of people in a file like `/etc/passwd`, in alphabetical order.
pub fn all(passwd: &str) -> Vec<Person> {
    let mut all: Vec<_> = passwd.lines().filter_map(person).collect();
    all.sort_by_cached_key(|p| (p.name.to_lowercase(), p.login.clone()));
    all
}

fn person(line: &str) -> Option<Person> {
    let mut parts = line.split(':');
    let mut next = || parts.next();
    let (login, _, uid, _, gecos, _, shell) = (next()?, next()?, next()?, next()?, next()?, next()?, next()?);
    let uid: u32 = uid.parse().ok()?;
    let real = (1000..60_000).contains(&uid) && !["/nologin", "/false"].iter().any(|s| shell.ends_with(s));
    if !real || !is_login(login) {
        return None;
    }
    let name = gecos.split(',').next().unwrap_or_default().trim();
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    Some(Person { login: login.to_owned(), name: if name.is_empty() { login.to_owned() } else { name } })
}

/// The home of an account in a file like `/etc/passwd`.
pub fn home(passwd: &str, login: &str) -> Option<PathBuf> {
    let line = passwd.lines().find(|l| l.split(':').next() == Some(login))?;
    let home = Path::new(line.split(':').nth(5)?);
    (home.is_absolute() && home != Path::new("/")).then(|| home.to_owned())
}

/// Whether this can be the name of an account: what is typed goes into the journal and to PAM.
pub fn is_login(name: &str) -> bool {
    let fine = |c: char| !c.is_control() && !c.is_whitespace() && !"/:\"'\\".contains(c);
    !name.is_empty() && name.len() <= 255 && !name.starts_with('-') && name.chars().all(fine)
}

/// The small file that remembers who logged in last.
pub struct Memory(PathBuf);

impl Memory {
    /// In this folder, which belongs to the login screen.
    pub fn new(folder: &Path) -> Self {
        Self(folder.join("last-person"))
    }

    /// The account that was used last.
    pub fn read(&self) -> Option<String> {
        let name = fs::read_to_string(&self.0).ok()?;
        let name = name.trim_end_matches('\n');
        is_login(name).then(|| name.to_owned())
    }

    /// Remembers an account. The file is always whole, even when the power goes.
    pub fn write(&self, login: &str) -> io::Result<()> {
        if self.read().as_deref() == Some(login) {
            return Ok(());
        }
        let new = self.0.with_extension("new");
        fs::write(&new, format!("{login}\n"))?;
        fs::File::open(&new)?.sync_all()?;
        fs::rename(&new, &self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_people_are_shown() {
        let passwd = "root:x:0:0:Super User:/root:/bin/bash\n\
            greetd:x:970:970:greetd:/var/lib/greetd:/usr/sbin/nologin\n\
            nobody:x:65534:65534:Kernel Overflow User:/:/usr/sbin/nologin\n\
            zeynep:x:1001:1001:Zeynep Işık,,,:/var/home/zeynep:/usr/bin/fish\n\
            deniz:x:1000:1000:Deniz Kaya:/var/home/deniz:/bin/bash\n\
            misafir:x:1002:1002::/var/home/misafir:/bin/sh\n\
            backup:x:1003:1003:Backup:/srv:/sbin/nologin\n\
            broken line\n\
            bad name:x:1004:1004::/:/bin/sh\n";
        let people = all(passwd);
        let names: Vec<_> = people.iter().map(|p| (p.login.as_str(), p.name.as_str())).collect();
        assert_eq!(names, [("deniz", "Deniz Kaya"), ("misafir", "misafir"), ("zeynep", "Zeynep Işık")]);
    }

    #[test]
    fn homes_are_found_by_the_whole_name() {
        let passwd = "deniz2:x:1001:1001::/var/home/deniz2:/bin/bash\ndeniz:x:1000:1000:Deniz:/var/home/deniz:/bin/bash\n\
            odd:x:1002:1002::relative:/bin/sh\nshort:x\n";
        assert_eq!(home(passwd, "deniz").as_deref(), Some(Path::new("/var/home/deniz")));
        for nobody in ["odd", "short", "", "x"] {
            assert_eq!(home(passwd, nobody), None, "{nobody}");
        }
    }

    #[test]
    fn the_last_person_is_remembered() {
        let folder = std::env::temp_dir().join(format!("hale-greeter-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let memory = Memory::new(&folder);
        assert_eq!(memory.read(), None);
        memory.write("deniz").unwrap();
        memory.write("deniz").unwrap();
        assert_eq!(memory.read().as_deref(), Some("deniz"));
        fs::write(folder.join("last-person"), "../../etc\nx").unwrap();
        assert_eq!(memory.read(), None);
        fs::remove_dir_all(folder).unwrap();
    }
}
