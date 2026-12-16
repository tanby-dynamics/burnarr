# What GPUI 0.3 gives the MVP (Windows)

Research for [#5](https://github.com/tanby-dynamics/burnarr/issues/5). It covers what GPUI 0.3.0 from crates.io does on Windows for each MVP need, and where we have to fill a gap ourselves.

**Sources.** Everything below comes from the published 0.3.0 sources in the local cargo registry (`~/.cargo/registry/src/index.crates.io-*/`): the `gpui-0.3.0` crate (cross-platform API) and `gpui_platform_windows-0.3.0` (the Windows backend). Paths are relative to those crate roots. The two are abbreviated as `gpui/` and `win/`.

## Summary

| Need | GPUI 0.3 on Windows | Gap and fix |
|---|---|---|
| Open dialog, multi-select | Yes: `App::prompt_for_paths` with `PathPromptOptions { multiple: true }` uses `IFileOpenDialog` | **No file-type filter.** Use `rfd` or call `IFileOpenDialog` ourselves |
| Save As `.burn` | Partly: `App::prompt_for_new_path` uses `IFileSaveDialog` | **Filter is hard-coded to "All files (\*.\*)" and there is no default extension.** Use `rfd` or our own `IFileSaveDialog`, or append `.burn` ourselves |
| Drop from Explorer | Yes: OLE `IDropTarget` becomes an internal drag of `ExternalPaths`, with `on_drop`, `drag_over`, `can_drop` and `on_drag_move` | No OS-level refusal: the cursor always shows "copy", so we filter by extension after the drop |
| Background work with progress | Yes: `cx.background_spawn`, `cx.spawn`, `WeakEntity::update`, `futures` channels | Run the IMAPI2 burn on our own COM thread, not GPUI's thread pool |
| Modal dialogs | Three ways: `Window::prompt` (native TaskDialog), `App::set_prompt_builder` (drawn in the window), `WindowKind::Dialog` (a native modal window) | No ready-made modal component. Build one in `burnarr-ui` as an in-window overlay |
| Intercept close | Yes: `Window::on_window_should_close`, run on `WM_CLOSE`, which the drawn close button and Alt+F4 both send | The callback is synchronous; to confirm, return `false`, ask, then `remove_window()`. **Windows shutdown and log-off cannot be blocked** |
| Application menus | **No.** `set_menus` only stores the menus on Windows | Draw the menu bar and dropdowns ourselves (the design wants that anyway) |
| List virtualisation | Yes: `uniform_list` and `list` with `ListState` | Not needed: a CD holds at most 99 tracks |

## Native file dialogs

**API.** `App::prompt_for_paths(PathPromptOptions) -> oneshot::Receiver<Result<Option<Vec<PathBuf>>>>` and `App::prompt_for_new_path(&Path, Option<&str>) -> oneshot::Receiver<Result<Option<PathBuf>>>` (`gpui/src/app.rs`, around lines 2289 and 2302). `PathPromptOptions` has only `files`, `directories`, `multiple` and `prompt`, the OK button label (`gpui/src/platform.rs`, around line 3163). Neither call takes file-type filters or a default extension.

**Windows implementation.** `win/src/platform.rs`:

- `file_open_dialog` creates `IFileOpenDialog` with `FOS_FILEMUSTEXIST`, plus `FOS_ALLOWMULTISELECT` when `multiple` is set, and `FOS_PICKFOLDERS` when `directories` is set. It never calls `SetFileTypes`, so the dialog shows every file. Multi-select works.
- `file_save_dialog` creates `IFileSaveDialog`, sets the folder and suggested file name, and then calls `SetFileTypes` with a single hard-coded entry, `"All files" / "*.*"`. It never calls `SetDefaultExtension`, so a user who types `mix` gets `mix`, not `mix.burn`. It does not set `FOS_OVERWRITEPROMPT` explicitly, but that is already the default for `FileSaveDialog`.
- Both dialogs run on a separate `windows-native-dialog` thread with an STA apartment, owned by the active window, and are serialised per owner (`win/src/dialog.rs`, `show_dialog`). The UI keeps pumping messages while a dialog is open.
- `can_select_mixed_files_and_dirs()` returns `false` on Windows.

**Gap and fix.**

- **Open (audio filter):** use `rfd::AsyncFileDialog` with `.add_filter("Audio", &["wav","flac","mp3","ogg","aiff","aif"])`, `.set_parent(window)` and `.pick_files()`. GPUI's `Window` implements `raw_window_handle::HasWindowHandle` (`gpui/src/window.rs`, around line 8607), which is what `set_parent` takes. The alternative is about 60 lines of our own `IFileOpenDialog` with `SetFileTypes`, copying GPUI's `file_open_dialog`, behind `cfg(windows)`. Either way, re-check extensions after the dialog returns, because the user can type `*.*` in the file name box.
- **Save As `.burn`:** `rfd::AsyncFileDialog::new().add_filter("Burnarr project", &["burn"]).set_file_name(...).save_file()`. Our own `IFileSaveDialog` would call `SetFileTypes` and `SetDefaultExtension("burn")`. Cheapest of all: keep GPUI's dialog and append `.burn` when the returned path has no extension. That still shows "All files", though.
- Using `rfd` everywhere keeps the cross-platform story simple. If we call Win32 directly instead, `gpui_platform_windows` already depends on `windows = "0.62"`, so using the same version avoids a second copy of the crate.

## Files dropped from Explorer

**Windows side.** `win/src/window.rs` registers an OLE drop target (`RegisterDragDrop`, near line 1553) implemented by `WindowsDragDropHandler` (`IDropTarget_Impl`, near line 1186):

- `DragEnter` reads `CF_HDROP` and sends `FileDropEvent::Entered { position, paths: ExternalPaths }`. A drag that isn't files gets `DROPEFFECT_NONE` and sends no event.
- `DragOver` sends `FileDropEvent::Pending { position }`. `Drop` sends `FileDropEvent::Submit { position }`. `DragLeave` sends `FileDropEvent::Exited`.
- `DragOver` and `Drop` always set `DROPEFFECT_COPY`. The app has no way to refuse a drag at the OS level, for example when none of the files are audio, so the cursor shows "copy" for any files.
- `IDropTargetHelper` draws the Explorer drag image.

**GPUI side.** `gpui/src/window.rs` (around line 6670) turns these events into an ordinary internal drag:

- `Entered` sets `cx.active_drag` to the `ExternalPaths` value (`gpui/src/interactive.rs`, around line 715; `paths()` gives `&[PathBuf]`) and dispatches a `MouseMove` with the left button pressed.
- `Pending` becomes a `MouseMove`. `Submit` becomes a `MouseUp` and activates the app. `Exited` clears the active drag and refreshes the window.

So a dropzone uses the same element API as internal drag and drop (`gpui/src/elements/div.rs`):

- `.on_drop::<ExternalPaths>(|paths, window, cx| ...)` receives the paths.
- `.drag_over::<ExternalPaths>(|style, paths, window, cx| style.border_color(...))` styles the element while files are over it. This is the `.is-over` cyan state. It only applies to the hovered element, so for "anywhere on the window lights the dropzone" (`docs/design/patterns.md`), either put `on_drop` and `group_drag_over` on the root and style the dropzone through a group, or have the dropzone check `cx.has_active_drag()` or the active drag's type when rendering.
- `.can_drop(|value, window, cx| ...)` decides whether a drop is delivered to the element, for example to require at least one audio extension.
- `.on_drag_move::<ExternalPaths>(...)` gives the cursor position while dragging, which is enough for a drop-line insertion index if we ever drop between rows. The MVP appends to the end.
- `gpui/examples/drag_drop.rs` shows the pattern.

**Gap:** none that blocks us. Filter extensions in `can_drop` and `on_drop`, and expect folders in the path list. Whether to recurse into dropped folders is a product decision for #7.

## Background work that reports progress

- **Executors** (`gpui/src/executor.rs`): `BackgroundExecutor::spawn` for `Send` futures on worker threads; on Windows that is the system thread pool, `TrySubmitThreadpoolCallback` in `win/src/dispatcher.rs`. `ForegroundExecutor::spawn` runs on the UI thread. `BackgroundExecutor::timer(Duration)` gives a timer. `ForegroundExecutor::to_send()` returns a `SendForegroundExecutor` that can queue main-thread work from any thread; on Windows it posts a window message.
- **From a view** (`gpui/src/app/context.rs`): `cx.background_spawn(fut)` and `cx.spawn(async move |this: WeakEntity<V>, cx: &mut AsyncApp| ...)`. Inside the async block, `this.update(cx, |view, cx| { view.progress = p; cx.notify(); })` changes state and redraws. `cx.spawn_in(window, ...)` gives an `AsyncWindowContext` when we need the window too. Dropping the returned `Task` cancels it; call `.detach()` to keep it running.
- **Channels:** GPUI depends on `futures 0.3` but does not re-export a channel type for apps. Add `futures`, or `async-channel`/`flume`, to the binary. The usual pattern: the worker sends `Progress` messages on a channel, and a `cx.spawn` loop awaits `rx.next()` and updates the view entity. To avoid redrawing on every sector, throttle or coalesce updates (for example, keep only the latest value per frame).
- **Decoding** (CPU work, `Send`) fits `cx.background_spawn`.
- **Burning through IMAPI2** should *not* run on GPUI's thread pool. IMAPI2 is COM, the write call blocks for minutes, and progress arrives through `DDiscFormat2DataEvents` callbacks on the thread that owns the COM objects. Pool threads have no guaranteed COM apartment, and a long blocking job ties up a pool thread. Use a dedicated `std::thread` that calls `CoInitializeEx`, the way GPUI's own dialog thread does (`win/src/dialog.rs`, `Apartment`), and have it send progress over a channel to a `cx.spawn` loop. This fits the "drive trait plus fake drive" decision: the trait's progress output is a channel or callback, not anything from GPUI.

**Gap:** none in GPUI. We supply the channel crate and the COM thread.

## Modal dialogs over the main window

GPUI has no modal or overlay component; that is gpui-component's or Zed's `ModalLayer` job. It does give us three building blocks:

1. **`Window::prompt(level, message, detail, answers, cx) -> oneshot::Receiver<usize>`** (`gpui/src/window.rs`, around line 7702). With the default prompt builder, Windows shows a native `TaskDialogIndirect` owned by the window (`win/src/window.rs`, `fn prompt`, around line 741), titled "Info", "Warning" or "Critical". It works, but it is Windows-styled, not the Burnarr design.
2. **`App::set_prompt_builder(...)`** (`gpui/src/app.rs`, around line 3364) replaces every `Window::prompt` with a GPUI view of our own (`PromptHandle::with_view`, `gpui/src/window/prompts.rs`). GPUI lays the prompt out to fill the whole window and paints it above everything else, including deferred draws (`gpui/src/window.rs`, around line 4503). It moves focus to the prompt and restores it afterwards. Our view must still `occlude()` its backdrop to block clicks underneath. This is a good fit for simple confirmations in the design system: "discard unsaved changes?", "cancel the burn?". Only one prompt per window can be open at a time; `Window::prompt` panics if called again from inside a prompt builder.
3. **`WindowKind::Dialog`** (`gpui/src/platform.rs`, around line 3093): a separate native window. On Windows (`win/src/window.rs`, around line 473), it disables the currently active window with `EnableWindow(parent, false)`, creates the new one owned by that window with `WS_POPUP | WS_CAPTION` and `WS_EX_DLGMODALFRAME`, and re-enables the parent when it closes (`win/src/events.rs`, around line 341). It is truly modal at the OS level. Drawbacks: the parent is whatever `GetActiveWindow()` returns, not one we pass in; the dialog needs its own drawn title bar and `WindowControlArea`; and the design's backdrop over the main window cannot be shown.

**Recommendation:** the Burn dialog (with phases, drive picker and progress) should be an **in-window overlay component in `burnarr-ui`**. A root-level `deferred(...)` layer, or a child drawn after the main content, with an occluding backdrop, a `FocusHandle` to trap focus, and Escape bound to cancel. This matches `docs/design/patterns.md` ("Dialogs": modal, focus trapped, Escape cancels, focus returns). Simple yes/no confirmations can go through `set_prompt_builder`, so `window.prompt(...)` stays a one-liner. `anchored()` (`gpui/src/elements/anchored.rs`) positions dropdowns and menus. Note that `WindowKind::AnchoredPopup` (native popups) is rejected on Windows (`win/src/window.rs`, around line 452: "Native popups are not implemented on Windows yet"), so popups must be in-window.

## Intercepting window close

- **API:** `Window::on_window_should_close(cx, |window, cx| -> bool)` (`gpui/src/window.rs`, around line 7905). Returning `false` keeps the window open.
- **Windows path:** `WM_CLOSE` calls `handle_close_msg` (`win/src/events.rs`, around line 318), which runs the `should_close` callback first and returns early if it says no. Our drawn close button is a `WindowControlArea::Close`; it hit-tests as `HTCLOSE`, and the click posts `WM_CLOSE` (`win/src/events.rs`, around line 1166). Alt+F4 and "Close window" from the taskbar also send `WM_CLOSE`. So every user-initiated close goes through the hook.
- **Asking first:** the callback is synchronous and can't wait for an answer. The pattern: if there is nothing to protect, return `true`. Otherwise, start `window.prompt(...)` (or open our overlay), return `false`, and in a `cx.spawn_in` task await the answer. If confirmed, set a "really closing" flag and call `window.remove_window()` (`gpui/src/window.rs`, around line 3039), which does not run the hook again.
- **App quit:** `App::on_app_quit` (`gpui/src/app.rs`, around line 3107) registers async cleanup with a timeout, but "it is not possible to cancel the quit event at this point". `App::quit()` doesn't ask the window hooks either. So our own Quit action must run the same confirmation before calling `cx.quit()`.
- **Gap: OS shutdown and log-off.** The Windows backend answers `WM_QUERYENDSESSION` with `1` unconditionally (`win/src/platform.rs`, around line 1251) and handles `WM_ENDSESSION` as a quit. Nothing lets the app say "a burn is running". Protecting a burn from shutdown would take raw Win32: `ShutdownBlockReasonCreate` on our HWND (taken from `HasWindowHandle`) while burning, plus a subclass or hook to return `FALSE` from `WM_QUERYENDSESSION`, which is hard because GPUI owns the window procedure. `SetThreadExecutionState(ES_SYSTEM_REQUIRED)` during a burn to stop sleep is easy and worth doing. (Done in #39: `burnarr_burn::Desktop` subclasses the main window and GPUI's hidden `Zed::PlatformWindow` with `SetWindowSubclass`, so it answers first.)

## Application menus with our own title bar

- `App::set_menus(impl IntoIterator<Item = Menu>)` exists (`gpui/src/app.rs`, around line 3164), with `Menu`, `MenuItem::action` and so on (`gpui/src/platform/app_menu.rs`). On Windows, `set_menus` only **stores** the menus (`win/src/platform.rs`, around line 971); no native menu bar is ever created. `App::get_menus()` returns them so an app can draw them itself, which is what Zed does on Windows and Linux.
- `Window::show_window_menu` (the system menu) has a no-op default, and the Windows backend does not override it. Native Alt+Space still works because the window has `WS_SYSMENU`.
- `set_dock_menu` on Windows fills the taskbar jump list (`win/src/destination_list.rs`), not a menu bar.

**Gap and fix:** draw the File / Edit / Disc / Help menu bar in the title bar and the dropdowns in-window (`deferred(anchored(...))`) in `burnarr-ui`, with items that dispatch GPUI `Action`s, so keyboard shortcuts (`cx.bind_keys`) and menus share one action set. Using `cx.set_menus(...)` as the single source of truth and drawing from `cx.get_menus()` is optional. It would also give macOS a native menu later. Menu headers must be clickable, not `WindowControlArea::Drag`, or the hit test will treat them as caption.

## List virtualisation

- `uniform_list(id, item_count, |range, window, cx| -> Vec<impl IntoElement>)` (`gpui/src/elements/uniform_list.rs`) renders only the visible rows of equal height. `UniformListScrollHandle::scroll_to_item` scrolls to a row.
- `list(ListState, ...)` (`gpui/src/elements/list.rs`) handles rows of varying height. `ListState::splice` and `ListState::reset` keep it in sync.
- **Not needed for the MVP.** A Red Book audio CD holds at most 99 tracks, so a plain `div().children(...)` with `overflow_y_scroll()` is enough. If the track list ever needs it, `uniform_list` is a drop-in, since track rows are all the same height. Internal drag to reorder uses `.on_drag(value, ...)` and `.on_drop::<T>` on rows (`gpui/src/elements/div.rs`).

## Implications for other tickets

- **#7 track list:** files dropped anywhere on the window all go through the same `ExternalPaths` path, so we can't refuse a drag at the OS level. Decide what happens to non-audio files and folders in a drop (ignore silently? report?). 99 tracks is the real ceiling: a capacity rule (#8), not a virtualisation concern.
- **#9 burn pipeline:** the burn runs on its own COM (STA) thread with a progress channel, not on `background_spawn`. GPUI cannot block OS shutdown during a burn; decide whether the MVP uses `ShutdownBlockReasonCreate` and `SetThreadExecutionState` through raw Win32, or accepts the risk.
- **#10 crate boundaries:** `burnarr-ui` gains a modal overlay and a menu bar with dropdowns, both behaviour-heavy, which ADR 0001 flagged as possible gpui-component candidates. The binary gains a file-dialog dependency (`rfd`, or a `cfg(windows)` module on `windows 0.62`) and a channel crate.
- **#6 `.burn` format:** Save As can't add `.burn` by itself through GPUI's dialog. Whichever dialog we use, the app should append the extension when it is missing.
