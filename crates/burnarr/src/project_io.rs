//! The real file dialogs behind [`ProjectIo`]: Open and Save as, both
//! filtered to `.burn` projects.

use std::rc::Rc;

use burnarr_project::EXTENSION;

use crate::main_window::ProjectIo;

pub fn project_io() -> ProjectIo {
    ProjectIo {
        pick_open: Rc::new(|window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("Open project")
                .add_filter("Burnarr projects", &[EXTENSION])
                .set_parent(window)
                .pick_file();
            cx.foreground_executor()
                .spawn(async move { dialog.await.map(|file| file.path().to_owned()) })
        }),
        pick_save: Rc::new(|suggested, window, cx| {
            let dialog = rfd::AsyncFileDialog::new()
                .set_title("Save project as")
                .add_filter("Burnarr projects", &[EXTENSION])
                .set_file_name(suggested)
                .set_parent(window)
                .save_file();
            cx.foreground_executor()
                .spawn(async move { dialog.await.map(|file| file.path().to_owned()) })
        }),
    }
}
