//! Watch directories so editor rename-on-save and newly created files work.
use crate::{Events, UserEvent};
use apus::config::{self, Loader};
use rustix::fs::inotify::{self, WatchFlags};
use std::{
    collections::BTreeSet,
    ffi::{OsStr, OsString},
    io,
    mem::MaybeUninit,
    os::{fd::OwnedFd, unix::ffi::OsStrExt},
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::Duration,
};

struct Watch {
    fd: OwnedFd,
    missing: Option<OsString>,
    themes: Option<i32>,
}

impl Watch {
    fn arm(dir: &Path) -> io::Result<Self> {
        let flags = WatchFlags::CLOSE_WRITE
            | WatchFlags::MOVED_TO
            | WatchFlags::MOVED_FROM
            | WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVE_SELF
            | WatchFlags::DELETE_SELF;
        loop {
            let fd = inotify::init(inotify::CreateFlags::CLOEXEC)?;
            let parent = dir
                .ancestors()
                .find(|p| p.is_dir())
                .unwrap_or(Path::new("/"));
            let missing = dir
                .strip_prefix(parent)
                .unwrap()
                .iter()
                .next()
                .map(OsStr::to_owned);
            if let Err(e) = inotify::add_watch(&fd, parent, flags) {
                if e == rustix::io::Errno::NOENT {
                    continue;
                }
                return Err(e.into());
            }
            // The missing component might have appeared before add_watch.
            if missing
                .as_ref()
                .is_some_and(|name| parent.join(name).is_dir())
            {
                continue;
            }
            let themes = match inotify::add_watch(&fd, dir.join("themes"), flags) {
                Ok(wd) => Some(wd),
                Err(rustix::io::Errno::NOENT) => None,
                Err(e) => return Err(e.into()),
            };
            return Ok(Self {
                fd,
                missing,
                themes,
            });
        }
    }

    // A nameless event (including queue overflow) or directory replacement
    // requires new watches and a complete snapshot.
    fn wait(&self, dir: &Path, loader: &mut Loader) -> io::Result<bool> {
        let mut buf = [MaybeUninit::uninit(); 4096];
        let mut reader = inotify::Reader::new(&self.fd, &mut buf);
        let mut main = false;
        let mut changed = BTreeSet::new();
        let mut reset = false;
        let mut delayed = false;
        loop {
            let event = match reader.next() {
                Ok(event) => event,
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(e.into()),
            };
            if let Some(file) = event.file_name() {
                let name = OsStr::from_bytes(file.to_bytes());
                if self.themes == Some(event.wd()) {
                    if !file.to_bytes().starts_with(b".") && file.to_bytes().ends_with(b".toml") {
                        changed.insert(name.to_owned());
                    }
                } else if let Some(missing) = &self.missing {
                    reset |= name == missing;
                } else {
                    reset |= name == "themes";
                    main |= name == "config.toml";
                }
            } else {
                reset = true;
            }
            if !reset && !main && changed.is_empty() {
                continue;
            }
            if !delayed {
                thread::sleep(Duration::from_millis(80));
                delayed = true;
            }
            if reset {
                return Ok(true);
            }
            if reader.is_buffer_empty() && rustix::io::ioctl_fionread(&self.fd)? == 0 {
                break;
            }
        }
        if main {
            loader.invalidate_main();
        }
        for name in changed {
            loader.invalidate_theme(dir.join("themes").join(name));
        }
        Ok(false)
    }
}

pub struct State {
    dir: PathBuf,
    watch: Watch,
    loader: Loader,
}

// Arm before the initial read. Saves during window setup stay queued.
pub fn init() -> Option<State> {
    let state = config::directory().and_then(|dir| {
        Ok(State {
            watch: Watch::arm(&dir)?,
            dir,
            loader: Loader::default(),
        })
    });
    match state {
        Ok(mut state) => {
            let cfg = state.loader.load(&state.dir, &config::get());
            cfg.report();
            config::install(Arc::new(cfg));
            Some(state)
        }
        Err(e) => {
            config::init();
            eprintln!("Apus: {}: {e}", apus::config::messages().watcher);
            None
        }
    }
}

impl State {
    pub fn start(self, events: Events) {
        if let Err(e) = thread::Builder::new()
            .name("apus-config".into())
            .spawn(move || {
                if let Err(e) = self.run(&events) {
                    eprintln!("Apus: {}: {e}", apus::config::messages().watcher);
                }
            })
        {
            eprintln!("Apus: {}: {e}", apus::config::messages().watcher);
        }
    }

    fn run(mut self, events: &Events) -> io::Result<()> {
        let mut previous = config::get();
        loop {
            let reset = self.watch.wait(&self.dir, &mut self.loader)?;
            if reset {
                self.watch = Watch::arm(&self.dir)?;
                self.loader = Loader::default();
            }
            let next = self.loader.load(&self.dir, &previous);
            if next != *previous {
                next.report();
                previous = Arc::new(next);
                if events
                    .send_event(UserEvent::Reload(previous.clone()))
                    .is_err()
                {
                    return Ok(());
                }
            }
        }
    }
}
