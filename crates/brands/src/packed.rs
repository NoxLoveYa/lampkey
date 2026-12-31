//! The layout files as `build.rs` packed them. Those of one brand are unpacked and parsed when one of its layouts is
//! first asked for, and the layouts are kept.

use std::{collections::BTreeMap, io::Read, sync::OnceLock};

use flate2::read::DeflateDecoder;
use led_core::{Layout, Layouts};

/// `(brand folder, [(layout id, bytes of its file)], the files deflated as one)`.
type Packed = (
    &'static str,
    &'static [(&'static str, usize)],
    &'static [u8],
);

const PACKED: &[Packed] = include!(concat!(env!("OUT_DIR"), "/packed.rs"));

/// The id and text of every layout file of the brand folder, by id. Unpacks anew at each call, and nothing keeps the
/// texts.
pub fn files(brand: &str) -> Vec<(&'static str, String)> {
    let Some(&(_, files, packed)) = PACKED.iter().find(|(folder, ..)| *folder == brand) else {
        return Vec::new();
    };
    let mut unpacked = DeflateDecoder::new(packed);
    files
        .iter()
        // The bytes are the ones `build.rs` packed: this does not fail.
        .map_while(|&(id, len)| {
            let mut text = vec![0; len];
            unpacked.read_exact(&mut text).ok()?;
            Some((id, String::from_utf8(text).ok()?))
        })
        .collect()
}

pub(crate) struct PackedLayouts {
    brand: &'static str,
    parsed: OnceLock<BTreeMap<&'static str, Layout>>,
}

impl PackedLayouts {
    pub(crate) const fn new(brand: &'static str) -> Self {
        Self {
            brand,
            parsed: OnceLock::new(),
        }
    }

    /// A file that cannot be parsed, is not valid or has another id than its path is left out, so the program does
    /// without it instead of stopping: the contract test (`tests/contract.rs`) finds it.
    fn parsed(&self) -> &BTreeMap<&'static str, Layout> {
        self.parsed.get_or_init(|| {
            files(self.brand)
                .into_iter()
                .filter_map(|(id, text)| {
                    let layout = Layout::from_json(&text).ok()?;
                    // The size of a model's matrix is not known here; its provider's tests check the cells.
                    let ok = layout.id == id && layout.validate(u8::MAX, u8::MAX).is_ok();
                    ok.then_some((id, layout))
                })
                .collect()
        })
    }
}

impl Layouts for PackedLayouts {
    fn get(&self, id: &str) -> Option<Layout> {
        self.parsed().get(id).cloned()
    }

    fn each(&self, visit: &mut dyn FnMut(&Layout)) {
        self.parsed().values().for_each(visit);
    }
}
