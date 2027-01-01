//! Allow one submission to overlap CPU work on the following frame.
use std::sync::{
    Arc,
    mpsc::{Receiver, SyncSender, sync_channel},
};
use wgpu::{CommandBuffer, Queue, SubmissionIndex, SurfaceTexture};
use winit::window::Window;

type Job = (CommandBuffer, Option<(Arc<Window>, SurfaceTexture)>);

pub struct Pipeline {
    jobs: SyncSender<Job>,
    done: Receiver<SubmissionIndex>,
    busy: bool,
}

impl Pipeline {
    /// Avoid handing off tiny edits such as a lone cursor or keystroke.
    pub fn worthwhile(stats: &crate::FrameStats) -> bool {
        stats.grid_bytes >= 128 || stats.glyphs >= 16
    }

    pub fn pending(&self) -> bool {
        self.busy
    }

    pub fn new(queue: Queue) -> std::io::Result<Self> {
        let (jobs, work) = sync_channel::<Job>(1);
        let (complete, done) = sync_channel(1);
        std::thread::Builder::new()
            .name("apus-submit".into())
            .spawn(move || {
                while let Ok((cmd, display)) = work.recv() {
                    let index = queue.submit([cmd]);
                    if let Some((window, frame)) = display {
                        window.pre_present_notify();
                        frame.present();
                    }
                    if complete.send(index).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            jobs,
            done,
            busy: false,
        })
    }

    pub fn submit(&mut self, cmd: CommandBuffer, display: Option<(Arc<Window>, SurfaceTexture)>) {
        assert!(!self.busy);
        self.jobs
            .send((cmd, display))
            .unwrap_or_else(|_| panic!("{}", crate::config::messages().stopped));
        self.busy = true;
    }

    /// Wait for the host submission, not GPU completion. Call before the next
    /// queue.write_buffer, or it could be flushed with the preceding frame.
    pub fn finish(&mut self) -> Option<SubmissionIndex> {
        std::mem::take(&mut self.busy).then(|| {
            self.done
                .recv()
                .unwrap_or_else(|_| panic!("{}", crate::config::messages().stopped))
        })
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        if self.busy {
            let _ = self.done.recv();
        }
    }
}
