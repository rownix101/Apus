use std::{
    future::Future,
    pin::pin,
    sync::{Arc, Condvar, Mutex},
    task::{Context, Poll, Wake, Waker},
};

#[derive(Default)]
struct Signal {
    notified: Mutex<bool>,
    ready: Condvar,
}

impl Wake for Signal {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        *self.notified.lock().unwrap() = true;
        self.ready.notify_one();
    }
}

/// Drive one GPU initialization future on the calling thread.
/// The future must make progress without an external async runtime.
pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let signal = Arc::new(Signal::default());
    let waker = Waker::from(signal.clone());
    let mut cx = Context::from_waker(&waker);
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {
            return value;
        }
        // A wake may arrive inside poll, before we start waiting.
        let notified = signal.notified.lock().unwrap();
        *signal.ready.wait_while(notified, |flag| !*flag).unwrap() = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{future::poll_fn, sync::mpsc, thread, time::Duration};

    #[test]
    fn accepts_borrowed_futures() {
        let name = String::from("apus");
        assert_eq!(block_on(async { name.as_str() }), "apus");
    }

    #[test]
    fn handles_early_and_cross_thread_wakes() {
        let (send_waker, recv_waker) = mpsc::channel();
        let (done, result) = mpsc::channel();
        let worker = thread::spawn(move || {
            let mut polls = 0;
            let value = block_on(poll_fn(|cx| {
                polls += 1;
                match polls {
                    1 => {
                        cx.waker().wake_by_ref();
                        cx.waker().wake_by_ref();
                        Poll::Pending
                    }
                    2 => {
                        send_waker.send(cx.waker().clone()).unwrap();
                        Poll::Pending
                    }
                    _ => Poll::Ready(polls),
                }
            }));
            done.send(value).unwrap();
        });
        let timeout = Duration::from_secs(5);
        let waker = recv_waker.recv_timeout(timeout).unwrap();
        // Duplicate notifications from the first poll must not cause a busy loop.
        assert_eq!(
            result.recv_timeout(Duration::from_millis(20)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        waker.wake();
        assert_eq!(result.recv_timeout(timeout).unwrap(), 3);
        worker.join().unwrap();
    }
}
