//! What the IPC threads and the engine share about one connected GUI: the messages waiting to be written to it.

use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
    },
};

use led_core::{DeviceId, device::Event, ipc::Response};

/// A connected GUI. The id tells the engine whose layout check is whose.
#[derive(Clone)]
pub struct Client {
    pub id: u64,
    pub outbox: Arc<Outbox>,
}

impl Client {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            outbox: Arc::new(Outbox::default()),
        }
    }
}

/// Messages for one GUI, read by that client's writer thread.
///
/// Replies queue in order. Events are state, not history (`DeviceChanged` carries the whole entry), so only the
/// newest event per device is kept: a GUI that stops reading costs a few entries, never grows the queue, and
/// never blocks the engine, and when it reads again it sees the current state.
#[derive(Default)]
pub struct Outbox {
    queue: Mutex<Queue>,
    /// Something to read.
    ready: Condvar,
    /// Room for another reply.
    space: Condvar,
    /// Events queued so far, also those a newer one replaced: tests count what the engine sent.
    #[cfg(test)]
    pub events_pushed: std::sync::atomic::AtomicUsize,
}

/// Replies a GUI may leave unread before its reader thread waits.
const MAX_REPLIES: usize = 64;

#[derive(Default)]
struct Queue {
    replies: VecDeque<Response>,
    events: BTreeMap<EventKey, Event>,
    closed: bool,
}

/// Events with the same key replace each other: each carries the whole state of its subject.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum EventKey {
    Device(DeviceId),
    Preview(DeviceId),
    Labels(DeviceId),
    ProfilesChanged,
    ActiveProfile,
    Provider(String),
    OpenInstall(String),
    Light,
}

fn key_of(event: &Event) -> EventKey {
    match event {
        Event::ProviderChanged { provider } => EventKey::Provider(provider.clone()),
        Event::OpenInstall { provider } => EventKey::OpenInstall(provider.clone()),
        Event::Light(_) => EventKey::Light,
        Event::DeviceChanged(entry) => EventKey::Device(entry.id.clone()),
        Event::DeviceRemoved(id) => EventKey::Device(id.clone()),
        Event::Preview { device, .. } => EventKey::Preview(device.clone()),
        Event::Labels { device, .. } => EventKey::Labels(device.clone()),
        Event::ProfilesChanged => EventKey::ProfilesChanged,
        Event::ActiveProfile(_) => EventKey::ActiveProfile,
    }
}

impl Outbox {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Queues a reply, waiting while [`MAX_REPLIES`] are already queued: a GUI that sends requests but never reads
    /// its answers stalls its own reader thread, not the daemon's memory. Only that thread calls this, never the
    /// engine. Returns at once when the queue is closed.
    pub fn push_reply(&self, reply: Response) {
        let mut queue = self.lock();
        while !queue.closed && queue.replies.len() >= MAX_REPLIES {
            queue = self.space.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
        if !queue.closed {
            queue.replies.push_back(reply);
            self.ready.notify_one();
        }
    }

    /// Replaces an older event about the same device.
    pub fn push_event(&self, event: Event) {
        let mut queue = self.lock();
        if !queue.closed {
            #[cfg(test)]
            self.events_pushed
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            queue.events.insert(key_of(&event), event);
            self.ready.notify_one();
        }
    }

    /// Ends the queue: pending messages are dropped and [`Outbox::next`] returns `None`.
    pub fn close(&self) {
        let mut queue = self.lock();
        queue.closed = true;
        queue.replies.clear();
        queue.events.clear();
        self.ready.notify_all();
        self.space.notify_all();
    }

    pub fn is_closed(&self) -> bool {
        self.lock().closed
    }

    /// Blocks for the next message, replies first. `None` once closed.
    pub fn next(&self) -> Option<Response> {
        let mut queue = self.lock();
        loop {
            if queue.closed {
                return None;
            }
            if let Some(reply) = queue.replies.pop_front() {
                self.space.notify_one();
                return Some(reply);
            }
            if let Some((_, event)) = queue.events.pop_first() {
                return Some(Response::Event(event));
            }
            queue = self.ready.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }

    #[cfg(test)]
    pub fn try_next(&self) -> Option<Response> {
        let mut queue = self.lock();
        queue
            .replies
            .pop_front()
            .or_else(|| queue.events.pop_first().map(|(_, e)| Response::Event(e)))
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use led_core::device::{DeviceEntry, DeviceStatus};

    use super::*;

    fn entry(id: &str, status: DeviceStatus) -> DeviceEntry {
        DeviceEntry {
            id: DeviceId(id.into()),
            provider: "p".into(),
            name: id.into(),
            usb: (1, 2),
            status,
            layout: None,
            caps: None,
            sdk_offer: None,
            switch: None,
        }
    }

    #[test]
    fn replies_come_first_and_in_order() {
        let outbox = Outbox::default();
        outbox.push_event(Event::DeviceRemoved(DeviceId("a".into())));
        outbox.push_reply(Response::Ok);
        outbox.push_reply(Response::Error("x".into()));
        assert_eq!(outbox.next(), Some(Response::Ok));
        assert_eq!(outbox.next(), Some(Response::Error("x".into())));
        assert!(matches!(outbox.next(), Some(Response::Event(_))));
    }

    #[test]
    fn a_slow_reader_only_sees_the_newest_event_per_device() {
        let outbox = Outbox::default();
        for status in [
            DeviceStatus::Ready,
            DeviceStatus::Disconnected,
            DeviceStatus::Ready,
        ] {
            outbox.push_event(Event::DeviceChanged(entry("a", status)));
        }
        outbox.push_event(Event::DeviceChanged(entry("b", DeviceStatus::Ready)));
        outbox.push_event(Event::DeviceRemoved(DeviceId("b".into())));
        let mut seen = Vec::new();
        while let Some(r) = outbox.try_next() {
            seen.push(r);
        }
        assert_eq!(
            seen,
            [
                Response::Event(Event::DeviceChanged(entry("a", DeviceStatus::Ready))),
                Response::Event(Event::DeviceRemoved(DeviceId("b".into()))),
            ]
        );
    }

    #[test]
    fn previews_and_profile_events_replace_only_their_own_kind() {
        use led_core::{Frame, ProfileId, Rgb, profile::ActiveProfile};
        let id = DeviceId("a".into());
        let preview = |n| Event::Preview {
            device: id.clone(),
            frame: Frame::filled(n, Rgb::WHITE),
            keys_down: vec![],
        };
        let active = |unsaved| {
            Event::ActiveProfile(ActiveProfile {
                id: ProfileId::new("p").unwrap(),
                unsaved,
            })
        };
        let outbox = Outbox::default();
        outbox.push_event(Event::DeviceChanged(entry("a", DeviceStatus::Ready)));
        outbox.push_event(preview(1));
        outbox.push_event(preview(2));
        outbox.push_event(Event::ProfilesChanged);
        outbox.push_event(Event::ProfilesChanged);
        outbox.push_event(active(true));
        outbox.push_event(active(false));
        let mut seen = Vec::new();
        while let Some(Response::Event(e)) = outbox.try_next() {
            seen.push(e);
        }
        assert_eq!(seen.len(), 4, "{seen:?}");
        assert!(seen.contains(&preview(2)) && !seen.contains(&preview(1)));
        assert!(seen.contains(&active(false)) && !seen.contains(&active(true)));
        assert!(seen.contains(&Event::DeviceChanged(entry("a", DeviceStatus::Ready))));
    }

    #[test]
    fn next_blocks_until_a_push_and_ends_on_close() {
        let outbox = Arc::new(Outbox::default());
        let reader = thread::spawn({
            let outbox = Arc::clone(&outbox);
            move || (outbox.next(), outbox.next())
        });
        // Whether the reader waits first or the push comes first, close ends it: the reply may or may not be
        // taken before the queue is dropped.
        outbox.push_reply(Response::Ok);
        outbox.close();
        let (first, second) = reader.join().unwrap();
        assert!(matches!(first, Some(Response::Ok) | None));
        assert_eq!(second, None);
        outbox.push_reply(Response::Ok);
        assert_eq!(outbox.next(), None, "nothing is queued after close");
        assert!(outbox.is_closed());
    }

    #[test]
    fn replies_wait_for_a_reader_beyond_the_limit() {
        let outbox = Arc::new(Outbox::default());
        let (done, finished) = std::sync::mpsc::channel();
        let writer = thread::spawn({
            let outbox = Arc::clone(&outbox);
            move || {
                for _ in 0..=MAX_REPLIES {
                    outbox.push_reply(Response::Ok);
                }
                done.send(()).unwrap();
            }
        });
        // MAX_REPLIES + 1 pushes and nobody reading: the last one waits. The wait below is for something that must
        // not happen, so it can only make a broken queue pass by luck, never a working one fail.
        while outbox.lock().replies.len() < MAX_REPLIES {
            thread::yield_now();
        }
        assert!(
            finished
                .recv_timeout(std::time::Duration::from_millis(100))
                .is_err(),
            "the 65th reply went through with no reader"
        );
        // Reading one makes room.
        assert_eq!(outbox.next(), Some(Response::Ok));
        finished
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the waiting push resumes once a reply is read");
        writer.join().unwrap();
        // Closing wakes a waiting push as well.
        let outbox = Arc::new(Outbox::default());
        let writer = thread::spawn({
            let outbox = Arc::clone(&outbox);
            move || {
                for _ in 0..=MAX_REPLIES {
                    outbox.push_reply(Response::Ok);
                }
            }
        });
        while outbox.lock().replies.len() < MAX_REPLIES {
            thread::yield_now();
        }
        outbox.close();
        writer.join().unwrap();
    }

    #[test]
    fn client_ids_differ() {
        assert_ne!(Client::new().id, Client::new().id);
    }
}
