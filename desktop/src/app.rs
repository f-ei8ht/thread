use rune::tok::{self, TextStyle, motion, type_};
use rune::{AppSpec, Cx, El, col, el, row, text};

const WINDOW_SIZE: (f32, f32) = (640.0, 420.0);
const APPEARANCE_SWITCH: &str = "home/appearance-switch";

#[derive(Default)]
pub(super) struct State {
    dark: bool,
}

pub(super) fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: &[("dark", |state| state.dark = true)],
        ..AppSpec::new("Thread", WINDOW_SIZE, State::default, view)
    }
}

fn view(state: &State, _: &mut Cx<State>) -> El {
    let theme = tok::theme(state.dark);
    let knob = el()
        .key("home/appearance-knob")
        .size(20.0, 20.0)
        .radius(10.0)
        .fill(theme.knob)
        .absolute(if state.dark { 22.0 } else { 2.0 }, 2.0);
    let switch = el()
        .key(APPEARANCE_SWITCH)
        .role("switch")
        .label("Dark appearance")
        .checked(state.dark)
        .focusable(true)
        .focus_ring(2.0, 2.0, tok::accent(0, state.dark))
        .size(44.0, 24.0)
        .radius(12.0)
        .fill(if state.dark {
            tok::accent(0, true)
        } else {
            theme.control_off
        })
        .motion(motion::SNAPPY)
        .on_press(|state: &mut State| state.dark = !state.dark)
        .child(knob);

    col()
        .key("home")
        .w_full()
        .h_full()
        .center()
        .gap(24.0)
        .fill(theme.bg)
        .child(
            col()
                .center()
                .gap(6.0)
                .child(
                    text("Thread")
                        .font(TextStyle::new(34.0, 600.0))
                        .color(theme.text),
                )
                .child(
                    text("Desktop client")
                        .font(type_::BODY)
                        .color(theme.text_secondary),
                ),
        )
        .child(
            row()
                .center()
                .gap(12.0)
                .child(text("Dark appearance").font(type_::LABEL).color(theme.text))
                .child(switch),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Runtime};

    fn start() -> Runtime<State> {
        let mut runtime = Runtime::new(
            State::default(),
            view,
            WINDOW_SIZE,
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        runtime.frame(0.0);
        runtime
    }

    #[test]
    fn clicking_appearance_switch_toggles_dark_mode_in_both_directions() {
        let mut runtime = start();
        assert!(!runtime.state.dark);

        for expected_dark in [true, false] {
            let (x, y) = runtime.find(APPEARANCE_SWITCH).expect("appearance switch");
            runtime.pointer_down(x, y);
            runtime.pointer_up(x, y);
            runtime.frame(1.0 / 60.0);
            assert_eq!(runtime.state.dark, expected_dark);
        }
    }

    #[test]
    fn tab_and_space_operate_the_appearance_switch() {
        let mut runtime = start();
        runtime.key(KeyEvent::from(Key::Tab));
        runtime.frame(1.0 / 60.0);
        assert!(runtime.elements().iter().any(|element| {
            element.key.as_deref() == Some(APPEARANCE_SWITCH) && element.focused
        }));

        let space = KeyEvent::from(Key::Text(" ".into()));
        runtime.key(space.clone());
        runtime.key_up(space);
        runtime.frame(1.0 / 60.0);
        assert!(runtime.state.dark);
    }
}
