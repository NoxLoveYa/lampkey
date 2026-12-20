//! STUB: the 60HE family only. Replaced by the full model table from the parallel session; keep the
//! public signatures identical.

use led_core::{Layout, LayoutVariant};

pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub slug: &'static str,
    pub device_type: u8,
    pub max_rows: u8,
    pub max_cols: u8,
    pub variants: &'static [LayoutVariant],
    pub default_variant: LayoutVariant,
}

pub const VENDOR_IDS: &[u16] = &[0x31E3, 0x03EB];

const VARIANTS_60: &[LayoutVariant] = &[LayoutVariant::Ansi, LayoutVariant::Iso];

const MODELS: &[Model] = &[
    model_60(0x1300, "Wooting 60HE", "60he"),
    model_60(0x1310, "Wooting 60HE (ARM)", "60he-arm"),
    model_60(0x1320, "Wooting 60HE+", "60he-plus"),
    model_60(0x1340, "Wooting 60HE V2", "60he-v2"),
];

const fn model_60(pid: u16, name: &'static str, slug: &'static str) -> Model {
    Model {
        pid,
        name,
        slug,
        device_type: 3,
        max_rows: 6,
        max_cols: 14,
        variants: VARIANTS_60,
        default_variant: LayoutVariant::Ansi,
    }
}

pub fn all() -> &'static [Model] {
    MODELS
}

/// Also matches the gamepad-mode alternative PIDs (`pid & 0xFFF0`).
pub fn by_pid(pid: u16) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.pid == pid & 0xFFF0)
}

pub fn by_device_type(device_type: u8) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.device_type == device_type)
}

pub fn layout_id(model: &Model, v: LayoutVariant) -> String {
    format!("wooting/{}-{}", model.slug, v.slug())
}

/// Stub: a generic grid of the model's matrix under the requested id.
pub fn load_layout(id: &str) -> Option<Layout> {
    let (slug, variant) = id.strip_prefix("wooting/")?.rsplit_once('-')?;
    let model = MODELS.iter().find(|m| m.slug == slug)?;
    let variant = model.variants.iter().find(|v| v.slug() == variant)?;
    let mut layout = Layout::generic_grid(model.max_rows, model.max_cols);
    layout.id = id.to_string();
    layout.model = model.name.to_string();
    layout.variant = *variant;
    Some(layout)
}
