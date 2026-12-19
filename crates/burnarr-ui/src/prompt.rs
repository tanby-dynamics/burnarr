//! `window.prompt(..)` drawn in the Burnarr design: [`install_prompts`]
//! makes every prompt a small dialog (wider with three answers) over a
//! [`ModalOverlay`].

use gpui::{
    App, Context, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement,
    ParentElement, PromptButton, PromptHandle, PromptLevel, PromptResponse, Render,
    RenderablePromptHandle, SharedString, Styled, Window, div, prelude::*,
};

use crate::{
    Button, Dialog, DialogTone, Icon, ModalOverlay,
    tokens::{color, typography},
};

/// How a button looks in a prompt's footer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerStyle {
    Primary,
    Secondary,
    Danger,
}

/// Where a prompt's answers go and which keys reach them, worked out from
/// the level and the buttons passed to `window.prompt`.
///
/// The `Ok` button is the primary action, rightmost; the rest keep their
/// order before it. Escape answers the `Cancel` button. A prompt with one
/// button treats it as both. At `Critical` level, a prompt that can be
/// cancelled is a destructive confirm: its action is red and Cancel gets
/// the first focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrangement {
    /// Answer indexes, left to right, with how each is drawn.
    pub footer: Vec<(usize, AnswerStyle)>,
    /// The answer Escape gives, if any.
    pub escape: Option<usize>,
    /// The answer whose button has focus when the prompt opens.
    pub first_focus: usize,
}

impl Arrangement {
    pub fn new(level: PromptLevel, buttons: &[PromptButton]) -> Self {
        let single = (buttons.len() == 1).then_some(0);
        let primary = buttons
            .iter()
            .position(|b| matches!(b, PromptButton::Ok(_)))
            .or(single);
        let escape = buttons.iter().position(PromptButton::is_cancel).or(single);
        let destructive = level == PromptLevel::Critical && escape.is_some() && escape != primary;
        let mut footer: Vec<_> = (0..buttons.len())
            .filter(|&ix| Some(ix) != primary)
            .map(|ix| (ix, AnswerStyle::Secondary))
            .collect();
        if let Some(primary) = primary {
            let style = if destructive {
                AnswerStyle::Danger
            } else {
                AnswerStyle::Primary
            };
            footer.push((primary, style));
        }
        let first_focus = if destructive { escape } else { primary }
            .or(escape)
            .unwrap_or(0);
        Self {
            footer,
            escape,
            first_focus,
        }
    }
}

/// Makes `window.prompt(..)` draw Burnarr's prompt instead of the system's
/// message box. [`crate::init`] calls this; tests call it themselves.
pub fn install_prompts(cx: &mut App) {
    cx.set_prompt_builder(build_prompt);
}

fn build_prompt(
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    buttons: &[PromptButton],
    handle: PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> RenderablePromptHandle {
    let view = cx.new(|cx| PromptView::new(level, message, detail, buttons, cx));
    handle.with_view(view, window, cx)
}

/// A prompt: a small dialog with the question as its title, the detail as
/// its body and the answers in its footer.
pub struct PromptView {
    level: PromptLevel,
    message: SharedString,
    detail: Option<SharedString>,
    labels: Vec<SharedString>,
    arrangement: Arrangement,
    /// One per answer, in answer order.
    focus: Vec<FocusHandle>,
}

impl PromptView {
    fn new(
        level: PromptLevel,
        message: &str,
        detail: Option<&str>,
        buttons: &[PromptButton],
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            level,
            message: message.to_owned().into(),
            detail: detail
                .filter(|d| !d.is_empty())
                .map(|d| d.to_owned().into()),
            labels: buttons.iter().map(|b| b.label().clone()).collect(),
            arrangement: Arrangement::new(level, buttons),
            focus: buttons.iter().map(|_| cx.focus_handle()).collect(),
        }
    }
}

impl EventEmitter<PromptResponse> for PromptView {}

impl Focusable for PromptView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.focus.get(self.arrangement.first_focus) {
            Some(handle) => handle.clone(),
            None => cx.focus_handle(),
        }
    }
}

impl Render for PromptView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (tone, icon) = match self.level {
            PromptLevel::Info => (DialogTone::Default, Icon::Info),
            PromptLevel::Warning => (DialogTone::Default, Icon::Warn),
            PromptLevel::Critical => (DialogTone::Danger, Icon::Error),
        };
        let message = self.message.to_string();
        let mut dialog = Dialog::new(self.message.clone())
            .map(|dialog| match self.labels.len() {
                0..=2 => dialog.small(),
                _ => dialog.medium(),
            })
            .tone(tone)
            .icon(icon)
            .title_selector(format!("prompt: {message}"));
        if let Some(detail) = self.detail.clone() {
            let selector = format!("prompt-detail: {detail}");
            dialog = dialog.child(
                typography::BODY
                    .apply(div())
                    .debug_selector(move || selector)
                    .text_color(color::TEXT_BODY)
                    .child(detail),
            );
        }
        for &(ix, style) in &self.arrangement.footer {
            let label = self.labels[ix].clone();
            let id = SharedString::from(format!("prompt-answer-{ix}"));
            let button = match style {
                AnswerStyle::Primary => Button::primary(id, label.clone()),
                AnswerStyle::Secondary => Button::secondary(id, label.clone()),
                AnswerStyle::Danger => Button::danger(id, label.clone()),
            }
            .focus(&self.focus[ix])
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(PromptResponse(ix));
                cx.stop_propagation();
            }));
            dialog = dialog.action(
                div()
                    .debug_selector(move || format!("prompt-{label}"))
                    .child(button),
            );
        }
        let order = self
            .arrangement
            .footer
            .iter()
            .map(|&(ix, _)| self.focus[ix].clone())
            .collect();
        let escape = self.arrangement.escape;
        let view = cx.entity().downgrade();
        ModalOverlay::new("prompt")
            .focus_order(order)
            .on_dismiss(move |_, cx| {
                if let Some(ix) = escape {
                    view.update(cx, |_, cx| cx.emit(PromptResponse(ix))).ok();
                }
            })
            .child(dialog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use AnswerStyle::*;

    fn save_prompt() -> Vec<PromptButton> {
        vec![
            PromptButton::ok("Save"),
            PromptButton::new("Don't save"),
            PromptButton::cancel("Cancel"),
        ]
    }

    #[test]
    fn the_ok_answer_is_primary_and_rightmost_and_escape_cancels() {
        let arrangement = Arrangement::new(PromptLevel::Warning, &save_prompt());
        assert_eq!(
            arrangement,
            Arrangement {
                footer: vec![(1, Secondary), (2, Secondary), (0, Primary)],
                escape: Some(2),
                first_focus: 0,
            }
        );
    }

    #[test]
    fn a_critical_confirm_has_a_red_action_and_focuses_cancel() {
        let buttons = [
            PromptButton::ok("Stop and close"),
            PromptButton::cancel("Keep burning"),
        ];
        let arrangement = Arrangement::new(PromptLevel::Critical, &buttons);
        assert_eq!(arrangement.footer, [(1, Secondary), (0, Danger)]);
        assert_eq!(arrangement.first_focus, 1);
    }

    #[test]
    fn a_lone_button_is_primary_and_escape_answers_it_even_when_critical() {
        let arrangement = Arrangement::new(PromptLevel::Critical, &["OK".into()]);
        assert_eq!(
            arrangement,
            Arrangement {
                footer: vec![(0, Primary)],
                escape: Some(0),
                first_focus: 0,
            }
        );
    }

    #[test]
    fn without_ok_or_cancel_nothing_is_primary_and_escape_does_nothing() {
        let buttons: [PromptButton; 2] = ["Keep".into(), "Discard".into()];
        let arrangement = Arrangement::new(PromptLevel::Info, &buttons);
        assert_eq!(arrangement.footer, [(0, Secondary), (1, Secondary)]);
        assert_eq!(arrangement.escape, None);
        assert_eq!(arrangement.first_focus, 0);
    }

    mod drawn {
        use std::cell::RefCell;
        use std::rc::Rc;

        use gpui::{KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext};

        use super::*;
        use crate::bind_modal_keys;

        /// An empty window to prompt from.
        struct Host;

        impl Render for Host {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().size_full()
            }
        }

        /// Opens a window and asks the save question in it; the answer lands
        /// in the returned cell.
        fn ask(cx: &mut TestAppContext) -> (Rc<RefCell<Option<usize>>>, &mut VisualTestContext) {
            cx.update(|cx| {
                bind_modal_keys(cx);
                install_prompts(cx);
            });
            let (_, cx) = cx.add_window_view(|_, _| Host);
            let answer = Rc::new(RefCell::new(None));
            let slot = answer.clone();
            cx.update(|window, cx| {
                let rx = window.prompt(
                    PromptLevel::Warning,
                    "Save changes to Summer mix?",
                    None,
                    &save_prompt(),
                    cx,
                );
                cx.spawn(async move |_| *slot.borrow_mut() = rx.await.ok())
                    .detach();
            });
            cx.run_until_parked();
            (answer, cx)
        }

        /// Enter, down and up: a focused button clicks on the key's release.
        fn press_enter(cx: &mut VisualTestContext) {
            cx.simulate_keystrokes("enter");
            cx.simulate_event(KeyUpEvent {
                keystroke: Keystroke::parse("enter").unwrap(),
            });
        }

        fn is_open(cx: &mut VisualTestContext) -> bool {
            cx.update(|window, _| window.has_active_prompt())
        }

        #[gpui::test]
        fn the_question_is_drawn_as_the_title_with_its_answers(cx: &mut TestAppContext) {
            let (answer, cx) = ask(cx);
            assert!(is_open(cx));
            assert!(
                cx.debug_bounds("prompt: Save changes to Summer mix?")
                    .is_some()
            );
            let save = cx.debug_bounds("prompt-Save").expect("Save");
            let dont = cx.debug_bounds("prompt-Don't save").expect("Don't save");
            assert!(dont.right() < save.left(), "Save is rightmost");

            cx.simulate_click(dont.center(), Modifiers::none());
            cx.run_until_parked();
            assert_eq!(*answer.borrow(), Some(1));
            assert!(!is_open(cx));
        }

        #[gpui::test]
        fn answers_too_wide_for_one_row_stay_inside_the_dialog(cx: &mut TestAppContext) {
            cx.update(install_prompts);
            let (_, cx) = cx.add_window_view(|_, _| Host);
            cx.simulate_resize(gpui::size(gpui::px(960.), gpui::px(640.)));
            const ANSWERS: [&str; 3] = [
                "A first answer with a very long label",
                "A second answer with a very long label",
                "A third answer with a very long label",
            ];
            cx.update(|window, cx| {
                drop(window.prompt(PromptLevel::Info, "Which?", None, &ANSWERS, cx))
            });
            cx.run_until_parked();
            let dialog = cx.debug_bounds("dialog").expect("dialog");
            assert_eq!(dialog.size.width, gpui::px(560.));
            for answer in ANSWERS {
                let selector: &'static str = Box::leak(format!("prompt-{answer}").into());
                let button = cx.debug_bounds(selector).expect(selector);
                assert!(button.left() >= dialog.left() + gpui::px(28.), "{button:?}");
                assert!(
                    button.right() <= dialog.right() - gpui::px(28.),
                    "{button:?}"
                );
                assert!(button.bottom() <= dialog.bottom(), "{button:?}");
            }
        }

        #[gpui::test]
        fn enter_gives_the_primary_answer_it_has_focus_first(cx: &mut TestAppContext) {
            let (answer, cx) = ask(cx);
            press_enter(cx);
            cx.run_until_parked();
            assert_eq!(*answer.borrow(), Some(0));
        }

        #[gpui::test]
        fn escape_cancels(cx: &mut TestAppContext) {
            let (answer, cx) = ask(cx);
            cx.simulate_keystrokes("escape");
            cx.run_until_parked();
            assert_eq!(*answer.borrow(), Some(2));
            assert!(!is_open(cx));
        }

        #[gpui::test]
        fn tab_goes_round_the_answers_and_stays_in_the_prompt(cx: &mut TestAppContext) {
            let (answer, cx) = ask(cx);
            // Save → Don't save → Cancel → Save → Don't save.
            cx.simulate_keystrokes("tab tab tab tab");
            press_enter(cx);
            cx.run_until_parked();
            assert_eq!(*answer.borrow(), Some(1));
        }

        /// A window whose title bar strip and body count their clicks.
        #[derive(Default)]
        struct Clicks {
            bar: usize,
            body: usize,
        }

        impl Render for Clicks {
            fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
                div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("bar")
                            .flex_none()
                            .h(crate::tokens::size::TARGET_MIN)
                            .on_click(cx.listener(|this, _, _, _| this.bar += 1)),
                    )
                    .child(
                        div()
                            .id("body")
                            .flex_1()
                            .on_click(cx.listener(|this, _, _, _| this.body += 1)),
                    )
            }
        }

        #[gpui::test]
        fn the_title_bar_stays_usable_and_the_rest_is_blocked(cx: &mut TestAppContext) {
            cx.update(install_prompts);
            let (view, cx) = cx.add_window_view(|_, _| Clicks::default());
            cx.update(|window, cx| drop(window.prompt(PromptLevel::Info, "Hi", None, &["OK"], cx)));
            cx.run_until_parked();

            cx.simulate_click(gpui::point(gpui::px(5.), gpui::px(5.)), Modifiers::none());
            cx.simulate_click(gpui::point(gpui::px(5.), gpui::px(200.)), Modifiers::none());

            view.read_with(cx, |clicks, _| {
                assert_eq!((clicks.bar, clicks.body), (1, 0));
            });
        }

        #[gpui::test]
        fn shift_tab_goes_round_backwards(cx: &mut TestAppContext) {
            let (answer, cx) = ask(cx);
            cx.simulate_keystrokes("shift-tab");
            press_enter(cx);
            cx.run_until_parked();
            assert_eq!(*answer.borrow(), Some(2));
        }
    }
}
