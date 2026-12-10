//! The sockets' watcher on Linux (and with the fake desktop): what holds the sockets
//! while the full program does not run, and the light phase under systemd's socket.
//! When it starts the full program, and what it answers meanwhile, are the rules of
//! `crate::wake` (and `crate::door`, `crate::find`); this is how it sleeps in the kernel
//! on the sockets, its signals and a notice, and how it starts, waits for and stops
//! its child process.

use std::net::TcpStream;
use std::os::fd::{AsRawFd, RawFd};
use std::time::{Duration, Instant};

use anyhow::Result;
use log::{debug, info, warn};

use crate::platform::dialogs::Notice;
use crate::platform::signals;
use crate::platform::sockets::{self, Sockets};
use crate::wake::{
    FIRST_WORDS, QUIT_ALL, QUIT_WAIT, RAN_WELL, Sorted, Sorter, Start, Wake,
    open_pairing_on_the_bus, pause_after, sort_linger,
};

/// The notice's descriptor, while one is up.
fn notice_fd(sorter: &Sorter) -> Option<RawFd> {
    sorter.notice().map(Notice::fd)
}

/// A connection the light phase accepted: kept when it says something within
/// [`FIRST_WORDS`] (a headset starts its handshake at once), else let go.
fn says_something(stream: &TcpStream) -> bool {
    match sockets::readable(&[stream.as_raw_fd()], Some(FIRST_WORDS)) {
        Ok(ready) if ready[0] => {
            let mut byte = [0u8; 1];
            // Something to read, not the end: a peer that only closed says nothing.
            matches!(stream.peek(&mut byte), Ok(1))
        }
        _ => false,
    }
}

/// The light phase under systemd: answers what is waiting on `sockets`, and says
/// whether the full program is to start (and why). `None`: nothing came for it within
/// [`SORT_LINGER`](crate::wake::SORT_LINGER) of the last thing, the program leaves.
pub fn sort(sockets: &Sockets) -> Result<Option<Sorted>> {
    let mut sorter = Sorter::new(sockets.port())?;
    let tcp = sockets.tcp.as_raw_fd();
    let linger = sort_linger();
    let mut first = true;
    let mut last = Instant::now();
    let started = |why| Ok(Some(Sorted { why, first: None }));
    loop {
        let now = Instant::now();
        let until = sorter
            .notice_until(now)
            .map_or(last + linger, |n| n.max(last + linger));
        let wait = if first {
            Duration::ZERO
        } else {
            until.saturating_duration_since(now)
        };
        let mut fds = vec![tcp];
        fds.extend(sockets.udp.as_ref().map(AsRawFd::as_raw_fd));
        fds.extend(notice_fd(&sorter));
        let ready = sockets::readable(&fds, Some(wait))?;
        let at = |fd: RawFd| fds.iter().position(|f| *f == fd).is_some_and(|i| ready[i]);
        if !ready.contains(&true) {
            if first {
                return started(Wake::Started);
            }
            if Instant::now() >= until {
                return Ok(None);
            }
            continue;
        }
        first = false;
        last = Instant::now();
        if at(tcp) {
            match sockets.tcp.accept() {
                Ok((stream, _)) if says_something(&stream) => {
                    return Ok(Some(Sorted {
                        why: Wake::Connection,
                        first: Some(stream),
                    }));
                }
                Ok((_, from)) => debug!("a connection from {from} said nothing: let go"),
                Err(e) => warn!("accepting a connection failed: {e}"),
            }
        }
        if let Some(udp) = &sockets.udp
            && at(udp.as_raw_fd())
            && let Some(why) = sorter.query(udp)
        {
            return started(why);
        }
        if let Some(fd) = notice_fd(&sorter)
            && at(fd)
            && let Some(why) = sorter.notice_said()
        {
            return started(why);
        }
    }
}

/// The full program running as the watcher's child.
struct Child {
    pid: libc::pid_t,
    started: Instant,
}

/// How a child ended, from `waitpid`'s status.
fn ended(status: libc::c_int) -> Option<i32> {
    libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status))
}

/// The sockets' watcher: holds `sockets` and starts the full program with `start`
/// when a headset comes, until asked to quit. `window`: start it at once for the
/// settings window (`prostir` when nothing ran). Its exit code.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the watcher owns the sockets and how to start until it returns"
)]
pub fn watch(sockets: Sockets, start: Start, window: bool) -> Result<i32> {
    let pipe = signals::install(
        &[
            signals::QUIT_SIGNALS.as_slice(),
            &[libc::SIGUSR1, libc::SIGCHLD],
        ]
        .concat(),
    )?;
    let mut sorter = Sorter::new(sockets.port())?;
    let tcp = sockets.tcp.as_raw_fd();
    let udp = sockets.udp.as_ref().map(AsRawFd::as_raw_fd);
    let mut child: Option<Child> = None;
    let mut fails = 0u32;
    let mut not_before: Option<Instant> = None;
    // Whether it started; one that cannot start waits as a crash does, so the
    // connection waiting does not start it again and again.
    let launch = |wake: Wake, child: &mut Option<Child>| {
        info!("starting Prostir: {wake:?}");
        match sockets::start_with(&start.exe, &start.args_for(wake), &sockets) {
            Ok(pid) => {
                *child = Some(Child {
                    pid,
                    started: Instant::now(),
                });
                true
            }
            Err(e) => {
                warn!("cannot start Prostir ({}): {e}", start.exe.display());
                false
            }
        }
    };
    if let Some(udp) = &sockets.udp {
        info!(
            "answering headsets that ask for this PC: discovery on UDP port {}",
            udp.local_addr()?.port()
        );
    }
    info!(
        "asleep until a headset comes: waiting for the headset on port {}",
        sockets.port()
    );
    let failed_to_start = |fails: &mut u32, not_before: &mut Option<Instant>| {
        *fails += 1;
        *not_before = Some(Instant::now() + pause_after(*fails));
    };
    if window && !launch(Wake::Window, &mut child) {
        failed_to_start(&mut fails, &mut not_before);
    }
    loop {
        // A child that ended (its SIGCHLD may have been one of several at once).
        if let Some(c) = &child {
            let mut status = 0;
            // SAFETY: waits without blocking for this process's own child.
            let pid = unsafe { libc::waitpid(c.pid, &raw mut status, libc::WNOHANG) };
            if pid == c.pid {
                let ran = c.started.elapsed();
                child = None;
                // The full program may have paired or forgotten headsets.
                sorter.read_files_again();
                match ended(status) {
                    Some(0) => {
                        fails = 0;
                        info!("Prostir went to sleep: waiting for the headset");
                    }
                    Some(QUIT_ALL) => {
                        info!("Prostir was asked to quit: the watcher quits too");
                        return Ok(0);
                    }
                    how => {
                        fails = if ran >= RAN_WELL { 1 } else { fails + 1 };
                        let pause = pause_after(fails);
                        warn!(
                            "Prostir ended ({}): started again for the next headset, in {} s at the soonest",
                            how.map_or_else(|| "killed".to_owned(), |c| format!("code {c}")),
                            pause.as_secs()
                        );
                        not_before = Some(Instant::now() + pause);
                    }
                }
            }
        }
        let now = Instant::now();
        let paused = not_before.filter(|t| *t > now);
        let mut fds = vec![pipe.as_raw_fd()];
        if child.is_none() {
            if paused.is_none() {
                fds.push(tcp);
            }
            fds.extend(udp);
        }
        fds.extend(notice_fd(&sorter));
        let wait = crate::brain::earliest([paused, sorter.notice_until(now)])
            .map(|at| at.saturating_duration_since(Instant::now()));
        let ready = sockets::readable(&fds, wait)?;
        let at = |fd: RawFd| fds.iter().position(|f| *f == fd).is_some_and(|i| ready[i]);
        if at(pipe.as_raw_fd()) {
            match signals::wait_for_signal(&pipe) {
                Some(libc::SIGCHLD) => continue,
                Some(libc::SIGUSR1) => {
                    match &child {
                        // Starting, not on the bus yet: it opens the window once it
                        // takes the signal (blocked until then, see `start_with`).
                        Some(c) => {
                            // SAFETY: a signal to this process's own child.
                            unsafe { libc::kill(c.pid, libc::SIGUSR1) };
                        }
                        None => {
                            if !launch(Wake::Window, &mut child) {
                                failed_to_start(&mut fails, &mut not_before);
                            }
                        }
                    }
                    continue;
                }
                Some(signal) => {
                    info!("{} received: quitting", signals::name(signal));
                    if let Some(c) = child.take() {
                        stop(c.pid);
                    }
                    return Ok(0);
                }
                None => anyhow::bail!("reading signals failed"),
            }
        }
        if child.is_some() {
            if let Some(fd) = notice_fd(&sorter)
                && at(fd)
                && sorter.notice_said() == Some(Wake::Pair)
            {
                // The program runs already: it opens pairing on the bus.
                open_pairing_on_the_bus();
            }
            continue;
        }
        let mut wake = None;
        if at(tcp) {
            wake = Some(Wake::Connection);
        } else if let (Some(fd), Some(socket)) = (udp, &sockets.udp)
            && at(fd)
        {
            wake = sorter.query(socket).filter(|_| paused.is_none());
        }
        if wake.is_none()
            && let Some(fd) = notice_fd(&sorter)
            && at(fd)
        {
            wake = sorter.notice_said();
        }
        if let Some(wake) = wake
            && !launch(wake, &mut child)
        {
            failed_to_start(&mut fails, &mut not_before);
        }
    }
}

/// Asks the full program to quit, and waits for it (ending it if it takes too long).
fn stop(pid: libc::pid_t) {
    // SAFETY: signals and waits for this process's own child.
    unsafe {
        libc::kill(pid, libc::SIGTERM);
        let until = Instant::now() + QUIT_WAIT;
        let mut status = 0;
        while libc::waitpid(pid, &raw mut status, libc::WNOHANG) == 0 {
            if Instant::now() >= until {
                warn!("Prostir did not quit in time: ending it");
                libc::kill(pid, libc::SIGKILL);
                libc::waitpid(pid, &raw mut status, 0);
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
