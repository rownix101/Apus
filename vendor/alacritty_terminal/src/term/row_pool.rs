//! One bounded reserve per reader. Only the worker replenishes active reserves.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rtrb::{Consumer, Producer, RingBuffer};

use super::cell::Cell;
use crate::grid::Row;

struct Reserve {
    rows: Consumer<Row<Cell>>,
    refill: Arc<Refill>,
}

struct Refill {
    columns: usize,
    // Only accessed by the worker. The reader owns the consumer exclusively.
    rows: Mutex<Producer<Row<Cell>>>,
    active: AtomicBool,
}

impl Reserve {
    #[cold]
    fn new(columns: usize) -> Self {
        let count = (96 * 1024 / size_of::<Cell>() / columns).clamp(2, 48);
        let (tx, rows) = RingBuffer::new(count);
        Self {
            rows,
            refill: Arc::new(Refill {
                columns,
                rows: Mutex::new(tx),
                active: AtomicBool::new(false),
            }),
        }
    }

    #[inline]
    fn take(&mut self) -> Row<Cell> {
        let refill = &self.refill;
        if !refill.active.load(Ordering::Acquire) {
            self.activate();
        }
        self.rows.pop().unwrap_or_else(|_| Row::new(refill.columns))
    }

    #[cold]
    fn activate(&self) {
        let refill = &self.refill;
        if let Some(tx) = worker() {
            refill.active.store(true, Ordering::Relaxed);
            if tx.try_send(refill.clone()).is_err() {
                refill.active.store(false, Ordering::Relaxed);
            }
        }
    }
}

type Request = Arc<Refill>;

fn worker() -> Option<&'static mpsc::SyncSender<Request>> {
    static WORKER: OnceLock<Option<mpsc::SyncSender<Request>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(16);
            std::thread::Builder::new()
                .name("apus-rows".into())
                .spawn(move || refill(rx))
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

// A full reserve can just mean a gap between PTY reads. Back off during
// short gaps, then stop polling altogether until the next activation.
const REFILL_INTERVAL: Duration = Duration::from_micros(160);
const IDLE: Duration = Duration::from_millis(4);

fn refill(rx: mpsc::Receiver<Request>) {
    let mut active = Vec::new();
    let mut delay = REFILL_INTERVAL;
    let mut burst_until = Instant::now();
    let mut demand = 0;
    loop {
        if active.is_empty() {
            let Ok(first) = rx.recv() else { return };
            active.push((first, Instant::now()));
        }
        let now = Instant::now();
        active.extend(rx.try_iter().map(|request| (request, now)));
        let mut busy = false;
        active.retain_mut(|(reserve, last)| {
            let mut rows = reserve.rows.lock();
            let free = rows.slots();
            if rows.is_abandoned() || (free == 0 && now.duration_since(*last) >= IDLE) {
                reserve.active.store(false, Ordering::Release);
                return false;
            }
            if free != 0 {
                *last = now;
                demand += free;
                // Publish a group with one index update. Only this worker
                // produces rows, so the number of free slots cannot shrink.
                let chunk = rows.write_chunk_uninit(free).unwrap();
                chunk.fill_from_iter(std::iter::repeat_with(|| Row::new(reserve.columns)));
                // After a complete drain, briefly stay awake to cover a
                // burst even if the reader is still allocating a fallback.
                if free == rows.buffer().capacity() {
                    burst_until = Instant::now() + Duration::from_micros(32);
                }
                busy |= !rows.is_full();
            }
            true
        });
        if !busy && !active.is_empty() && Instant::now() >= burst_until {
            delay = if demand >= 3 {
                REFILL_INTERVAL
            } else {
                (delay * 2).min(IDLE / 3)
            };
            demand = 0;
            if let Ok(request) = rx.recv_timeout(delay) {
                active.push((request, Instant::now()));
            }
        }
    }
}

#[inline]
pub(super) fn take(columns: usize) -> Row<Cell> {
    thread_local! { static RESERVE: RefCell<Option<Reserve>> = const { RefCell::new(None) }; }
    RESERVE.with_borrow_mut(|slot| {
        if slot.as_ref().is_none_or(|r| r.refill.columns != columns) {
            *slot = Some(Reserve::new(columns));
        }
        slot.as_mut().unwrap().take()
    })
}

#[test]
fn width_changes_never_reuse_incompatible_rows() {
    for columns in [100, 12, 180, 1, 90] {
        for _ in 0..64 {
            let row = take(columns);
            assert_eq!(row.len(), columns);
            assert!(row.is_clear());
        }
    }
}

#[test]
fn reserve_idles_and_restarts_without_losing_rows() {
    let mut reserve = Reserve::new(100);
    let expected = (96 * 1024 / size_of::<Cell>() / 100).clamp(2, 48);
    for _ in 0..2 {
        assert_eq!(reserve.take().len(), 100);
        let deadline = Instant::now() + Duration::from_secs(2);
        while reserve.refill.active.load(Ordering::Acquire) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(reserve.rows.slots(), expected);
    }
}

#[test]
fn empty_reserve_never_waits_for_the_producer() {
    let mut reserve = Reserve::new(80);
    reserve.refill.active.store(true, Ordering::Relaxed);
    let refill = reserve.refill.clone();
    let _producer = refill.rows.lock();
    let row = reserve.take();
    assert_eq!(row.len(), 80);
    assert!(row.is_clear());
}
