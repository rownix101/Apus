// Overlap nonblocking reads and parsing only for sustained Linux PTY output.
// A single parser follows the stream across reads, including incomplete
// control sequences, UTF-8 characters and synchronized updates.
use std::time::{Duration, Instant};

use super::*;

pub(super) const THRESHOLD: usize = 8192;
// Leave room for the last read to take a whole PTY burst instead of
// splitting it into a short read and another syscall in the next chunk.
const CHUNK: usize = 64 * 1024;
const CAPACITY: usize = CHUNK + 16 * 1024;
const QUEUE_DEPTH: usize = 4;
const POLL_INTERVAL: Duration = Duration::from_millis(5);
const BUDGET: usize = 2048 * 1024;

enum Job {
    Start(Box<ansi::Processor>),
    Data(Vec<u8>, usize),
    Finish,
}

pub(super) struct Worker {
    submit: Sender<Job>,
    done: Receiver<Box<ansi::Processor>>,
    buffers: Receiver<Vec<u8>>,
    current: Vec<u8>,
}

impl Worker {
    pub(super) fn new<U: EventListener + Send + 'static>(
        terminal: Arc<FairMutex<Term<U>>>,
    ) -> io::Result<Self> {
        let (submit, jobs) = mpsc::channel();
        let (results, done) = mpsc::channel();
        let (recycle, buffers) = mpsc::channel();
        for _ in 0..QUEUE_DEPTH {
            recycle.send(vec![0; CAPACITY]).unwrap();
        }
        std::thread::Builder::new()
            .name("PTY parser".into())
            .spawn(move || {
                while let Ok(Job::Start(mut parser)) = jobs.recv() {
                    while let Ok(Job::Data(bytes, len)) = jobs.recv() {
                        parser.advance(&mut *terminal.lock(), &bytes[..len]);
                        if recycle.send(bytes).is_err() {
                            return;
                        }
                    }
                    if results.send(parser).is_err() {
                        return;
                    }
                }
            })?;
        Ok(Self {
            submit,
            done,
            buffers,
            current: vec![0; CAPACITY],
        })
    }

    // Buffer ownership bounds the queue to QUEUE_DEPTH outstanding chunks. Always
    // recover the parser before returning to poll, even after a read error.
    pub(super) fn run<U: EventListener>(
        &mut self,
        reader: &mut impl Read,
        processor: &mut Option<Box<ansi::Processor>>,
        terminal: &FairMutex<Term<U>>,
    ) -> (usize, io::Result<()>) {
        let mut processed = 0;
        let mut result = Ok(());
        let start = Instant::now();
        while processed < BUDGET {
            let mut len = 0;
            let mut retries = 0;
            while len < CHUNK {
                match reader.read(&mut self.current[len..]) {
                    Ok(0) => break,
                    Ok(n) => len += n,
                    // Bridge brief gaps between writes without parking the
                    // parser. Never retry on an idle or interactive read.
                    Err(e) if e.kind() == ErrorKind::WouldBlock && processed > 0 && retries < 2 => {
                        retries += 1;
                    },
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => {
                        if e.kind() != ErrorKind::WouldBlock && e.raw_os_error() != Some(libc::EIO)
                        {
                            result = Err(e);
                        }
                        break;
                    }
                }
            }
            if len == 0 {
                break;
            }
            if processed == 0 {
                // The previous burst may have ended just before a keystroke.
                if len < THRESHOLD {
                    processor
                        .as_mut()
                        .unwrap()
                        .advance(&mut *terminal.lock(), &self.current[..len]);
                    return (len, result);
                }
                self.submit
                    .send(Job::Start(processor.take().unwrap()))
                    .unwrap();
            }
            processed += len;
            self.submit
                .send(Job::Data(std::mem::take(&mut self.current), len))
                .unwrap();
            self.current = self.buffers.recv().unwrap();
            if result.is_err() || start.elapsed() >= POLL_INTERVAL {
                break;
            }
        }
        if processed > 0 {
            self.submit.send(Job::Finish).unwrap();
            *processor = Some(self.done.recv().unwrap());
        }
        (processed, result)
    }
}
