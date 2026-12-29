use rune::tok::{self, TextStyle, motion, type_};
use rune::{AppSpec, Cx, El, col, el, row, text};

const WINDOW_SIZE: (f32, f32) = (640.0, 420.0);
const APPEARANCE_SWITCH: &str = "home/appearance-switch";

#[cfg(debug_assertions)]
use thread_desktop::{
    api::{Client, Error},
    config::Backend,
};

#[cfg(debug_assertions)]
#[derive(Default, PartialEq, Debug)]
enum Connection {
    #[default]
    Idle,
    Loading,
    Ready,
    Failed(Error),
}

#[derive(Default)]
pub(super) struct State {
    dark: bool,
    #[cfg(debug_assertions)]
    client: Option<Client>,
    #[cfg(debug_assertions)]
    connection: Connection,
    #[cfg(debug_assertions)]
    readiness: rune::Latest<Result<(), Error>>,
}

pub(super) fn spec() -> AppSpec<State> {
    AppSpec {
        scenes: &[("dark", |state| state.dark = true)],
        #[cfg(debug_assertions)]
        setup: Some(|state, waker| state.readiness.set_waker(waker)),
        #[cfg(debug_assertions)]
        poll: Some(|state, _, _| state.apply_readiness()),
        ..AppSpec::new("Thread", WINDOW_SIZE, State::default, view)
    }
}

#[cfg(debug_assertions)]
impl State {
    fn check_backend(&mut self) {
        if self.connection == Connection::Loading {
            return;
        }
        if let Some(client) = self.client.clone() {
            self.connection = Connection::Loading;
            self.readiness.request(client, |client| client.ready());
        }
    }

    fn apply_readiness(&mut self) -> bool {
        let Some(result) = self.readiness.take() else {
            return false;
        };
        self.connection = match result {
            Ok(()) => Connection::Ready,
            Err(error) => Connection::Failed(error),
        };
        true
    }
}

#[cfg(debug_assertions)]
pub(super) fn development_app() -> Result<rune::App<State>, thread_desktop::config::InvalidBackend>
{
    let client = Backend::from_env()?.map(Client::new);
    Ok(spec().with_state(State {
        client,
        ..State::default()
    }))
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
        .cursor(rune::Cursor::Pointer)
        .on_press(|state: &mut State| state.dark = !state.dark)
        .child(knob);

    let home = col()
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
        );
    #[cfg(debug_assertions)]
    if state.client.is_some() {
        let label = match state.connection {
            Connection::Idle => "Check backend",
            Connection::Loading => "Checking backend…",
            Connection::Ready => "Backend ready. Check again",
            Connection::Failed(Error::Problem(503)) => "Backend not ready. Retry",
            Connection::Failed(Error::Timeout) => "Request timed out. Retry",
            Connection::Failed(Error::Network) => "Connection failed. Retry",
            Connection::Failed(_) => "Unexpected response. Retry",
        };
        return home.child(
            row()
                .key("home/check-backend")
                .role("button")
                .label(label)
                .focusable(true)
                .disabled(state.connection == Connection::Loading)
                .focus_ring(2.0, 2.0, tok::accent(0, state.dark))
                .h(32.0)
                .px(14.0)
                .center()
                .radius(8.0)
                .fill(theme.card)
                .border(1.0, theme.card_border)
                .cursor(rune::Cursor::Pointer)
                .on_press(State::check_backend)
                .child(text(label).font(type_::LABEL).color(theme.text)),
        );
    }
    home
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Runtime};

    fn start() -> Runtime<State> {
        start_with(State::default())
    }

    fn start_with(state: State) -> Runtime<State> {
        let mut runtime = Runtime::new(
            state,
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

    #[cfg(debug_assertions)]
    #[test]
    fn delayed_readiness_does_not_block_input_and_wakes_the_view() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{Arc, mpsc},
            thread,
            time::Duration,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let backend = format!("http://{}", listener.local_addr().unwrap())
            .parse()
            .unwrap();
        let (started, pending) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let (wake, notified) = mpsc::channel();
        let deadline = Duration::from_secs(3);
        let server = thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut bytes = [0; 1024];
            assert!(socket.read(&mut bytes).unwrap() > 0);
            started.send(()).unwrap();
            wait.recv_timeout(deadline).unwrap();
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"status\":\"ok\"}").unwrap();
        });
        let mut rt = start_with(State {
            client: Some(Client::new(backend)),
            ..State::default()
        });
        spec().setup.unwrap()(
            &mut rt.state,
            Arc::new(move || {
                let _ = wake.send(());
            }),
        );
        rt.frame(0.01);
        let (x, y) = rt.find("home/check-backend").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.02);
        pending.recv_timeout(deadline).unwrap();
        assert_eq!(rt.state.connection, Connection::Loading);
        let (x, y) = rt.find(APPEARANCE_SWITCH).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.03);
        assert!(rt.state.dark && rt.state.readiness.is_pending());
        release.send(()).unwrap();
        notified.recv_timeout(deadline).unwrap();
        assert!(rt.state.apply_readiness());
        assert_eq!(rt.state.connection, Connection::Ready);
        assert!(!rt.state.apply_readiness());
        server.join().unwrap();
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
