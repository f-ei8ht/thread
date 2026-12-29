use rune::{
    App, AppSpec, Cx, El, Latest, ScrollSpec, TextEdit, col, el, row, text, text_input,
    tok::{self, type_},
};
use thread_desktop::{
    api::{Client, Error, Session, Token, User},
    config::Backend,
    credentials::Credentials,
};
use zeroize::{Zeroize, Zeroizing};

struct Account {
    token: Token,
    user: User,
    saved: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Settings,
    Sessions,
}
#[derive(Clone, Copy)]
enum Pending {
    Initialize,
    Restore,
    Register,
    SignIn,
    Sessions,
    SignOut,
}
enum Screen {
    Starting,
    Busy(Pending),
    SignedOut,
    RestoreFailed,
    StorageFailed,
    SaveFailed(Account),
    SignedIn(Account),
}
#[derive(Clone)]
enum Confirm {
    All,
    Revoke(String, bool),
    Local,
}
pub(super) struct State {
    client: Client,
    store: Credentials,
    result: Latest<Done>,
    screen: Screen,
    register: bool,
    email: TextEdit,
    name: TextEdit,
    password: TextEdit,
    confirm_password: TextEdit,
    notice: &'static str,
    logout_failed: bool,
    page: Page,
    sessions: Option<Vec<Session>>,
    confirm: Option<Confirm>,
}
impl Drop for State {
    fn drop(&mut self) {
        self.password.text.zeroize();
        self.confirm_password.text.zeroize();
    }
}

enum Done {
    NoSession,
    RestoreFailed,
    StorageFailed,
    Registered,
    Failure(Error),
    SignedIn(Account),
    SaveFailed(Account),
    Active(Account, Result<Vec<Session>, Error>),
    ActionFailed(Account, Error),
    SignedOut(bool),
    LocalFailed,
}
fn unauthorized(error: Error) -> bool {
    matches!(error, Error::Http(401) | Error::Problem(401))
}
fn message(error: Error) -> &'static str {
    match error {
        Error::Problem(401) | Error::Http(401) => "Email or password is incorrect.",
        Error::Problem(409) | Error::Http(409) => "That email is already registered.",
        Error::Problem(422) | Error::Http(422) => "Check the fields and try again.",
        Error::Problem(429) | Error::Http(429) => "Too many attempts. Wait a minute and try again.",
        Error::Timeout => "The request timed out. Try again.",
        Error::Network | Error::Problem(503) | Error::Http(503) => {
            "Thread could not reach a ready server. Try again."
        }
        _ => "Thread received an unexpected response. Try again.",
    }
}
fn input(secure: bool) -> TextEdit {
    let mut value = TextEdit::default();
    value.set_single_line(true);
    if secure { value.secure() } else { value }
}

impl State {
    fn new(backend: Backend) -> Self {
        Self {
            store: Credentials::new(backend.clone()),
            client: Client::new(backend),
            result: Latest::default(),
            screen: Screen::Starting,
            register: false,
            email: input(false),
            name: input(false),
            password: input(true),
            confirm_password: input(true),
            notice: "",
            logout_failed: false,
            page: Page::Home,
            sessions: None,
            confirm: None,
        }
    }
    fn wipe(&mut self) {
        self.password.text.zeroize();
        self.confirm_password.text.zeroize();
        self.password = input(true);
        self.confirm_password = input(true);
    }
    fn restore(&mut self, initial: bool) {
        self.screen = Screen::Busy(if initial {
            Pending::Initialize
        } else {
            Pending::Restore
        });
        self.result.request(
            (self.store.clone(), self.client.clone()),
            |(store, client)| match store.load() {
                Ok(None) => Done::NoSession,
                Err(_) => Done::StorageFailed,
                Ok(Some(token)) => match client.me(&token) {
                    Ok(user) => Done::SignedIn(Account {
                        token,
                        user,
                        saved: true,
                    }),
                    Err(error) if unauthorized(error) => Done::SignedOut(store.clear().is_err()),
                    Err(_) => Done::RestoreFailed,
                },
            },
        );
    }
    fn submit(&mut self) {
        if !matches!(self.screen, Screen::SignedOut) {
            return;
        }
        let email = self.email.text.trim().to_owned();
        let name = self.name.text.trim().to_owned();
        let secret = &self.password.text;
        if email.is_empty() || !email.contains('@') || secret.is_empty() {
            self.notice = "Enter an email and password.";
            return;
        }
        if secret.len() > 512 {
            self.notice = "The password is too long.";
            return;
        }
        if self.register {
            if !(1..=80).contains(&name.chars().count()) || name.chars().any(char::is_control) {
                self.notice = "Enter a display name of 1 to 80 characters.";
                return;
            }
            if !(15..=128).contains(&secret.chars().count()) {
                self.notice = "Use 15 to 128 characters for your password.";
                return;
            }
            if *secret != self.confirm_password.text {
                self.notice = "Passwords do not match.";
                return;
            }
        }
        let secret = Zeroizing::new(std::mem::take(&mut self.password.text));
        self.wipe();
        self.notice = "";
        let registering = self.register;
        self.screen = Screen::Busy(if registering {
            Pending::Register
        } else {
            Pending::SignIn
        });
        self.result.request(
            (self.client.clone(), self.store.clone()),
            move |(client, store)| {
                if registering {
                    return client
                        .register(&email, &secret, &name)
                        .map_or_else(Done::Failure, |_| Done::Registered);
                }
                match client.sign_in(&email, &secret) {
                    Ok((token, user)) => {
                        let saved = store.save(&token).is_ok();
                        let account = Account { token, user, saved };
                        if saved {
                            Done::SignedIn(account)
                        } else {
                            Done::SaveFailed(account)
                        }
                    }
                    Err(error) => Done::Failure(error),
                }
            },
        );
    }
    fn take_account(&mut self, pending: Pending) -> Option<Account> {
        if !matches!(self.screen, Screen::SignedIn(_) | Screen::SaveFailed(_)) {
            return None;
        }
        match std::mem::replace(&mut self.screen, Screen::Busy(pending)) {
            Screen::SignedIn(account) | Screen::SaveFailed(account) => Some(account),
            _ => unreachable!(),
        }
    }
    fn list(&mut self) {
        let Some(account) = self.take_account(Pending::Sessions) else {
            return;
        };
        self.page = Page::Sessions;
        self.notice = "";
        self.result.request(
            (self.client.clone(), self.store.clone(), account),
            |(client, store, account)| {
                let result = client.sessions(&account.token);
                if result.as_ref().is_err_and(|e| unauthorized(*e)) {
                    Done::SignedOut(account.saved && store.clear().is_err())
                } else {
                    Done::Active(account, result)
                }
            },
        );
    }
    fn action(&mut self, action: Option<Confirm>) {
        let Some(account) = self.take_account(Pending::SignOut) else {
            return;
        };
        self.confirm = None;
        self.result.request(
            (self.client.clone(), self.store.clone(), account),
            move |(client, store, account)| {
                if matches!(action, Some(Confirm::Local)) {
                    return if account.saved && store.clear().is_err() {
                        Done::LocalFailed
                    } else {
                        Done::NoSession
                    };
                }
                let (result, current) = match action {
                    Some(Confirm::Revoke(ref id, current)) => {
                        (client.revoke(&account.token, id), current)
                    }
                    Some(Confirm::All) => (client.logout(&account.token, true), true),
                    _ => (client.logout(&account.token, false), true),
                };
                match result {
                    Err(e) if unauthorized(e) => {
                        Done::SignedOut(account.saved && store.clear().is_err())
                    }
                    Ok(()) if current => Done::SignedOut(account.saved && store.clear().is_err()),
                    Ok(()) | Err(Error::Problem(404) | Error::Http(404))
                        if matches!(action, Some(Confirm::Revoke(..))) =>
                    {
                        let result = client.sessions(&account.token);
                        if result.as_ref().is_err_and(|e| unauthorized(*e)) {
                            Done::SignedOut(account.saved && store.clear().is_err())
                        } else {
                            Done::Active(account, result)
                        }
                    }
                    Err(e) => Done::ActionFailed(account, e),
                    Ok(()) => Done::SignedOut(account.saved && store.clear().is_err()),
                }
            },
        );
    }
    fn forget(&mut self) {
        self.screen = Screen::Busy(Pending::SignOut);
        self.result.request(self.store.clone(), |store| {
            if store.clear().is_ok() {
                Done::NoSession
            } else {
                Done::LocalFailed
            }
        });
    }
    fn poll(&mut self) -> bool {
        let Some(done) = self.result.take() else {
            return false;
        };
        self.apply_result(done);
        true
    }

    fn apply_result(&mut self, done: Done) {
        self.logout_failed = false;
        self.screen = match done {
            Done::NoSession => {
                self.notice = "";
                self.register = false;
                Screen::SignedOut
            }
            Done::LocalFailed => {
                self.notice = "Could not remove the saved credential. Remove it in your system keyring before restarting.";
                self.register = false;
                Screen::SignedOut
            }
            Done::SignedOut(failed) => {
                self.notice = if failed {
                    "Session ended, but the saved credential could not be removed."
                } else {
                    "Session ended. Sign in to continue."
                };
                self.register = false;
                self.sessions = None;
                Screen::SignedOut
            }
            Done::RestoreFailed => Screen::RestoreFailed,
            Done::StorageFailed => Screen::StorageFailed,
            Done::Registered => {
                self.register = false;
                self.notice = "Account created. Sign in to continue.";
                Screen::SignedOut
            }
            Done::Failure(error) => {
                self.notice = message(error);
                Screen::SignedOut
            }
            Done::SignedIn(account) => {
                self.page = Page::Home;
                self.notice = "";
                self.sessions = None;
                Screen::SignedIn(account)
            }
            Done::SaveFailed(account) => Screen::SaveFailed(account),
            Done::Active(account, result) => {
                match result {
                    Ok(list) => {
                        self.sessions = Some(list);
                        self.notice = "";
                    }
                    Err(error) => self.notice = message(error),
                };
                Screen::SignedIn(account)
            }
            Done::ActionFailed(account, error) => {
                self.notice = message(error);
                self.logout_failed = true;
                Screen::SignedIn(account)
            }
        };
    }
}

pub fn app(backend: Backend) -> App<State> {
    let mut spec = AppSpec::without_init("Thread", (900., 640.), view);
    spec.min_size = Some((620., 560.));
    spec.setup = Some(|s, wake| {
        s.result.set_waker(wake);
        s.restore(true);
    });
    spec.poll = Some(|s, _, _| s.poll());
    spec.with_state(State::new(backend))
        .settle_ready(std::time::Duration::from_secs(10), |s| {
            !matches!(s.screen, Screen::Starting | Screen::Busy(_))
        })
}

fn button(
    key: impl Into<String>,
    title: &'static str,
    primary: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let t = tok::theme(true);
    row()
        .key(key.into())
        .role("button")
        .label(title)
        .focusable(true)
        .focus_ring(2., 2., tok::accent(0, true))
        .h(36.)
        .px(12.)
        .center()
        .radius(7.)
        .fill(if primary {
            tok::accent(0, true)
        } else {
            t.card
        })
        .border(1., t.card_border)
        .cursor(rune::Cursor::Pointer)
        .on_press(action)
        .child(text(title).font(type_::LABEL).color(t.text))
}
fn title(value: &str) -> El {
    text(value).font(type_::TITLE).color(tok::theme(true).text)
}
fn note(value: &str) -> El {
    text(value)
        .font(type_::BODY)
        .color(tok::theme(true).text_secondary)
}
static EYE: rune::Icon = rune::Icon {
    name: "password-eye",
    view: 256.0,
    body: include_str!("../assets/icons/phosphor/eye.svg.inc"),
};
static EYE_OFF: rune::Icon = rune::Icon {
    name: "password-eye-off",
    view: 256.0,
    body: include_str!("../assets/icons/phosphor/eye-slash.svg.inc"),
};

fn field(
    key: &'static str,
    label: &'static str,
    data: &TextEdit,
    edit: fn(&mut State) -> &mut TextEdit,
) -> El {
    let t = tok::theme(true);
    const FIELD_HEIGHT: f32 = 40.0;
    let input = text_input(data, rune::tok::TextStyle::new(14.0, 400.0).lh(20.0))
        .single_line()
        .align_y(rune::Align::Center)
        .caret_style(rune::CaretStyle::default().width(2.0))
        .key(key)
        .label(label)
        .color(t.text)
        .grow(1.)
        .shrink()
        .h(FIELD_HEIGHT)
        .px(12.)
        .radius(7.)
        .fill(t.card)
        .border(1., t.card_border)
        .focus_ring(2., 2., tok::accent(0, true))
        .on_edit(edit)
        .on_submit(|s: &mut State, _| s.submit());
    let mut control = row().w_full().gap(6.).child(input);
    if key == "auth/password" || key == "auth/confirm-password" {
        let revealed = data.is_revealed();
        let glyph = if revealed { &EYE_OFF } else { &EYE };
        let action = match (key, revealed) {
            ("auth/confirm-password", true) => "Hide password confirmation",
            ("auth/confirm-password", false) => "Show password confirmation",
            (_, true) => "Hide password",
            (_, false) => "Show password",
        };
        control = control.child(
            row()
                .key(format!("{key}/visibility"))
                .role("button")
                .label(action)
                .focusable(true)
                .focus_ring(2., 2., tok::accent(0, true))
                .size(FIELD_HEIGHT, FIELD_HEIGHT)
                .center()
                .radius(7.)
                .fill(t.card)
                .border(1., t.card_border)
                .cursor(rune::Cursor::Pointer)
                .on_press(move |s: &mut State| {
                    let field = edit(s);
                    field.set_revealed(!field.is_revealed());
                })
                .child(rune::icon(glyph, 18.).color(t.text_secondary)),
        );
    }
    col()
        .gap(6.)
        .child(text(label).font(type_::LABEL).color(t.text))
        .child(control)
}
fn view(s: &State, _: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    let root = col().w_full().h_full().fill(t.bg);
    if let Screen::SignedIn(account) = &s.screen {
        return root.child(shell(s, account));
    }
    let mut panel = col().w(360.).gap(12.);
    let screen = match &s.screen {
        Screen::Starting => panel.child(title("Starting Thread")),
        Screen::Busy(stage) => panel.child(title(match stage { Pending::Initialize => "Checking saved credentials", Pending::Restore => "Restoring session", Pending::Register => "Creating account", Pending::SignIn => "Signing in", Pending::Sessions => "Checking sessions", Pending::SignOut => "Ending session" })),
        Screen::RestoreFailed => panel.child(title("Could not restore session")).child(note("Retry to keep your saved credential. Removing it here does not revoke the remote session.")).child(button("auth/retry", "Retry", true, |s| s.restore(false))).child(button("auth/forget", "Remove saved session", false, State::forget)).child(button("auth/login", "Back to sign in", false, |s| s.screen = Screen::SignedOut)),
        Screen::StorageFailed => panel.child(title("Keyring unavailable")).child(note("Unlock your system keyring to restore a session, or sign in again.")).child(button("auth/retry", "Retry", true, |s| s.restore(false))).child(button("auth/login", "Back to sign in", false, |s| s.screen = Screen::SignedOut)),
        Screen::SaveFailed(_) => panel.child(title("Session could not be saved")).child(note("Your keyring did not accept the credential. A memory-only session ends when Thread closes.")).child(button("auth/memory", "Continue in memory", true, |s| { if let Screen::SaveFailed(account) = std::mem::replace(&mut s.screen, Screen::SignedOut) { s.page = Page::Home; s.notice = ""; s.sessions = None; s.screen = Screen::SignedIn(account); } })).child(button("auth/cancel", "Revoke and return", false, |s| s.action(None))),
        Screen::SignedOut => {
            panel = panel.child(title(if s.register { "Create account" } else { "Sign in" }));
            if s.register { panel = panel.child(field("auth/name", "Display name", &s.name, |s| &mut s.name)); }
            panel = panel.child(field("auth/email", "Email", &s.email, |s| &mut s.email)).child(field("auth/password", "Password", &s.password, |s| &mut s.password));
            if s.register { panel = panel.child(field("auth/confirm-password", "Confirm password", &s.confirm_password, |s| &mut s.confirm_password)); }
            panel.child(button("auth/submit", if s.register { "Create account" } else { "Sign in" }, true, State::submit))
                .child(button("auth/switch", if s.register { "Back to sign in" } else { "Create an account" }, false, |s| { s.wipe(); s.notice = ""; s.register = !s.register; }))
                .child(note(s.notice))
        }
        Screen::SignedIn(_) => unreachable!(),
    };
    root.center().child(screen)
}
fn shell(s: &State, account: &Account) -> El {
    let t = tok::theme(true);
    let user = &account.user;
    let sidebar = col()
        .w(190.)
        .h_full()
        .padding(16.)
        .gap(9.)
        .fill(t.card)
        .child(title("Thread"))
        .child(button("nav/home", "Home", s.page == Page::Home, |s| {
            s.page = Page::Home;
            s.confirm = None;
        }))
        .child(button(
            "nav/settings",
            "Settings",
            s.page == Page::Settings,
            |s| {
                s.page = Page::Settings;
                s.confirm = None;
            },
        ))
        .child(button(
            "nav/sessions",
            "Sessions",
            s.page == Page::Sessions,
            State::list,
        ))
        .child(el().grow(1.))
        .child(note(&user.display_name))
        .child(button("nav/logout", "Sign out", false, |s| s.action(None)));
    let mut content = col()
        .grow(1.)
        .h_full()
        .padding(24.)
        .gap(12.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if let Some(action) = &s.confirm {
        content = content.child(title(match action {
            Confirm::All => "Sign out all sessions?",
            Confirm::Revoke(..) => "Revoke this session?",
            Confirm::Local => "Sign out on this device only?",
        }));
        if matches!(action, Confirm::Local) {
            content = content.child(note("The remote session may remain valid."));
        }
        let action = action.clone();
        content = content.child(
            row()
                .gap(8.)
                .child(button("confirm/yes", "Confirm", true, move |s| {
                    s.action(Some(action.clone()))
                }))
                .child(button("confirm/no", "Cancel", false, |s| s.confirm = None)),
        );
        return row().w_full().h_full().child(sidebar).child(content);
    }
    content = match s.page {
        Page::Home => content
            .child(title("Home"))
            .child(note(&format!("Welcome, {}", user.display_name)))
            .child(note("Workspace features are not available yet.")),
        Page::Settings => content
            .child(title("Settings"))
            .child(account_profile(user))
            .child(note(if account.saved {
                "Session saved in your system keyring."
            } else {
                "Memory-only session."
            })),
        Page::Sessions => {
            let mut list = content
                .child(title("Sessions"))
                .child(note("Up to 50 active sessions."))
                .child(
                    row()
                        .gap(8.)
                        .child(button("sessions/refresh", "Refresh", false, State::list))
                        .child(button(
                            "sessions/all",
                            "Sign out all sessions",
                            false,
                            |s| s.confirm = Some(Confirm::All),
                        )),
                );
            if let Some(sessions) = &s.sessions {
                if sessions.is_empty() {
                    list = list.child(note("No active sessions."));
                }
                for session in sessions {
                    let agent: String = session
                        .user_agent
                        .as_deref()
                        .unwrap_or("Unknown client")
                        .chars()
                        .filter(|c| !c.is_control())
                        .take(80)
                        .collect();
                    let current = session.current;
                    let id = session.id.clone();
                    list = list.child(
                        col()
                            .gap(5.)
                            .padding(10.)
                            .radius(7.)
                            .fill(t.card)
                            .child(note(if current {
                                "Current session"
                            } else {
                                "Other session"
                            }))
                            .child(note(&agent))
                            .child(note(&format!("Created {}", session.created_at)))
                            .child(note(&format!("Expires {}", session.expires_at)))
                            .child(button(
                                format!("sessions/{id}/revoke"),
                                "Revoke",
                                false,
                                move |s| s.confirm = Some(Confirm::Revoke(id.clone(), current)),
                            )),
                    );
                }
            }
            list
        }
    };
    if s.logout_failed {
        content = content.child(button("auth/local", "Sign out locally", false, |s| {
            s.confirm = Some(Confirm::Local)
        }));
    }
    if !s.notice.is_empty() {
        content = content.child(note(s.notice));
    }
    row().w_full().h_full().child(sidebar).child(content)
}

fn account_profile(user: &User) -> El {
    col()
        .key("profile/account")
        .gap(8.)
        .child(title("Account"))
        .child(note(&format!("Display name: {}", user.display_name)))
        .child(note(&format!("Email: {}", user.email)))
        .child(note(if user.email_verified {
            "Email verified"
        } else {
            "Email not verified"
        }))
        .child(note(&format!(
            "Account created: {}",
            user.created_at
                .split('T')
                .next()
                .unwrap_or(&user.created_at)
        )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State::new("http://127.0.0.1:8080".parse().unwrap())
    }

    #[test]
    fn registration_mismatch_stays_local_and_success_clears_the_form_mode() {
        let mut s = state();
        s.screen = Screen::SignedOut;
        s.register = true;
        s.name.text = "Fixture".into();
        s.email.text = "fixture@example.test".into();
        s.password.text = "synthetic test password".into();
        s.submit();
        assert_eq!(s.notice, "Passwords do not match.");
        assert!(!s.result.is_busy());
        s.wipe();
        s.apply_result(Done::Registered);
        assert!(!s.register && matches!(s.screen, Screen::SignedOut));
        assert!(s.password.text.is_empty() && s.confirm_password.text.is_empty());
        assert_eq!(s.email.text, "fixture@example.test");
    }

    #[test]
    fn settings_opens_the_account_profile_at_minimum_window_size() {
        let mut state = state();
        state.screen = Screen::SignedIn(Account {
            token: Token::new("A".repeat(43)).unwrap(),
            saved: true,
            user: User {
                id: "fixture".into(),
                email: "profile@example.test".into(),
                display_name: "Profile Fixture".into(),
                email_verified: false,
                created_at: "2026-12-29T12:00:00Z".into(),
            },
        });
        let mut rt = rune::Runtime::new(
            state,
            view,
            (620., 560.),
            rune::Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("profile/account").is_none());
        let (x, y) = rt.find("nav/settings").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.016);
        assert!(rt.find("profile/account").is_some());
        assert!(rt.state.page == Page::Settings);
    }

    #[test]
    fn busy_auth_does_not_submit_again() {
        let mut s = state();
        s.screen = Screen::Busy(Pending::SignIn);
        s.email.text = "fixture@example.test".into();
        s.password.text = "synthetic test password".into();
        s.submit();
        assert!(matches!(s.screen, Screen::Busy(Pending::SignIn)));
        assert!(!s.result.is_busy());
    }

    #[test]
    fn keyring_errors_and_failed_deletion_do_not_restore_authentication() {
        let mut s = state();
        s.apply_result(Done::StorageFailed);
        assert!(matches!(s.screen, Screen::StorageFailed));
        s.apply_result(Done::RestoreFailed);
        assert!(matches!(s.screen, Screen::RestoreFailed));
        s.apply_result(Done::SignedOut(true));
        assert!(matches!(s.screen, Screen::SignedOut));
        assert!(s.notice.contains("could not be removed"));
        assert!(!s.poll());
        s.apply_result(Done::LocalFailed);
        assert!(matches!(s.screen, Screen::SignedOut));
        assert!(s.notice.contains("system keyring"));
    }
}
