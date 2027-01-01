//! Keep this in its own process so other PTY tests cannot affect the fd count.
#![cfg(target_os = "linux")]
use alacritty_terminal::{event::WindowSize, tty};

#[test]
fn failed_launch_does_not_leak_signal_sockets() {
    let dir = tempfile::tempdir().unwrap();
    let options = tty::Options {
        shell: Some(tty::Shell::new(
            dir.path().join("absent").display().to_string(),
            vec![],
        )),
        ..Default::default()
    };
    let size = WindowSize {
        num_cols: 80,
        num_lines: 24,
        cell_width: 10,
        cell_height: 20,
    };
    let launch = || {
        assert_eq!(
            tty::new(&options, size, 0).err().unwrap().kind(),
            std::io::ErrorKind::NotFound
        )
    };
    launch();
    let fds = || std::fs::read_dir("/proc/self/fd").unwrap().count();
    let before = fds();
    for _ in 0..12 {
        launch();
    }
    assert_eq!(fds(), before);
}
