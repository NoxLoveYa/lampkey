//! What the SDK reports for a board -> model, layout id and how sure we are.

use led_core::{Layout, LayoutStatus, LayoutVariant};

use crate::models::{self, Model};

/// An owned copy of the SDK's `WOOTING_USB_META` fields we use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceMeta {
    pub model: String,
    pub device_type: i32,
    /// `WOOTING_DEVICE_LAYOUT`, -1 unknown.
    pub layout: i32,
    pub max_rows: u8,
    pub max_cols: u8,
}

#[derive(Clone, Copy)]
pub struct Resolved {
    /// `None` for a board newer than our table.
    pub model: Option<&'static Model>,
    pub status: LayoutStatus,
}

/// SDK layout enum: ANSI, ISO, JIS, ANSI_SPLIT, ISO_SPLIT.
fn variant_from_sdk(layout: i32) -> Option<LayoutVariant> {
    usize::try_from(layout)
        .ok()
        .and_then(|i| LayoutVariant::ALL.get(i).copied())
}

/// The model by its SDK name, else by device type (a variant of the 60HE we do not list by name).
fn find_model(meta: &DeviceMeta) -> Option<&'static Model> {
    models::all()
        .iter()
        .find(|m| m.name == meta.model)
        .or_else(|| {
            u8::try_from(meta.device_type)
                .ok()
                .and_then(models::by_device_type)
        })
}

/// Layout id and status:
/// - known model, reported layout the model ships in: that layout, `Exact`;
/// - known model, layout unknown or not offered by the model: its default variant, `Guessed`;
/// - unknown model: `generic-<rows>x<cols>`, `Unknown`.
pub fn resolve(meta: &DeviceMeta) -> (String, Resolved) {
    let Some(model) = find_model(meta) else {
        let id = Layout::generic_id(meta.max_rows, meta.max_cols);
        return (
            id,
            Resolved {
                model: None,
                status: LayoutStatus::Unknown,
            },
        );
    };
    match variant_from_sdk(meta.layout).filter(|v| model.variants.contains(v)) {
        Some(v) => (
            models::layout_id(model, v),
            Resolved {
                model: Some(model),
                status: LayoutStatus::Exact,
            },
        ),
        None => (
            models::layout_id(model, model.default_variant),
            Resolved {
                model: Some(model),
                status: LayoutStatus::Guessed,
            },
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(model: &str, device_type: i32, layout: i32) -> DeviceMeta {
        DeviceMeta {
            model: model.into(),
            device_type,
            layout,
            max_rows: 6,
            max_cols: 14,
        }
    }

    fn sdk_code(v: LayoutVariant) -> i32 {
        LayoutVariant::ALL.iter().position(|x| *x == v).unwrap() as i32
    }

    fn plus() -> &'static Model {
        models::by_pid(0x1320).expect("60HE+ is in the table")
    }

    #[test]
    fn known_model_and_shipped_layout_is_exact_for_every_variant() {
        let m = plus();
        for v in m.variants {
            let (id, r) = resolve(&meta(m.name, i32::from(m.device_type), sdk_code(*v)));
            assert_eq!(id, models::layout_id(m, *v));
            assert_eq!(r.status, LayoutStatus::Exact);
            assert_eq!(r.model.unwrap().pid, m.pid);
        }
    }

    #[test]
    fn known_model_with_unknown_or_unshipped_layout_is_guessed() {
        let m = plus();
        let mut codes = vec![-1, 99];
        codes.extend(
            LayoutVariant::ALL
                .iter()
                .filter(|v| !m.variants.contains(v))
                .map(|v| sdk_code(*v)),
        );
        for layout in codes {
            let (id, r) = resolve(&meta(m.name, i32::from(m.device_type), layout));
            assert_eq!(
                id,
                models::layout_id(m, m.default_variant),
                "layout {layout}"
            );
            assert_eq!(r.status, LayoutStatus::Guessed, "layout {layout}");
        }
    }

    #[test]
    fn unlisted_name_falls_back_to_the_device_type() {
        let m = plus();
        let (id, r) = resolve(&meta("Wooting Future", i32::from(m.device_type), -1));
        assert_eq!(r.status, LayoutStatus::Guessed);
        let by_type = models::by_device_type(m.device_type).unwrap();
        assert_eq!(id, models::layout_id(by_type, by_type.default_variant));
    }

    #[test]
    fn unknown_model_is_a_generic_grid() {
        let mut m = meta("Wooting Zero", 42, 0);
        m.max_rows = 4;
        m.max_cols = 9;
        let (id, r) = resolve(&m);
        assert_eq!(id, "generic-4x9");
        assert_eq!(r.status, LayoutStatus::Unknown);
        assert!(r.model.is_none());
        assert_eq!(
            resolve(&meta("N/A", -1, -1)).1.status,
            LayoutStatus::Unknown
        );
    }
}
