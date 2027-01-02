use mia_domain::Refused;

/// Takes the answer to a question.
pub type Sender<T> = async_channel::Sender<Result<T, Refused>>;

/// What comes of something the engine was asked for. Nobody has to wait for it.
pub struct Answer<T>(async_channel::Receiver<Result<T, Refused>>);

impl<T> Answer<T> {
    /// One that comes through the sender. If that is dropped, mia is about to end.
    pub fn later() -> (Sender<T>, Self) {
        let (sender, receiver) = async_channel::bounded(1);
        (sender, Self(receiver))
    }

    pub async fn get(self) -> Result<T, Refused> {
        self.0.recv().await.unwrap_or(Err(Refused::Quitting))
    }

    /// Like `get`, for a thread that has nothing else to do.
    pub fn wait(self) -> Result<T, Refused> {
        self.0.recv_blocking().unwrap_or(Err(Refused::Quitting))
    }
}

impl<T> From<Result<T, Refused>> for Answer<T> {
    /// An answer that is known already.
    fn from(result: Result<T, Refused>) -> Self {
        let (sender, answer) = Self::later();
        let _ = sender.try_send(result);
        answer
    }
}
