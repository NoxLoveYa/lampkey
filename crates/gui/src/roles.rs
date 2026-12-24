//! What each layer of a look is, as the screens say it: the base, or what lies on it (`docs/DESIGN.md` 4). The role of
//! an effect is `led_core::Role`; here its place in the pile counts too.
//! `layers[0]` is the top layer, as in the profile.

use std::{cell::RefCell, rc::Rc};

use led_core::{EffectKind, Layer, Role};
use slint::{
    ComponentHandle as _, Image, Model as _, ModelExt as _, ModelRc, SharedString, VecModel,
};

use crate::{
    Choice, Icons, LayerRole, LedIcons, MainWindow, Mark, RoleArt, RoleWord, draw, thumbs,
};

/// The roles an effect can have, from the ground up.
pub const ALL: [Role; 4] = [Role::Base, Role::Animated, Role::Reactive, Role::Painted];

pub fn of(role: Role) -> LayerRole {
    match role {
        Role::Base => LayerRole::Base,
        Role::Animated => LayerRole::Animated,
        Role::Reactive => LayerRole::Reactive,
        Role::Painted => LayerRole::Painted,
    }
}

/// The one word of a role, the same on every screen.
pub fn word(role: LayerRole) -> &'static str {
    match role {
        LayerRole::Base => "Base",
        LayerRole::Animated => "Animated",
        LayerRole::Colour => "Colour",
        LayerRole::Reactive => "Reactive",
        LayerRole::Painted => "Painted",
    }
}

/// What the role does, in one line.
pub fn sentence(role: Role) -> &'static str {
    match role {
        Role::Base => "Lights the whole keyboard. Every look starts with one.",
        Role::Animated => "Moves over the base.",
        Role::Reactive => "Answers when you type.",
        Role::Painted => "Keys you colour by hand.",
    }
}

/// A role with its word, for the screens.
pub fn marked(role: LayerRole) -> RoleWord {
    RoleWord {
        role,
        word: word(role).into(),
    }
}

/// The look has something to stand on: its lowest layer is a base.
pub fn has_base(layers: &[Layer]) -> bool {
    layers
        .last()
        .is_some_and(|l| l.effect.kind().role() == Role::Base)
}

/// What each layer is at its place. Only the lowest can be the base: one that lies higher adds its movement, or its
/// colour when it is still.
pub fn in_place(layers: &[Layer]) -> Vec<LayerRole> {
    let lowest = layers.len().saturating_sub(1);
    let layers = layers.iter().enumerate();
    layers
        .map(|(i, layer)| match layer.effect.kind() {
            EffectKind::Static if i < lowest => LayerRole::Colour,
            kind if i < lowest && kind.role() == Role::Base => LayerRole::Animated,
            kind => of(kind.role()),
        })
        .collect()
}

/// What `layers` are made of, from the ground up, each once.
pub fn made_of(layers: &[Layer]) -> Vec<LayerRole> {
    let mut parts = Vec::new();
    for role in in_place(layers).into_iter().rev() {
        if !parts.contains(&role) {
            parts.push(role);
        }
    }
    parts
}

/// "Base + Reactive".
pub fn words(parts: &[LayerRole]) -> String {
    let words: Vec<&str> = parts.iter().map(|&p| word(p)).collect();
    words.join(" + ")
}

/// `parts` as a row of marks. The same parts are the same model every time, so a card that did not change is equal to
/// itself and is not made again.
pub fn row(parts: &[LayerRole]) -> ModelRc<RoleWord> {
    type Rows = Vec<(Vec<LayerRole>, ModelRc<RoleWord>)>;
    thread_local! {
        static ROWS: RefCell<Rows> = const { RefCell::new(Vec::new()) };
    }
    ROWS.with_borrow_mut(|rows| {
        if let Some((_, row)) = rows.iter().find(|(of, _)| of == parts) {
            return row.clone();
        }
        let marks: Vec<RoleWord> = parts.iter().map(|&p| marked(p)).collect();
        let row = ModelRc::from(Rc::new(VecModel::from(marks)));
        rows.push((parts.to_vec(), row.clone()));
        row
    })
}

/// The icon of a role, as `RoleMark` of `ui/parts/role.slint` shows it.
pub(crate) fn glyph(window: &MainWindow, role: LayerRole) -> SharedString {
    let icons = window.global::<LedIcons<'_>>();
    match role {
        LayerRole::Base => icons.get_role_base(),
        LayerRole::Animated => icons.get_role_animated(),
        LayerRole::Colour => icons.get_role_colour(),
        LayerRole::Reactive => icons.get_role_reactive(),
        LayerRole::Painted => window.global::<Icons<'_>>().get_brush(),
    }
}

/// The pictures of the role marks (`RoleArt` of `ui/parts/role.slint`), also for the rows and choices of the kit. The
/// same question gets the same model, so a binding that runs again makes no card and no chip anew.
pub(crate) fn wire_art(window: &MainWindow) {
    let masks = Rc::new(draw::icon_masks());
    let art = window.global::<RoleArt<'_>>();

    let mask = masks.clone();
    art.on_mask(move |glyph, size, filled| mask(glyph, size, filled));

    let (mask, weak) = (masks.clone(), window.as_weak());
    let kept = RefCell::new(Vec::<(Vec<RoleWord>, u32, ModelRc<Mark>)>::new());
    art.on_marks(move |parts, size| {
        let parts: Vec<RoleWord> = parts.iter().collect();
        let mut kept = kept.borrow_mut();
        let known = kept.iter().find(|k| k.0 == parts && k.1 == size.to_bits());
        if let Some((.., marks)) = known {
            return marks.clone();
        }
        let Some(window) = weak.upgrade() else {
            return ModelRc::default();
        };
        let mark_of = |part: &RoleWord| Mark {
            text: part.word.clone(),
            picture: mask(
                glyph(&window, part.role),
                size,
                part.role == LayerRole::Base,
            ),
            ..Mark::default()
        };
        let marks: Vec<Mark> = parts.iter().map(mark_of).collect();
        let marks = ModelRc::from(Rc::new(VecModel::from(marks)));
        kept.push((parts, size.to_bits(), marks.clone()));
        marks
    });

    let weak = window.as_weak();
    // One row of choices asks, at one size: the last answer is all there is to keep. It follows the rows it came from.
    let kept = RefCell::new(None::<(ModelRc<Choice>, u32, ModelRc<Choice>)>);
    art.on_choices(move |choices, size| {
        let mut kept = kept.borrow_mut();
        if let Some((from, at, answer)) = &*kept
            && *from == choices
            && *at == size.to_bits()
        {
            return answer.clone();
        }
        let Some(window) = weak.upgrade() else {
            return choices;
        };
        let (mask, base) = (masks.clone(), glyph(&window, LayerRole::Base));
        let drawn = choices.clone().map(move |mut choice: Choice| {
            if !choice.mark.is_empty() {
                let picture: Image = mask(choice.mark.clone(), size, choice.mark == base);
                choice.picture = picture;
            }
            choice
        });
        let drawn = ModelRc::new(drawn);
        *kept = Some((choices, size.to_bits(), drawn.clone()));
        drawn
    });
}

/// The keyboard would be dark but for what moves or for the keys pressed: these layers are made to lie on a look, not
/// to be one. Painted keys are a look of their own when they have no base.
pub fn lies_over(layers: &[Layer]) -> bool {
    !layers.is_empty()
        && layers
            .iter()
            .all(|l| matches!(l.effect.kind().role(), Role::Animated | Role::Reactive))
}

/// Something in `layers` moves without a key press.
pub fn moves(layers: &[Layer]) -> bool {
    let mut layers = layers.iter();
    layers.any(|l| !l.needs_input() && thumbs::moves(std::slice::from_ref(l)))
}

#[cfg(test)]
mod tests {
    use led_core::{EffectSpec, Scene};

    use super::*;

    const DRIFT: EffectKind = EffectKind::Scene(Scene::Fireflies);

    fn stack(kinds: &[EffectKind]) -> Vec<Layer> {
        let layers = kinds
            .iter()
            .map(|&k| Layer::new(EffectSpec::default_for(k)));
        layers.collect()
    }

    #[test]
    fn a_layer_is_the_base_only_at_the_bottom() {
        use EffectKind::*;
        use LayerRole as R;
        let of = |kinds: &[EffectKind]| in_place(&stack(kinds));
        assert_eq!(
            of(&[Paint, Ripple, DRIFT, Wave, Static, Static]),
            [
                R::Painted,
                R::Reactive,
                R::Animated,
                R::Animated,
                R::Colour,
                R::Base
            ]
        );
        assert_eq!(of(&[Wave]), [R::Base]);
        // What is no base does not become one by lying at the bottom.
        assert_eq!(of(&[Static, Ripple]), [R::Colour, R::Reactive]);
        assert!(of(&[]).is_empty());
        for (kinds, base) in [
            (&[Ripple, Wave][..], true),
            (&[Wave, Ripple], false),
            (&[DRIFT], false),
            (&[Paint], false),
            (&[], false),
        ] {
            assert_eq!(has_base(&stack(kinds)), base, "{kinds:?}");
        }
    }

    #[test]
    fn a_look_is_said_from_the_ground_up_and_each_role_once() {
        use EffectKind::*;
        let said = |kinds: &[EffectKind]| words(&made_of(&stack(kinds)));
        assert_eq!(said(&[Wave]), "Base");
        assert_eq!(said(&[Ripple, Fade, Static]), "Base + Reactive");
        assert_eq!(
            said(&[Paint, Ripple, Wave, DRIFT, Static]),
            "Base + Animated + Reactive + Painted"
        );
        assert_eq!(said(&[Ripple]), "Reactive");
        assert_eq!(said(&[]), "");
    }

    #[test]
    fn the_same_parts_are_the_same_row() {
        let parts = [LayerRole::Base, LayerRole::Reactive];
        assert!(row(&parts) == row(&parts));
        assert!(row(&parts) != row(&parts[..1]));
    }

    #[test]
    fn only_what_moves_or_reacts_and_has_no_base_lies_over_a_look() {
        use EffectKind::*;
        for (kinds, over) in [
            (&[Ripple][..], true),
            (&[Ripple, DRIFT], true),
            (&[Ripple, Static], false),
            // It would hide the look in use as well as replace it.
            (&[Static, Ripple], false),
            (&[Paint], false),
            (&[], false),
        ] {
            assert_eq!(lies_over(&stack(kinds)), over, "{kinds:?}");
        }
    }

    #[test]
    fn what_waits_for_a_key_does_not_move() {
        use EffectKind::*;
        assert!(moves(&stack(&[Ripple, Wave])) && moves(&stack(&[DRIFT])));
        assert!(!moves(&stack(&[Ripple, Static])) && !moves(&stack(&[Paint])));
    }
}
