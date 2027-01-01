//! Verify ordering across both fixed replies and replies requiring window geometry.
#[test]
#[ignore = "requires a Vulkan desktop and Python 3"]
fn mixed_terminal_queries_are_answered_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let result = dir.path().join("result");
    let status = std::process::Command::new(env!("CARGO_BIN_EXE_apus"))
        .env("XDG_CONFIG_HOME", dir.path())
        .args([
            "python3",
            "-c",
            r#"
import fcntl, os, select, struct, sys, termios, tty
from pathlib import Path

tty.setraw(0)
rows, cols, width, height = struct.unpack('HHHH', fcntl.ioctl(0, termios.TIOCGWINSZ, bytes(8)))
query = b'\x1b[H\x1b[5n\x1b[14t\x1b[18t\x1b[6n\x1b[c'
reply = f'\x1b[0n\x1b[4;{height};{width}t\x1b[8;{rows};{cols}t\x1b[1;1R\x1b[?6c'.encode()
for count in (1, 20, 200):
    os.write(1, query * count)
    buf = bytearray()
    while len(buf) < len(reply) * count and select.select([0], [], [], 2)[0]:
        buf.extend(os.read(0, 8192))
    if buf != reply * count:
        Path(sys.argv[1]).write_text(f'{count} queries returned {len(buf)} bytes: {buf[:120]!r}')
        sys.exit(1)
Path(sys.argv[1]).write_text('ok')
"#,
        ])
        .arg(&result)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(result).unwrap(), "ok");
}
