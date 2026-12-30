//! The one thread that asks the boards, and what waits for it.

// Only Windows has boards to ask so far.
#![cfg_attr(not(windows), allow(dead_code))]

use std::{
    any::TypeId,
    io,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, SyncSender},
    },
    thread,
};

use led_core::{Answered, HidPort, Pending, VendorHid};

use super::{Bus, Unsettled, exchange};

/// The exchanges that may wait for their turn.
const WAITING: usize = 8;

type Job<B> = Box<dyn FnOnce(&B, &mut Unsettled) + Send>;

/// Asks the board that `board` names, on a thread that does nothing else; `read` puts the questions. `answered` is
/// called when what is given back has the answer, or will have none. `None`, without it: nothing may be sent to that
/// board, or the same is already being asked of it.
#[cfg(windows)]
pub fn ask_board<T: Send + 'static>(
    board: (u16, u16),
    hid: VendorHid,
    read: fn(&mut dyn HidPort) -> io::Result<T>,
    answered: Answered,
) -> Option<Pending<T>> {
    static QUEUE: std::sync::OnceLock<Option<Queue<super::windows::Hid>>> =
        std::sync::OnceLock::new();
    let start = || {
        Queue::start(super::windows::Hid::default)
            .inspect_err(|e| log::warn!("cannot ask the keyboards: {e}"))
            .ok()
    };
    QUEUE
        .get_or_init(start)
        .as_ref()?
        .ask(board, hid, read, answered)
}

#[cfg(not(windows))]
pub fn ask_board<T: Send + 'static>(
    _board: (u16, u16),
    _hid: VendorHid,
    _read: fn(&mut dyn HidPort) -> io::Result<T>,
    _answered: Answered,
) -> Option<Pending<T>> {
    None
}

struct Queue<B> {
    jobs: SyncSender<Job<B>>,
    waiting: Mutex<Vec<Waiting>>,
}

/// An exchange that is queued or under way.
struct Waiting {
    model: (u16, u16),
    answer: TypeId,
    called_off: Arc<AtomicBool>,
    /// Gone when the exchange is over.
    running: Weak<()>,
}

/// Calls back when dropped: every way out of an exchange tells the one who waits.
struct Wake(Option<Answered>);

impl Drop for Wake {
    fn drop(&mut self) {
        if let Some(answered) = self.0.take() {
            answered();
        }
    }
}

impl<B: Bus + 'static> Queue<B> {
    /// `bus` is made on the thread, and stays there.
    fn start(bus: impl FnOnce() -> B + Send + 'static) -> io::Result<Self> {
        let (jobs, queued) = mpsc::sync_channel::<Job<B>>(WAITING);
        thread::Builder::new()
            .name("lampkey-ask".into())
            .spawn(move || {
                let bus = bus();
                let mut unsettled = Unsettled::default();
                for job in queued {
                    job(&bus, &mut unsettled);
                }
            })?;
        Ok(Self {
            jobs,
            waiting: Mutex::default(),
        })
    }

    fn ask<T: Send + 'static>(
        &self,
        board: (u16, u16),
        hid: VendorHid,
        read: fn(&mut dyn HidPort) -> io::Result<T>,
        answered: Answered,
    ) -> Option<Pending<T>> {
        // One name for a board, whichever of its ids it was asked by.
        let model = *hid.ids_of(board).first()?;
        let mut waiting = self.waiting.lock().unwrap_or_else(|e| e.into_inner());
        waiting.retain(|w| w.running.strong_count() > 0 && !w.called_off.load(Ordering::SeqCst));
        let answer = TypeId::of::<T>();
        if waiting
            .iter()
            .any(|w| w.model == model && w.answer == answer)
        {
            return None;
        }
        let (tx, called_off, pending) = Pending::channel();
        let running = Arc::new(());
        waiting.push(Waiting {
            model,
            answer,
            called_off: Arc::clone(&called_off),
            running: Arc::downgrade(&running),
        });
        let wake = Wake(Some(answered));
        let job: Job<B> = Box::new(move |bus, unsettled| {
            match exchange(bus, unsettled, &hid, board, &called_off, read) {
                Ok(answer) => {
                    let _ = tx.send(answer);
                }
                Err(e) => log::debug!("cannot ask {:04x}:{:04x}: {e}", board.0, board.1),
            }
            // In this order: the one woken finds the answer or the closed channel, and may ask again.
            drop(running);
            drop(tx);
            drop(wake);
        });
        self.jobs.try_send(job).ok()?;
        Some(pending)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{Receiver, Sender, TryRecvError},
        time::Duration,
    };

    use led_core::AppId;

    use super::{super::Collection, super::Wire, *};

    const BOARD: (u16, u16) = (0x1234, 0x0010);
    const HID: VendorHid = VendorHid {
        usage_page: 0xFF00,
        usage: 1,
        input_report: 16,
        feature_report: 8,
        boards: &[AppId {
            usb: BOARD,
            model: BOARD,
        }],
    };

    /// Longer than anything here takes: only a test that fails waits it out.
    const WAIT: Duration = Duration::from_secs(30);

    /// Names who asks, by the last of the ids it may ask at, and waits to be let go. The board has no interface.
    struct Gate {
        entered: Sender<u16>,
        release: Receiver<()>,
    }

    /// [`HID`] for the asker `name`, which [`Gate`] then tells apart from the others.
    fn asker(name: u16) -> VendorHid {
        let of_board = |usb| AppId { usb, model: BOARD };
        VendorHid {
            boards: Box::leak(Box::new([of_board(BOARD), of_board((BOARD.0, name))])),
            ..HID
        }
    }

    struct Nothing;

    impl Wire for Nothing {
        fn now(&self) -> Duration {
            Duration::ZERO
        }

        fn drain(&mut self) -> io::Result<()> {
            Ok(())
        }

        fn send(&mut self, _: &[u8], _: Duration) -> io::Result<()> {
            panic!("nothing is there to send to");
        }

        fn receive(&mut self, _: Duration) -> io::Result<Option<Vec<u8>>> {
            Ok(None)
        }
    }

    impl Bus for Gate {
        type Wire = Nothing;

        fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
            Ok(vec![BOARD])
        }

        fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
            let _ = self.entered.send(ids[ids.len() - 1].1);
            let _ = self.release.recv_timeout(WAIT);
            Ok(Vec::new())
        }

        fn open(&self, _: &Collection) -> io::Result<Nothing> {
            Ok(Nothing)
        }
    }

    #[test]
    fn a_board_is_asked_once_at_a_time_and_whoever_waits_is_woken() {
        let (entered, asked) = mpsc::channel();
        let (release, held) = mpsc::channel();
        let queue = Queue::start(move || Gate {
            entered,
            release: held,
        })
        .unwrap();
        let (woken, wakes) = mpsc::channel();
        let ask = |name: u16| {
            let woken = woken.clone();
            let answered = Box::new(move || woken.send(name).unwrap());
            queue.ask::<()>(BOARD, asker(name), |_| Ok(()), answered)
        };
        let entered = || asked.recv_timeout(WAIT);
        let wake = || wakes.recv_timeout(WAIT);

        let first = ask(1).unwrap();
        assert_eq!(entered(), Ok(1));
        assert!(ask(2).is_none(), "it is being asked");
        drop(first);
        let second = ask(3).expect("the first one was called off");
        assert_eq!(second.try_recv(), Err(TryRecvError::Empty));
        release.send(()).unwrap();
        assert_eq!(wake(), Ok(1));
        assert_eq!(entered(), Ok(3));
        release.send(()).unwrap();
        assert_eq!(wake(), Ok(3));
        assert_eq!(second.try_recv(), Err(TryRecvError::Disconnected));
        // A called off one that waits for its turn does not look at the devices at all.
        let third = ask(4).unwrap();
        assert_eq!(entered(), Ok(4));
        let other = queue.ask::<u8>(BOARD, asker(40), |_| Ok(0), Box::new(|| {}));
        drop(other.expect("another question"));
        release.send(()).unwrap();
        assert_eq!(wake(), Ok(4));
        drop(third);
        let fifth = ask(5).unwrap();
        assert_eq!(entered(), Ok(5), "not the one called off");
        release.send(()).unwrap();
        assert_eq!(wake(), Ok(5));
        assert_eq!(asked.try_recv(), Err(TryRecvError::Empty));
        drop(fifth);
    }
}
