use std::thread;

/// Does something that blocks on a thread of its own, so that nothing else has to wait for it.
/// `None` if it broke off, which only a defect or a system without a thread to spare can cause.
pub async fn on_a_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, result) = async_channel::bounded(1);
    let started = thread::Builder::new().spawn(move || done.send_blocking(work()));
    drop(started);
    result.recv().await.ok()
}
