//! Skyward's own update page: choosing an image file to update Skyward from,
//! without a network, and following the write.

use super::*;

/// Updating Skyward, as its page shows it: writing the chosen image's
/// overlay or recovery image, how far that has come, and how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkywardJob {
    /// None until writing has begun.
    pub stage: Option<SkywardStage>,
    pub outcome: Option<SkywardEnd>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkywardStage {
    /// The build is written and read back: bytes so far, of all.
    Write { done: u64, total: u64 },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkywardEnd {
    /// Skyward is updated in these slots' recovery partitions or
    /// vendor_boot recovery fragments.
    Updated(Vec<Slot>),
    /// The battery is too low to write on: its level, and whether it
    /// charges. Nothing was written.
    LowCharge { level: u8, charging: bool },
    /// The image could not go in, or where it goes could not be told: why.
    /// Nothing was written.
    NotWritten(String),
    /// Writing into these slots failed after some of it was written: why.
    WriteFailed(Vec<Slot>, String),
}

impl App {
    /// How far updating Skyward has come.
    pub fn skyward_progress(&mut self, stage: SkywardStage) {
        let job = self.state.skyward_job.as_mut().expect("only an update under way moves on");
        job.stage = Some(stage);
        if self.screen() == Screen::SkywardUpdate {
            self.refresh();
        }
    }

    /// Updating Skyward has ended: its page says how, lit for the user to
    /// read.
    pub fn skyward_ended(&mut self, end: SkywardEnd, now: u64) {
        let job = self.state.skyward_job.as_mut().expect("only an update under way ends");
        job.outcome = Some(end);
        self.wake(now);
        self.refresh();
    }

    /// Open `place` to choose an image file for Skyward's own update.
    pub(super) fn pick_skyward_image(&mut self, place: Place, now: u64) -> Vec<Effect> {
        if !matches!(self.state.install, Install::Idle | Install::Finished { .. }) {
            self.say(self.state.lang.pick(INSTALL_UNFINISHED), now);
            return Vec::new();
        }
        if self.state.updating_skyward() {
            return Vec::new();
        }
        self.state.skyward_pick = true;
        self.open(Screen::Choose(place));
        self.arrive_at(Screen::Choose(place))
    }

    /// Update Skyward from the image at `path` in `place`, chosen in a place's
    /// folder; the image is checked and written by the runtime.
    pub(super) fn update_skyward_image(&mut self, place: Place, path: String, now: u64) -> Vec<Effect> {
        let l = self.state.lang;
        if !std::path::Path::new(&path).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("img")) {
            self.say(l.pick(texts::skyward_update::NOT_IMAGE), now);
            return Vec::new();
        }
        if !matches!(self.state.install, Install::Idle | Install::Finished { .. }) {
            self.say(l.pick(INSTALL_UNFINISHED), now);
            return Vec::new();
        }
        if self.state.updating_skyward() {
            return Vec::new();
        }
        self.state.skyward_pick = false;
        if matches!(self.screen(), Screen::Choose(_)) {
            self.leave(true);
            self.stack.pop();
            self.state.confirm = 0.0;
            self.settle_page();
        }
        self.state.skyward_job = Some(SkywardJob { stage: None, outcome: None });
        self.refresh();
        vec![Effect::UpdateSkyward { place, path }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    #[test]
    fn skyward_updates_from_a_chosen_img_and_its_page_stays_until_written() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Settings, W, H, PPD);
        app.refresh();
        let offered = |app: &mut App| app.frame(&f, &i).hits.iter().any(|h| h.action == Action::Open(Screen::SkywardUpdate));
        assert!(!offered(&mut app), "a phone that keeps its recovery in neither partitions nor vendor_boot");
        app.state.recovery_partitions = true;
        app.refresh();
        assert!(offered(&mut app), "a phone with recovery partitions");
        app.state.recovery_partitions = false;
        app.state.vendor_boot_recovery = true;
        app.refresh();
        assert!(offered(&mut app), "a phone with recovery in vendor_boot");

        app.state.data = Data::Open;
        assert!(tap(&mut app, &f, &i, Action::Open(Screen::SkywardUpdate)).is_empty(), "no network is asked");
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::PickSkywardImage(Place::Storage)));
        assert_eq!(
            tap(&mut app, &f, &i, Action::PickSkywardImage(Place::Storage)),
            vec![Effect::ReadPlace(Place::Storage, String::new())]
        );
        assert_eq!(app.screen(), Screen::Choose(Place::Storage));
        app.set_place(Place::Storage, String::new(), Ok(vec![entry("other.zip", FileKind::File), entry("skyward.img", FileKind::File)]), LISTED);
        let shown: Vec<&str> = app.state.storage.entries.as_ref().expect("listed").iter().map(|e| e.name.as_str()).collect();
        assert_eq!(shown, ["skyward.img"], "only image files are shown for Skyward");

        assert_eq!(
            tap(&mut app, &f, &i, Action::ChooseEntry(0)),
            vec![Effect::UpdateSkyward { place: Place::Storage, path: "skyward.img".into() }]
        );
        assert_eq!(app.screen(), Screen::SkywardUpdate, "back on the update page");
        assert_eq!(app.state.skyward_job, Some(SkywardJob { stage: None, outcome: None }));

        app.skyward_progress(SkywardStage::Write { done: 1 << 20, total: 4 << 20 });
        app.key(Key::Back, 0);
        assert_eq!(app.screen(), Screen::SkywardUpdate, "the page stays while writing");
        app.skyward_ended(SkywardEnd::Updated(vec![Slot::A, Slot::B]), 3000);
        assert_eq!(tap_at(&mut app, &f, &i, Action::RebootTo(Target::Recovery), 5000), vec![Effect::Reboot(Target::Recovery)]);
        app.key(Key::Back, 5100);
        assert_eq!(app.screen(), Screen::Settings);
    }

    #[test]
    fn choosing_another_kind_of_file_says_to_pick_an_img() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Settings, W, H, PPD);
        app.state.vendor_boot_recovery = true;
        app.state.data = Data::Open;
        app.refresh();
        tap(&mut app, &f, &i, Action::Open(Screen::SkywardUpdate));
        tap(&mut app, &f, &i, Action::PickSkywardImage(Place::Storage));
        app.set_place(Place::Storage, String::new(), Ok(vec![entry("skyward.img", FileKind::File)]), LISTED);
        app.state.skyward_pick = true;
        assert!(app.update_skyward_image(Place::Storage, "skyward.zip".into(), 0).is_empty());
        assert_eq!(app.screen(), Screen::Choose(Place::Storage));
        assert_eq!(app.state.skyward_job, None);
    }
}
