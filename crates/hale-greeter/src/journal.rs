//! Everything we print goes to the journal: a word on the terminal would push the picture away.

use std::{
    fs::File,
    io::{self, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::net::UnixStream,
    },
};

const JOURNAL: &str = "/run/systemd/journal/stdout";

/// The input, output and errors a program was started with.
pub struct Terminal([OwnedFd; 3]);

/// Sends output and errors to the journal under this name, and returns what they were before.
pub fn take_over(name: &str) -> io::Result<Terminal> {
    let copy = |fd: rustix::fd::BorrowedFd<'_>| rustix::io::fcntl_dupfd_cloexec(fd, 3);
    let old = Terminal([copy(rustix::stdio::stdin())?, copy(rustix::stdio::stdout())?, copy(rustix::stdio::stderr())?]);
    let nothing = File::options().read(true).write(true).open("/dev/null")?;
    rustix::stdio::dup2_stdin(&nothing)?;
    match journal(name) {
        Ok(journal) => {
            rustix::stdio::dup2_stdout(&journal)?;
            rustix::stdio::dup2_stderr(&journal)?;
        }
        Err(_) => {
            rustix::stdio::dup2_stdout(&nothing)?;
            rustix::stdio::dup2_stderr(&nothing)?;
        }
    }
    Ok(old)
}

/// A stream whose lines become entries; see sd_journal_stream_fd(3).
fn journal(name: &str) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(JOURNAL)?;
    // Name, unit, priority, whether lines begin with one, and three places it could be copied to.
    write!(stream, "{name}\n\n6\n1\n0\n0\n0\n")?;
    stream.shutdown(std::net::Shutdown::Read)?;
    Ok(stream)
}

impl Terminal {
    /// Puts everything back as it was.
    pub fn restore(self) -> io::Result<()> {
        let [input, output, errors] = self.0;
        rustix::stdio::dup2_stdin(input.as_fd())?;
        rustix::stdio::dup2_stdout(output.as_fd())?;
        rustix::stdio::dup2_stderr(errors.as_fd())?;
        Ok(())
    }
}
