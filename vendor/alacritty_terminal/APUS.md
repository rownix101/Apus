Based on alacritty_terminal 0.26.0 from crates.io, licensed under Apache-2.0.
The standalone manifest uses explicit edition and Rust version values and adds
unicode-segmentation. Apus modifies src/term/mod.rs to store emoji grapheme
continuations in the lead cell and account for their terminal width.
Upstream integration test fixtures and the registry lockfile are omitted.

For fish command-line editing, src/term/mod.rs translates component-based
cursor motion into grid columns. src/term/cell.rs supports erasing the tail
of a joined emoji without discarding its remaining components.
