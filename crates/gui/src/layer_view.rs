//! How a layer is shown and edited in the layer list and the inspector: titles, thumbnails, and typed access to
//! the parameters the effects share (colors, speed, direction).

use led_core::{
    Direction, EffectSpec, Layer, Profile, Rgb,
    effect::{MAX_SPEED, MIN_SPEED},
};

use crate::effect_list;

/// Stripes in a layer thumbnail.
const THUMB_MAX: usize = 6;
/// The slider's middle is the effect's natural pace (`effect.rs`), so each half has its own scale.
const SPEED_MID: f32 = 1.0;

/// The name the user gave the layer, else the effect's label.
pub fn title(layer: &Layer) -> String {
    if layer.name.is_empty() {
        layer.effect.kind().label().to_owned()
    } else {
        layer.name.clone()
    }
}

/// What the v3 screens call the layer: its name, else the one of its effect.
pub fn name(layer: &Layer) -> String {
    if layer.name.is_empty() {
        effect_name(layer)
    } else {
        layer.name.clone()
    }
}

/// The name of its effect, as the effect picker says it.
pub fn effect_name(layer: &Layer) -> String {
    let kind = layer.effect.kind();
    effect_list::effect(kind)
        .map_or(kind.label(), |e| e.name)
        .to_owned()
}

/// "3 layers: Per-key paint, Wave, Static color" (top layer first).
pub fn summary(profile: &Profile) -> String {
    let n = profile.layers.len();
    if n == 0 {
        return "No layers".to_owned();
    }
    let kinds: Vec<&str> = profile
        .layers
        .iter()
        .map(|l| l.effect.kind().label())
        .collect();
    format!(
        "{n} layer{}: {}",
        if n == 1 { "" } else { "s" },
        kinds.join(", ")
    )
}

fn spread(colors: &[Rgb]) -> Vec<Rgb> {
    if colors.len() <= THUMB_MAX {
        return colors.to_vec();
    }
    (0..THUMB_MAX)
        .map(|i| colors[i * (colors.len() - 1) / (THUMB_MAX - 1)])
        .collect()
}

/// Up to six stripes that say what the layer looks like; empty for an empty paint layer.
pub fn thumb(layer: &Layer) -> Vec<Rgb> {
    match &layer.effect {
        EffectSpec::Paint { keys } => {
            let mut out: Vec<Rgb> = Vec::new();
            for c in keys.values() {
                if out.len() < 3 && !out.contains(c) {
                    out.push(*c);
                }
            }
            out
        }
        spec => spread(spec.colors().unwrap_or_default()),
    }
}

/// `n` colors spread evenly over `colors`, ends included (a one-color list repeats); empty stays empty.
/// The thumbnail draws a gradient with a fixed number of stops.
pub fn resample(colors: &[Rgb], n: usize) -> Vec<Rgb> {
    match colors {
        [] => Vec::new(),
        _ if n < 2 => colors[..1].to_vec(),
        _ => (0..n)
            .map(|i| colors[(i * (colors.len() - 1) + (n - 1) / 2) / (n - 1)])
            .collect(),
    }
}

pub fn speed(spec: &EffectSpec) -> Option<f32> {
    match spec {
        EffectSpec::Breathing { speed, .. }
        | EffectSpec::Wave { speed, .. }
        | EffectSpec::Spectrum { speed, .. }
        | EffectSpec::Ripple { speed, .. }
        | EffectSpec::Fade { speed, .. }
        | EffectSpec::Scene { speed, .. } => Some(*speed),
        _ => None,
    }
}

pub fn set_speed(spec: &mut EffectSpec, value: f32) -> bool {
    match spec {
        EffectSpec::Breathing { speed, .. }
        | EffectSpec::Wave { speed, .. }
        | EffectSpec::Spectrum { speed, .. }
        | EffectSpec::Ripple { speed, .. }
        | EffectSpec::Fade { speed, .. }
        | EffectSpec::Scene { speed, .. } => {
            *speed = value.clamp(MIN_SPEED, MAX_SPEED);
            true
        }
        _ => false,
    }
}

/// The direction control shows for a Wave, for a Static color that is a gradient (two colors or more) and for a
/// scene that uses it.
pub fn direction(spec: &EffectSpec) -> Option<Direction> {
    match spec {
        EffectSpec::Wave { direction, .. } => Some(*direction),
        EffectSpec::Static { colors, direction } if colors.len() >= 2 => Some(*direction),
        EffectSpec::Scene {
            scene, direction, ..
        } if scene.uses_direction() => Some(*direction),
        _ => None,
    }
}

/// True when the direction was applied (the effect has one).
pub fn set_direction(spec: &mut EffectSpec, value: Direction) -> bool {
    match spec {
        EffectSpec::Wave { direction, .. } | EffectSpec::Static { direction, .. } => {
            *direction = value;
            true
        }
        EffectSpec::Scene {
            scene, direction, ..
        } if scene.uses_direction() => {
            *direction = value;
            true
        }
        _ => false,
    }
}

/// How the strip under the color row shows the list, when the effect makes a gradient of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Strip {
    /// First color at one end, last at the other (a Static gradient).
    Open,
    /// The last color blends back into the first (Wave, Spectrum).
    Loop,
}

pub fn strip(spec: &EffectSpec) -> Option<Strip> {
    match spec {
        EffectSpec::Wave { .. } | EffectSpec::Spectrum { .. } => Some(Strip::Loop),
        EffectSpec::Static { colors, .. } if colors.len() >= 2 => Some(Strip::Open),
        _ => None,
    }
}

/// Order of the direction control: left, right, up, down.
pub const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];

/// Speed 0.1 .. 4.0 as a 0 .. 1 slider with 1.0 in the middle.
pub fn speed_to_slider(speed: f32) -> f32 {
    let s = speed.clamp(MIN_SPEED, MAX_SPEED);
    if s <= SPEED_MID {
        (s - MIN_SPEED) / (SPEED_MID - MIN_SPEED) * 0.5
    } else {
        0.5 + (s - SPEED_MID) / (MAX_SPEED - SPEED_MID) * 0.5
    }
}

pub fn slider_to_speed(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.5 {
        MIN_SPEED + v / 0.5 * (SPEED_MID - MIN_SPEED)
    } else {
        SPEED_MID + (v - 0.5) / 0.5 * (MAX_SPEED - SPEED_MID)
    }
}

/// "1.5x"; one decimal below ten.
pub fn speed_text(speed: f32) -> String {
    format!("{speed:.1}x")
}

pub fn percent(unit: f32) -> String {
    format!("{}%", (unit * 100.0).round() as i32)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, ProfileId};

    use super::*;

    fn layer(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    #[test]
    fn title_is_the_name_or_the_effect_label() {
        let mut l = layer(EffectKind::Wave);
        assert_eq!(title(&l), "Wave");
        l.name = "WASD and Esc".into();
        assert_eq!(title(&l), "WASD and Esc");
    }

    #[test]
    fn a_layer_without_a_name_is_called_like_its_effect_in_the_picker() {
        let mut l = layer(EffectKind::Spectrum);
        assert_eq!(
            (name(&l), effect_name(&l)),
            ("Colour cycle".to_owned(), "Colour cycle".to_owned())
        );
        l.name = "Desk glow".into();
        assert_eq!(
            (name(&l), effect_name(&l)),
            ("Desk glow".to_owned(), "Colour cycle".to_owned())
        );
    }

    #[test]
    fn summary_lists_the_kinds_top_first() {
        let mut p = Profile::new(ProfileId::new("p").unwrap(), "Gaming");
        p.layers = vec![layer(EffectKind::Paint), layer(EffectKind::Wave)];
        assert_eq!(summary(&p), "2 layers: Per-key paint, Wave");
        p.layers.truncate(1);
        assert_eq!(summary(&p), "1 layer: Per-key paint");
        p.layers.clear();
        assert_eq!(summary(&p), "No layers");
    }

    #[test]
    fn thumbs_are_short_and_distinct() {
        assert_eq!(thumb(&layer(EffectKind::Static)).len(), 1);
        assert!(thumb(&layer(EffectKind::Paint)).is_empty());
        assert_eq!(thumb(&layer(EffectKind::Wave)).len(), 6);
        assert_eq!(thumb(&layer(EffectKind::Spectrum)).len(), 6);
        let mut paint = layer(EffectKind::Paint);
        if let EffectSpec::Paint { keys } = &mut paint.effect {
            use led_core::KeyId::{KeyA, KeyB, KeyC, KeyD};
            for (i, key) in [KeyA, KeyB, KeyC, KeyD].into_iter().enumerate() {
                keys.insert(key, Rgb::new(i as u8 % 2, 0, 0));
            }
        }
        assert_eq!(thumb(&paint).len(), 2, "distinct colors only");
        // A long list is spread, ends included.
        let mut wave = layer(EffectKind::Wave);
        let long: Vec<Rgb> = (0..16).map(|i| Rgb::new(i, 0, 0)).collect();
        *wave.effect.colors_mut().unwrap() = long.clone();
        let t = thumb(&wave);
        assert_eq!((t.len(), t[0], t[5]), (6, long[0], long[15]));
    }

    #[test]
    fn resample_keeps_the_ends_and_repeats_short_lists() {
        let l: Vec<Rgb> = (0..6).map(|i| Rgb::new(i, 0, 0)).collect();
        assert_eq!(resample(&l, 3), vec![l[0], l[3], l[5]]);
        assert_eq!(resample(&l[..1], 3), vec![l[0]; 3]);
        assert_eq!(resample(&l[..2], 3), vec![l[0], l[1], l[1]]);
        assert_eq!(resample(&l, 6), l);
        assert!(resample(&[], 3).is_empty());
        assert_eq!(resample(&l, 1), vec![l[0]]);
    }

    #[test]
    fn speed_and_direction_follow_the_effect() {
        let mut spec = EffectSpec::default_for(EffectKind::Ripple);
        assert!(speed(&spec).is_some());
        assert!(set_speed(&mut spec, 99.0));
        assert_eq!(
            speed(&spec),
            Some(MAX_SPEED),
            "clamped into the valid range"
        );
        assert!(set_speed(&mut spec, 0.0));
        assert_eq!(speed(&spec), Some(MIN_SPEED));

        let mut paint = EffectSpec::default_for(EffectKind::Paint);
        assert!(speed(&paint).is_none() && !set_speed(&mut paint, 1.0));

        let mut wave = EffectSpec::default_for(EffectKind::Wave);
        assert_eq!(direction(&wave), Some(Direction::Right));
        assert!(set_direction(&mut wave, Direction::Up));
        assert_eq!(direction(&wave), Some(Direction::Up));
        assert!(direction(&spec).is_none() && !set_direction(&mut spec, Direction::Up));
    }

    #[test]
    fn a_static_color_has_a_direction_only_as_a_gradient() {
        let mut spec = EffectSpec::default_for(EffectKind::Static);
        assert!(direction(&spec).is_none() && strip(&spec).is_none());
        spec.colors_mut().unwrap().push(Rgb::WHITE);
        assert_eq!(direction(&spec), Some(Direction::Right));
        assert_eq!(strip(&spec), Some(Strip::Open));
        assert!(set_direction(&mut spec, Direction::Down));
        assert_eq!(direction(&spec), Some(Direction::Down));
    }

    #[test]
    fn the_strip_shows_for_the_gradient_effects_only() {
        let strip_of = |kind| strip(&EffectSpec::default_for(kind));
        assert_eq!(strip_of(EffectKind::Wave), Some(Strip::Loop));
        assert_eq!(strip_of(EffectKind::Spectrum), Some(Strip::Loop));
        for kind in [
            EffectKind::Breathing,
            EffectKind::Ripple,
            EffectKind::Fade,
            EffectKind::Paint,
        ] {
            assert_eq!(strip_of(kind), None, "{kind:?}");
        }
    }

    #[test]
    fn the_speed_slider_is_centered_on_the_natural_pace() {
        assert_eq!(speed_to_slider(1.0), 0.5);
        assert!((slider_to_speed(0.5) - 1.0).abs() < 1e-6);
        assert!((slider_to_speed(0.0) - MIN_SPEED).abs() < 1e-6);
        assert!((slider_to_speed(1.0) - MAX_SPEED).abs() < 1e-6);
        for speed in [0.1, 0.4, 1.0, 2.5, 4.0] {
            let back = slider_to_speed(speed_to_slider(speed));
            assert!((back - speed).abs() < 1e-5, "{speed} -> {back}");
        }
        // Whatever the slider says is a valid speed.
        for i in 0..=100 {
            let s = slider_to_speed(i as f32 / 100.0);
            assert!((MIN_SPEED..=MAX_SPEED).contains(&s));
        }
        assert_eq!(speed_text(1.0), "1.0x");
        assert_eq!(percent(0.855), "86%");
    }
}
