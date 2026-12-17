//! A thread in COM's multithreaded apartment for IMAPI2 calls.
//!
//! Every IMAPI2 class is free-threaded, and GPUI's own threads are either
//! single-threaded apartments (the UI thread) or not COM threads at all
//! (its background pool). So all of burnarr's IMAPI2 calls run here, and no
//! COM object leaves the thread.

use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};

use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};

type Job = Box<dyn FnOnce() + Send>;

/// A thread in the multithreaded apartment that runs jobs one at a time.
/// Dropping it lets the thread finish its jobs, leave COM and end.
pub struct ComThread {
    jobs: Sender<Job>,
}

impl ComThread {
    /// Starts a thread named `name` that joins the multithreaded apartment.
    pub fn spawn(name: &str) -> std::io::Result<Self> {
        let (jobs, queue) = channel::<Job>();
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                // SAFETY: called once on this new thread, before any COM use,
                // and balanced by CoUninitialize when it succeeded.
                let joined = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                // Each job catches its own panic and hands it back to `run`.
                for job in queue {
                    job();
                }
                if joined {
                    unsafe { CoUninitialize() };
                }
            })?;
        Ok(Self { jobs })
    }

    /// The one thread every IMAPI2 drive in the app shares for reading
    /// status, capacity and speeds.
    pub fn shared() -> &'static ComThread {
        static SHARED: OnceLock<ComThread> = OnceLock::new();
        SHARED.get_or_init(|| ComThread::spawn("burnarr com").expect("starting the COM thread"))
    }

    /// Runs `job` on the thread and waits for its result. A job that panics
    /// panics here too; the thread keeps going.
    pub fn run<R: Send + 'static>(&self, job: impl FnOnce() -> R + Send + 'static) -> R {
        let (result, answer) = channel();
        let job: Job = Box::new(move || {
            let _ = result.send(catch_unwind(AssertUnwindSafe(job)));
        });
        self.jobs.send(job).expect("the COM thread is running");
        match answer.recv().expect("the COM thread answers every job") {
            Ok(value) => value,
            Err(panic) => resume_unwind(panic),
        }
    }

    /// Queues `job` on the thread without waiting for it. A job that panics
    /// just ends; the thread keeps going.
    pub fn send(&self, job: impl FnOnce() + Send + 'static) {
        let job: Job = Box::new(move || {
            let _ = catch_unwind(AssertUnwindSafe(job));
        });
        self.jobs.send(job).expect("the COM thread is running");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{APTTYPE, APTTYPE_MTA, APTTYPEQUALIFIER, CoGetApartmentType};

    fn apartment() -> Option<APTTYPE> {
        let (mut kind, mut qualifier) = (APTTYPE(-1), APTTYPEQUALIFIER(0));
        unsafe { CoGetApartmentType(&mut kind, &mut qualifier) }
            .ok()
            .map(|_| kind)
    }

    #[test]
    fn jobs_run_in_the_multithreaded_apartment() {
        let com = ComThread::spawn("burnarr com test").unwrap();
        assert_eq!(com.run(apartment), Some(APTTYPE_MTA));
    }

    #[test]
    fn jobs_run_on_its_own_named_thread() {
        let com = ComThread::spawn("burnarr com test").unwrap();
        let name = com.run(|| std::thread::current().name().map(str::to_owned));
        assert_eq!(name.as_deref(), Some("burnarr com test"));
    }

    #[test]
    fn a_panicking_job_leaves_the_thread_running() {
        let com = ComThread::spawn("burnarr com test").unwrap();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            com.run(|| panic!("job failed"))
        }));
        assert!(panicked.is_err());
        assert_eq!(com.run(|| 2 + 2), 4);
    }
}
