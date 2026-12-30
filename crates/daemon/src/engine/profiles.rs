//! Profile, draft and settings requests (the doc comment on `Request` is the spec), and what the tray and the
//! `Topic::Profiles` subscribers are told about them.

use std::collections::BTreeMap;

use led_core::{
    DeviceId, EffectSpec, Frame, Layer, Layout, Profile, ProfileId, Rgb,
    device::{Event, Topic},
    effect::MAX_PAINT_KEYS,
    ipc::{Request, Response},
    key::merge_paint,
    profile::{ActiveProfile, ProfileList},
};
use platform::tray::{TrayModel, TrayProfile};

use super::Engine;
use crate::client::Client;

/// The active profile's unsaved copy, made by `PreviewProfile` or an M1 paint request.
pub struct Draft {
    pub profile: Profile,
    /// The connection that edited last. Its closing ends the draft.
    pub owner: u64,
}

impl Engine {
    pub(super) fn profile_request(&mut self, client: &Client, request: Request) -> Response {
        match request {
            Request::Subscribe(Topic::Preview) => {
                self.preview.subscribe(client.clone());
                // The first frame at once: a static profile renders only when it changes.
                for id in self.preview_ids() {
                    if let Some(event) = self.preview_event(&id) {
                        client.outbox.push_event(event);
                    }
                }
                Response::Ok
            }
            Request::Unsubscribe(Topic::Preview) => {
                self.preview.unsubscribe(client.id);
                self.legends.unwatch(client.id);
                Response::Ok
            }
            Request::Subscribe(Topic::Profiles) => {
                self.profile_bus.subscribe(client.clone());
                Response::Ok
            }
            Request::Unsubscribe(Topic::Profiles) => {
                self.profile_bus.unsubscribe(client.id);
                Response::Ok
            }
            Request::ListProfiles => Response::Profiles(ProfileList {
                profiles: self.profiles.summaries(),
                active: self.active_state(),
                skipped: self.profiles.skipped(),
                unread: self.profiles.unread(),
            }),
            Request::GetProfile { id } => match self.profiles.get(&id) {
                Some(profile) => Response::Profile(profile.clone()),
                None => Response::Error(format!("no such look: {id}")),
            },
            Request::ImportProfile { json } => {
                let made = self.profiles.import(&json);
                self.changed(made)
            }
            Request::RenameProfile { id, name } => match self.profiles.rename(&id, &name) {
                Ok(()) => {
                    if let Some(draft) = self.draft.as_mut().filter(|d| d.profile.id == id) {
                        draft.profile.name = name;
                    }
                    self.profiles_dirty = true;
                    Response::Ok
                }
                Err(e) => Response::Error(e),
            },
            Request::DeleteProfile { id } => self.delete(&id),
            Request::DeleteUnused { id } if id == *self.profiles.active_id() => {
                Response::Error("that look is on the keyboard".into())
            }
            Request::DeleteUnused { id } => self.delete(&id),
            Request::SetActiveProfile { id } => {
                let result = self.profiles.set_active(&id);
                // The change holds for this run even when the file could not be written.
                if *self.profiles.active_id() == id {
                    self.draft = None;
                }
                match result {
                    Ok(()) => Response::Ok,
                    Err(e) => Response::Error(e),
                }
            }
            Request::SaveProfile(profile) => {
                let id = profile.id.clone();
                match self.profiles.save(profile) {
                    Ok(()) => {
                        self.end_draft_of(&id);
                        self.profiles_dirty = true;
                        Response::Ok
                    }
                    Err(e) => Response::Error(e),
                }
            }
            Request::PreviewProfile(profile) => {
                if let Err(e) = profile.validate() {
                    return Response::Error(e.to_string());
                }
                if profile.id != *self.profiles.active_id() {
                    return Response::Error(format!(
                        "{} is not the look in use; only that one can be previewed",
                        profile.id
                    ));
                }
                self.draft = Some(Draft {
                    profile,
                    owner: client.id,
                });
                Response::Ok
            }
            Request::RevertProfile => {
                self.draft = None;
                Response::Profile(self.profiles.active().clone())
            }
            Request::GetSettings => {
                if self.profiles.reread_settings() {
                    self.host.settings(self.profiles.settings());
                }
                Response::Settings(self.profiles.settings().clone())
            }
            Request::SetSettings(settings) => {
                let result = self.profiles.set_settings(settings);
                // An invalid value changed nothing; a file that could not be written still applies for this run.
                self.host.settings(self.profiles.settings());
                match result {
                    Ok(()) => Response::Ok,
                    Err(e) => Response::Error(e),
                }
            }
            Request::SetStaticColor { device, color } => {
                self.edit_draft(client, &device, |profile, _| {
                    profile.layers = vec![Layer::new(EffectSpec::solid(color))];
                    Ok(())
                })
            }
            Request::SetKeyColors { device, keys } => {
                self.edit_draft(client, &device, |profile, layout| {
                    paint_keys(profile, layout, &keys)
                })
            }
            Request::SetFrame { device, frame } => {
                self.edit_draft(client, &device, |profile, layout| {
                    paint_frame(profile, layout, &frame)
                })
            }
            other => unreachable!("not a profile request: {other:?}"),
        }
    }

    fn delete(&mut self, id: &ProfileId) -> Response {
        match self.profiles.delete(id) {
            Ok(()) => {
                self.end_draft_of(id);
                self.profiles_dirty = true;
                Response::Ok
            }
            Err(e) => Response::Error(e),
        }
    }

    fn changed(&mut self, made: Result<Profile, String>) -> Response {
        match made {
            Ok(profile) => {
                self.profiles_dirty = true;
                Response::Profile(profile)
            }
            Err(e) => Response::Error(e),
        }
    }

    /// Ends the draft when it belongs to profile `id`.
    fn end_draft_of(&mut self, id: &ProfileId) {
        if self.draft.as_ref().is_some_and(|d| d.profile.id == *id) {
            self.draft = None;
        }
    }

    /// Changes a copy of what is shown (the draft, or else the active profile) and makes it the draft.
    fn edit_draft(
        &mut self,
        client: &Client,
        device: &DeviceId,
        edit: impl FnOnce(&mut Profile, &Layout) -> Result<(), String>,
    ) -> Response {
        let idx = match self.live_index(device) {
            Ok(idx) => idx,
            Err(message) => return Response::Error(message),
        };
        let layout = &self.devices[idx]
            .live
            .as_ref()
            .expect("checked by live_index")
            .layout;
        let mut profile = self.profile().clone();
        if let Err(e) = edit(&mut profile, layout) {
            return Response::Error(e);
        }
        if let Err(e) = profile.validate() {
            return Response::Error(e.to_string());
        }
        self.draft = Some(Draft {
            profile,
            owner: client.id,
        });
        Response::Ok
    }

    pub(super) fn active_state(&self) -> ActiveProfile {
        ActiveProfile {
            id: self.profiles.active_id().clone(),
            unsaved: self
                .draft
                .as_ref()
                .is_some_and(|d| d.profile != *self.profiles.active()),
        }
    }

    /// Tells `Topic::Profiles` subscribers and the tray what changed since the last call.
    pub(super) fn publish_profiles(&mut self) {
        let active = self.active_state();
        if self.published.active.as_ref() != Some(&active) {
            self.published.active = Some(active.clone());
            self.profile_bus.push(Event::ActiveProfile(active));
        }
        if std::mem::take(&mut self.profiles_dirty) {
            self.profile_bus.push(Event::ProfilesChanged);
        }
        let model = self.tray_model();
        if self.published.tray.as_ref() != Some(&model) {
            self.published.tray = Some(model.clone());
            self.host.tray(model);
        }
    }

    fn tray_model(&self) -> TrayModel {
        let connected = self.devices.iter().find(|d| d.connected());
        let installs = self.tray_installs();
        // A board that waits for its SDK is the news when no other board works, else one that is left alone: it is
        // there, though no profile is on it.
        let left = self.devices.iter().find(|d| d.refused());
        let mut status = match (connected, self.missing_sdk_status(), left) {
            (None, Some(waiting), _) => waiting,
            (None, None, Some(left)) => format!("{} \u{b7} Left alone", left.name),
            (device, ..) => format!(
                "{} \u{b7} {}",
                device.map_or("No keyboard", |d| d.name.as_str()),
                self.profile().name
            ),
        };
        if !self.light {
            status.push_str(" \u{b7} light off");
        }
        TrayModel {
            light_off: !self.light,
            status,
            dont_ask: !installs.is_empty() && !self.profiles.settings().dont_ask_sdk_install,
            installs,
            profiles: self
                .profiles
                .ordered()
                .into_iter()
                .map(|p| TrayProfile {
                    id: p.id.to_string(),
                    name: p.name.clone(),
                })
                .collect(),
            active: Some(self.profiles.active_id().to_string()),
        }
    }
}

/// `SetKeyColors`: merges into the top-most enabled Paint layer, or adds one on top.
fn paint_keys(
    profile: &mut Profile,
    layout: &Layout,
    keys: &BTreeMap<led_core::KeyId, Rgb>,
) -> Result<(), String> {
    let top = profile
        .layers
        .iter()
        .position(|l| l.enabled && matches!(l.effect, EffectSpec::Paint { .. }));
    let index = top.unwrap_or_else(|| {
        profile.layers.insert(
            0,
            Layer::new(EffectSpec::Paint {
                keys: BTreeMap::new(),
            }),
        );
        0
    });
    let EffectSpec::Paint { keys: painted } = &mut profile.layers[index].effect else {
        unreachable!("the layer at `index` is a Paint layer");
    };
    merge_paint(painted, keys, &layout.space_lights().collect::<Vec<_>>());
    if painted.len() > MAX_PAINT_KEYS {
        return Err(format!(
            "a paint layer holds at most {MAX_PAINT_KEYS} keys, got {}",
            painted.len()
        ));
    }
    Ok(())
}

/// `SetFrame`: one Paint layer with a color for every key of `layout`.
fn paint_frame(profile: &mut Profile, layout: &Layout, frame: &Frame) -> Result<(), String> {
    if !frame.fits(layout) {
        return Err(format!(
            "the frame has {} colours but the layout has {} keys",
            frame.len(),
            layout.keys.len()
        ));
    }
    let keys = layout
        .keys
        .iter()
        .zip(frame.iter())
        .map(|(key, color)| (key.id, *color))
        .collect();
    profile.layers = vec![Layer::new(EffectSpec::Paint { keys })];
    Ok(())
}

#[cfg(test)]
mod tests {
    use led_core::KeyId;

    use super::*;

    #[test]
    fn painting_the_bar_in_one_form_replaces_the_other() {
        let (red, blue) = (Rgb::new(255, 0, 0), Rgb::new(0, 0, 255));
        let mut profile = Profile::new(ProfileId::new("p1").unwrap(), "P");
        let held = |p: &Profile| match &p.layers[0].effect {
            EffectSpec::Paint { keys } => keys.clone(),
            other => panic!("expected Paint, got {other:?}"),
        };
        let segments: BTreeMap<_, _> = [1, 2, 4, 5].map(|n| (KeyId::SpaceLed(n), blue)).into();
        let layout = Layout::from_json(include_str!(
            "../../../provider-wooting/layouts/wooting/60he-plus-ansi.json"
        ))
        .unwrap();
        let whole = BTreeMap::from([(KeyId::Space, red)]);
        paint_keys(&mut profile, &layout, &whole).unwrap();
        paint_keys(&mut profile, &layout, &segments).unwrap();
        assert_eq!(held(&profile), segments, "the four lights replace `Space`");
        paint_keys(&mut profile, &layout, &whole).unwrap();
        assert_eq!(held(&profile), whole);
    }
}
