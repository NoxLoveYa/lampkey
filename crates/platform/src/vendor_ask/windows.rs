//! The vendor interfaces as Windows has them, all input and output overlapped, so that every wait has an end.

use std::{io, time::Duration};

use super::{ANSWER, Bus, Collection, Wire};
use crate::{
    hid::{
        interface::{Present, collections},
        transfer::{Port, Stuck, open_port},
    },
    system_events::present_usb,
};

#[derive(Default)]
pub(super) struct Hid {
    stuck: Stuck,
}

impl Bus for Hid {
    type Wire = Port;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(present_usb()?.iter().map(|u| (u.vid, u.pid)).collect())
    }

    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
        let found = collections(ids)?.into_iter();
        Ok(found
            .map(|Present { path, usb, caps }| Collection {
                path,
                usb,
                usage_page: caps.UsagePage,
                usage: caps.Usage,
                input_report: caps.InputReportByteLength,
                feature_report: caps.FeatureReportByteLength,
            })
            .collect())
    }

    fn open(&self, collection: &Collection) -> io::Result<Port> {
        let input = collection.input_report.into();
        open_port(&collection.path, input, self.stuck.clone())
    }
}

impl Wire for Port {
    fn now(&self) -> Duration {
        self.opened.elapsed()
    }

    fn drain(&mut self) -> io::Result<()> {
        self.flush(ANSWER)
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        self.set_feature(report, limit)
    }

    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
        self.read(limit)
    }
}

#[cfg(test)]
mod tests {
    use std::{io::Write, os::windows::io::OwnedHandle};

    use super::*;
    use crate::{hid::transfer::signalled_within, vendor_keys::imp::tests::pipe};

    impl Hid {
        /// A port over `file`, which stands in for the device.
        fn port(&self, path: String, file: OwnedHandle, input: usize) -> Port {
            Port::new(path, file, input, self.stuck.clone())
        }
    }

    #[test]
    fn a_port_whose_transfer_does_not_end_does_nothing_more() {
        let (mut device, client) = pipe();
        let mut port = Hid::default().port("pipe".into(), client, 2);
        // As when Windows holds on to the transfer, also once it is cancelled.
        port.wait = |_, _| false;
        let held = port.receive(Duration::ZERO).map_err(|e| e.kind());
        assert_eq!(held, Err(io::ErrorKind::TimedOut), "not a quiet read");
        port.wait = signalled_within;
        device.write_all(&[1, 2]).unwrap();
        let after = port.receive(Duration::from_secs(30));
        assert!(after.is_err(), "a report is there, and is not read");
    }
}
