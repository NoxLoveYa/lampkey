//! The interfaces for light as Windows has them.

use std::{io, time::Duration};

use led_core::SendBy;

use super::{
    gate::{Bus, Collection},
    interface::{Present, collections},
    link::Wire,
    transfer::{Port, Stuck, open_port},
};
use crate::{physical_device, system_events::present_usb};

pub(super) struct System;

impl Bus for System {
    type Wire = Light;

    fn devices(&self) -> io::Result<Vec<(u16, u16)>> {
        Ok(present_usb()?.iter().map(|u| (u.vid, u.pid)).collect())
    }

    fn collections(&self, ids: &[(u16, u16)]) -> io::Result<Vec<Collection>> {
        let found = collections(ids)?.into_iter();
        Ok(found
            .map(|Present { path, usb, caps }| {
                let device = physical_device::of_interface(&path);
                Collection {
                    path,
                    usb,
                    usage_page: caps.UsagePage,
                    usage: caps.Usage,
                    input_report: caps.InputReportByteLength,
                    output_report: caps.OutputReportByteLength,
                    feature_report: caps.FeatureReportByteLength,
                    device,
                    arrived: device.and_then(physical_device::arrived).unwrap_or(0),
                }
            })
            .collect())
    }

    fn open(&self, collection: &Collection, send: SendBy) -> io::Result<Light> {
        let input = collection.input_report.into();
        let port = open_port(&collection.path, input, Stuck::default())?;
        Ok(Light { port, send })
    }
}

/// A port, and how its reports go out.
pub(super) struct Light {
    port: Port,
    send: SendBy,
}

impl Light {
    /// A transfer that was over only as it was cancelled missed its limit all the same.
    fn in_time<T>(&self, done: T) -> io::Result<T> {
        match self.port.late {
            true => Err(io::ErrorKind::TimedOut.into()),
            false => Ok(done),
        }
    }
}

impl Wire for Light {
    fn now(&self) -> Duration {
        self.port.opened.elapsed()
    }

    fn drain(&mut self, limit: Duration) -> io::Result<()> {
        self.port.flush(limit)?;
        self.in_time(())
    }

    fn send(&mut self, report: &[u8], limit: Duration) -> io::Result<()> {
        match self.send {
            SendBy::Feature => self.port.set_feature(report, limit)?,
            SendBy::Output { .. } => self.port.write(report, limit)?,
        }
        self.in_time(())
    }

    fn receive(&mut self, limit: Duration) -> io::Result<Option<Vec<u8>>> {
        let report = self.port.read(limit)?;
        // No report at all is told as that; one that came as the wait was given up is too late.
        match report {
            Some(report) => self.in_time(Some(report)),
            None => Ok(None),
        }
    }
}
