//! A short message at the bottom of the window that fades in and away.

use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, Context, IntoElement, Render, Role, SharedString, Task,
    TestSupportExt as _, Window, div, ease_out_quint, prelude::*, px,
};

use crate::theme::palette;

const FADE: Duration = Duration::from_millis(140);
/// No message is shown shorter than this.
const SHORTEST: Duration = Duration::from_millis(800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Hidden,
    Shown,
    Leaving,
}

pub struct Toast {
    text: SharedString,
    phase: Phase,
    /// Counts the messages, so that each one is faded in anew.
    number: usize,
    timer: Option<Task<()>>,
}

impl Default for Toast {
    fn default() -> Self {
        Self {
            text: SharedString::default(),
            phase: Phase::Hidden,
            number: 0,
            timer: None,
        }
    }
}

impl Toast {
    pub fn show(&mut self, text: impl Into<SharedString>, time: Duration, cx: &mut Context<Self>) {
        self.text = text.into();
        tracing::debug!(text = %self.text, "Toast");
        self.phase = Phase::Shown;
        self.number += 1;
        let executor = cx.background_executor().clone();
        self.timer = Some(cx.spawn(async move |this, cx| {
            executor.timer(time.max(SHORTEST)).await;
            // Both fail only when the window is gone.
            let _ = this.update(cx, |this, cx| this.enter(Phase::Leaving, cx));
            executor.timer(FADE).await;
            let _ = this.update(cx, |this, cx| this.enter(Phase::Hidden, cx));
        }));
        cx.notify();
    }

    fn enter(&mut self, phase: Phase, cx: &mut Context<Self>) {
        self.phase = phase;
        cx.notify();
    }

    /// The message on the screen.
    #[must_use]
    pub fn message(&self) -> Option<&str> {
        (self.phase != Phase::Hidden).then_some(&self.text)
    }
}

impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        if self.phase == Phase::Hidden {
            return div().into_any_element();
        }
        let leaving = self.phase == Phase::Leaving;
        let fade = Animation::new(FADE).with_easing(ease_out_quint());
        div()
            .id("toast")
            .test_support()
            .role(Role::Status)
            .aria_label(self.text.clone())
            .min_w(px(120.0))
            .max_w(px(520.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(p.border_strong)
            .bg(p.card)
            .text_color(p.text)
            .text_center()
            .child(self.text.clone())
            .with_animation(
                (if leaving { "toast-out" } else { "toast-in" }, self.number),
                fade,
                move |toast, progress| {
                    toast.opacity(if leaving { 1.0 - progress } else { progress })
                },
            )
            .into_any_element()
    }
}
