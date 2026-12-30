//! The GUI's one connection to the daemon, driven by two threads so the UI thread never blocks on the pipe.
//!
//! - **writer** waits on a channel of `(Request, tag)`. It queues the tag, then writes the frame.
//! - **reader** blocks on the pipe. A `Response::Event` goes out as [`Incoming::Event`]; any other reply
//!   belongs to the oldest request still waiting (the daemon answers one reply per request, in order), so
//!   its tag is popped and the reply goes out as [`Incoming::Reply`].
//!
//! The tag is whatever the caller needs to interpret the reply (`T`); the client doesn't look at it. Both
//! threads call one `sink`, which the GUI points at `slint::invoke_from_event_loop`. A broken pipe ends both
//! threads with one [`Incoming::Closed`].

use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

use led_core::{
    device::Event,
    ipc::{IpcError, Request, Response, read_frame, write_frame},
};

#[derive(Debug)]
pub enum Incoming<T> {
    /// The reply to the request sent with `tag`.
    Reply(T, Response),
    Event(Event),
    /// The pipe broke (daemon quit or crashed); no more messages follow.
    Closed(String),
}

pub struct Client<T> {
    requests: mpsc::Sender<Queued<T>>,
}

/// What waits for the writer, in order.
enum Queued<T> {
    Request(Request, T),
    /// Told once every request queued before is answered.
    Answered(mpsc::Sender<()>),
}

/// A request written and not yet answered.
struct Waiting<T> {
    tag: T,
    /// Told when the answer comes: each [`Client::flush`] that waits for this one.
    flushes: Vec<mpsc::Sender<()>>,
}

impl<T: Send + 'static> Client<T> {
    /// Starts the two threads on the two halves of the connection.
    pub fn start<R, W>(
        mut reader: R,
        mut writer: W,
        sink: impl Fn(Incoming<T>) + Send + Sync + 'static,
    ) -> io::Result<Self>
    where
        R: Read + Send + 'static,
        W: Write + Send + 'static,
    {
        let sink = Arc::new(sink);
        let waiting = Arc::new(Mutex::new(VecDeque::<Waiting<T>>::new()));
        let (requests, queue) = mpsc::channel::<Queued<T>>();

        // Both threads can notice that the pipe broke: said once.
        let closed = Arc::new(AtomicBool::new(false));
        let (read_sink, read_waiting) = (sink.clone(), waiting.clone());
        let read_closed = closed.clone();
        thread::Builder::new()
            .name("lampkey-gui-read".into())
            .spawn(move || {
                let why = loop {
                    match read_frame::<_, Response>(&mut reader) {
                        Ok(Response::Event(event)) => read_sink(Incoming::Event(event)),
                        Ok(reply) => {
                            let waited = read_waiting
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .pop_front();
                            match waited {
                                Some(Waiting { tag, flushes }) => {
                                    read_sink(Incoming::Reply(tag, reply));
                                    for flush in flushes {
                                        let _ = flush.send(());
                                    }
                                }
                                None => {
                                    log::warn!("daemon reply with no request waiting: {reply:?}")
                                }
                            }
                        }
                        Err(e) => break e.to_string(),
                    }
                };
                let first = !read_closed.swap(true, Ordering::SeqCst);
                // No answer comes any more: a flush that waits for one is told so by its channel closing.
                read_waiting
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear();
                if first {
                    read_sink(Incoming::Closed(why));
                }
            })?;

        thread::Builder::new()
            .name("lampkey-gui-write".into())
            .spawn(move || {
                // Ends when the `Client` is dropped (the channel closes) or the pipe breaks.
                while let Ok(queued) = queue.recv() {
                    let (request, tag) = match queued {
                        Queued::Request(request, tag) => (request, tag),
                        Queued::Answered(done) => {
                            let mut waiting = waiting.lock().unwrap_or_else(|e| e.into_inner());
                            match waiting.back_mut() {
                                Some(last) => last.flushes.push(done),
                                // Empty because all is answered, not because the reader gave up.
                                None if !closed.load(Ordering::SeqCst) => {
                                    let _ = done.send(());
                                }
                                None => {}
                            }
                            continue;
                        }
                    };
                    // Queue the tag first: the reply can't beat it to the reader.
                    waiting
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push_back(Waiting {
                            tag,
                            flushes: Vec::new(),
                        });
                    match write_frame(&mut writer, &request) {
                        Ok(()) => {}
                        // Checked before any byte is written: the pipe is intact, only this request fails.
                        Err(e @ IpcError::FrameTooLarge(_)) => {
                            let last = waiting.lock().unwrap_or_else(|e| e.into_inner()).pop_back();
                            if let Some(Waiting { tag, .. }) = last {
                                sink(Incoming::Reply(tag, Response::Error(e.to_string())));
                            }
                        }
                        Err(e) => {
                            if !closed.swap(true, Ordering::SeqCst) {
                                sink(Incoming::Closed(e.to_string()));
                            }
                            break;
                        }
                    }
                }
            })?;

        Ok(Client { requests })
    }

    /// Queues `request`; never blocks. A request after the connection closed is dropped.
    pub fn send(&self, request: Request, tag: T) {
        if self.requests.send(Queued::Request(request, tag)).is_err() {
            log::debug!("request dropped, the connection is closed");
        }
    }

    /// Waits until the daemon has answered every request sent so far, `most` at the longest. A request only in the
    /// pipe is not enough: the writer goes with this process, and a daemon that ends leaves unread what it has not
    /// taken. `false`: not all are answered, or the connection is closed.
    pub fn flush(&self, most: Duration) -> bool {
        let (done, answered) = mpsc::channel();
        self.requests.send(Queued::Answered(done)).is_ok() && answered.recv_timeout(most).is_ok()
    }
}

pub type Halves = (Box<dyn Read + Send>, Box<dyn Write + Send>);

/// The two halves of an established connection, readable and writable at the same time. Do the handshake
/// first: it needs the whole stream.
#[cfg(windows)]
pub fn split(stream: platform::ipc::IpcStream) -> io::Result<Halves> {
    /// Both threads hold the stream: `&IpcStream` reads and writes. The pipe handle is overlapped
    /// (platform::ipc), so a read in flight doesn't hold up a write.
    struct Shared(Arc<platform::ipc::IpcStream>);

    impl Read for Shared {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            (&*self.0).read(buf)
        }
    }

    impl Write for Shared {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            (&*self.0).write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            (&*self.0).flush()
        }
    }

    let stream = Arc::new(stream);
    Ok((Box::new(Shared(stream.clone())), Box::new(Shared(stream))))
}

#[cfg(not(windows))]
pub fn split(_: platform::ipc::IpcStream) -> io::Result<Halves> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the GUI needs Windows for now",
    ))
}

#[cfg(test)]
mod tests {
    use std::{
        sync::mpsc::{Receiver, Sender, channel},
        time::Duration,
    };

    use led_core::{DeviceId, device::Topic};

    use super::*;

    /// One direction of an in-memory pipe.
    struct PipeRead(Receiver<Vec<u8>>, Vec<u8>);
    struct PipeWrite(Sender<Vec<u8>>);

    impl Read for PipeRead {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                match self.0.recv() {
                    Ok(chunk) => self.1 = chunk,
                    Err(_) => return Ok(0),
                }
            }
            let n = buf.len().min(self.1.len());
            buf[..n].copy_from_slice(&self.1[..n]);
            self.1.drain(..n);
            Ok(n)
        }
    }

    impl Write for PipeWrite {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0
                .send(buf.to_vec())
                .map_err(|_| io::ErrorKind::BrokenPipe)?;
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn pipe() -> (PipeWrite, PipeRead) {
        let (tx, rx) = channel();
        (PipeWrite(tx), PipeRead(rx, Vec::new()))
    }

    const WAIT: Duration = Duration::from_secs(10);

    /// A client on in-memory pipes, plus the daemon's ends.
    fn setup() -> (
        Client<&'static str>,
        Receiver<Incoming<&'static str>>,
        PipeRead,
        PipeWrite,
    ) {
        let (to_daemon, daemon_in) = pipe();
        let (daemon_out, from_daemon) = pipe();
        let (out_tx, out_rx) = channel();
        let out_tx = Mutex::new(out_tx);
        let client = Client::start(from_daemon, to_daemon, move |m| {
            let _ = out_tx.lock().unwrap().send(m);
        })
        .unwrap();
        (client, out_rx, daemon_in, daemon_out)
    }

    fn device() -> DeviceId {
        DeviceId("d".into())
    }

    #[test]
    fn replies_come_back_with_their_tags_in_order() {
        let (client, out, mut daemon_in, mut daemon_out) = setup();
        client.send(Request::ListDevices, "list");
        client.send(Request::GetFrame { device: device() }, "frame");
        assert_eq!(
            read_frame::<_, Request>(&mut daemon_in).unwrap(),
            Request::ListDevices
        );
        assert_eq!(
            read_frame::<_, Request>(&mut daemon_in).unwrap(),
            Request::GetFrame { device: device() }
        );
        write_frame(&mut daemon_out, &Response::Devices(vec![])).unwrap();
        write_frame(&mut daemon_out, &Response::Error("nope".into())).unwrap();
        match out.recv_timeout(WAIT).unwrap() {
            Incoming::Reply("list", Response::Devices(d)) => assert!(d.is_empty()),
            other => panic!("{other:?}"),
        }
        match out.recv_timeout(WAIT).unwrap() {
            Incoming::Reply("frame", Response::Error(e)) => assert_eq!(e, "nope"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn events_between_a_request_and_its_reply_do_not_steal_the_tag() {
        let (client, out, mut daemon_in, mut daemon_out) = setup();
        client.send(Request::Subscribe(Topic::Devices), "sub");
        read_frame::<_, Request>(&mut daemon_in).unwrap();
        write_frame(
            &mut daemon_out,
            &Response::Event(Event::DeviceRemoved(device())),
        )
        .unwrap();
        write_frame(&mut daemon_out, &Response::Ok).unwrap();
        assert!(matches!(
            out.recv_timeout(WAIT).unwrap(),
            Incoming::Event(Event::DeviceRemoved(_))
        ));
        assert!(matches!(
            out.recv_timeout(WAIT).unwrap(),
            Incoming::Reply("sub", Response::Ok)
        ));
    }

    #[test]
    fn events_before_any_request_are_delivered() {
        let (_client, out, _daemon_in, mut daemon_out) = setup();
        write_frame(
            &mut daemon_out,
            &Response::Event(Event::DeviceRemoved(device())),
        )
        .unwrap();
        assert!(matches!(
            out.recv_timeout(WAIT).unwrap(),
            Incoming::Event(_)
        ));
    }

    #[test]
    fn a_closed_pipe_reports_closed_once() {
        let (client, out, daemon_in, daemon_out) = setup();
        drop(daemon_out);
        assert!(matches!(
            out.recv_timeout(WAIT).unwrap(),
            Incoming::Closed(_)
        ));
        // The writer notices a broken pipe on its next write.
        drop(daemon_in);
        client.send(Request::ListDevices, "late");
        // Both threads end and drop the sink, with nothing more said.
        drop(client);
        assert!(out.recv_timeout(WAIT).is_err());
    }

    #[test]
    fn an_oversized_request_fails_alone_and_the_client_stays_usable() {
        let (client, out, mut daemon_in, mut daemon_out) = setup();
        client.send(
            Request::ImportProfile {
                json: " ".repeat(1_100_000),
            },
            "big",
        );
        match out.recv_timeout(WAIT).unwrap() {
            Incoming::Reply("big", Response::Error(_)) => {}
            other => panic!("{other:?}"),
        }
        client.send(Request::ListDevices, "list");
        assert_eq!(
            read_frame::<_, Request>(&mut daemon_in).unwrap(),
            Request::ListDevices
        );
        write_frame(&mut daemon_out, &Response::Devices(vec![])).unwrap();
        assert!(matches!(
            out.recv_timeout(WAIT).unwrap(),
            Incoming::Reply("list", Response::Devices(_))
        ));
    }

    #[test]
    fn a_flush_waits_for_the_daemons_answer_and_never_for_ever() {
        let (client, _out, mut daemon_in, mut daemon_out) = setup();
        assert!(client.flush(WAIT), "nothing was asked");
        client.send(Request::ListDevices, "last");
        read_frame::<_, Request>(&mut daemon_in).unwrap();
        // In the pipe is not enough: a daemon that ends now would never act on it.
        assert!(!client.flush(Duration::from_millis(50)), "not answered");
        write_frame(&mut daemon_out, &Response::Devices(vec![])).unwrap();
        assert!(client.flush(WAIT));

        // Two that wait for one answer are both told. The request after them says that both are queued.
        client.send(Request::ListDevices, "shared");
        let waiters = [(); 2].map(|()| {
            let (done, answered) = mpsc::channel();
            client.requests.send(Queued::Answered(done)).unwrap();
            answered
        });
        client.send(Request::ListDevices, "after");
        read_frame::<_, Request>(&mut daemon_in).unwrap();
        read_frame::<_, Request>(&mut daemon_in).unwrap();
        write_frame(&mut daemon_out, &Response::Devices(vec![])).unwrap();
        for answered in waiters {
            answered.recv_timeout(WAIT).unwrap();
        }
        write_frame(&mut daemon_out, &Response::Devices(vec![])).unwrap();

        // A daemon that goes is no reason to wait.
        client.send(Request::ListDevices, "late");
        read_frame::<_, Request>(&mut daemon_in).unwrap();
        drop(daemon_out);
        assert!(!client.flush(WAIT));
    }

    #[test]
    fn sending_never_blocks_the_caller() {
        let (client, _out, _daemon_in, _daemon_out) = setup();
        for _ in 0..1000 {
            client.send(Request::ListDevices, "spam");
        }
    }
}
