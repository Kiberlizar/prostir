//! The thread that reads an encoder's bus, and the guard that tells the encoder's owner
//! when that thread stops abnormally.
//!
//! The owner learns of an encoder's errors and of the end of its stream only through
//! this thread. Were the thread to unwind, the encoder would go on without anybody
//! reading them, and a monitor whose stream failed would stay black with nothing to make
//! it again.

use std::cell::Cell;
use std::sync::Arc;
use std::thread::JoinHandle;

use super::EncoderEvent;

/// Runs `read`, the loop over the bus's messages, on a thread named `name`, giving it
/// `on_event` to tell the owner what it reads. When `read` returns, it has said why
/// already (an error, the end of the stream), or the encoder is being dropped: a normal
/// end adds nothing. When it unwinds, the owner hears [`EncoderEvent::Failed`] once, as
/// after an error of the pipeline, and makes the encoder again; not when the panic came
/// from `on_event` itself, which would then panic again while the thread unwinds and so
/// abort the whole program. Nothing goes to the log here: the panic is there already
/// (the panic hook).
pub(super) fn spawn<F>(
    name: String,
    on_event: Arc<F>,
    read: impl FnOnce(&dyn Fn(EncoderEvent) -> bool) + Send + 'static,
) -> std::io::Result<JoinHandle<()>>
where
    F: Fn(EncoderEvent) -> bool + Send + Sync + 'static,
{
    std::thread::Builder::new().name(name).spawn(move || {
        let telling = Cell::new(false);
        let tell = |event| {
            telling.set(true);
            let more = on_event(event);
            telling.set(false);
            more
        };
        let mut end = BusEnd {
            on_event: Arc::clone(&on_event),
            telling: &telling,
            returned: false,
        };
        read(&tell);
        end.returned = true;
    })
}

/// Says that the bus thread stopped abnormally when it is dropped before `read`
/// returned (while the thread unwinds), unless the owner's `on_event` was what
/// panicked (`telling`).
struct BusEnd<'a, F: Fn(EncoderEvent) -> bool> {
    on_event: Arc<F>,
    telling: &'a Cell<bool>,
    returned: bool,
}

impl<F: Fn(EncoderEvent) -> bool> Drop for BusEnd<'_, F> {
    fn drop(&mut self) {
        if !self.returned && !self.telling.get() {
            (self.on_event)(EncoderEvent::Failed(
                "the encoder's bus thread stopped abnormally".to_owned(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// What an owner was told, in order.
    type Told = Arc<Mutex<Vec<String>>>;

    /// What an owner hears, in order: the text of each failure, or `other`.
    fn heard() -> (
        Told,
        Arc<impl Fn(EncoderEvent) -> bool + Send + Sync + 'static>,
    ) {
        let told = Arc::new(Mutex::new(Vec::new()));
        let to = Arc::clone(&told);
        let on_event = move |e: EncoderEvent| {
            let what = match e {
                EncoderEvent::Failed(why) => why,
                _ => "other".to_owned(),
            };
            to.lock().unwrap().push(what);
            false
        };
        (told, Arc::new(on_event))
    }

    fn name() -> String {
        "gst-bus-test".to_owned()
    }

    /// A bus thread that panics tells its owner that the encoder failed, once.
    #[test]
    fn a_bus_thread_that_panics_says_the_encoder_failed() {
        let (told, on_event) = heard();
        let thread = spawn(name(), on_event, |_| panic!("a bug in the bus loop")).unwrap();
        assert!(thread.join().is_err(), "it panicked");
        assert_eq!(
            *told.lock().unwrap(),
            ["the encoder's bus thread stopped abnormally"]
        );
    }

    /// A bus thread that ends by itself adds nothing to what it said: one failure it
    /// read on the bus stays one event, and an end with nothing to say (the encoder
    /// dropped) stays none.
    #[test]
    fn a_bus_thread_that_ends_adds_no_event() {
        let (told, on_event) = heard();
        let thread = spawn(name(), on_event, |tell| {
            tell(EncoderEvent::Failed("not negotiated".to_owned()));
        })
        .unwrap();
        thread.join().unwrap();
        assert_eq!(*told.lock().unwrap(), ["not negotiated"]);

        let (told, on_event) = heard();
        spawn(name(), on_event, |_| {}).unwrap().join().unwrap();
        assert!(told.lock().unwrap().is_empty());
    }

    /// The owner's own callback panics: the thread ends without calling it again while
    /// it unwinds (which would abort the program).
    #[test]
    fn a_callback_that_panics_is_not_called_again() {
        let calls = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&calls);
        let on_event = Arc::new(move |_: EncoderEvent| -> bool {
            counted.fetch_add(1, Ordering::Relaxed);
            panic!("a bug in the owner")
        });
        let thread = spawn(name(), on_event, |tell| {
            tell(EncoderEvent::Failed("not negotiated".to_owned()));
        })
        .unwrap();
        assert!(
            thread.join().is_err(),
            "it panicked, and the program goes on"
        );
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }
}
