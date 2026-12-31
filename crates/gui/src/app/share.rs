//! Share (`docs/DESIGN.md` 5.12, `docs/PRESETS.md` 9): a look, or a preset of your own, goes to GitHub for everyone.
//! Lampkey itself sends nothing: it opens the form of the project in the browser with the preset in its address, so
//! GitHub has it as the page opens, and it is public once the person submits. What goes into the form is what the page
//! shows, and what the bot behind it would refuse is said here first.

use std::rc::Rc;

use led_core::{
    Layer, Layout, Profile, ProfileId,
    effect::MAX_NAME_CHARS,
    preset::{
        MAX_AUTHOR_CHARS, MAX_DESCRIPTION_CHARS, ONLINE_PRESET_LIMIT, Preset, PresetError,
        ShareLink, for_sharing, is_reserved_author, same_look, share_link,
    },
    text::is_unseen,
};
use slint::{ComponentHandle, ModelRc, VecModel};

use super::{
    App, State,
    area::{Area, on},
    layers::ground,
    looks::LookState,
    presets::on_keyboard,
    stage::{Source, StageView},
    sync_model,
};
use crate::{
    Choice, MainWindow, MenuRow, Screen, ShareUi,
    draft::Draft,
    preset_list::TAGS,
    presets::{self, Entry, Subject},
    roles,
    sample::with_layout,
};

/// The area `share`: `ui/share`.
pub(crate) struct Share;

/// What is shared.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shared {
    Look(ProfileId),
    /// An own preset, by its key.
    Own(String),
}

/// What a person writes about it. What is on screen, and so what is shared: [`plain`] took out what cannot be seen.
#[derive(Debug, Clone, Default, PartialEq)]
struct Words {
    name: String,
    author: String,
    description: String,
    /// Places in [`TAGS`].
    tags: Vec<usize>,
}

/// The page that is open, or was: the words of the same look are still there when it opens again.
pub(super) struct Page {
    of: Shared,
    title: String,
    /// What is sent of the light, the layers that give light ([`for_sharing`]), as the stage shows it: a change of the look
    /// after this does not reach the form. Or why it cannot be shared at all.
    base: Result<Preset, &'static str>,
    /// The light has layers that are not in `base`.
    left_out: bool,
    words: Words,
    /// The tags with a chip.
    chips: Vec<usize>,
    /// The form that was opened.
    sent: Option<ShareLink>,
}

#[derive(Default)]
pub(crate) struct ShareState {
    page: Option<Page>,
    /// Where it was opened from.
    from: Option<Screen>,
    /// A chip keeps its focus when another one gets on or off.
    chips: Rc<VecModel<Choice>>,
}

/// What stands in the way, next to what causes it.
#[derive(Debug, Default, PartialEq)]
struct Wrong {
    /// About the light: no word can help.
    light: String,
    name: &'static str,
    author: &'static str,
    /// The description is too long.
    long: bool,
    /// There is no name yet.
    unnamed: bool,
}

impl Wrong {
    /// Why the button is off; empty when it is on.
    fn tip(&self) -> &'static str {
        if !self.light.is_empty() {
            "This light can't be shared"
        } else if self.unnamed {
            "Give it a name first"
        } else if !self.name.is_empty() {
            "Choose another name first"
        } else if !self.author.is_empty() {
            "Change your name first"
        } else if self.long {
            "Shorten the description first"
        } else {
            ""
        }
    }
}

/// `text` without what a shared preset may not hold: characters nobody can see. Tabs become spaces.
fn plain(text: &str, lines: bool) -> String {
    let seen = |c: char| match c {
        '\n' if lines => Some(c),
        '\t' | '\n' => Some(' '),
        c => Some(c).filter(|&c| !c.is_control() && !is_unseen(c)),
    };
    text.chars().filter_map(seen).collect()
}

/// The preset that goes into the form.
fn compose(base: &Preset, words: &Words) -> Preset {
    let some = |text: &str| Some(text.trim().to_owned()).filter(|t| !t.is_empty());
    let mut preset = base.clone();
    preset.name = words.name.trim().to_owned();
    preset.meta.author = some(&words.author);
    preset.meta.description = some(&words.description);
    let tags = TAGS.iter().enumerate();
    let tags = tags.filter(|(i, _)| words.tags.contains(i));
    preset.meta.tags = tags.map(|(_, (tag, _))| (*tag).to_owned()).collect();
    preset
}

/// `known`: the presets that everyone has or can get, as far as this computer knows them.
fn check<'a>(page: &Page, known: impl Iterator<Item = &'a Entry> + Clone) -> Wrong {
    let base = match &page.base {
        Ok(base) => base,
        Err(why) => {
            return Wrong {
                light: (*why).to_owned(),
                ..Wrong::default()
            };
        }
    };
    let words = &page.words;
    let same = known
        .clone()
        .find(|e| e.preset().is_some_and(|p| same_look(p, base)));
    if let Some(same) = same {
        return Wrong {
            light: format!(
                "This light is in Presets already, as \u{201c}{}\u{201d}. Change it before you share it.",
                same.title
            ),
            ..Wrong::default()
        };
    }
    let name = words.name.trim().to_lowercase();
    let mut wrong = Wrong {
        name: if name.chars().count() > MAX_NAME_CHARS {
            "Use at most 64 characters"
        } else if known
            .into_iter()
            .any(|e| e.title.trim().to_lowercase() == name)
        {
            "That name is already taken."
        } else {
            ""
        },
        author: if words.author.trim().chars().count() > MAX_AUTHOR_CHARS {
            "Use at most 64 characters"
        } else if is_reserved_author(&words.author) {
            "That name is kept for Lampkey."
        } else {
            ""
        },
        long: words.description.trim().chars().count() > MAX_DESCRIPTION_CHARS,
        unnamed: name.is_empty(),
        light: String::new(),
    };
    if wrong.tip().is_empty()
        && let Err(e) = share_link(&compose(base, words))
    {
        wrong.light = match e {
            PresetError::TooLarge { .. } => {
                "This light is too large to share. Remove a layer, or paint fewer keys.".to_owned()
            }
            PresetError::LayoutMissing => {
                "Its file does not say which keyboard the painted keys are from, so it can't be shared."
                    .to_owned()
            }
            PresetError::HiddenText("layer name", _) => {
                "A layer name holds a character nobody can see. Type that name again.".to_owned()
            }
            PresetError::HiddenText("keyboard name", _) => {
                "The keyboard's name holds a character nobody can see, so this can't be shared."
                    .to_owned()
            }
            e => format!("It can't be shared: {e}."),
        };
    }
    wrong
}

/// The preset as `link` carries it to GitHub: what is in the file, and not what was meant to be in it.
fn in_link(link: &ShareLink) -> Option<Preset> {
    let text = match link {
        ShareLink::Paste { text, .. } => text.clone(),
        ShareLink::Filled { url } => {
            let mut rest = url.split_once("&preset=")?.1.bytes();
            let mut bytes = Vec::new();
            while let Some(byte) = rest.next() {
                if byte == b'%' {
                    let hex = [rest.next()?, rest.next()?];
                    let hex = std::str::from_utf8(&hex).ok()?;
                    bytes.push(u8::from_str_radix(hex, 16).ok()?);
                } else {
                    bytes.push(byte);
                }
            }
            String::from_utf8(bytes).ok()?
        }
    };
    Preset::parse(&text, ONLINE_PRESET_LIMIT).ok()
}

/// The names `file` holds, as they are: those of its layers and of its keyboard. Empty when it has none.
fn names_in(file: &Preset) -> String {
    let quoted = |name: &str| format!("\u{201c}{name}\u{201d}");
    let mut layers: Vec<String> = Vec::new();
    for name in file.layers.iter().map(|l| l.name.as_str()) {
        let name = quoted(name);
        if name != quoted("") && !layers.contains(&name) {
            layers.push(name);
        }
    }
    let mut parts = Vec::new();
    if !layers.is_empty() {
        let word = if layers.len() == 1 { "layer" } else { "layers" };
        parts.push(format!("{word} {}", layers.join(", ")));
    }
    let board = file
        .layout
        .as_ref()
        .map(|l| l.name.as_deref().unwrap_or(&l.id));
    parts.extend(board.map(|name| format!("keyboard {}", quoted(name))));
    parts.join(", ")
}

/// What the button does and what becomes public, and the same in short. `copies`: the preset is too long for the
/// link, so the button copies it and the person pastes it. `left_out`: not every layer of the light is in it.
fn public_text(of: &Shared, names: &str, copies: bool, left_out: bool) -> (String, String) {
    let it = match of {
        Shared::Look(_) => "this look",
        Shared::Own(_) => "this preset",
    };
    let (does, short) = if copies {
        (
            format!("The button copies {it} and opens GitHub, where you paste it."),
            format!("Copies {it} for you to paste on GitHub."),
        )
    } else {
        // The preset is in the address of the form: GitHub has it as soon as the page opens.
        (
            format!("Continue sends {it} to GitHub, into a form that is filled in."),
            format!("Continue sends {it} to GitHub."),
        )
    };
    // The names come last: however many they are, what happens to them has been said.
    let names = if names.is_empty() {
        String::new()
    } else {
        format!(" In it: {names}.")
    };
    let out = if left_out {
        " Layers that give no light are left out."
    } else {
        ""
    };
    (
        format!(
            "{does} It is public once you submit it, free to use, with your GitHub name.{out}{names}"
        ),
        format!("{short} Public once you submit it, with your GitHub name.{out}{names}"),
    )
}

/// So many letters of tags have room beside "More".
const CHIP_LETTERS: usize = 12;
const CHIPS: usize = 3;

/// The tags with a chip: the chosen ones first of all, then those that had one, then from the first on. In their own
/// order, so that a chip stays where it is.
fn chips(chosen: &[usize], before: &[usize]) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut room = CHIP_LETTERS;
    let on = (0..TAGS.len()).filter(|i| chosen.contains(i));
    for i in on.chain(before.iter().copied()).chain(0..TAGS.len()) {
        let letters = TAGS[i].1.len();
        if out.len() < CHIPS && letters <= room && !out.contains(&i) {
            room -= letters;
            out.push(i);
        }
    }
    out.sort_unstable();
    out
}

impl Page {
    fn new(of: Shared, title: &str, base: Result<Preset, &'static str>, author: String) -> Self {
        let meta = base.as_ref().ok().map(|b| b.meta.clone());
        let meta = meta.unwrap_or_default();
        let has = |tag: &str| meta.tags.iter().any(|t| t == tag);
        let words = Words {
            name: plain(title, false),
            author: plain(&meta.author.unwrap_or(author), false),
            description: plain(&meta.description.unwrap_or_default(), true),
            tags: (0..TAGS.len()).filter(|&i| has(TAGS[i].0)).collect(),
        };
        Self {
            of,
            title: title.to_owned(),
            chips: chips(&words.tags, &[]),
            base,
            left_out: false,
            words,
            sent: None,
        }
    }

    fn toggle(&mut self, tag: usize) {
        if tag >= TAGS.len() {
            return;
        }
        let tags = &mut self.words.tags;
        match tags.iter().position(|&t| t == tag) {
            Some(at) => drop(tags.remove(at)),
            None => tags.push(tag),
        }
        self.chips = chips(&self.words.tags, &self.chips);
    }
}

const NO_BOARD: &str =
    "Connect your keyboard first: painted keys have to say which one they are from.";
const NOTHING_SHOWN: &str = "No layer gives any light, so there is nothing to share.";

/// What is sent of a look, without words.
fn of_look(look: &Profile, layout: Option<&Layout>) -> Result<Preset, &'static str> {
    // Before it is built: painted keys that are not sent ask for no keyboard.
    let mut shown = look.clone();
    shown.layers.retain(Layer::is_lit);
    if shown.layers.is_empty() || shown.brightness <= 0.0 {
        return Err(NOTHING_SHOWN);
    }
    presets::build(Subject::Profile(&shown), &look.name, "", layout).map_err(|why| {
        if layout.is_none() {
            return NO_BOARD;
        }
        log::warn!("cannot share the look: {why}");
        "Lampkey can't make a preset of this look."
    })
}

impl Area for Share {
    fn wire(&self, app: &App, window: &MainWindow) {
        app.wire_share(window);
    }

    fn opened(&self, app: &App, _: Screen) {
        // A light that is in a shared preset already is refused: the files say which light they have.
        app.online_load(|_| true);
        app.sync_share(true);
    }

    fn closed(&self, app: &App, _: Screen) {
        if let Some(page) = &mut app.state.borrow_mut().share.page {
            page.sent = None;
        }
    }

    /// The form is open in the browser: back to the words of it, to change one and open it again.
    fn escape(&self, app: &App) -> bool {
        let sent = app.edit_share(|page| page.sent.take().is_some());
        sent == Some(true)
    }

    fn parent(&self, app: &App, _: Screen) -> Option<Screen> {
        Some(app.state.borrow().share.from.unwrap_or(Screen::Looks))
    }

    fn stage(&self, app: &App, _: Screen) -> StageView {
        app.share_stage()
    }

    fn layout_changed(&self, app: &App) {
        if app.state.borrow().screen != Screen::Share {
            return;
        }
        // A look with painted keys waited for a keyboard.
        let of = {
            let s = app.state.borrow();
            let page = s.share.page.as_ref();
            page.filter(|p| p.base.is_err()).map(|p| p.of.clone())
        };
        let base = of.and_then(|of| app.share_base(&of));
        if let Some((_, base, left_out)) = base {
            app.edit_share(|page| {
                page.base = base;
                page.left_out = left_out;
            });
            app.refresh_stage();
        }
    }
}

impl App {
    /// The name of what is shared, what is sent of its light and whether layers of it are not; `None` when it is not
    /// there (yet).
    fn share_base(&self, of: &Shared) -> Option<(String, Result<Preset, &'static str>, bool)> {
        let s = self.state.borrow();
        let left_out = |layers: &[Layer]| layers.iter().any(|l| !l.is_lit());
        match of {
            Shared::Look(id) => {
                let shown = s.draft.as_ref().map(Draft::profile).filter(|p| &p.id == id);
                let look = shown.or_else(|| s.session.look(id))?;
                let base = of_look(look, s.layout.as_ref());
                Some((look.name.clone(), base, left_out(&look.layers)))
            }
            Shared::Own(key) => {
                let preset = s.presets.entry(key)?.preset()?;
                let sent = for_sharing(preset);
                let base = if sent.layers.is_empty() || sent.brightness <= 0.0 {
                    Err(NOTHING_SHOWN)
                } else {
                    Ok(sent)
                };
                Some((preset.name.clone(), base, left_out(&preset.layers)))
            }
        }
    }

    pub(super) fn share_look(&self, id: &ProfileId) {
        self.flush_edit();
        self.open_share(Shared::Look(id.clone()));
    }

    pub(super) fn share_own(&self, key: &str) {
        self.open_share(Shared::Own(key.to_owned()));
    }

    /// "Share a look", where no look is named: the one on the keyboard, or My looks when that is none of them.
    pub(super) fn share_any(&self) {
        let head = self.look_head();
        match (head.id, head.state) {
            (Some(id), LookState::Saved | LookState::Edited) => self.share_look(&id),
            _ => {
                self.go(Screen::Looks);
                self.toast("Right-click the look you want to share");
            }
        }
    }

    fn open_share(&self, of: Shared) {
        let Some((title, base, left_out)) = self.share_base(&of) else {
            return self.show_error("The look is still loading. Try again in a moment.");
        };
        let author = self.store().map(|s| s.author()).unwrap_or_default();
        {
            let mut s = self.state.borrow_mut();
            let s = &mut *s;
            let old = s.share.page.take();
            // The same one again: what was typed is still there, for the light of now.
            let kept = old.filter(|old| old.of == of && old.title == title);
            let page = match kept {
                Some(old) => Page { base, ..old },
                None => Page::new(of, &title, base, author),
            };
            s.share.page = Some(Page { left_out, ..page });
            s.share.from = Some(s.screen);
        }
        self.go(Screen::Share);
    }

    fn edit_share<R>(&self, edit: impl FnOnce(&mut Page) -> R) -> Option<R> {
        let out = edit(self.state.borrow_mut().share.page.as_mut()?);
        self.sync_share(false);
        Some(out)
    }

    fn wire_share(&self, window: &MainWindow) {
        let ui = window.global::<ShareUi<'_>>();
        ui.set_chips(ModelRc::from(self.state.borrow().share.chips.clone()));
        on!(self, ui, on_edited, |a| a.share_edited());
        on!(self, ui, on_chip_toggled, |a, i| {
            a.edit_share(|page| {
                let tag = usize::try_from(i).ok().and_then(|i| page.chips.get(i));
                if let Some(&tag) = tag {
                    page.toggle(tag);
                }
            });
        });
        on!(self, ui, on_tag_toggled, |a, i| {
            a.edit_share(|page| page.toggle(usize::try_from(i).unwrap_or(usize::MAX)));
        });
        on!(self, ui, on_send, |a| a.share_send());
        on!(self, ui, on_open_again, |a| {
            let sent = a.share_sent();
            if let Some(link) = sent {
                a.open_form(&link);
            }
        });
        on!(self, ui, on_copy_again, |a| {
            if let Some(ShareLink::Paste { text, .. }) = a.share_sent()
                && a.copy_preset(&text)
            {
                a.toast("Copied");
            }
        });
        on!(self, ui, on_done, |a| {
            let from = a.state.borrow().share.from;
            a.go(from.unwrap_or(Screen::Looks));
        });
    }

    fn share_sent(&self) -> Option<ShareLink> {
        let s = self.state.borrow();
        s.share.page.as_ref()?.sent.clone()
    }

    /// The fields are read. What cannot be seen goes from them too: they show what will be shared.
    fn share_edited(&self) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<ShareUi<'_>>();
        let (name, author) = (ui.get_name(), ui.get_author());
        let description = ui.get_description();
        let words = Words {
            name: plain(&name, false),
            author: plain(&author, false),
            description: plain(&description, true),
            tags: Vec::new(),
        };
        // Written only when it is another text: it would move the cursor.
        if words.name != name.as_str() {
            ui.set_name(words.name.as_str().into());
        }
        if words.author != author.as_str() {
            ui.set_author(words.author.as_str().into());
        }
        if words.description != description.as_str() {
            ui.set_description(words.description.as_str().into());
        }
        self.edit_share(|page| {
            let tags = std::mem::take(&mut page.words.tags);
            page.words = Words { tags, ..words };
        });
    }

    /// "Continue on GitHub".
    fn share_send(&self) {
        let ready = {
            let s = self.state.borrow();
            let Some(page) = &s.share.page else { return };
            let fine = check(page, known(&s)).tip().is_empty();
            let base = page.base.as_ref().ok().filter(|_| fine);
            base.map(|base| (compose(base, &page.words), page.words.author.clone()))
        };
        let Some((preset, author)) = ready else {
            return self.sync_share(false);
        };
        let link = match share_link(&preset) {
            Ok(link) => link,
            Err(e) => return self.show_error(&format!("Couldn't share {}: {e}", preset.name)),
        };
        if !self.open_form(&link) {
            return;
        }
        // It worked this time.
        self.dismiss_error();
        if let Some(dir) = self.host.presets_dir() {
            crate::author::write(&dir, &author);
        }
        self.edit_share(|page| page.sent = Some(link));
    }

    /// A preset that is too long for a link is on the clipboard before the form asks for it. `false`: it did not open.
    fn open_form(&self, link: &ShareLink) -> bool {
        let url = match link {
            ShareLink::Filled { url } => url,
            ShareLink::Paste { url, text } => {
                if !self.copy_preset(text) {
                    return false;
                }
                url
            }
        };
        let opened = self.host.open_url(url);
        if let Err(e) = &opened {
            self.show_error(&format!("Couldn't open the browser: {e}"));
        }
        opened.is_ok()
    }

    fn copy_preset(&self, text: &str) -> bool {
        let copied = self.host.copy_text(text);
        if let Err(e) = &copied {
            log::warn!("cannot copy the preset: {e}");
            self.show_error(
                "Couldn't copy the preset. Another program uses the clipboard. Try again.",
            );
        }
        copied.is_ok()
    }

    fn share_stage(&self) -> StageView {
        let s = self.state.borrow();
        let Some(page) = &s.share.page else {
            return StageView::default();
        };
        let layout = s.layout.as_ref();
        let mut layers: Vec<Layer> = match (&page.base, &page.of) {
            (Ok(base), _) => on_keyboard(base, layout).layers,
            (Err(_), Shared::Look(id)) => {
                let shown = s.draft.as_ref().map(Draft::profile).filter(|p| &p.id == id);
                let look = shown.or_else(|| s.session.look(id));
                look.map(|l| l.layers.clone()).unwrap_or_default()
            }
            (Err(_), Shared::Own(_)) => Vec::new(),
        };
        if roles::lies_over(&layers) {
            layers.push(ground());
        }
        StageView {
            source: Source::Layers {
                layout: Rc::new(with_layout(layout, Layout::clone)),
                layers,
            },
            name: format!("{} on a keyboard", page.title),
            ..StageView::default()
        }
    }

    /// Shared presets were read from the cache: what the bot would refuse may be another now.
    pub(super) fn share_known_changed(&self) {
        if self.state.borrow().screen == Screen::Share {
            self.sync_share(false);
        }
    }

    /// Writes the page. `fields`: it opens, so the fields get their text too.
    fn sync_share(&self, fields: bool) {
        let Some(window) = self.window.upgrade() else {
            return;
        };
        let ui = window.global::<ShareUi<'_>>();
        let s = self.state.borrow();
        let Some(page) = &s.share.page else { return };
        let wrong = check(page, known(&s));
        let words = &page.words;
        if fields {
            ui.set_name(words.name.as_str().into());
            ui.set_author(words.author.as_str().into());
            ui.set_description(words.description.as_str().into());
        }
        ui.set_place(match page.of {
            Shared::Look(_) => 2,
            Shared::Own(_) => 1,
        });
        ui.set_title(format!("Share {}", page.title).into());
        let base = page.base.as_ref().ok();
        let composed = base.map(|base| compose(base, words));
        // Nothing is opened or copied here: the link says what the button will do.
        let link = composed.as_ref().and_then(|p| share_link(p).ok());
        let copies = matches!(link, Some(ShareLink::Paste { .. }));
        // Words the bot would refuse give no link; the button is off then.
        let file = link.as_ref().and_then(in_link).or(composed);
        let names = file.as_ref().map(names_in).unwrap_or_default();
        let (long, short) = public_text(&page.of, &names, copies, page.left_out);
        ui.set_copies(copies);
        let trouble = !wrong.light.is_empty();
        ui.set_trouble(trouble);
        ui.set_sub(if trouble { &wrong.light } else { &long }.into());
        ui.set_sub_short(if trouble { &wrong.light } else { &short }.into());
        ui.set_name_error(wrong.name.into());
        ui.set_author_error(wrong.author.into());
        let count = words.description.trim().chars().count();
        ui.set_count(format!("{count} of {MAX_DESCRIPTION_CHARS}").into());
        ui.set_too_long(wrong.long);
        let on = |i: &usize| words.tags.contains(i);
        let choice = |&i: &usize| Choice {
            text: TAGS[i].1.into(),
            ..Choice::default()
        };
        sync_model(&s.share.chips, page.chips.iter().map(choice).collect());
        ui.set_chips_on(ModelRc::new(VecModel::from_iter(page.chips.iter().map(on))));
        let row = |i: usize| MenuRow {
            text: TAGS[i].1.into(),
            checked: on(&i),
            ..MenuRow::default()
        };
        ui.set_tags(ModelRc::new(VecModel::from_iter((0..TAGS.len()).map(row))));
        let hidden = words.tags.iter().filter(|t| !page.chips.contains(t));
        let hidden = hidden.count();
        ui.set_more(
            if hidden == 0 {
                "More".to_owned()
            } else {
                format!("+{hidden}")
            }
            .into(),
        );
        ui.set_send_tip(wrong.tip().into());
        ui.set_can_send(wrong.tip().is_empty());
        ui.set_copied(matches!(page.sent, Some(ShareLink::Paste { .. })));
        ui.set_sent(page.sent.is_some());
    }
}

/// The presets everyone has, and the shared ones this computer has a list of.
fn known(s: &State) -> impl Iterator<Item = &Entry> + Clone {
    let [builtin, _, online] = s.presets.local();
    builtin.iter().chain(online)
}

#[cfg(test)]
mod tests {
    use led_core::{EffectKind, EffectSpec, KeyId, Rgb, preset::ONLINE_PRESET_LIMIT};

    use super::*;

    fn page(layers: Vec<Layer>) -> Page {
        let look = Profile {
            layers,
            ..presets_look()
        };
        let base = of_look(&look, Some(&crate::sample::ansi_60(false)));
        Page::new(
            Shared::Look(look.id.clone()),
            &look.name,
            base,
            "mika".into(),
        )
    }

    fn presets_look() -> Profile {
        let warm = crate::preset_list::warm_white();
        let mut look = warm.profile(ProfileId::new("a").unwrap());
        look.name = "Harbour road".into();
        look
    }

    fn painted() -> Vec<Layer> {
        let keys = [(KeyId::KeyW, Rgb::WHITE), (KeyId::KeyA, Rgb::WHITE)];
        vec![
            Layer::new(EffectSpec::Paint { keys: keys.into() }),
            Layer::new(EffectSpec::default_for(EffectKind::Wave)),
        ]
    }

    #[test]
    fn what_is_shared_is_what_was_shown() {
        let mut page = page(painted());
        page.words = Words {
            name: " Night & day ".into(),
            author: "  ".into(),
            description: "Two lines\nof it ".into(),
            tags: vec![3, 0],
        };
        assert_eq!(check(&page, [].iter()), Wrong::default());
        let base = page.base.as_ref().unwrap();
        let preset = compose(base, &page.words);
        assert_eq!(preset.layers, painted());
        assert_eq!(preset.name, "Night & day");
        assert_eq!(preset.meta.author, None, "left out when empty");
        assert_eq!(preset.meta.description.as_deref(), Some("Two lines\nof it"));
        assert_eq!(preset.meta.tags, ["calm", "neon"]);
        let json = preset.to_json().unwrap();
        assert_eq!(Preset::parse(&json, ONLINE_PRESET_LIMIT).unwrap(), preset);
    }

    #[test]
    fn the_line_shows_the_names_the_file_holds_as_they_are() {
        let mut layers = painted();
        layers[0].name = "Keys & \"caps\" 100%".into();
        layers[1].name = "Sea".into();
        let page = page(layers);
        let base = page.base.as_ref().unwrap();
        let board = base.layout.as_ref().unwrap().name.clone().unwrap();
        // Out of the link, as it goes to GitHub.
        let file = in_link(&share_link(&compose(base, &page.words)).unwrap()).unwrap();
        assert_eq!(
            names_in(&file),
            format!(
                "layers \u{201c}Keys & \"caps\" 100%\u{201d}, \u{201c}Sea\u{201d}, keyboard \u{201c}{board}\u{201d}"
            )
        );
        let mut bare = file.clone();
        bare.layout = None;
        bare.layers.iter_mut().for_each(|l| l.name.clear());
        assert_eq!(names_in(&bare), "");
        assert!(!public_text(&page.of, "", false, false).0.contains("In it"));
    }

    /// The checks of the screen judge what is sent, not what the look holds besides.
    #[test]
    fn layers_that_do_not_show_change_nothing_that_is_checked() {
        let builtin = presets::builtin();
        let mut off = painted().remove(0);
        off.enabled = false;
        // The light of a preset everyone has, under a layer that is off.
        let candy = crate::preset_list::built_in("effect/candy").unwrap();
        let look = Profile {
            layers: [vec![off.clone()], candy.layers].concat(),
            brightness: candy.brightness,
            ..presets_look()
        };
        let base = of_look(&look, None);
        assert!(
            base.is_ok(),
            "painted keys that stay here ask for no keyboard"
        );
        let page = Page::new(Shared::Look(look.id.clone()), "Mine", base, "mika".into());
        let said = check(&page, builtin.iter()).light;
        assert!(said.contains("\u{201c}Candy\u{201d}"), "{said}");

        let dark = Profile {
            layers: vec![off],
            ..presets_look()
        };
        assert_eq!(of_look(&dark, None), Err(NOTHING_SHOWN));
        let mut unlit = painted().remove(1);
        unlit.brightness = 0.0;
        for look in [
            Profile {
                layers: vec![unlit],
                ..presets_look()
            },
            Profile {
                brightness: 0.0,
                ..presets_look()
            },
        ] {
            assert_eq!(of_look(&look, None), Err(NOTHING_SHOWN));
        }
    }

    #[test]
    fn a_layer_name_with_a_character_nobody_sees_is_said() {
        let mut layers = painted();
        layers[1].name = "Se\u{00AD}a".into();
        assert_eq!(
            check(&page(layers), [].iter()).light,
            "A layer name holds a character nobody can see. Type that name again."
        );
    }

    #[test]
    fn what_the_bot_refuses_is_said_first() {
        let builtin = presets::builtin();
        let mut page = page(painted());
        let said = |page: &Page| check(page, builtin.iter());
        assert_eq!(said(&page).tip(), "");
        page.words.name = " AURORA ".into();
        assert_eq!(said(&page).name, "That name is already taken.");
        page.words.name = "x".repeat(65);
        assert!(!said(&page).name.is_empty());
        page.words.name = " ".into();
        assert_eq!(said(&page).tip(), "Give it a name first");
        page.words.name = "Mine".into();
        page.words.author = "lamp-key".into();
        assert_eq!(said(&page).author, "That name is kept for Lampkey.");
        page.words.author = String::new();
        page.words.description = "x".repeat(281);
        assert!(said(&page).long && !said(&page).tip().is_empty());
        page.words.description.pop();
        assert_eq!(said(&page), Wrong::default());
        // The light of a preset that is there, whatever it is called.
        page.base = Ok(crate::preset_list::built_in("profile/aurora").unwrap());
        assert!(said(&page).light.contains("\u{201c}Aurora\u{201d}"));
        // Painted keys without a keyboard, and more than a file may hold.
        let look = Profile {
            layers: painted(),
            ..presets_look()
        };
        assert_eq!(of_look(&look, None), Err(NO_BOARD));
    }

    #[test]
    fn text_nobody_can_see_does_not_get_into_a_field() {
        assert_eq!(
            plain("a\u{200b}b\u{00ad}\u{202e}c\td\r\ne", true),
            "abc d\ne"
        );
        assert_eq!(plain("a\nb", false), "a b");
        assert_eq!(plain("\u{5149} \u{1f4a1}", false), "\u{5149} \u{1f4a1}");
    }

    #[test]
    fn a_chosen_tag_has_a_chip_and_the_chips_stay_in_place() {
        let named = |chips: &[usize]| -> Vec<&str> { chips.iter().map(|&i| TAGS[i].1).collect() };
        let first = chips(&[], &[]);
        assert_eq!(named(&first), ["Calm", "Warm", "Cool"]);
        let neon = chips(&[3], &first);
        assert_eq!(named(&neon), ["Calm", "Warm", "Neon"]);
        assert_eq!(
            chips(&[], &neon),
            neon,
            "let go, it stays under the pointer"
        );
        // Long words take the room of two.
        assert_eq!(named(&chips(&[5], &neon)), ["Colourful"]);
        assert_eq!(chips(&[0, 1, 2, 3], &neon), first);
    }
}
