#![cfg(target_os = "linux")]

use alacritty_terminal::{
    Term,
    event::{VoidListener, WindowSize},
    event_loop::{EventLoop, Msg},
    sync::FairMutex,
    term::test::TermSize,
    tty,
};
use std::{
    fs,
    sync::Arc,
    thread::sleep,
    time::{Duration, Instant},
};

fn until(timeout: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !condition() {
        if start.elapsed() >= timeout {
            return false;
        }
        sleep(Duration::from_millis(10));
    }
    true
}

fn ticks() -> u64 {
    fs::read_to_string("/proc/self/stat")
        .unwrap()
        .rsplit_once(") ")
        .unwrap()
        .1
        .split_whitespace()
        .skip(11)
        .take(2)
        .map(|s| s.parse::<u64>().unwrap())
        .sum()
}

fn session(
    script: &str,
) -> (
    u32,
    Arc<FairMutex<Term<VoidListener>>>,
    EventLoop<tty::Pty, VoidListener>,
) {
    let dir = tempfile::tempdir().unwrap();
    let ready = dir.path().join("ready");
    let term = Arc::new(FairMutex::new(Term::new(
        Default::default(),
        &TermSize::new(80, 24),
        VoidListener,
    )));
    let options = tty::Options {
        shell: Some(tty::Shell::new(
            "/bin/sh".into(),
            vec![
                "-c".into(),
                format!("{script}; : > \"$1\"; exec sleep 1.5"),
                "sh".into(),
                ready.display().to_string(),
            ],
        )),
        ..Default::default()
    };
    let pty = tty::new(
        &options,
        WindowSize {
            num_cols: 80,
            num_lines: 24,
            cell_width: 10,
            cell_height: 20,
        },
        0,
    )
    .unwrap();
    let pid = pty.child().id();
    let io = EventLoop::new(term.clone(), VoidListener, pty, true, false).unwrap();
    assert!(until(Duration::from_secs(3), || ready.exists()));
    (pid, term, io)
}

#[test]
fn hangup_drains_output_then_sleeps_until_child_exit() {
    let (_, term, io) = session("printf done; exec </dev/null >/dev/null 2>&1");
    let reader = io.spawn();
    sleep(Duration::from_millis(100));
    let start = ticks();
    sleep(Duration::from_millis(400));
    let cpu = ticks() - start;
    eprintln!("CPU ticks during 400 ms of hangup: {cpu}");
    assert!(!reader.is_finished());
    assert!(cpu < 15, "busy polling after hangup");
    let output: String = {
        use alacritty_terminal::index::{Column, Line, Point};
        let term = term.lock();
        (0..4)
            .map(|i| term.grid()[Point::new(Line(0), Column(i))].c)
            .collect()
    };
    assert_eq!(output, "done");
    assert!(until(Duration::from_secs(3), || reader.is_finished()));
    drop(reader.join().unwrap());
}

#[test]
fn shutdown_releases_terminal_before_hup_ignoring_child_exits() {
    let (pid, term, io) = session("trap '' HUP");
    let weak = Arc::downgrade(&term);
    drop(term);
    let tx = io.channel();
    drop(io.spawn());
    tx.send(Msg::Shutdown).unwrap();
    drop(tx);
    let proc = std::path::PathBuf::from(format!("/proc/{pid}"));
    assert!(until(Duration::from_millis(700), || weak.strong_count() == 0));
    let stat = fs::read_to_string(proc.join("stat")).expect("child should be allowed to finish");
    assert!(!stat.contains(") Z "), "child already exited");
    assert!(
        until(Duration::from_secs(3), || !proc.exists()),
        "unreaped child"
    );
}

#[test]
fn shutdown_wakes_a_hung_up_reader() {
    let (_, _, io) = session("exec </dev/null >/dev/null 2>&1");
    let tx = io.channel();
    let reader = io.spawn();
    sleep(Duration::from_millis(100));
    tx.send(Msg::Input(b"unused".to_vec().into())).unwrap();
    tx.send(Msg::Shutdown).unwrap();
    assert!(until(Duration::from_millis(700), || reader.is_finished()));
    drop(reader.join().unwrap());
}

#[test]
fn short_input_respects_resizes_and_paste_backpressure() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    let options = tty::Options {
        shell: Some(tty::Shell::new(
            "/bin/sh".into(),
            vec![
                "-ec".into(),
                // Leave the slave unread until the master has a partial write.
                r#"stty raw -echo
                : > ready
                dd bs=1 count=1 of=first 2>/dev/null
                dd bs=1 count=1 of=second 2>/dev/null
                stty size > size
                while [ ! -f drain ]; do sleep 0.01; done
                dd bs=262148 iflag=fullblock count=1 of=body 2>/dev/null"#
                    .into(),
            ],
        )),
        working_directory: Some(path.to_path_buf()),
        ..Default::default()
    };
    let size = WindowSize {
        num_cols: 80,
        num_lines: 24,
        cell_width: 10,
        cell_height: 20,
    };
    let term = Arc::new(FairMutex::new(Term::new(
        Default::default(),
        &TermSize::new(80, 24),
        VoidListener,
    )));
    let pty = tty::new(&options, size, 0).unwrap();
    let io = EventLoop::new(term, VoidListener, pty, true, false).unwrap();
    let tx = io.channel();
    let wait = |name| assert!(until(Duration::from_secs(3), || path.join(name).exists()));
    wait("ready");
    // With no reader thread yet, only the nonblocking path can deliver 'a'.
    tx.send(Msg::Input(b"a".as_slice().into())).unwrap();
    wait("first");
    tx.send(Msg::Resize(WindowSize {
        num_cols: 99,
        ..size
    }))
    .unwrap();
    tx.send(Msg::Input(b"b".as_slice().into())).unwrap();
    let mut expected = vec![b'x'; 256 * 1024];
    tx.send(Msg::Input(expected.clone().into())).unwrap();
    let reader = io.spawn();
    wait("size");
    for byte in b"tail" {
        tx.clone().send(Msg::Input(vec![*byte].into())).unwrap();
    }
    fs::write(path.join("drain"), []).unwrap();
    assert!(until(Duration::from_secs(3), || reader.is_finished()));
    drop(reader.join().unwrap());
    expected.extend(b"tail");
    assert_eq!(fs::read(path.join("first")).unwrap(), b"a");
    assert_eq!(fs::read(path.join("second")).unwrap(), b"b");
    assert_eq!(
        fs::read_to_string(path.join("size")).unwrap().trim(),
        "24 99"
    );
    assert!(fs::read(path.join("body")).unwrap() == expected);
    assert!(tx.send(Msg::Input(b"c".as_slice().into())).is_err());
}
