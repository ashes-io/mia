use serde_json::Value;

/// Takes the reply to something the other end has said. Dropping it says that there is none.
pub struct Reply(Option<Deliver>);

type Deliver = Box<dyn FnOnce(Option<Value>) + Send>;

impl Reply {
    pub(crate) fn new(deliver: impl FnOnce(Option<Value>) + Send + 'static) -> Self {
        Self(Some(Box::new(deliver)))
    }

    pub fn send(mut self, word: Value) {
        self.deliver(Some(word));
    }

    fn deliver(&mut self, word: Option<Value>) {
        if let Some(deliver) = self.0.take() {
            deliver(word);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.deliver(None);
    }
}
