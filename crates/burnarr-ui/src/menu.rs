//! Menus (`.menu` in `components.css`): the title bar's menu bar with its
//! dropdowns, and context menus. See "Menus" in `docs/design/components.md`.
//!
//! A menu's items run [`Action`]s, so a menu item and its shortcut always do
//! the same thing: running an item gives focus back to where it was, then
//! dispatches the item's action from there.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AccessibleAction, Action, AnyElement, App, Bounds, Context, Entity, FocusHandle,
    InteractiveElement, IntoElement, KeyBinding, MouseButton, MouseDownEvent, MouseUpEvent,
    ParentElement, Pixels, Point, RenderOnce, Role, SharedString, StatefulInteractiveElement,
    Styled, Window, actions, anchored, canvas, deferred, div, prelude::FluentBuilder, px, relative,
};

use crate::{
    TypeStyle,
    tokens::{color, radius, shadow, space, typography},
};

actions!(
    burnarr_menu,
    [
        /// Up: the open menu's previous item, wrapping round.
        SelectPreviousItem,
        /// Down: the open menu's next item, wrapping round; on a focused
        /// menu bar, opens the highlighted menu.
        SelectNextItem,
        /// Left: the menu bar's previous menu.
        PreviousMenu,
        /// Right: the menu bar's next menu.
        NextMenu,
        /// Enter: runs the highlighted item, or opens the highlighted menu.
        RunItem,
        /// Escape: closes the menu and gives focus back.
        CloseMenu,
        /// F10: focuses the menu bar's first menu without opening it.
        FocusMenuBar,
    ]
);

/// Opens the menu bar's menu at this index with its first item
/// highlighted (Alt+F, Alt+E, …). The app binds and handles it, since only
/// the app knows its menus' letters.
#[derive(Clone, PartialEq, Default, Debug, gpui::Action)]
#[action(namespace = burnarr_menu, no_json)]
pub struct OpenMenu(pub usize);

/// The key context a focused menu sets. Its keys are bound here only.
pub const MENU_CONTEXT: &str = "Menu";

/// Arrows, Enter and Escape inside a menu. [`crate::init`] calls this.
pub fn bind_menu_keys(cx: &mut App) {
    let menu = Some(MENU_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("up", SelectPreviousItem, menu),
        KeyBinding::new("down", SelectNextItem, menu),
        KeyBinding::new("left", PreviousMenu, menu),
        KeyBinding::new("right", NextMenu, menu),
        KeyBinding::new("enter", RunItem, menu),
        KeyBinding::new("escape", CloseMenu, menu),
    ]);
}

/// One command in a menu.
pub struct MenuItem {
    label: SharedString,
    action: Box<dyn Action>,
    shortcut: Option<SharedString>,
    disabled: bool,
    disabled_reason: Option<SharedString>,
    danger: bool,
}

impl Clone for MenuItem {
    fn clone(&self) -> Self {
        Self {
            label: self.label.clone(),
            action: self.action.boxed_clone(),
            shortcut: self.shortcut.clone(),
            disabled: self.disabled,
            disabled_reason: self.disabled_reason.clone(),
            danger: self.danger,
        }
    }
}

impl MenuItem {
    /// `label` is a verb, with "…" when the item opens a dialog.
    pub fn new(label: impl Into<SharedString>, action: impl Action) -> Self {
        Self {
            label: label.into(),
            action: Box::new(action),
            shortcut: None,
            disabled: false,
            disabled_reason: None,
            danger: false,
        }
    }

    /// The shortcut, written as a readout ("CTRL+SHIFT+O", "ALT+↑", "DEL").
    pub fn shortcut(mut self, text: impl Into<SharedString>) -> Self {
        self.shortcut = Some(text.into());
        self
    }

    /// Off, with `reason` written under it in small yellow text (design
    /// rule 8). `None` leaves the item on.
    pub fn disabled_because(mut self, reason: Option<impl Into<SharedString>>) -> Self {
        self.disabled_reason = reason.map(Into::into);
        self.disabled = self.disabled_reason.is_some();
        self
    }

    /// Off with nothing written under it, for when the reason is plain to
    /// see. Otherwise use [`Self::disabled_because`].
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `.menu__item--danger`: red, for destructive items.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn label(&self) -> &SharedString {
        &self.label
    }

    pub fn shortcut_text(&self) -> Option<&SharedString> {
        self.shortcut.as_ref()
    }

    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// The reason written under the item while it's off, if it has one.
    pub fn disabled_reason(&self) -> Option<&SharedString> {
        self.disabled_reason.as_ref()
    }

    pub fn is_danger(&self) -> bool {
        self.danger
    }
}

/// An item or a separator (`.menu__sep`).
#[derive(Clone)]
pub enum MenuEntry {
    Item(MenuItem),
    Separator,
}

/// A titled list of items: one of the menu bar's menus, or a context menu.
#[derive(Clone)]
pub struct Menu {
    title: SharedString,
    entries: Vec<MenuEntry>,
}

impl Menu {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            entries: Vec::new(),
        }
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.entries.push(MenuEntry::Item(item));
        self
    }

    pub fn separator(mut self) -> Self {
        self.entries.push(MenuEntry::Separator);
        self
    }

    pub fn title(&self) -> &SharedString {
        &self.title
    }

    pub fn entries(&self) -> &[MenuEntry] {
        &self.entries
    }
}

/// The entry `forward` (or back) from `from` that is an item, wrapping
/// round and skipping separators; from nowhere, the first (or last) item.
fn step(entries: &[MenuEntry], from: Option<usize>, forward: bool) -> Option<usize> {
    let items: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| matches!(entry, MenuEntry::Item(_)))
        .map(|(ix, _)| ix)
        .collect();
    let len = items.len();
    if len == 0 {
        return None;
    }
    let at = from.and_then(|from| items.iter().position(|&ix| ix == from));
    let next = match (at, forward) {
        (None, true) => 0,
        (None, false) => len - 1,
        (Some(at), true) => (at + 1) % len,
        (Some(at), false) => (at + len - 1) % len,
    };
    Some(items[next])
}

/// What a menu bar or a context menu has open and highlighted. Create one
/// per menu bar or context menu with `cx.new(MenuState::new)` and keep it.
pub struct MenuState {
    focus: FocusHandle,
    /// The menus as last rendered.
    menus: Vec<Menu>,
    open: Option<usize>,
    /// The menu bar's highlighted menu while it has focus.
    header: usize,
    highlight: Option<usize>,
    /// Where focus was before the menu took it.
    restore: Option<FocusHandle>,
    /// A context menu's top-left corner, in window coordinates.
    position: Option<Point<Pixels>>,
    /// The menu bar's bounds, so a click on its menus isn't a click outside.
    bar: Rc<Cell<Option<Bounds<Pixels>>>>,
}

impl MenuState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            menus: Vec::new(),
            open: None,
            header: 0,
            highlight: None,
            restore: None,
            position: None,
            bar: Rc::default(),
        }
    }

    /// Whether a menu is open.
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Opens the menu bar's menu `ix`. From the keyboard its first item is
    /// highlighted.
    pub fn open_menu(
        &mut self,
        ix: usize,
        keyboard: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(menu) = self.menus.get(ix) else {
            return;
        };
        self.highlight = if keyboard {
            step(&menu.entries, None, true)
        } else {
            None
        };
        self.open = Some(ix);
        self.header = ix;
        self.position = None;
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Opens a context menu with its top-left corner at `position`.
    pub fn open_at(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open = Some(0);
        self.highlight = None;
        self.position = Some(position);
        self.take_focus(window, cx);
        cx.notify();
    }

    /// F10: focuses the menu bar with its first menu highlighted, closed.
    pub fn focus_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.highlight = None;
        self.header = 0;
        self.take_focus(window, cx);
        cx.notify();
    }

    /// Closes any open menu and gives focus back to where it was.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.highlight = None;
        self.position = None;
        if self.focus.is_focused(window) {
            match self.restore.take() {
                Some(previous) => window.focus(&previous, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    fn take_focus(&mut self, window: &mut Window, cx: &mut App) {
        if !self.focus.is_focused(window) {
            self.restore = window.focused(cx);
            window.focus(&self.focus, cx);
        }
    }

    fn entries(&self) -> &[MenuEntry] {
        self.open
            .and_then(|ix| self.menus.get(ix))
            .map_or(&[], |menu| &menu.entries)
    }

    fn step_item(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.open.is_none() {
            // A focused, closed menu bar: Down opens the highlighted menu.
            if forward {
                self.open_menu(self.header, true, window, cx);
            }
            return;
        }
        self.highlight = step(self.entries(), self.highlight, forward);
        cx.notify();
    }

    fn step_menu(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let len = self.menus.len();
        if self.position.is_some() || len < 2 {
            return;
        }
        let next = if forward {
            (self.header + 1) % len
        } else {
            (self.header + len - 1) % len
        };
        if self.open.is_some() {
            self.open_menu(next, true, window, cx);
        } else {
            self.header = next;
            cx.notify();
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match (self.open, self.highlight) {
            (None, _) => self.open_menu(self.header, true, window, cx),
            (Some(_), Some(ix)) => self.run(ix, window, cx),
            (Some(_), None) => {}
        }
    }

    /// Runs entry `ix` of the open menu, unless it is off: closes the menu,
    /// gives focus back, then dispatches the item's action from there.
    fn run(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(MenuEntry::Item(item)) = self.entries().get(ix) else {
            return;
        };
        if item.disabled {
            return;
        }
        let action = item.action.boxed_clone();
        self.close(window, cx);
        window.dispatch_action(action, cx);
    }

    fn set_highlight(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.highlight != Some(ix) {
            self.highlight = Some(ix);
            cx.notify();
        }
    }

    /// Registers the keys of a focused menu on `el`.
    fn key_actions<E: InteractiveElement>(state: &Entity<Self>, el: E) -> E {
        let on = |f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let state = state.clone();
            move |window: &mut Window, cx: &mut App| {
                state.update(cx, |this, cx| f(this, window, cx))
            }
        };
        let (up, down, left, right, enter, escape) = (
            on(|this, window, cx| this.step_item(false, window, cx)),
            on(|this, window, cx| this.step_item(true, window, cx)),
            on(|this, window, cx| this.step_menu(false, window, cx)),
            on(|this, window, cx| this.step_menu(true, window, cx)),
            on(Self::confirm),
            on(Self::close),
        );
        el.key_context(MENU_CONTEXT)
            .on_action(move |_: &SelectPreviousItem, window, cx| up(window, cx))
            .on_action(move |_: &SelectNextItem, window, cx| down(window, cx))
            .on_action(move |_: &PreviousMenu, window, cx| left(window, cx))
            .on_action(move |_: &NextMenu, window, cx| right(window, cx))
            .on_action(move |_: &RunItem, window, cx| enter(window, cx))
            .on_action(move |_: &CloseMenu, window, cx| escape(window, cx))
    }
}

/// `.menu__shortcut`: VT323 at 18px.
const SHORTCUT: TypeStyle = TypeStyle {
    size: px(18.),
    line_height: 1.,
    ..typography::READOUT
};

/// `.menu`: the open menu's items, in a bordered, shadowed panel.
fn menu_list(
    state: &Entity<MenuState>,
    menu: &Menu,
    highlight: Option<usize>,
) -> gpui::Stateful<gpui::Div> {
    let title = menu.title.clone();
    let items = menu
        .entries
        .iter()
        .enumerate()
        .map(|(ix, entry)| match entry {
            MenuEntry::Separator => div()
                .h(px(1.))
                .mx(space::S1)
                .my(px(6.))
                .bg(color::DENIM_500)
                .into_any_element(),
            MenuEntry::Item(item) => menu_item(state, ix, item, highlight == Some(ix)),
        });
    div()
        .id(SharedString::from(format!("menu-{title}")))
        .debug_selector(move || format!("menu-open-{title}"))
        .role(Role::Menu)
        .aria_label(menu.title.clone())
        .occlude()
        .flex()
        .flex_col()
        .min_w(px(220.))
        .p(px(6.))
        .bg(color::DENIM_800)
        .border_1()
        .border_color(color::DENIM_400)
        .rounded(radius::MD)
        .shadow(shadow::MENU.boxes())
        .children(items)
}

/// `.menu__item`: the label, the shortcut right-aligned as a readout and,
/// when the item is off for a written reason, that reason under it in small
/// yellow text.
fn menu_item(
    state: &Entity<MenuState>,
    ix: usize,
    item: &MenuItem,
    highlighted: bool,
) -> AnyElement {
    let off = item.disabled;
    let label_color = match (off, item.danger, highlighted) {
        (true, _, _) => color::TEXT_DIM,
        (false, true, _) => color::NEON_ERROR,
        (false, false, true) => color::NEON_CYAN,
        (false, false, false) => color::TEXT_PRIMARY,
    };
    let label = item.label.clone();
    let (hover, release, press) = (state.clone(), state.clone(), state.clone());
    div()
        .id(("menu-item", ix))
        .debug_selector(move || format!("menu-item-{label}"))
        .role(Role::MenuItem)
        .aria_label(item.label.clone())
        .when_some(item.disabled_reason.clone(), |el, reason| {
            el.aria_description(reason)
        })
        .when_some(item.shortcut.clone(), |el, keys| el.aria_keyshortcuts(keys))
        .flex()
        .flex_col()
        .justify_center()
        .min_h(px(36.))
        .px(px(10.))
        .py(space::S1)
        .rounded(radius::SM)
        .when(highlighted, |el| el.bg(color::DENIM_600))
        .when(!off, |el| el.cursor_pointer())
        .on_mouse_move(move |_, _, cx| hover.update(cx, |this, cx| this.set_highlight(ix, cx)))
        // Not `on_click`, which needs the press on the item too: as elsewhere
        // on Windows, a press on a menu's header can be released on an item.
        .on_mouse_up(MouseButton::Left, move |_, window, cx| {
            release.update(cx, |this, cx| this.run(ix, window, cx))
        })
        // `on_click` would have offered this to assistive technology.
        .on_a11y_action(AccessibleAction::Click, move |_, window, cx| {
            press.update(cx, |this, cx| this.run(ix, window, cx))
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(space::S6)
                .child(
                    typography::BODY
                        .apply(div())
                        .text_color(label_color)
                        .whitespace_nowrap()
                        .child(item.label.clone()),
                )
                .when_some(item.shortcut.clone(), |el, keys| {
                    // Plain GPUI text, not TrackedText: VT323 has no arrows,
                    // and only GPUI's text falls back to another face for them.
                    el.child(
                        SHORTCUT
                            .apply(div())
                            .flex_none()
                            .text_color(color::TEXT_DIM)
                            .child(keys),
                    )
                }),
        )
        .when_some(item.disabled_reason.clone(), |el, reason| {
            let label = item.label.clone();
            el.child(
                typography::SMALL
                    .apply(div())
                    .debug_selector(move || format!("menu-reason-{label}"))
                    .text_color(color::NEON_WARN)
                    .child(reason),
            )
        })
        .into_any_element()
}

/// The title bar's menu bar (`.menubar`): a header per menu, each opening
/// its dropdown below it. Give it to [`crate::WindowFrame::menu_bar`].
///
/// The app binds Alt+letter to [`OpenMenu`] and F10 to [`FocusMenuBar`] and
/// passes them to [`MenuState::open_menu`] and [`MenuState::focus_bar`].
#[derive(IntoElement)]
pub struct MenuBar {
    state: Entity<MenuState>,
    menus: Vec<Menu>,
    inert: bool,
}

impl MenuBar {
    pub fn new(state: Entity<MenuState>, menus: Vec<Menu>) -> Self {
        Self {
            state,
            menus,
            inert: false,
        }
    }

    /// While a modal is open the menu bar does nothing.
    pub fn inert(mut self, inert: bool) -> Self {
        self.inert = inert;
        self
    }
}

impl RenderOnce for MenuBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let inert = self.inert;
        let titles: Vec<SharedString> = self.menus.iter().map(|m| m.title.clone()).collect();
        let (open, header, highlight, focus, bar) = state.update(cx, |this, _| {
            this.menus = self.menus;
            (
                this.open,
                this.header,
                this.highlight,
                this.focus.clone(),
                this.bar.clone(),
            )
        });
        let open = open.filter(|_| !inert);
        let bar_focused = !inert && focus.is_focused(window);
        let mut dropdown = open.map(|ix| {
            let (state, bar) = (state.clone(), bar.clone());
            let list = menu_list(&state, &state.read(cx).menus[ix], highlight);
            let close_outside =
                move |position: Point<Pixels>, window: &mut Window, cx: &mut App| {
                    // A press or release on the menu bar is its headers' to handle.
                    if !bar.get().is_some_and(|b| b.contains(&position)) {
                        state.update(cx, |this, cx| this.close(window, cx));
                    }
                };
            let released_outside = close_outside.clone();
            list.on_mouse_down_out(move |event: &MouseDownEvent, window, cx| {
                close_outside(event.position, window, cx)
            })
            // The end of a drag from a header that missed the menu.
            .on_mouse_up_out(
                MouseButton::Left,
                move |event: &MouseUpEvent, window, cx| {
                    released_outside(event.position, window, cx)
                },
            )
        });
        let headers: Vec<AnyElement> = titles
            .into_iter()
            .enumerate()
            .map(|(ix, title)| {
                let lit = open == Some(ix) || (bar_focused && open.is_none() && header == ix);
                let (down, hover) = (state.clone(), state.clone());
                let selector = format!("menu-{title}");
                let header = typography::SMALL
                    .apply(div())
                    .id(("menu-header", ix))
                    .debug_selector(move || selector)
                    .role(Role::MenuItem)
                    .aria_expanded(open == Some(ix))
                    .text_size(px(14.))
                    .py(px(6.))
                    .px(px(10.))
                    .rounded(radius::SM)
                    .text_color(color::TEXT_MUTED)
                    .when(lit, |el| {
                        el.bg(color::DENIM_600).text_color(color::TEXT_PRIMARY)
                    })
                    .when(!inert, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(color::DENIM_600).text_color(color::TEXT_PRIMARY))
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                // The menu moves focus itself.
                                window.prevent_default();
                                down.update(cx, |this, cx| {
                                    if this.open == Some(ix) {
                                        this.close(window, cx)
                                    } else {
                                        this.open_menu(ix, false, window, cx)
                                    }
                                })
                            })
                            .on_hover(move |hovered, window, cx| {
                                hover.update(cx, |this, cx| {
                                    // With a menu open, pointing at another
                                    // header opens that one instead.
                                    if *hovered && this.open.is_some_and(|open| open != ix) {
                                        this.open_menu(ix, false, window, cx)
                                    }
                                })
                            })
                    })
                    .child(title);
                div()
                    .relative()
                    .child(header)
                    .when(open == Some(ix), |el| {
                        el.children(dropdown.take().map(|list| {
                            div().absolute().left_0().top(relative(1.)).child(
                                deferred(
                                    anchored().snap_to_window_with_margin(space::S2).child(list),
                                )
                                .with_priority(1),
                            )
                        }))
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .id("menu-bar")
            .role(Role::MenuBar)
            .relative()
            .flex()
            .items_center()
            .gap(px(2.))
            .h_full()
            // Not part of the title bar's drag area.
            .occlude()
            .when(!inert, |el| {
                MenuState::key_actions(&state, el.track_focus(&focus))
            })
            .child(
                canvas(move |bounds, _, _| bar.set(Some(bounds)), |_, _, _, _| {})
                    .absolute()
                    .size_full(),
            )
            .children(headers)
    }
}

/// A right-click menu, drawn at the point [`MenuState::open_at`] was given.
/// Render it anywhere in the window; it draws nothing while closed.
#[derive(IntoElement)]
pub struct ContextMenu {
    state: Entity<MenuState>,
    menu: Menu,
}

impl ContextMenu {
    pub fn new(state: Entity<MenuState>, menu: Menu) -> Self {
        Self { state, menu }
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state;
        let menu = self.menu.clone();
        let (open, position, highlight, focus) = state.update(cx, |this, _| {
            this.menus = vec![self.menu];
            (this.open, this.position, this.highlight, this.focus.clone())
        });
        let list = match (open, position) {
            (Some(_), Some(position)) => {
                let outside = state.clone();
                let list = menu_list(&state, &menu, highlight)
                    .track_focus(&focus)
                    .on_mouse_down_out(move |_, window, cx| {
                        outside.update(cx, |this, cx| this.close(window, cx))
                    });
                Some(
                    deferred(
                        anchored()
                            .position(position)
                            .snap_to_window_with_margin(space::S2)
                            .child(MenuState::key_actions(&state, list)),
                    )
                    .with_priority(1),
                )
            }
            _ => None,
        };
        div().children(list)
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext, Context, Focusable, Modifiers, MouseButton, Render, TestAppContext,
        VisualTestContext, actions, div, px, size,
    };

    use super::*;

    actions!(menu_test, [One, Two, Three]);

    fn menus() -> Vec<Menu> {
        vec![
            Menu::new("File")
                .item(MenuItem::new("One", One).shortcut("CTRL+1"))
                .separator()
                .item(MenuItem::new("Two", Two).disabled_because(Some("Not now"))),
            Menu::new("Edit").item(MenuItem::new("Three", Three).shortcut("DEL").danger()),
        ]
    }

    struct Host {
        bar: Entity<MenuState>,
        context: Entity<MenuState>,
        focus: FocusHandle,
        inert: bool,
        ran: Vec<&'static str>,
    }

    impl Focusable for Host {
        fn focus_handle(&self, _: &App) -> FocusHandle {
            self.focus.clone()
        }
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let (bar, context) = (self.bar.clone(), self.context.clone());
            let (open, focus_bar) = (self.bar.clone(), self.bar.clone());
            div()
                .id("host")
                .key_context("Host")
                .track_focus(&self.focus)
                .size_full()
                .on_action(cx.listener(|this, _: &One, _, _| this.ran.push("one")))
                .on_action(cx.listener(|this, _: &Two, _, _| this.ran.push("two")))
                .on_action(cx.listener(|this, _: &Three, _, _| this.ran.push("three")))
                .on_action(move |action: &OpenMenu, window, cx| {
                    open.update(cx, |this, cx| this.open_menu(action.0, true, window, cx))
                })
                .on_action(move |_: &FocusMenuBar, window, cx| {
                    focus_bar.update(cx, |this, cx| this.focus_bar(window, cx))
                })
                .child(
                    div()
                        .flex()
                        .h(px(44.))
                        .child(MenuBar::new(bar, menus()).inert(self.inert)),
                )
                .child(
                    div()
                        .id("spot")
                        .debug_selector(|| "spot".into())
                        // Clear of the dropdowns.
                        .ml(px(400.))
                        .size(px(200.))
                        .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                            context.update(cx, |this, cx| this.open_at(event.position, window, cx));
                            window.prevent_default();
                        }),
                )
                .child(ContextMenu::new(
                    self.context.clone(),
                    Menu::new("Track").item(MenuItem::new("Three", Three)),
                ))
        }
    }

    fn open(cx: &mut TestAppContext) -> (Entity<Host>, &mut VisualTestContext) {
        cx.update(|cx| {
            bind_menu_keys(cx);
            cx.bind_keys([
                KeyBinding::new("alt-f", OpenMenu(0), Some("Host")),
                KeyBinding::new("alt-e", OpenMenu(1), Some("Host")),
                KeyBinding::new("f10", FocusMenuBar, Some("Host")),
            ]);
        });
        let (host, cx) = cx.add_window_view(|_, cx| Host {
            bar: cx.new(MenuState::new),
            context: cx.new(MenuState::new),
            focus: cx.focus_handle(),
            inert: false,
            ran: Vec::new(),
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        cx.update(|window, cx| {
            let focus = host.read(cx).focus.clone();
            window.focus(&focus, cx);
        });
        (host, cx)
    }

    fn click(cx: &mut VisualTestContext, selector: &'static str) {
        let bounds = cx
            .debug_bounds(selector)
            .unwrap_or_else(|| panic!("no {selector}"));
        cx.simulate_click(bounds.center(), Modifiers::none());
        cx.run_until_parked();
    }

    fn shown(cx: &mut VisualTestContext, selector: &'static str) -> bool {
        cx.run_until_parked();
        cx.debug_bounds(selector).is_some()
    }

    fn ran(host: &Entity<Host>, cx: &mut VisualTestContext) -> Vec<&'static str> {
        host.read_with(cx, |host, _| host.ran.clone())
    }

    fn host_focused(host: &Entity<Host>, cx: &mut VisualTestContext) -> bool {
        cx.update(|window, cx| host.read(cx).focus.is_focused(window))
    }

    fn highlighted(host: &Entity<Host>, cx: &mut VisualTestContext) -> Option<usize> {
        host.read_with(cx, |host, cx| host.bar.read(cx).highlight)
    }

    #[test]
    fn stepping_skips_separators_and_wraps_round() {
        let file = &menus()[0].entries;
        assert_eq!(step(file, None, true), Some(0));
        assert_eq!(step(file, None, false), Some(2));
        assert_eq!(step(file, Some(0), true), Some(2));
        assert_eq!(step(file, Some(2), true), Some(0));
        assert_eq!(step(file, Some(0), false), Some(2));
        assert_eq!(step(&[MenuEntry::Separator], None, true), None);
    }

    #[gpui::test]
    fn clicking_a_header_opens_its_menu_and_clicking_an_item_runs_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        assert!(!shown(cx, "menu-open-File"));

        click(cx, "menu-File");
        assert!(shown(cx, "menu-open-File"));
        click(cx, "menu-item-One");

        assert_eq!(ran(&host, cx), ["one"]);
        assert!(!shown(cx, "menu-open-File"));
        assert!(host_focused(&host, cx), "focus goes back");
    }

    #[gpui::test]
    fn clicking_the_open_header_or_outside_the_menu_closes_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        click(cx, "menu-File");
        click(cx, "menu-File");
        assert!(!shown(cx, "menu-open-File"));

        click(cx, "menu-File");
        click(cx, "spot");
        assert!(!shown(cx, "menu-open-File"));
        assert!(host_focused(&host, cx));
        assert!(ran(&host, cx).is_empty());
    }

    /// Presses on `from`, drags over each of `over` and releases on the last.
    fn drag(cx: &mut VisualTestContext, from: &'static str, over: &[&'static str]) {
        let at = cx.debug_bounds(from).unwrap().center();
        cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
        let mut at = at;
        for selector in over {
            at = cx
                .debug_bounds(selector)
                .unwrap_or_else(|| panic!("no {selector}"))
                .center();
            cx.simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
        cx.run_until_parked();
    }

    #[gpui::test]
    fn dragging_from_a_header_and_releasing_on_an_item_runs_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        drag(cx, "menu-File", &["menu-item-One"]);
        assert_eq!(ran(&host, cx), ["one"]);
        assert!(!shown(cx, "menu-open-File"));
        assert!(host_focused(&host, cx), "focus goes back");

        drag(cx, "menu-File", &["menu-Edit", "menu-item-Three"]);
        assert_eq!(ran(&host, cx), ["one", "three"], "by way of another header");
        assert!(!shown(cx, "menu-open-Edit"));
    }

    #[gpui::test]
    fn releasing_a_drag_off_the_items_runs_nothing(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        drag(cx, "menu-File", &["menu-item-Two"]);
        assert!(
            shown(cx, "menu-open-File"),
            "an item that is off keeps it open"
        );
        cx.simulate_keystrokes("escape");

        drag(cx, "menu-File", &["menu-Edit"]);
        assert!(shown(cx, "menu-open-Edit"), "a header keeps its menu open");
        cx.simulate_keystrokes("escape");

        drag(cx, "menu-File", &["menu-item-One", "spot"]);
        assert!(!shown(cx, "menu-open-File"), "outside closes it");
        assert!(host_focused(&host, cx));
        assert!(ran(&host, cx).is_empty());
    }

    #[gpui::test]
    fn a_disabled_item_shows_its_reason_and_does_nothing(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        click(cx, "menu-File");
        assert!(shown(cx, "menu-reason-Two"));
        assert!(!shown(cx, "menu-reason-One"));

        click(cx, "menu-item-Two");
        assert!(ran(&host, cx).is_empty());
        assert!(shown(cx, "menu-open-File"), "stays open");

        cx.simulate_keystrokes("down down enter");
        assert!(ran(&host, cx).is_empty(), "Enter on it does nothing either");
    }

    #[gpui::test]
    fn the_keyboard_opens_moves_through_and_runs_items(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        cx.simulate_keystrokes("alt-f");
        assert!(shown(cx, "menu-open-File"));
        assert_eq!(highlighted(&host, cx), Some(0), "first item highlighted");

        cx.simulate_keystrokes("down");
        assert_eq!(highlighted(&host, cx), Some(2), "the separator is skipped");
        cx.simulate_keystrokes("down");
        assert_eq!(highlighted(&host, cx), Some(0), "wraps round");

        cx.simulate_keystrokes("right");
        assert!(shown(cx, "menu-open-Edit"));
        assert!(!shown(cx, "menu-open-File"));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        assert_eq!(ran(&host, cx), ["three"]);
        assert!(!shown(cx, "menu-open-Edit"));
        assert!(host_focused(&host, cx));
    }

    #[gpui::test]
    fn escape_closes_the_menu_and_gives_focus_back(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        cx.simulate_keystrokes("alt-e");
        assert!(shown(cx, "menu-open-Edit"));
        cx.simulate_keystrokes("escape");
        assert!(!shown(cx, "menu-open-Edit"));
        assert!(host_focused(&host, cx));
        assert!(ran(&host, cx).is_empty());
    }

    #[gpui::test]
    fn f10_focuses_the_first_menu_and_down_opens_it(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        cx.simulate_keystrokes("f10");
        assert!(!shown(cx, "menu-open-File"));
        assert!(!host_focused(&host, cx), "the menu bar has focus");

        cx.simulate_keystrokes("left down");
        assert!(
            shown(cx, "menu-open-Edit"),
            "Left wraps round to the last menu"
        );
        cx.simulate_keystrokes("escape");
        assert!(host_focused(&host, cx));
    }

    #[gpui::test]
    fn an_inert_menu_bar_opens_nothing(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        host.update(cx, |host, cx| {
            host.inert = true;
            cx.notify();
        });
        click(cx, "menu-File");
        assert!(!shown(cx, "menu-open-File"));
    }

    #[gpui::test]
    fn a_context_menu_opens_where_it_is_asked_and_runs_its_items(cx: &mut TestAppContext) {
        let (host, cx) = open(cx);
        let spot = cx.debug_bounds("spot").unwrap();
        cx.simulate_mouse_down(spot.center(), MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(spot.center(), MouseButton::Right, Modifiers::none());
        assert!(shown(cx, "menu-open-Track"));
        let menu = cx.debug_bounds("menu-open-Track").unwrap();
        assert_eq!(menu.origin, spot.center());

        cx.simulate_keystrokes("down enter");
        cx.run_until_parked();
        assert_eq!(ran(&host, cx), ["three"]);
        assert!(!shown(cx, "menu-open-Track"));
        assert!(host_focused(&host, cx));
    }
}
