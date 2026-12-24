//! Everything we print goes to the journal: a word on the terminal would push the picture away.

use std::{
    fs::File,
    io::{self, Write},
    os::unix::net::UnixStream,
};

const JOURNAL: &str = "/run/systemd/journal/stdout";

/// Sends output and errors to the journal under this name; nothing is read any more.
pub fn take_over(name: &str) -> io::Result<()> {
    let nothing = File::options().read(true).write(true).open("/dev/null")?;
    rustix::stdio::dup2_stdin(&nothing)?;
    match journal(name) {
        Ok(journal) => {
            rustix::stdio::dup2_stdout(&journal)?;
            rustix::stdio::dup2_stderr(&journal)
        }
        Err(_) => {
            rustix::stdio::dup2_stdout(&nothing)?;
            rustix::stdio::dup2_stderr(&nothing)
        }
    }
    .map_err(io::Error::from)
}

/// A stream whose lines become entries; see sd_journal_stream_fd(3).
fn journal(name: &str) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(JOURNAL)?;
    // Name, unit, priority, whether lines begin with one, and three places it could be copied to.
    write!(stream, "{name}\n\n6\n1\n0\n0\n0\n")?;
    stream.shutdown(std::net::Shutdown::Read)?;
    Ok(stream)
}
