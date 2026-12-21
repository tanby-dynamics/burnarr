//! Edit › Track details…, the track context menu's, F2, Enter and a
//! double-click on a row: the Track details dialog, and setting what it
//! applies.

use gpui::{App, Context, Focusable, KeyBinding, Window, actions, prelude::*};

use crate::track_details_dialog::{TrackDetailsDialog, TrackDetailsEvent, TrackTexts};

use super::MainWindow;

actions!(
    burnarr,
    [
        /// Edit › Track details…, F2 and Enter.
        OpenTrackDetails,
    ]
);

/// F2 and Enter open Track details. Bound to the main window's context, so a
/// modal leaves them inert.
pub fn bind_keys(cx: &mut App) {
    let main = Some("MainWindow");
    cx.bind_keys([
        KeyBinding::new("enter", OpenTrackDetails, main),
        KeyBinding::new("f2", OpenTrackDetails, main),
    ]);
}

impl MainWindow {
    /// Opens the Track details dialog on the selected track with its title
    /// focused, unless it's off. Closing it gives focus back to the window,
    /// whose focused row hasn't changed.
    pub(super) fn open_track_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.selection();
        if self.modal_open(window) || self.project.details_blocked(&selected).is_some() {
            return;
        }
        let Some(track) = self
            .project
            .tracks()
            .iter()
            .find(|track| selected.contains(&track.id()))
        else {
            return;
        };
        let texts = TrackTexts::of(&self.project, track);
        let dialog = cx.new(|cx| TrackDetailsDialog::new(texts, window, cx));
        cx.subscribe_in(&dialog, window, |this, dialog, event, window, cx| {
            if let TrackDetailsEvent::Apply(details) = event {
                let id = dialog.read(cx).track();
                this.project.set_track_title(id, details.title.clone());
                this.project.set_track_artist(id, details.artist.clone());
            }
            this.track_details_dialog = None;
            window.focus(&this.focus, cx);
            cx.notify();
        })
        .detach();
        window.focus(&dialog.focus_handle(cx), cx);
        self.track_details_dialog = Some(dialog);
        cx.notify();
    }

    /// A track was read: if the dialog is open, its fields fall back to what
    /// its own file now says, and its hints follow any track's tags, since
    /// one can give the project CD-Text.
    pub(super) fn refresh_track_details(&self, cx: &mut Context<Self>) {
        let Some(dialog) = &self.track_details_dialog else {
            return;
        };
        let id = dialog.read(cx).track();
        if let Some(track) = self.project.tracks().iter().find(|track| track.id() == id) {
            let texts = TrackTexts::of(&self.project, track);
            dialog.update(cx, |dialog, cx| dialog.set_texts(texts, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;

    use burnarr_project::{Length, ReadError, ReadState, TrackInfo};
    use gpui::{
        Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Task, TestAppContext,
        VisualTestContext,
    };

    use super::super::test_support::{click, leak, open_window_with, shown};
    use super::super::{MainWindow, TrackIo};

    /// What reading each file finds, by file name. A file not in it is never
    /// read.
    type Reads = Rc<RefCell<Vec<(&'static str, ReadState)>>>;

    fn tagged(title: Option<&str>, artist: Option<&str>) -> ReadState {
        ReadState::Ready(TrackInfo {
            title: title.map(str::to_owned),
            artist: artist.map(str::to_owned),
            length: Length::new(200 * 44_100, 44_100),
            channels: 2,
        })
    }

    /// Opens the window, active as it is while the user types, with one
    /// track per entry of `files`, read as it says, and the first selected.
    fn open<'a>(
        cx: &'a mut TestAppContext,
        files: &[(&'static str, Option<ReadState>)],
    ) -> (Entity<MainWindow>, Reads, &'a mut VisualTestContext) {
        let paths: Vec<PathBuf> = files
            .iter()
            .map(|(name, _)| PathBuf::from(format!("D:/{name}")))
            .collect();
        let reads: Reads = Rc::new(RefCell::new(
            files
                .iter()
                .filter_map(|(name, state)| Some((*name, state.clone()?)))
                .collect(),
        ));
        let lookup = reads.clone();
        let io = TrackIo {
            pick_tracks: Rc::new(move |_, _| Task::ready(Some(paths.clone()))),
            pick_folder: Rc::new(|_, _| Task::ready(None)),
            read_track: Rc::new(move |path, cx| {
                let found = lookup
                    .borrow()
                    .iter()
                    .find(|(name, _)| path.ends_with(name))
                    .map(|(_, state)| state.clone());
                match found {
                    Some(state) => Task::ready(state),
                    None => cx.background_executor().spawn(std::future::pending()),
                }
            }),
        };
        let (view, cx) = open_window_with(cx, io, |window| window);
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        cx.simulate_keystrokes("home");
        view.update(cx, |this, _| this.project.mark_saved());
        (view, reads, cx)
    }

    /// Three tracks with neither tags nor anything typed.
    fn three(cx: &mut TestAppContext) -> (Entity<MainWindow>, Reads, &mut VisualTestContext) {
        let plain = || Some(tagged(None, None));
        open(
            cx,
            &[("1.wav", plain()), ("2.wav", plain()), ("3.wav", plain())],
        )
    }

    /// The selected rows' numbers.
    fn selected(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<usize> {
        view.read_with(cx, |this, _| {
            let order = this.order();
            let place = |id| order.iter().position(|o| *o == id).unwrap() + 1;
            this.selection().into_iter().map(place).collect()
        })
    }

    /// Row `ix`'s Track title and Track artist, as the list shows them.
    fn row(
        view: &Entity<MainWindow>,
        cx: &mut VisualTestContext,
        ix: usize,
    ) -> (String, Option<String>) {
        view.read_with(cx, |this, _| {
            let track = &this.project().tracks()[ix];
            let artist = this.project().track_artist(track);
            (track.title().to_owned(), artist.map(str::to_owned))
        })
    }

    fn changed(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> bool {
        view.read_with(cx, |this, _| this.project().is_changed())
    }

    /// Clicks row `ix` as the `count`th click of a run in one place.
    fn nth_click(cx: &mut VisualTestContext, ix: usize, count: usize, modifiers: Modifiers) {
        let row = cx.debug_bounds(leak(format!("track-row-{ix}"))).unwrap();
        cx.simulate_event(MouseDownEvent {
            position: row.center(),
            modifiers,
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: row.center(),
            modifiers,
            button: MouseButton::Left,
            click_count: count,
        });
        cx.run_until_parked();
    }

    fn double_click(cx: &mut VisualTestContext, ix: usize, modifiers: Modifiers) {
        nth_click(cx, ix, 1, modifiers);
        nth_click(cx, ix, 2, modifiers);
    }

    fn right_click(cx: &mut VisualTestContext, ix: usize) {
        let row = cx.debug_bounds(leak(format!("track-row-{ix}"))).unwrap();
        cx.simulate_mouse_down(row.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(row.center(), MouseButton::Right, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn f2_enter_double_click_and_both_menus_open_it(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        let close = |cx: &mut VisualTestContext, how: &str| {
            assert!(shown(cx, "track-details-dialog"), "{how}");
            cx.simulate_keystrokes("escape");
            assert!(!shown(cx, "track-details-dialog"));
        };
        cx.simulate_keystrokes("f2");
        close(cx, "F2");
        cx.simulate_keystrokes("enter");
        close(cx, "Enter");
        double_click(cx, 1, Modifiers::none());
        assert_eq!(selected(&view, cx), [2]);
        close(cx, "double-click");
        click(cx, "menu-Edit");
        click(cx, "menu-item-Track details…");
        close(cx, "Edit menu");
        right_click(cx, 2);
        click(cx, "menu-item-Track details…");
        assert_eq!(selected(&view, cx), [3]);
        close(cx, "context menu");
    }

    #[gpui::test]
    fn a_double_click_among_several_selected_rows_edits_the_one_clicked(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        cx.simulate_keystrokes("ctrl-a");
        double_click(cx, 1, Modifiers::none());
        assert!(shown(cx, "track-details-dialog"));
        assert_eq!(selected(&view, cx), [2]);
    }

    #[gpui::test]
    fn clicks_with_ctrl_or_shift_and_drags_still_only_select_and_move(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        double_click(cx, 1, Modifiers::control());
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(selected(&view, cx), [1], "toggled on, then off");
        double_click(cx, 2, Modifiers::shift());
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(selected(&view, cx), [2, 3], "from the last click");

        // A click, then a press that turns into a drag.
        nth_click(cx, 0, 1, Modifiers::none());
        let first = cx.debug_bounds("track-row-0").unwrap();
        let last = cx.debug_bounds("track-row-2").unwrap();
        let end = last.bottom_left() + gpui::point(gpui::px(40.), gpui::px(-4.));
        cx.simulate_event(MouseDownEvent {
            position: first.center(),
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: 2,
            first_mouse: false,
        });
        for to in [
            first.center() + gpui::point(gpui::px(0.), gpui::px(8.)),
            end,
        ] {
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
        }
        cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(selected(&view, cx), [3], "moved to the end");
    }

    #[gpui::test]
    fn it_doesnt_open_while_a_modal_is_open(cx: &mut TestAppContext) {
        let (_view, _, cx) = three(cx);
        cx.simulate_keystrokes("ctrl-,");
        assert!(shown(cx, "settings-dialog"));
        cx.simulate_keystrokes("f2 enter");
        double_click(cx, 0, Modifiers::none());
        assert!(!shown(cx, "track-details-dialog"));
        assert!(shown(cx, "settings-dialog"));
    }

    #[gpui::test]
    fn it_makes_the_rest_of_the_app_inert(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        cx.simulate_keystrokes("f2 ctrl-p ctrl-, ctrl-b alt-e");
        assert!(shown(cx, "track-details-dialog"));
        for other in ["properties-dialog", "settings-dialog", "menu-open-Edit"] {
            assert!(!shown(cx, other), "{other}");
        }
        cx.simulate_keystrokes("down delete");
        assert_eq!(selected(&view, cx), [1]);
        assert_eq!(view.read_with(cx, |this, _| this.order().len()), 3);
    }

    /// Whether F2 and the Edit menu's item open the dialog, and the reason
    /// the menu shows if not.
    fn off(cx: &mut VisualTestContext) -> bool {
        cx.simulate_keystrokes("f2 enter");
        let keys = shown(cx, "track-details-dialog");
        click(cx, "menu-Edit");
        let reason = shown(cx, "menu-reason-Track details…");
        cx.simulate_keystrokes("escape");
        assert!(keys != reason, "off in the menu and for the keys alike");
        reason
    }

    #[gpui::test]
    fn it_is_off_for_no_track_several_tracks_and_a_reading_one(cx: &mut TestAppContext) {
        let (view, _, cx) = open(cx, &[("1.wav", Some(tagged(None, None))), ("2.wav", None)]);
        let reason = |cx: &mut VisualTestContext| {
            view.read_with(cx, |this, _| {
                let blocked = this.project().details_blocked(&this.selection());
                blocked.map(|reason| reason.to_string())
            })
        };
        cx.simulate_keystrokes("ctrl-a");
        assert!(off(cx), "several");
        assert_eq!(reason(cx).as_deref(), Some("Select one track to edit"));
        cx.simulate_keystrokes("end");
        assert!(off(cx), "reading");
        assert_eq!(reason(cx).as_deref(), Some("Still reading this track"));
        double_click(cx, 1, Modifiers::none());
        assert!(!shown(cx, "track-details-dialog"), "reading");
        cx.simulate_keystrokes("ctrl-space");
        assert!(selected(&view, cx).is_empty());
        assert!(off(cx), "none");
        assert_eq!(reason(cx).as_deref(), Some("Select one track to edit"));
    }

    #[gpui::test]
    fn an_error_row_can_be_edited(cx: &mut TestAppContext) {
        let missing = ReadState::Error(ReadError::Missing);
        let (view, _, cx) = open(cx, &[("gone.wav", Some(missing))]);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Denim Heart");
        cx.simulate_keystrokes("enter");
        assert_eq!(row(&view, cx, 0), ("Denim Heart".to_owned(), None));
    }

    #[gpui::test]
    fn apply_sets_the_title_and_artist_and_the_list_shows_them(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("  Denim Heart ");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("Polaroid Sun");
        click(cx, "track-details-apply");

        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(
            row(&view, cx, 0),
            ("Denim Heart".to_owned(), Some("Polaroid Sun".to_owned()))
        );
        assert!(shown(cx, "track-artist-0: Polaroid Sun"));
        assert_eq!(row(&view, cx, 1), ("2.wav".to_owned(), None));
        assert!(changed(&view, cx));

        view.update(cx, |this, _| this.project.mark_saved());
        cx.simulate_keystrokes("f2 enter");
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(row(&view, cx, 0).0, "Denim Heart", "it opened with it");
        assert!(!changed(&view, cx), "nothing changed");
    }

    #[gpui::test]
    fn cancel_and_escape_change_nothing(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Denim Heart");
        click(cx, "track-details-cancel");
        assert!(!shown(cx, "track-details-dialog"));
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Denim Heart");
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(row(&view, cx, 0), ("1.wav".to_owned(), None));
        assert!(!changed(&view, cx));
    }

    #[gpui::test]
    fn focus_goes_back_to_the_same_row_so_the_keys_carry_on_from_it(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("One");
        cx.simulate_keystrokes("enter down f2");
        assert!(shown(cx, "track-details-dialog"));
        cx.simulate_input("Two");
        cx.simulate_keystrokes("enter");
        assert_eq!(row(&view, cx, 0).0, "One");
        assert_eq!(row(&view, cx, 1).0, "Two");

        cx.simulate_keystrokes("f2 escape");
        assert_eq!(selected(&view, cx), [2]);
        cx.simulate_keystrokes("down");
        assert_eq!(selected(&view, cx), [3]);
        right_click(cx, 0);
        click(cx, "menu-item-Track details…");
        click(cx, "track-details-cancel");
        cx.simulate_keystrokes("down");
        assert_eq!(selected(&view, cx), [2], "from the context menu too");
    }

    /// Whether row `ix` has a typed title, and a typed artist.
    fn typed(view: &Entity<MainWindow>, cx: &mut VisualTestContext, ix: usize) -> (bool, bool) {
        view.read_with(cx, |this, _| {
            let track = &this.project().tracks()[ix];
            (
                track.typed_title().is_some(),
                track.typed_artist().is_some(),
            )
        })
    }

    /// One track, "03 denim heart.wav", with these tags.
    fn one<'a>(
        cx: &'a mut TestAppContext,
        title: Option<&str>,
        artist: Option<&str>,
    ) -> (Entity<MainWindow>, Reads, &'a mut VisualTestContext) {
        open(cx, &[("03 denim heart.wav", Some(tagged(title, artist)))])
    }

    #[gpui::test]
    fn fields_start_with_the_tags_and_applying_them_unchanged_stores_nothing(
        cx: &mut TestAppContext,
    ) {
        let (view, _, cx) = one(cx, Some("Summer ★ mix"), Some("Сплин"));
        cx.simulate_keystrokes("f2 tab tab");
        assert!(!shown(cx, "track-details-apply-off"), "no error for a tag");
        cx.simulate_keystrokes("shift-tab enter");
        assert!(!shown(cx, "track-details-dialog"));
        assert_eq!(typed(&view, cx, 0), (false, false));
        assert!(!changed(&view, cx));

        cx.simulate_keystrokes("f2 end");
        cx.simulate_input("!");
        cx.simulate_keystrokes("enter");
        assert!(
            shown(
                cx,
                "track-details-title-error: CD-Text titles can't hold “★”. \
                 Use letters, digits and punctuation from Western European languages."
            ),
            "changed text follows the rules"
        );
        assert!(shown(cx, "track-details-apply-off"));
        cx.simulate_keystrokes("backspace");
        assert!(!shown(cx, "track-details-apply-off"), "the tag again");
        cx.simulate_keystrokes("enter");
        assert!(!changed(&view, cx));
    }

    #[gpui::test]
    fn shift_backspace_edits_the_field_and_never_removes_the_track(cx: &mut TestAppContext) {
        let (view, _, cx) = one(cx, Some("Denim Heart"), None);
        cx.simulate_keystrokes("f2 end");
        cx.simulate_input("S");
        cx.simulate_keystrokes("shift-backspace shift-backspace enter");
        assert_eq!(row(&view, cx, 0), ("Denim Hear".to_owned(), None));
    }

    #[gpui::test]
    fn a_tag_with_a_line_break_or_over_80_characters_is_left_alone_too(cx: &mut TestAppContext) {
        let long = "a".repeat(81);
        let (view, _, cx) = one(cx, Some("Side A\r\nSide B"), Some(&long));
        cx.simulate_keystrokes("f2 enter");
        assert!(!shown(cx, "track-details-dialog"));
        assert!(!changed(&view, cx));
    }

    #[gpui::test]
    fn typing_the_tags_own_text_or_clearing_a_field_stores_nothing(cx: &mut TestAppContext) {
        let (view, _, cx) = one(cx, Some("Denim Heart"), Some("Polaroid Sun"));
        cx.simulate_keystrokes("f2 ctrl-a backspace");
        cx.simulate_input(" Denim Heart ");
        cx.simulate_keystrokes("tab ctrl-a backspace enter");
        assert_eq!(typed(&view, cx, 0), (false, false));
        assert!(!changed(&view, cx));

        // Over typed text, either goes back to the tag.
        for back in ["Denim Heart", ""] {
            cx.simulate_keystrokes("f2 ctrl-a backspace");
            cx.simulate_input("Denim Heart (live)");
            cx.simulate_keystrokes("enter");
            assert_eq!(typed(&view, cx, 0), (true, false));
            cx.simulate_keystrokes("f2 ctrl-a backspace");
            cx.simulate_input(back);
            cx.simulate_keystrokes("enter");
            assert_eq!(typed(&view, cx, 0), (false, false));
            assert_eq!(row(&view, cx, 0).0, "Denim Heart");
            assert!(changed(&view, cx));
        }
    }

    #[gpui::test]
    fn typed_text_the_file_has_since_been_tagged_with_is_no_change(cx: &mut TestAppContext) {
        let (view, reads, cx) = one(cx, None, None);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Denim Heart");
        cx.simulate_keystrokes("enter");
        reads.borrow_mut()[0].1 = tagged(Some("Denim Heart"), None);
        view.update(cx, |this, cx| {
            this.project.mark_saved();
            let track = &this.project.tracks()[0];
            this.read(track.id(), track.path().to_owned(), cx);
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("f2 enter");
        assert!(!changed(&view, cx));
    }

    #[gpui::test]
    fn an_empty_field_shows_what_it_falls_back_to(cx: &mut TestAppContext) {
        let (view, _, cx) = one(cx, None, Some("Polaroid Sun"));
        view.update(cx, |this, _| {
            let artist = burnarr_project::Artist::parse("Various").unwrap();
            this.project.set_album_artist(artist);
        });
        cx.simulate_keystrokes("f2");
        assert!(shown(
            cx,
            "track-details-title-placeholder: 03 denim heart.wav"
        ));
        cx.simulate_keystrokes("tab ctrl-a backspace");
        assert!(
            shown(cx, "track-details-artist-placeholder: Polaroid Sun"),
            "the tag comes before the Album artist"
        );
    }

    #[gpui::test]
    fn the_album_artist_stands_in_for_an_artist_of_the_tracks_own(cx: &mut TestAppContext) {
        let (view, _, cx) = one(cx, None, None);
        cx.simulate_keystrokes("f2");
        for artist in ["Various", ""] {
            assert!(!shown(
                cx,
                format!("track-details-artist-placeholder: {artist}")
            ));
        }
        cx.simulate_keystrokes("escape");
        view.update(cx, |this, _| {
            let artist = burnarr_project::Artist::parse("Various").unwrap();
            this.project.set_album_artist(artist);
        });
        cx.simulate_keystrokes("f2");
        assert!(shown(cx, "track-details-artist-placeholder: Various"));
        cx.simulate_keystrokes("enter");
        assert_eq!(typed(&view, cx, 0), (false, false));
    }

    #[gpui::test]
    fn it_shows_what_cd_text_will_carry_when_that_differs(cx: &mut TestAppContext) {
        let (_view, _, cx) = one(cx, Some("Don’t ★ Stop"), Some("東京"));
        cx.simulate_keystrokes("f2");
        let title = "track-details-title-hint: CD-Text will read “Don't ? Stop”";
        assert!(shown(cx, title));
        assert!(shown(
            cx,
            "track-details-artist-hint: CD-Text can't hold this artist, so it will be blank"
        ));

        // Typed text needs no adapting.
        cx.simulate_input("Don't Stop");
        assert!(!shown(cx, title));
        cx.simulate_keystrokes("ctrl-a backspace");
        assert!(shown(cx, title), "back to the tag");
    }

    #[gpui::test]
    fn a_title_from_the_files_name_goes_on_the_disc_without_its_extension(cx: &mut TestAppContext) {
        let (_view, _, cx) = one(cx, None, Some("Polaroid Sun"));
        cx.simulate_keystrokes("f2");
        let hint = "track-details-title-hint: CD-Text will read “03 denim heart”";
        assert!(shown(cx, hint));
        cx.simulate_input("Denim Heart");
        assert!(!shown(cx, hint));
        assert!(
            !shown(
                cx,
                "track-details-artist-hint: CD-Text will read “Polaroid Sun”"
            ),
            "it's carried as it reads"
        );
    }

    const FROM_THE_FILES_NAME: &str = "track-details-title-hint: CD-Text will read “1”";

    #[gpui::test]
    fn the_hint_shows_only_while_the_fields_give_the_project_cd_text(cx: &mut TestAppContext) {
        let (_view, _, cx) = three(cx);
        cx.simulate_keystrokes("f2");
        assert!(!shown(cx, FROM_THE_FILES_NAME), "only file names");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("Mia");
        assert!(shown(cx, FROM_THE_FILES_NAME), "a typed artist");
        cx.simulate_keystrokes("ctrl-a backspace");
        assert!(!shown(cx, FROM_THE_FILES_NAME), "cleared again");

        // Applied, then cleared in the dialog: the stored artist no longer
        // counts.
        cx.simulate_input("Mia");
        cx.simulate_keystrokes("enter f2");
        assert!(shown(cx, FROM_THE_FILES_NAME));
        cx.simulate_keystrokes("tab ctrl-a backspace");
        assert!(!shown(cx, FROM_THE_FILES_NAME));
    }

    #[gpui::test]
    fn the_hint_shows_when_the_rest_of_the_project_has_cd_text(cx: &mut TestAppContext) {
        let (view, _, cx) = three(cx);
        view.update(cx, |this, _| {
            let title = burnarr_project::AlbumTitle::parse("Road Trip").unwrap();
            this.project.set_album_title(title);
        });
        cx.simulate_keystrokes("f2");
        assert!(shown(cx, FROM_THE_FILES_NAME), "an Album title");
    }

    #[gpui::test]
    fn the_hint_follows_another_tracks_tags_once_read(cx: &mut TestAppContext) {
        let missing = ReadState::Error(ReadError::Missing);
        let (_view, reads, cx) = open(
            cx,
            &[
                ("1.wav", Some(tagged(None, None))),
                ("2.wav", Some(missing)),
            ],
        );
        cx.simulate_keystrokes("f2");
        assert!(!shown(cx, FROM_THE_FILES_NAME));
        reads.borrow_mut()[1].1 = tagged(Some("Closer"), None);
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(shown(cx, FROM_THE_FILES_NAME));
    }

    #[gpui::test]
    fn a_file_read_again_while_the_dialog_is_open_updates_what_it_falls_back_to(
        cx: &mut TestAppContext,
    ) {
        let missing = ReadState::Error(ReadError::Missing);
        let (view, reads, cx) = open(cx, &[("gone.wav", Some(missing))]);
        cx.simulate_keystrokes("f2");
        assert!(shown(cx, "track-details-title-placeholder: gone.wav"));
        reads.borrow_mut()[0].1 = tagged(Some("Denim Heart"), None);
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        assert!(shown(cx, "track-details-title-placeholder: Denim Heart"));
        cx.simulate_input("Denim Heart");
        cx.simulate_keystrokes("enter");
        assert_eq!(typed(&view, cx, 0), (false, false));
    }

    #[gpui::test]
    fn edits_survive_reading_the_file_again(cx: &mut TestAppContext) {
        let missing = ReadState::Error(ReadError::Missing);
        let (view, reads, cx) = open(cx, &[("gone.wav", Some(missing))]);
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Mine");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("Me");
        cx.simulate_keystrokes("enter");
        reads.borrow_mut()[0].1 = tagged(Some("Theirs"), Some("Them"));
        cx.deactivate_window();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        view.read_with(cx, |this, _| {
            assert_eq!(this.project().tracks()[0].tag_title(), Some("Theirs"));
        });
        assert_eq!(
            row(&view, cx, 0),
            ("Mine".to_owned(), Some("Me".to_owned()))
        );
    }
}
