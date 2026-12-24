//! The menu of a card (the kit's `CardMenu`): a right click on it, the Menu key or Shift+F10. The areas say what
//! their cards can do; here is which card is meant, and that the menu goes when that card does.

use std::rc::Rc;

use led_core::{Layer, ProfileId};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{App, CoverGroup, area::on, layers, sync_model};
use crate::{CardMenu, Icons, MainWindow, MenuRow, layer_view};

/// What a row does.
type Act = Box<dyn FnOnce(&App)>;

#[derive(Default)]
pub(crate) struct CardMenuState {
    rows: Rc<VecModel<MenuRow>>,
    /// The menu that opened last, until something was picked. One closed without that can still be here.
    open: Option<Open>,
}

struct Open {
    group: CoverGroup,
    index: i32,
    target: Target,
    acts: Vec<Act>,
}

/// What a card stands for: cards change their places, and the menu must not pass to another one.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    /// Beside the layers.
    NoLayer,
    Layer(ProfileId, Layer),
    Look(ProfileId),
    Preset(String),
}

impl App {
    pub(super) fn wire_card_menu(&self, window: &MainWindow) {
        let ui = window.global::<CardMenu<'_>>();
        ui.set_rows(ModelRc::from(self.state.borrow().card_menu.rows.clone()));
        let weak = self.me.clone();
        ui.on_asked(move |group, i| {
            let group = CoverGroup::of(&group);
            let asked = group.zip(weak.upgrade());
            asked.is_some_and(|(group, a)| a.open_card_menu(group, i).is_some())
        });
        on!(self, ui, on_picked, |a, row| a.card_row_picked(row));
    }

    fn card_target(&self, group: CoverGroup, i: i32) -> Option<Target> {
        let at = usize::try_from(i).ok();
        match group {
            CoverGroup::Layers => {
                let s = self.state.borrow();
                let look = s.draft.as_ref().filter(|_| !s.layers.held())?.profile();
                Some(match at {
                    Some(at) => Target::Layer(look.id.clone(), look.layers.get(at)?.clone()),
                    None => Target::NoLayer,
                })
            }
            // The strip has them in the same order.
            CoverGroup::StripLooks | CoverGroup::Looks => {
                self.look_card(i).map(|look| Target::Look(look.id))
            }
            CoverGroup::StripPresets => {
                let key = self.strip_key(i)?;
                let key = self.state.borrow().presets.key_of(&key);
                key.map(Target::Preset)
            }
            CoverGroup::Presets => self.card_key(i).map(Target::Preset),
            // A click does all there is to do with the others.
            _ => None,
        }
    }

    /// Fills the menu for card `index` of `group`. `None`: it has none.
    fn open_card_menu(&self, group: CoverGroup, index: i32) -> Option<()> {
        let window = self.window.upgrade()?;
        let target = self.card_target(group, index)?;
        let (name, mut rows): (String, Vec<(MenuRow, Act)>) = match &target {
            Target::NoLayer => {
                let full = self.with_draft(|d| !d.can_add())?;
                let row = MenuRow {
                    text: "Add a layer".into(),
                    icon: window.global::<Icons<'_>>().get_plus(),
                    disabled: full,
                    tip: if full { layers::FULL } else { "" }.into(),
                    ..MenuRow::default()
                };
                let act: Act = Box::new(|a| a.ask_new_layer());
                (self.look_name(), vec![(row, act)])
            }
            Target::Layer(_, layer) => {
                let i = index as usize;
                let act = |what| Box::new(move |a: &App| a.layer_action(what, i)) as Act;
                let rows = self.layer_rows(i).into_iter();
                let rows = rows.map(|(what, row)| (row, act(what)));
                (layer_view::title(layer), rows.collect())
            }
            Target::Look(id) => {
                let look = self.look_card(index)?;
                let act = |what| {
                    let id = id.clone();
                    Box::new(move |a: &App| a.look_action(what, Some(&id))) as Act
                };
                let rows = self.look_card_rows(look.on_keyboard).into_iter();
                let rows = rows.map(|(what, row)| (row, act(what)));
                (look.name, rows.collect())
            }
            Target::Preset(key) => {
                let act = |what| {
                    let key = key.clone();
                    Box::new(move |a: &App| a.do_with_key(what, &key)) as Act
                };
                let (name, rows) = self.preset_card_rows(key)?;
                let rows = rows.into_iter().map(|(what, row)| (row, act(what)));
                (name, rows.collect())
            }
        };
        // There is nothing above it to keep off.
        rows.first_mut()?.0.gap = false;
        let (rows, acts) = rows.into_iter().unzip();
        let model = {
            let menu = &mut self.state.borrow_mut().card_menu;
            menu.open = Some(Open {
                group,
                index,
                target,
                acts,
            });
            menu.rows.clone()
        };
        sync_model(&model, rows);
        let name = format!("More for {name}");
        window.global::<CardMenu<'_>>().set_name(name.into());
        Some(())
    }

    fn card_row_picked(&self, row: i32) {
        let open = self.state.borrow_mut().card_menu.open.take();
        let act = open
            .zip(usize::try_from(row).ok())
            .and_then(|(open, row)| open.acts.into_iter().nth(row));
        if let Some(act) = act {
            act(self);
        }
    }

    /// Something changed: the menu goes when its card is gone, or is another one now.
    pub(super) fn check_card_menu(&self) {
        let open = {
            let s = self.state.borrow();
            let open = s.card_menu.open.as_ref();
            open.map(|o| (o.group, o.index, o.target.clone()))
        };
        if let Some((group, index, target)) = open
            && self.card_target(group, index) != Some(target)
        {
            self.close_card_menu();
        }
    }

    pub(crate) fn close_card_menu(&self) {
        let open = self.state.borrow_mut().card_menu.open.take();
        if let (Some(_), Some(window)) = (open, self.window.upgrade()) {
            window.global::<CardMenu<'_>>().invoke_close();
        }
    }
}
