//! The project's `.burn` file: New, Open, Save and Save as, the title bar's
//! name and unsaved marker, and opening a file named on the command line.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use burnarr_project::{
    OpenError, Project, Selection, project_name, suggested_file_name, with_extension,
};
use burnarr_ui::{Icon, TitleBarButton};
use gpui::{
    App, ClickEvent, Context, PromptButton, PromptLevel, Task, Window, actions, prelude::*,
};

use super::{MainWindow, secondary};

actions!(
    burnarr,
    [NewProject, OpenProject, SaveProject, SaveProjectAs]
);

/// The save prompt's answers, in the order they're passed to it.
const SAVE: usize = 0;
const DONT_SAVE: usize = 1;

/// The project shortcuts. They work wherever focus is in the window.
pub fn bind_keys(cx: &mut App) {
    let bindings = [
        secondary("secondary-n", NewProject, None, cx),
        secondary("secondary-shift-o", OpenProject, None, cx),
        secondary("secondary-s", SaveProject, None, cx),
        secondary("secondary-shift-s", SaveProjectAs, None, cx),
    ];
    cx.bind_keys(bindings);
}

/// Opens the Open dialog, filtered to `.burn`; `None` if cancelled.
pub type PickOpen = Rc<dyn Fn(&mut Window, &mut App) -> Task<Option<PathBuf>>>;
/// Opens the Save as dialog with a suggested file name; `None` if cancelled.
pub type PickSave = Rc<dyn Fn(String, &mut Window, &mut App) -> Task<Option<PathBuf>>>;

/// The project file dialogs: swapped for fakes in tests.
#[derive(Clone)]
pub struct ProjectIo {
    pub pick_open: PickOpen,
    pub pick_save: PickSave,
}

impl MainWindow {
    /// Uses `io` for the Open and Save as dialogs instead of the system's.
    #[cfg(test)]
    pub fn with_project_io(mut self, io: ProjectIo) -> Self {
        self.project_io = io;
        self
    }

    /// The project's name: its file's name without `.burn`, or before its
    /// first save its Album title, else "Untitled".
    pub(super) fn name(&self) -> String {
        project_name(self.file.as_deref(), self.project.album_title())
    }

    /// What the title bar shows after "—": the file's name, or before the
    /// first save the Album title, else "Untitled".
    pub(super) fn document_name(&self) -> String {
        match self.file.as_deref().and_then(Path::file_name) {
            Some(file) => file.to_string_lossy().into_owned(),
            None => self.name(),
        }
    }

    /// The title bar's Save button, after the file's name: Save, as Ctrl+S
    /// does it. Always on, and inert while a modal is open.
    pub(super) fn save_button(&self, window: &Window, cx: &mut Context<Self>) -> TitleBarButton {
        TitleBarButton::new("save-project", Icon::Save, "Save project")
            .inert(self.modal_open(window))
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.save(window, cx).detach();
            }))
    }

    /// Registers New, Open, Save and Save as on the window's root.
    pub(super) fn project_actions(
        &self,
        root: gpui::Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &NewProject, window, cx| this.new_project(window, cx)))
            .on_action(
                cx.listener(|this, _: &OpenProject, window, cx| this.pick_and_open(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &SaveProject, window, cx| this.save(window, cx).detach()),
            )
            .on_action(
                cx.listener(|this, _: &SaveProjectAs, window, cx| {
                    this.save_as(window, cx).detach()
                }),
            )
    }

    /// With unsaved changes, asks "Save changes to <name>?" and saves if
    /// told to. Resolves to whether to go on: false after Cancel, or when
    /// Save didn't save (Save as was cancelled, or the write failed).
    fn save_changes_first(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        if !self.project.is_changed() {
            return Task::ready(true);
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Save changes to {}?", self.name()),
            None,
            &[
                PromptButton::ok("Save"),
                PromptButton::new("Don't save"),
                PromptButton::cancel("Cancel"),
            ],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Ok(SAVE) => {
                let Ok(saved) = this.update_in(cx, |this, window, cx| this.save(window, cx)) else {
                    return false;
                };
                saved.await
            }
            Ok(DONT_SAVE) => true,
            _ => false,
        })
    }

    /// Runs `then` once any unsaved changes are saved or let go, unless
    /// the user cancels. A prompt already showing means a question is
    /// already being asked, so nothing happens.
    fn after_saving_changes(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if window.has_active_prompt() {
            return;
        }
        let go_on = self.save_changes_first(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if go_on.await {
                this.update_in(cx, |this, window, cx| then(this, window, cx))
                    .ok();
            }
        })
        .detach();
    }

    /// New: an empty, untitled project, once changes are dealt with.
    fn new_project(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_saving_changes(window, cx, |this, _, cx| {
            this.replace_project(Project::new(), None, cx)
        });
    }

    /// Open: once changes are dealt with, picks a `.burn` file and opens
    /// it. Cancelling the picker leaves the project as it was.
    fn pick_and_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.after_saving_changes(window, cx, |this, window, cx| {
            let picked = (this.project_io.pick_open)(window, cx);
            cx.spawn_in(window, async move |this, cx| {
                if let Some(file) = picked.await {
                    this.update_in(cx, |this, window, cx| this.open_file(file, window, cx))
                        .ok();
                }
            })
            .detach();
        });
    }

    /// The window is being closed (the drawn close button, Alt+F4, the
    /// taskbar): with unsaved changes, asks first and closes only if not
    /// cancelled. A burn is dealt with before that (see `leave_burn`), and
    /// nothing happens while a cancelled burn is stopping. Returns whether
    /// to close now.
    pub(super) fn should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if window.has_active_prompt() || self.is_stopping(cx) || !self.leave_burn(window, cx) {
            return false;
        }
        // A preview stops with the window, without asking.
        if !self.project.is_changed() {
            self.stop_preview(cx);
            return true;
        }
        self.after_saving_changes(window, cx, |this, window, cx| {
            this.stop_preview(cx);
            window.remove_window()
        });
        false
    }

    /// Closes the window the way the close button does, asking about
    /// unsaved changes first. For File › Exit.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.should_close(window, cx) {
            window.remove_window();
        }
    }

    /// Opens the project in `file` in place of the current one, and reads
    /// every track's file again. A file that can't be opened leaves the
    /// current project as it was and says why.
    pub fn open_file(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let file = std::path::absolute(&file).unwrap_or(file);
        let opened = std::fs::read_to_string(&file)
            .map_err(|error| OpenFailure::Read(error.kind()))
            .and_then(|text| Project::from_burn(&text, &file).map_err(OpenFailure::Project));
        match opened {
            Ok(project) => self.replace_project(project, Some(file), cx),
            Err(failure) => {
                let body = format!("{}\n{}", open_failure(&failure), file.display());
                // Nothing to wait for: the prompt has one answer.
                drop(window.prompt(
                    PromptLevel::Critical,
                    &format!("Couldn't open {}", file_label(&file)),
                    Some(&body),
                    &[BACK_TO_PROJECT],
                    cx,
                ));
            }
        }
    }

    /// Makes `project` the window's project, saved in `file` if any, and
    /// starts reading each track's file.
    fn replace_project(&mut self, project: Project, file: Option<PathBuf>, cx: &mut Context<Self>) {
        self.stop_preview(cx);
        self.generation += 1;
        self.project = project;
        self.file = file;
        self.selection = Selection::new();
        self.keyboard_focus = false;
        self.scroll.scroll_to_item(0);
        let tracks: Vec<_> = self
            .project
            .tracks()
            .iter()
            .map(|track| (track.id(), track.path().to_owned()))
            .collect();
        for (id, path) in tracks {
            self.read(id, path, cx);
        }
        cx.notify();
    }

    /// Save: writes the project to its file, or acts as Save as when it has
    /// none yet. Resolves to whether it saved.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        match self.file.clone() {
            Some(file) => Task::ready(self.write_to(file, window, cx)),
            None => self.save_as(window, cx),
        }
    }

    /// Save as: picks where to save, always ending the name in `.burn`.
    /// Resolves to whether it saved.
    fn save_as(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let suggested = suggested_file_name(self.file.as_deref(), self.project.album_title());
        let picked = (self.project_io.pick_save)(suggested, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(file) = picked.await else {
                return false;
            };
            this.update_in(cx, |this, window, cx| {
                this.write_to(with_extension(&file), window, cx)
            })
            .unwrap_or(false)
        })
    }

    /// Writes the project to `file`, with track paths relative to it, and
    /// makes it the project's file. Returns whether it was written.
    fn write_to(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let file = std::path::absolute(&file).unwrap_or(file);
        match std::fs::write(&file, self.project.to_burn(&file)) {
            Ok(()) => {
                self.project.mark_saved();
                self.file = Some(file);
                cx.notify();
                true
            }
            Err(error) => {
                let body = format!("{}\n{}", save_failure(error.kind()), file.display());
                drop(window.prompt(
                    PromptLevel::Critical,
                    &format!("Couldn't save {}", file_label(&file)),
                    Some(&body),
                    &[BACK_TO_PROJECT],
                    cx,
                ));
                false
            }
        }
    }
}

/// The one answer to a failed open or save.
const BACK_TO_PROJECT: &str = "Back to project";

/// Why a project file couldn't be opened.
#[derive(Debug)]
enum OpenFailure {
    /// The file couldn't be read at all.
    Read(std::io::ErrorKind),
    /// It was read, but isn't a project this Burnarr can open.
    Project(OpenError),
}

/// A failed open's body: what happened, then what to do.
fn open_failure(failure: &OpenFailure) -> String {
    use std::io::ErrorKind;
    match failure {
        OpenFailure::Read(ErrorKind::NotFound) => {
            "The file isn't there any more. Check where it was saved, then open it again.".into()
        }
        OpenFailure::Read(ErrorKind::PermissionDenied) => {
            "Burnarr isn't allowed to read this file. Check its permissions, then open it again."
                .into()
        }
        OpenFailure::Read(_) => {
            "The file couldn't be read. Open it again, or open a copy of it.".into()
        }
        OpenFailure::Project(error @ OpenError::Newer) => {
            format!("{error}. Update Burnarr to open it.")
        }
        OpenFailure::Project(error @ OpenError::NotAProject) => {
            format!("{error}. Open a .burn file saved by Burnarr.")
        }
    }
}

/// A failed save's body: what happened, then what to do.
fn save_failure(kind: std::io::ErrorKind) -> &'static str {
    use std::io::ErrorKind;
    match kind {
        ErrorKind::NotFound => "That folder isn't there any more. Save the project somewhere else.",
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            "Burnarr isn't allowed to save there. Save the project somewhere else."
        }
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            "The drive is full. Free some space, or save the project somewhere else."
        }
        _ => "The file couldn't be written. Save again, or save the project somewhere else.",
    }
}

fn file_label(file: &Path) -> String {
    file.file_name().map_or_else(
        || file.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use burnarr_project::{AlbumTitle, GapMode, Length, Problem, ReadState, TrackInfo};
    use gpui::{Modifiers, TestAppContext, VisualTestContext};

    use super::super::{PickTracks, ReadTrack, TrackIo};
    use super::*;

    /// A folder of its own under the temp folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("burnarr-{name}-{}", std::process::id()));
            std::fs::remove_dir_all(&dir).ok();
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    /// Answers each dialog in turn from a script, recording the suggested
    /// Save as names.
    #[derive(Clone, Default)]
    struct Dialogs {
        tracks: Rc<RefCell<Vec<Vec<PathBuf>>>>,
        open: Rc<RefCell<Vec<Option<PathBuf>>>>,
        save: Rc<RefCell<Vec<Option<PathBuf>>>>,
        suggested: Rc<RefCell<Vec<String>>>,
        /// How many times the Open dialog was shown.
        opens: Rc<Cell<usize>>,
    }

    impl Dialogs {
        fn track_io(&self, read_track: ReadTrack) -> TrackIo {
            let tracks = self.tracks.clone();
            let pick_tracks: PickTracks =
                Rc::new(move |_, _| Task::ready(Some(tracks.borrow_mut().remove(0))));
            TrackIo {
                pick_tracks,
                pick_folder: Rc::new(|_, _| Task::ready(None)),
                read_track,
            }
        }

        fn project_io(&self) -> ProjectIo {
            let (open, save, suggested, opens) = (
                self.open.clone(),
                self.save.clone(),
                self.suggested.clone(),
                self.opens.clone(),
            );
            ProjectIo {
                pick_open: Rc::new(move |_, _| {
                    opens.set(opens.get() + 1);
                    Task::ready(open.borrow_mut().remove(0))
                }),
                pick_save: Rc::new(move |name, _, _| {
                    suggested.borrow_mut().push(name);
                    Task::ready(save.borrow_mut().remove(0))
                }),
            }
        }
    }

    /// Reads every file as 200 s of stereo, except files that don't exist.
    fn read_existing() -> ReadTrack {
        Rc::new(|path: PathBuf, _| {
            Task::ready(if path.exists() {
                ReadState::Ready(TrackInfo {
                    title: None,
                    artist: None,
                    length: Length::new(200 * 44_100, 44_100),
                    channels: 2,
                })
            } else {
                ReadState::Error(burnarr_project::ReadError::Missing)
            })
        })
    }

    fn open_window<'a>(
        cx: &'a mut TestAppContext,
        dialogs: &Dialogs,
    ) -> (gpui::Entity<MainWindow>, &'a mut VisualTestContext) {
        cx.update(|cx| {
            super::super::bind_keys(cx);
            burnarr_ui::bind_modal_keys(cx);
            burnarr_ui::bind_text_input_keys(cx);
            burnarr_ui::install_prompts(cx);
        });
        let (track_io, project_io) = (dialogs.track_io(read_existing()), dialogs.project_io());
        let (view, cx) = cx.add_window_view(|window, cx| {
            MainWindow::new(track_io, window, cx).with_project_io(project_io)
        });
        cx.update(|window, cx| {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (view, cx)
    }

    fn title(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> String {
        let name = view.read_with(cx, |this, _| this.document_name());
        if cx.debug_bounds("document-unsaved").is_some() {
            format!("{name} •")
        } else {
            name
        }
    }

    /// `debug_bounds` takes only static names.
    fn selector(name: String) -> &'static str {
        Box::leak(name.into_boxed_str())
    }

    fn prompt_is_open(cx: &mut VisualTestContext) -> bool {
        cx.update(|window, _| window.has_active_prompt())
    }

    /// Whether the drawn prompt asks exactly `question`.
    fn asks(cx: &mut VisualTestContext, question: &str) -> bool {
        cx.debug_bounds(selector(format!("prompt: {question}")))
            .is_some()
    }

    /// Clicks the prompt's `label` button.
    fn answer(cx: &mut VisualTestContext, label: &str) {
        let button = cx
            .debug_bounds(selector(format!("prompt-{label}")))
            .unwrap_or_else(|| panic!("no {label} button"));
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn touch(path: &Path) -> PathBuf {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"").unwrap();
        path.to_owned()
    }

    #[gpui::test]
    fn saving_an_untitled_project_asks_where_and_adds_the_burn_extension(cx: &mut TestAppContext) {
        let dir = TempDir::new("save-untitled");
        let song = touch(&dir.0.join("Summer").join("01 a.flac"));
        let dialogs = Dialogs::default();
        dialogs.tracks.borrow_mut().push(vec![song]);
        dialogs
            .save
            .borrow_mut()
            .push(Some(dir.0.join("Summer mix")));
        let (view, cx) = open_window(cx, &dialogs);
        assert_eq!(title(&view, cx), "Untitled");

        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        assert_eq!(title(&view, cx), "Untitled •");
        cx.simulate_keystrokes("ctrl-s");
        cx.run_until_parked();

        assert_eq!(*dialogs.suggested.borrow(), ["Untitled.burn"]);
        let saved = std::fs::read_to_string(dir.0.join("Summer mix.burn")).unwrap();
        assert!(saved.contains(r#""path": "Summer/01 a.flac""#), "{saved}");
        assert_eq!(title(&view, cx), "Summer mix.burn");
        view.read_with(cx, |this, _| assert_eq!(this.name(), "Summer mix"));
    }

    fn click_save(cx: &mut VisualTestContext) {
        let button = cx.debug_bounds("save-project").expect("save button");
        cx.simulate_click(button.center(), Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn the_save_button_asks_where_once_then_saves_to_the_same_file(cx: &mut TestAppContext) {
        let dir = TempDir::new("save-button");
        let dialogs = Dialogs::default();
        let picked = Some(dir.0.join("Summer mix"));
        dialogs.save.borrow_mut().push(picked);
        let (view, cx) = open_window(cx, &dialogs);
        set_album_title(&view, cx, "Road Trip");

        click_save(cx);
        assert_eq!(*dialogs.suggested.borrow(), ["Road Trip.burn"]);
        assert_eq!(title(&view, cx), "Summer mix.burn");

        set_album_title(&view, cx, "B-sides");
        assert_eq!(title(&view, cx), "Summer mix.burn •");
        click_save(cx);
        assert_eq!(title(&view, cx), "Summer mix.burn");
        assert_eq!(dialogs.suggested.borrow().len(), 1, "Save didn't ask again");
        let saved = std::fs::read_to_string(dir.0.join("Summer mix.burn")).unwrap();
        assert!(saved.contains("B-sides"), "{saved}");
    }

    #[gpui::test]
    fn the_save_button_works_with_nothing_to_save(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        dialogs.save.borrow_mut().push(None);
        let (_, cx) = open_window(cx, &dialogs);
        click_save(cx);
        assert_eq!(*dialogs.suggested.borrow(), ["Untitled.burn"]);
    }

    #[gpui::test]
    fn the_save_button_is_inert_while_a_prompt_is_open(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        let (_, cx) = unsaved(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-n");
        assert!(prompt_is_open(cx));
        click_save(cx);
        assert!(dialogs.suggested.borrow().is_empty());
        assert!(prompt_is_open(cx));
    }

    #[gpui::test]
    fn a_long_name_is_shortened_before_the_marker_and_save_button(cx: &mut TestAppContext) {
        let (view, cx) = open_window(cx, &Dialogs::default());
        // The smallest the window goes (`MIN_SIZE` in `main.rs`).
        cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(640.)));
        view.update(cx, |this, cx| {
            this.file = Some(PathBuf::from(format!("D:/{}.burn", "long ".repeat(40))));
            cx.notify();
        });
        set_album_title(&view, cx, "Road Trip");

        let mut bounds = |selector| cx.debug_bounds(selector).expect(selector);
        let name = bounds("document-name");
        let marker = bounds("document-unsaved");
        let button = bounds("save-project");
        let menu = bounds("menu-File");
        assert!(name.size.width > gpui::px(100.), "{name:?}");
        assert!(name.right() <= marker.left());
        assert!(marker.right() <= button.left());
        assert_eq!(button.size.width, gpui::px(44.));
        assert!(button.right() <= menu.left());
    }

    /// Sets the Album title as Project properties' Apply does.
    fn set_album_title(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext, text: &str) {
        view.update(cx, |this, cx| {
            this.project
                .set_album_title(AlbumTitle::parse(text).unwrap());
            cx.notify();
        });
    }

    #[gpui::test]
    fn a_project_never_saved_is_named_by_its_album_title(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        dialogs.save.borrow_mut().push(None);
        let (view, cx) = open_window(cx, &dialogs);

        set_album_title(&view, cx, "Road Trip: '26?");

        assert_eq!(title(&view, cx), "Road Trip: '26? •");
        cx.simulate_keystrokes("ctrl-n");
        assert!(asks(cx, "Save changes to Road Trip: '26??"));
        answer(cx, "Save");
        assert_eq!(*dialogs.suggested.borrow(), ["Road Trip '26.burn"]);
    }

    #[gpui::test]
    fn a_saved_project_keeps_its_files_name_when_the_album_title_changes(cx: &mut TestAppContext) {
        let dir = TempDir::new("album-title-saved");
        let dialogs = Dialogs::default();
        let save = [Some(dir.0.join("Summer mix")), None];
        dialogs.save.borrow_mut().extend(save);
        let (view, cx) = open_window(cx, &dialogs);
        set_album_title(&view, cx, "Road Trip '26");
        cx.simulate_keystrokes("ctrl-s");
        cx.run_until_parked();
        assert_eq!(title(&view, cx), "Summer mix.burn");

        set_album_title(&view, cx, "B-sides");

        assert_eq!(title(&view, cx), "Summer mix.burn •");
        cx.simulate_keystrokes("ctrl-n");
        assert!(asks(cx, "Save changes to Summer mix?"));
        answer(cx, "Cancel");
        cx.simulate_keystrokes("ctrl-shift-s");
        cx.run_until_parked();
        assert_eq!(
            *dialogs.suggested.borrow(),
            ["Road Trip '26.burn", "Summer mix.burn"]
        );
        assert!(!dir.0.join("B-sides.burn").exists());
    }

    #[gpui::test]
    fn changes_show_the_marker_and_save_writes_to_the_same_file_without_asking(
        cx: &mut TestAppContext,
    ) {
        let dir = TempDir::new("save-again");
        let dialogs = Dialogs::default();
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![touch(&dir.0.join("a.wav"))]);
        dialogs.save.borrow_mut().push(Some(dir.0.join("mix.burn")));
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-shift-s");
        cx.run_until_parked();
        assert_eq!(title(&view, cx), "mix.burn");

        super::super::test_support::choose_two_second_gaps(cx);
        assert_eq!(title(&view, cx), "mix.burn •");

        cx.simulate_keystrokes("ctrl-s");
        cx.run_until_parked();
        assert_eq!(dialogs.suggested.borrow().len(), 1, "Save didn't ask again");
        assert_eq!(title(&view, cx), "mix.burn");
        let saved = std::fs::read_to_string(dir.0.join("mix.burn")).unwrap();
        assert!(saved.contains(r#""gapMode": "twoSeconds""#), "{saved}");

        cx.simulate_keystrokes("delete");
        assert_eq!(title(&view, cx), "mix.burn •", "removing is a change");
    }

    #[gpui::test]
    fn cancelling_save_as_changes_nothing(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![PathBuf::from("D:/a.wav")]);
        dialogs.save.borrow_mut().push(None);
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o ctrl-s");
        cx.run_until_parked();
        assert_eq!(title(&view, cx), "Untitled •");
    }

    #[gpui::test]
    fn opening_a_project_reads_its_tracks_again_and_missing_files_are_error_rows(
        cx: &mut TestAppContext,
    ) {
        let dir = TempDir::new("open");
        touch(&dir.0.join("Summer").join("01 a.flac"));
        let file = dir.0.join("Summer mix.burn");
        std::fs::write(
            &file,
            r#"{ "format": "burnarr-project", "version": 1, "gapMode": "twoSeconds",
                 "tracks": [ { "path": "Summer/01 a.flac" }, { "path": "Summer/02 gone.flac" } ] }"#,
        )
        .unwrap();
        let dialogs = Dialogs::default();
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![PathBuf::from("D:/old.wav")]);
        dialogs.open.borrow_mut().push(Some(file));
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o");

        cx.simulate_keystrokes("ctrl-shift-o");
        answer(cx, "Don't save");

        view.read_with(cx, |this, _| {
            let project = this.project();
            let problems: Vec<_> = project.tracks().iter().map(|t| t.problem()).collect();
            assert_eq!(problems, [None, Some(Problem::Missing)]);
            assert_eq!(project.tracks()[0].length_text(), "03:20");
            assert_eq!(
                project.tracks()[1].path(),
                dir.0.join("Summer").join("02 gone.flac")
            );
            assert_eq!(project.gap_mode(), GapMode::TwoSeconds);
            assert!(this.selection().is_empty());
        });
        assert_eq!(title(&view, cx), "Summer mix.burn");
        assert!(cx.debug_bounds("track-problem-1").is_some());
    }

    #[gpui::test]
    fn edits_in_track_details_survive_saving_and_opening(cx: &mut TestAppContext) {
        let dir = TempDir::new("track-details");
        let song = touch(&dir.0.join("01 a.flac"));
        let file = dir.0.join("Summer mix.burn");
        let dialogs = Dialogs::default();
        dialogs.tracks.borrow_mut().push(vec![song]);
        dialogs.save.borrow_mut().push(Some(file.clone()));
        dialogs.open.borrow_mut().push(Some(file));
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        cx.simulate_keystrokes("f2");
        cx.simulate_input("Denim Heart");
        cx.simulate_keystrokes("tab");
        cx.simulate_input("Polaroid Sun");
        cx.simulate_keystrokes("enter ctrl-s");
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-n");
        cx.run_until_parked();
        assert_eq!(track_count(&view, cx), 0);

        cx.simulate_keystrokes("ctrl-shift-o");
        cx.run_until_parked();

        view.read_with(cx, |this, _| {
            let track = &this.project().tracks()[0];
            assert!(track.length().is_some(), "read again");
            assert_eq!(track.title(), "Denim Heart");
            assert_eq!(track.own_artist(), Some("Polaroid Sun"));
            assert!(!this.project().is_changed());
        });
    }

    #[gpui::test]
    fn a_project_from_a_newer_burnarr_is_refused_and_the_current_one_kept(cx: &mut TestAppContext) {
        let dir = TempDir::new("open-newer");
        let file = dir.0.join("future.burn");
        std::fs::write(&file, r#"{ "format": "burnarr-project", "version": 2 }"#).unwrap();
        let dialogs = Dialogs::default();
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![PathBuf::from("D:/a.wav")]);
        dialogs.open.borrow_mut().push(Some(file));
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o");
        cx.simulate_keystrokes("ctrl-shift-o");
        answer(cx, "Don't save");

        assert!(asks(cx, "Couldn't open future.burn"));
        view.read_with(cx, |this, _| assert_eq!(this.project().tracks().len(), 1));
        assert_eq!(title(&view, cx), "Untitled •");
        answer(cx, "Back to project");
        assert!(!prompt_is_open(cx));
    }

    #[gpui::test]
    fn a_failed_save_says_so_and_goes_back_to_the_project(cx: &mut TestAppContext) {
        let dir = TempDir::new("save-fails");
        let dialogs = Dialogs::default();
        dialogs
            .save
            .borrow_mut()
            .push(Some(dir.0.join("gone").join("mix.burn")));
        let (view, cx) = unsaved(cx, &dialogs);

        cx.simulate_keystrokes("ctrl-s");
        cx.run_until_parked();

        assert!(asks(cx, "Couldn't save mix.burn"));
        answer(cx, "Back to project");
        assert!(!prompt_is_open(cx));
        assert_eq!(title(&view, cx), "Untitled •");
    }

    #[test]
    fn open_failures_say_what_happened_and_what_to_do() {
        use std::io::ErrorKind;
        assert_eq!(
            open_failure(&OpenFailure::Read(ErrorKind::NotFound)),
            "The file isn't there any more. Check where it was saved, then open it again."
        );
        assert_eq!(
            open_failure(&OpenFailure::Read(ErrorKind::PermissionDenied)),
            "Burnarr isn't allowed to read this file. Check its permissions, then open it again."
        );
        assert_eq!(
            open_failure(&OpenFailure::Read(ErrorKind::Other)),
            "The file couldn't be read. Open it again, or open a copy of it."
        );
        assert_eq!(
            open_failure(&OpenFailure::Project(burnarr_project::OpenError::Newer)),
            "This project was saved by a newer Burnarr. Update Burnarr to open it."
        );
        assert_eq!(
            open_failure(&OpenFailure::Project(
                burnarr_project::OpenError::NotAProject
            )),
            "This file isn't a Burnarr project. Open a .burn file saved by Burnarr."
        );
    }

    #[test]
    fn save_failures_say_what_happened_and_what_to_do() {
        use std::io::ErrorKind;
        assert_eq!(
            save_failure(ErrorKind::NotFound),
            "That folder isn't there any more. Save the project somewhere else."
        );
        assert_eq!(
            save_failure(ErrorKind::PermissionDenied),
            "Burnarr isn't allowed to save there. Save the project somewhere else."
        );
        assert_eq!(
            save_failure(ErrorKind::StorageFull),
            "The drive is full. Free some space, or save the project somewhere else."
        );
        assert_eq!(
            save_failure(ErrorKind::Other),
            "The file couldn't be written. Save again, or save the project somewhere else."
        );
    }

    #[gpui::test]
    fn open_file_opens_a_project_named_on_the_command_line(cx: &mut TestAppContext) {
        let dir = TempDir::new("open-arg");
        let file = dir.0.join("mix.burn");
        std::fs::write(
            &file,
            r#"{ "format": "burnarr-project", "version": 1, "gapMode": "gapless", "tracks": [] }"#,
        )
        .unwrap();
        let (view, cx) = open_window(cx, &Dialogs::default());

        view.update_in(cx, |this, window, cx| this.open_file(file, window, cx));

        assert_eq!(title(&view, cx), "mix.burn");
        assert!(!prompt_is_open(cx));
    }

    #[gpui::test]
    fn new_starts_an_empty_untitled_project(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![PathBuf::from("D:/a.wav")]);
        let (view, cx) = open_window(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-o");
        cx.run_until_parked();
        cx.simulate_keystrokes("ctrl-n");
        answer(cx, "Don't save");
        view.read_with(cx, |this, _| assert!(this.project().tracks().is_empty()));
        assert_eq!(title(&view, cx), "Untitled");
    }

    /// A window holding one unsaved track, "D:/a.wav".
    fn unsaved<'a>(
        cx: &'a mut TestAppContext,
        dialogs: &Dialogs,
    ) -> (gpui::Entity<MainWindow>, &'a mut VisualTestContext) {
        dialogs
            .tracks
            .borrow_mut()
            .push(vec![PathBuf::from("D:/a.wav")]);
        let (view, cx) = open_window(cx, dialogs);
        cx.simulate_keystrokes("ctrl-o");
        assert_eq!(title(&view, cx), "Untitled •");
        (view, cx)
    }

    fn track_count(view: &gpui::Entity<MainWindow>, cx: &mut VisualTestContext) -> usize {
        view.read_with(cx, |this, _| this.project().tracks().len())
    }

    #[gpui::test]
    fn new_asks_to_save_changes_first_and_cancel_keeps_the_project(cx: &mut TestAppContext) {
        let (view, cx) = unsaved(cx, &Dialogs::default());

        cx.simulate_keystrokes("ctrl-n");
        assert!(asks(cx, "Save changes to Untitled?"));
        assert_eq!(track_count(&view, cx), 1, "nothing happens until answered");

        answer(cx, "Cancel");
        assert!(!prompt_is_open(cx));
        assert_eq!(track_count(&view, cx), 1);
        assert_eq!(title(&view, cx), "Untitled •");
    }

    #[gpui::test]
    fn escape_cancels_the_save_prompt(cx: &mut TestAppContext) {
        let (view, cx) = unsaved(cx, &Dialogs::default());
        cx.simulate_keystrokes("ctrl-n escape");
        assert!(!prompt_is_open(cx));
        assert_eq!(track_count(&view, cx), 1);
    }

    #[gpui::test]
    fn the_prompt_names_a_saved_project(cx: &mut TestAppContext) {
        let dir = TempDir::new("prompt-name");
        let dialogs = Dialogs::default();
        dialogs
            .save
            .borrow_mut()
            .push(Some(dir.0.join("Summer mix.burn")));
        let (_, cx) = unsaved(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-s");
        super::super::test_support::choose_two_second_gaps(cx);

        cx.simulate_keystrokes("ctrl-n");

        assert!(asks(cx, "Save changes to Summer mix?"));
    }

    #[gpui::test]
    fn save_saves_then_starts_the_new_project(cx: &mut TestAppContext) {
        let dir = TempDir::new("prompt-save");
        let dialogs = Dialogs::default();
        dialogs.save.borrow_mut().push(Some(dir.0.join("mix")));
        let (view, cx) = unsaved(cx, &dialogs);

        cx.simulate_keystrokes("ctrl-n");
        answer(cx, "Save");

        assert!(dir.0.join("mix.burn").exists());
        assert_eq!(track_count(&view, cx), 0);
        assert_eq!(title(&view, cx), "Untitled");
    }

    #[gpui::test]
    fn cancelling_save_as_from_the_prompt_keeps_the_project(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        dialogs.save.borrow_mut().push(None);
        let (view, cx) = unsaved(cx, &dialogs);

        cx.simulate_keystrokes("ctrl-n");
        answer(cx, "Save");

        assert_eq!(dialogs.suggested.borrow().len(), 1, "Save as was asked");
        assert_eq!(track_count(&view, cx), 1);
        assert_eq!(title(&view, cx), "Untitled •");
    }

    #[gpui::test]
    fn an_unchanged_project_is_replaced_without_asking(cx: &mut TestAppContext) {
        let (_, cx) = open_window(cx, &Dialogs::default());
        cx.simulate_keystrokes("ctrl-n");
        assert!(!prompt_is_open(cx));
    }

    #[gpui::test]
    fn open_asks_before_its_dialog_and_cancelling_that_after_dont_save_keeps_the_project(
        cx: &mut TestAppContext,
    ) {
        let dialogs = Dialogs::default();
        dialogs.open.borrow_mut().push(None);
        let (view, cx) = unsaved(cx, &dialogs);

        cx.simulate_keystrokes("ctrl-shift-o");
        assert!(asks(cx, "Save changes to Untitled?"));
        assert_eq!(dialogs.opens.get(), 0, "the prompt comes first");

        answer(cx, "Don't save");
        assert_eq!(dialogs.opens.get(), 1);
        assert_eq!(track_count(&view, cx), 1);
        assert_eq!(title(&view, cx), "Untitled •");
    }

    #[gpui::test]
    fn cancelling_the_prompt_never_shows_open_s_dialog(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        let (_, cx) = unsaved(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-shift-o escape");
        assert_eq!(dialogs.opens.get(), 0);
    }

    #[gpui::test]
    fn app_shortcuts_do_nothing_under_the_prompt(cx: &mut TestAppContext) {
        let dialogs = Dialogs::default();
        let (view, cx) = unsaved(cx, &dialogs);
        cx.simulate_keystrokes("ctrl-n");

        // Add tracks would take a script entry that isn't there, and panic.
        cx.simulate_keystrokes("ctrl-o ctrl-shift-o ctrl-a delete ctrl-s");

        assert!(asks(cx, "Save changes to Untitled?"));
        assert_eq!(track_count(&view, cx), 1);
        assert_eq!(dialogs.opens.get(), 0);
        assert!(dialogs.suggested.borrow().is_empty());
    }

    #[gpui::test]
    fn closing_with_changes_asks_and_dont_save_closes(cx: &mut TestAppContext) {
        let (_, cx) = unsaved(cx, &Dialogs::default());

        assert!(!cx.simulate_close(), "the window waits for the answer");
        assert!(asks(cx, "Save changes to Untitled?"));
        answer(cx, "Don't save");

        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn cancelling_the_close_keeps_the_window_and_project(cx: &mut TestAppContext) {
        let (view, cx) = unsaved(cx, &Dialogs::default());
        assert!(!cx.simulate_close());
        assert!(
            !cx.simulate_close(),
            "a second close while asking does nothing"
        );

        answer(cx, "Cancel");

        assert_eq!(cx.windows().len(), 1);
        assert_eq!(track_count(&view, cx), 1);
        assert!(!prompt_is_open(cx));
    }

    #[gpui::test]
    fn closing_saves_first_when_asked(cx: &mut TestAppContext) {
        let dir = TempDir::new("close-save");
        let dialogs = Dialogs::default();
        dialogs.save.borrow_mut().push(Some(dir.0.join("mix.burn")));
        let (_, cx) = unsaved(cx, &dialogs);

        assert!(!cx.simulate_close());
        answer(cx, "Save");

        assert!(dir.0.join("mix.burn").exists());
        assert!(cx.windows().is_empty());
    }

    #[gpui::test]
    fn closing_an_unchanged_project_closes_at_once(cx: &mut TestAppContext) {
        let (_, cx) = open_window(cx, &Dialogs::default());
        assert!(cx.simulate_close());
    }
}
