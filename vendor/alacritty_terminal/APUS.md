Based on alacritty_terminal 0.26.0 from crates.io, licensed under Apache-2.0.
The standalone manifest uses explicit edition and Rust version values and adds
unicode-segmentation. Apus modifies src/term/mod.rs to store emoji grapheme
continuations in the lead cell and account for their terminal width.
Upstream integration test fixtures and the registry lockfile are omitted.

For fish command-line editing, src/term/mod.rs translates component-based
cursor motion into grid columns. src/term/cell.rs supports erasing the tail
of a joined emoji without discarding its remaining components.

Apus uses the adjacent vte 0.15.0 sources from crates.io under the MIT
license. In vte/src/lib.rs and vte/src/ansi.rs, ASCII and UTF-8 runs in the
ground state are dispatched together, retaining the last character for REP.
CSI parameters are consumed in a loop with the same numeric and subparameter
handling as the bytewise parser. The simdutf8 compatibility API validates
non-ASCII runs and supplies the valid prefix length for partial PTY reads.
When completing a split UTF-8 character, VTE consumes just that character
and preserves control dispatch even when a C1 code spans two reads.

In alacritty_terminal/src/term/mod.rs, input_ascii and input_text write
runs one row at a time. A lazy 128 KiB table shared by all sessions stores
widths and emoji handling for the first two Unicode planes. Higher planes
use the same classifier directly. Cells in the untouched suffix of a row
reuse matching foreground, background and style.
For default-style appends, src/grid/row.rs exposes the cleared suffix
and lets the caller advance the occupied prefix once per run. The common
U+4E00..U+9FFF range is decoded in fixed three-byte, two-cell steps only
after UTF-8 validation. Other widths and cluster extensions are handled
at the first nonmatching scalar.

Overwrites batch complete wide pairs and clear stale cell extras.
Partial pairs, previous-line wrap cleanup and emoji composition during
overwrites use scalar input. Printable ASCII runs within UTF-8 reads
also use input_ascii.

src/term/emoji.rs caches validated two-column
emoji suffixes from the current run, up to 256 entries per thread. Cells
share the suffix through Arc and detach on mutation. Edits, split sequences,
and widening across the right margin still use scalar input. VTE scans
validated UTF-8 for C0 and C1 control bytes eight bytes at a time. ASCII
spans bypass redundant UTF-8 validation and consecutive controls are
dispatched in order without re-scanning for printable text. Full
line erasure uses Row::reset. In src/grid/row.rs, growing a row marks the
old cells occupied so the untouched suffix has a uniform background.

On Linux, src/tty/unix.rs clones the nonblocking PTY master for short
writes in src/event_loop.rs. A sender holds a weak reference and can write
up to 64 bytes immediately when no messages are pending. A partial write
queues its remainder. Queued writes and resizes stay pending until handled
so later keys cannot overtake them. Channel-only wakeups still try a write
before registering writable interest.

src/term/graphics/kitty.rs decodes complete Base64 groups during multipart
transfers and defers split groups and padding to the final decode. The
encoded length limit applies across chunks. Term::receiving_image lets the
window prepare a surface while waiting for the rest of an image.

src/tty/unix.rs removes ALACRITTY_WINDOW_ID from child sessions so terminal
detectors can identify Apus using TERM_PROGRAM and TERM_PROGRAM_VERSION.

In src/grid/storage.rs and src/grid/mod.rs, scrollback grows in batches of
row descriptors. Only live rows need cells. Viewport growth initializes
the history end, while scrolling initializes the bottom before restoring
fixed lines. Full rings rotate existing rows. On x86-64, single-line
recycling prefetches the background and occupied prefix of a future row.

src/term/cell.rs and src/term/row_pool.rs supply blank rows from one shared
worker through a bounded rtrb queue per reader. The worker publishes
rows in groups, checks for more demand briefly after a drain and stops
polling idle queues. Only the worker locks the producer. The reader pops
one row without waiting for a group, replaces the queue on a width change
and allocates locally if the worker falls behind. No terminal state goes to
the worker.

Row::reset delegates the dirty prefix to GridCell::reset_slice. Cell
resets default-background rows in blocks of 16 blanks. Array assignment
drops existing cell extras. Partial blocks and non-default backgrounds
use individual cell resets.

Single-line full-viewport growth uses a spare slot directly when available.
A fresh row already matches the default reset discriminant. Reused rows
and changed backgrounds still go through Row::reset. The last growth
uses the general path to trim spare slots after viewport changes.

On Linux, src/event_loop.rs switches the master to edge-triggered polling
during hangup and drains final output. src/tty/unix.rs unregisters the
SIGCHLD handler on launch failure and shares one reaper for children that
outlive their panes.

src/term/mod.rs bounds character deletion by the remaining row width and
clears all preceding rows for ED 1. Origin mode uses margin-relative
cursor coordinates for movement and reports. Keyboard protocol flags
follow the active stack entry. Terminal reset clears the window title,
and consecutive identical titles skip window notifications.

Term::damage_at clips partial damage to the displayed scroll offset.
The renderer uses this while the animated viewport is still moving toward
the grid's target offset. Term::damage keeps its original behavior.

Apus disables the optional regex-search feature. Bracket matching, semantic
selection and line navigation remain available without regex-automata.
The terminfo lookup uses std::env::home_dir directly on Linux.

On Linux, sustained PTY reads can overlap with parsing on a per-session
worker (src/event_loop/bulk.rs). Five reusable 80 KiB buffers allow four
outstanding chunks and one active read. Each 64 KiB target has 16 KiB
of headroom for the last read. The reader stops dispatching after about
2 MiB or 5 ms, then drains pending work. The same VTE processor returns before
the next poll. Interactive input and reference recording use inline parsing.
Row::occupied_len exposes the start of the uniform suffix for screen capture.
