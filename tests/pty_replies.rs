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
reply = f'\x1b[0n\x1b[4;{height};{width}t\x1b[8;{rows};{cols}t\x1b[1;1R\x1b[?62;4c'.encode()
query += b'\x1b[16t\x1b[?u\x1b[>1u\x1b[?u\x1b[<u\x1b[?u'
reply += f'\x1b[6;{height//rows};{width//cols}t\x1b[?0u\x1b[?1u\x1b[?0u'.encode()
query += b'\x1b]10;?\x07\x1b]11;?\x1b\\\x1b]4;1;?;196;?;255;?\x07'
reply += (b'\x1b]10;rgb:d6d6/dede/efef\x07\x1b]11;rgb:1010/1414/1c1c\x1b\\'
          b'\x1b]4;1;rgb:f7f7/7676/8e8e\x07\x1b]4;196;rgb:ffff/0000/0000\x07'
          b'\x1b]4;255;rgb:eeee/eeee/eeee\x07')
query += b'\x1b]4;1;#123456\x07\x1b]4;1;?\x07\x1b]104;1\x07\x1b]4;1;?\x07'
reply += b'\x1b]4;1;rgb:1212/3434/5656\x07\x1b]4;1;rgb:f7f7/7676/8e8e\x07'
query += b'\x1b_Gi=31,a=q,f=24,s=1,v=1;AAAA\x1b\\\x1b[?1;1;0S\x1b[?2;1;0S'
reply += b'\x1b_Gi=31;OK\x1b\\\x1b[?1;0;256S\x1b[?2;0;4096;4096S'
for flags in range(32):
    query += f'\x1b[>{flags}u\x1b[?u\x1b[<u'.encode()
    reply += f'\x1b[?{flags}u'.encode()
query += b'\x1b[?u\x1b[c'
reply += b'\x1b[?0u\x1b[?62;4c'
for count in (1, 20, 200):
    os.write(1, query * count)
    buf = bytearray()
    while len(buf) < len(reply) * count and select.select([0], [], [], 2)[0]:
        buf.extend(os.read(0, 8192))
    if buf != reply * count:
        Path(sys.argv[1]).write_text(f'{count} queries returned {len(buf)} bytes: {buf[:340]!r}')
        sys.exit(1)
# Cross read budgets with alternating wide characters and CSI state. Finish
# a split Unicode scalar after the stream goes idle, then check the cursor.
chunk = b'\x1b[H' + ('界a' * 29).encode() + b'\x1b[6n'
payload = memoryview(chunk * 6000 + b'\x1b[H\xe7')
while payload:
    payload = payload[os.write(1, payload):]
expected = b'\x1b[1;88R' * 6000
buf = bytearray()
while len(buf) < len(expected) and select.select([0], [], [], 2)[0]:
    buf.extend(os.read(0, 8192))
assert buf == expected, (len(buf), buf[:80])
os.write(1, b'\x95\x8c\x1b[6n')
buf.clear()
while len(buf) < 6 and select.select([0], [], [], 2)[0]:
    buf.extend(os.read(0, 32))
assert buf == b'\x1b[1;3R', buf
Path(sys.argv[1]).write_text('ok')
"#,
        ])
        .arg(&result)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read_to_string(result).unwrap(), "ok");
}
