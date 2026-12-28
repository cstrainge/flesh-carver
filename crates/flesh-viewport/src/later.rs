use std::thread::JoinHandle;

/// Something that takes a while to make, and is made on another thread meanwhile.
pub(crate) struct Later<T> {
    made: Option<T>,
    maker: Option<JoinHandle<T>>,
}

impl<T: Send + 'static> Later<T> {
    pub fn new(make: impl FnOnce() -> T + Send + 'static) -> Self {
        Self {
            made: None,
            maker: Some(std::thread::spawn(make)),
        }
    }

    /// The same for what is already there.
    pub fn ready(made: T) -> Self {
        Self {
            made: Some(made),
            maker: None,
        }
    }

    /// What it is, if someone has waited for it.
    pub fn made(&self) -> Option<&T> {
        self.made.as_ref()
    }

    /// Whether it is there, or could be right away.
    pub fn is_ready(&self) -> bool {
        self.maker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Waits for it if it is not there yet.
    pub fn get(&mut self) -> &T {
        if let Some(maker) = self.maker.take() {
            let made = maker.join();
            self.made = Some(made.unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
        }
        self.made.as_ref().expect("it was made")
    }
}
