//! What a layer is called, and typed access to the parameters the effects share (speed, direction).

use std::collections::BTreeSet;

use led_core::{
    Direction, EffectSpec, KeyId, Layer, Layout,
    effect::{MAX_SPEED, MIN_SPEED},
};

/// What a layer is called, on every screen: the name the user gave it, else the one of its effect.
pub fn title(layer: &Layer) -> String {
    if layer.name.is_empty() {
        effect_name(layer)
    } else {
        layer.name.clone()
    }
}

/// The name of its effect, as the effect picker says it.
pub fn effect_name(layer: &Layer) -> String {
    layer.effect.kind().label().to_owned()
}

/// "All keys", "12 keys", or with `of_all` "12 of 61 keys". The lights under one space bar are one key.
pub fn keys_text(layer: &Layer, layout: Option<&Layout>, of_all: bool) -> String {
    let Some(mask) = &layer.mask else {
        return "All keys".to_owned();
    };
    let mut chosen: BTreeSet<KeyId> = mask.iter().map(|k| k.base()).collect();
    let all: Option<BTreeSet<KeyId>> = layout.map(|l| l.keys.iter().map(|k| k.id.base()).collect());
    if let Some(all) = &all {
        chosen.retain(|k| all.contains(k));
    }
    match (all, chosen.len()) {
        (Some(all), n) if of_all => format!("{n} of {} keys", all.len()),
        (_, 0) => "No keys".to_owned(),
        (_, 1) => "1 key".to_owned(),
        (_, n) => format!("{n} keys"),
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
        EffectSpec::Static {
            colors, direction, ..
        } if colors.len() >= 2 => Some(*direction),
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

/// Order of the direction control: left, right, up, down.
pub const DIRECTIONS: [Direction; 4] = [
    Direction::Left,
    Direction::Right,
    Direction::Up,
    Direction::Down,
];

/// "1.5x"; one decimal below ten.
pub fn speed_text(speed: f32) -> String {
    format!("{speed:.1}x")
}

pub fn percent(unit: f32) -> String {
    format!("{}%", (unit * 100.0).round() as i32)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, Rgb};

    use super::*;

    fn layer(kind: EffectKind) -> Layer {
        Layer::new(EffectSpec::default_for(kind))
    }

    #[test]
    fn a_layer_without_a_name_is_called_like_its_effect_in_the_picker() {
        let mut l = layer(EffectKind::Spectrum);
        assert_eq!(
            (title(&l), effect_name(&l)),
            ("Colour cycle".to_owned(), "Colour cycle".to_owned())
        );
        l.name = "Desk glow".into();
        assert_eq!(
            (title(&l), effect_name(&l)),
            ("Desk glow".to_owned(), "Colour cycle".to_owned())
        );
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
        assert!(direction(&spec).is_none());
        spec.colors_mut().unwrap().push(Rgb::WHITE);
        assert_eq!(direction(&spec), Some(Direction::Right));
        assert!(set_direction(&mut spec, Direction::Down));
        assert_eq!(direction(&spec), Some(Direction::Down));
    }

    #[test]
    fn speed_and_percent_read_short() {
        assert_eq!(speed_text(1.0), "1.0x");
        assert_eq!(percent(0.855), "86%");
    }
}
