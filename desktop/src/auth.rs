use crate::boards::{self, BoardState};
use crate::workspaces::{self, Job, Target, Update, WorkspaceState};
use crate::{
    controls::{self, ButtonStyle},
    theme::opencode,
};
use rune::{
    App, AppSpec, Cx, El, Latest, ScrollSpec, TextEdit, col, row, text, text_input, tok::type_,
};
use thread_desktop::api::{boards::Board, workspaces::Workspace};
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
    Boards,
    Settings,
    Security,
    Sessions,
}
#[derive(Clone, Copy)]
enum Pending {
    Initialize,
    Restore,
    Register,
    SignIn,
    ProfileLoad,
    ProfileSave,
    Workspaces,
    Boards,
    PasswordChange,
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
    PasswordChange,
}
pub(super) struct State {
    client: Client,
    store: Credentials,
    result: Latest<Done>,
    screen: Screen,
    register: bool,
    field_issue: Option<FieldIssue>,
    email: TextEdit,
    name: TextEdit,
    password: TextEdit,
    confirm_password: TextEdit,
    current_password: TextEdit,
    profile_name: TextEdit,
    password_uncertain: bool,
    notice: &'static str,
    logout_failed: bool,
    page: Page,
    sessions: Option<Vec<Session>>,
    confirm: Option<Confirm>,
    pub(super) workspaces: WorkspaceState,
    pub(super) boards: BoardState,
}
impl Drop for State {
    fn drop(&mut self) {
        self.password.text.zeroize();
        self.confirm_password.text.zeroize();
        self.current_password.text.zeroize();
    }
}

type FieldIssue = (&'static str, &'static str);

struct FieldFeedback {
    submitted: Option<FieldIssue>,
    current: Option<FieldIssue>,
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
    Profile(Account, Result<User, Error>, bool),
    PasswordChanged(bool),
    PasswordFailed(Account, Error),
    Workspace(Account, Box<Update>, Vec<Board>),
    Board(Account, Box<boards::Update>),
}
fn unauthorized(error: Error) -> bool {
    matches!(error, Error::Http(401) | Error::Problem(401))
}
fn message(error: Error) -> &'static str {
    match error {
        Error::Problem(401) | Error::Http(401) => "Incorrect email or password.",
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
fn new_password_error(password: &str) -> Option<&'static str> {
    match password.chars().count() {
        0 => Some("Enter a password."),
        1..=7 => Some("Use at least 8 characters."),
        8..=128 => None,
        _ => Some("Use 128 characters or fewer."),
    }
}

fn confirmation_error(password: &str, confirmation: &str) -> Option<&'static str> {
    if confirmation.is_empty() {
        Some("Enter your password again.")
    } else if password != confirmation {
        Some("Passwords don't match.")
    } else {
        None
    }
}

pub(super) fn input(secure: bool) -> TextEdit {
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
            field_issue: None,
            email: input(false),
            name: input(false),
            password: input(true),
            confirm_password: input(true),
            current_password: input(true),
            profile_name: input(false),
            password_uncertain: false,
            notice: "",
            logout_failed: false,
            page: Page::Home,
            sessions: None,
            confirm: None,
            workspaces: WorkspaceState::default(),
            boards: BoardState::default(),
        }
    }
    fn wipe(&mut self) {
        self.field_issue = None;
        self.password.text.zeroize();
        self.confirm_password.text.zeroize();
        self.password = input(true);
        self.confirm_password = input(true);
        self.current_password.text.zeroize();
        self.current_password = input(true);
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
    fn auth_issue(&self) -> Option<FieldIssue> {
        let email = self.email.text.trim();
        let name = self.name.text.trim();
        if self.register
            && (!(1..=80).contains(&name.chars().count()) || name.chars().any(char::is_control))
        {
            return Some((
                "auth/name",
                if name.is_empty() {
                    "Enter your display name."
                } else {
                    "Use 80 characters or fewer and no control characters."
                },
            ));
        }
        let plausible_email = email.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && !domain.contains('@')
                && domain
                    .split_once('.')
                    .is_some_and(|(name, suffix)| !name.is_empty() && !suffix.is_empty())
        });
        if email.is_empty() || (self.register && !plausible_email) {
            return Some((
                "auth/email",
                if email.is_empty() {
                    "Enter your email."
                } else {
                    "Enter an email address like name@example.com."
                },
            ));
        }
        let password = &self.password.text;
        if !self.register {
            return password
                .is_empty()
                .then_some(("auth/password", "Enter your password."));
        }
        if let Some(error) = new_password_error(password) {
            return Some(("auth/password", error));
        }
        if let Some(error) = confirmation_error(password, &self.confirm_password.text) {
            return Some(("auth/confirm-password", error));
        }
        None
    }

    fn submit(&mut self) {
        if !matches!(self.screen, Screen::SignedOut) {
            return;
        }
        self.field_issue = self.auth_issue();
        self.notice = "";
        if self.field_issue.is_some() {
            return;
        }
        let email = self.email.text.trim().to_owned();
        let name = self.name.text.trim().to_owned();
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
                    Err(Error::Http(422) | Error::Problem(422)) => Done::Failure(Error::Http(401)),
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
    fn navigate(&mut self, page: Page) {
        self.wipe();
        if page != Page::Boards {
            self.boards.apply(boards::Panel::None);
        }
        self.page = page;
        self.confirm = None;
        self.notice = "";
    }

    pub(super) fn showing_workspaces(&self) -> bool {
        self.page == Page::Home
    }

    pub(super) fn clear_notice(&mut self) {
        self.notice = "";
    }

    pub(super) fn workspace_fetch(&mut self, target: Target) {
        self.workspace_job(Job::Fetch(target));
    }

    pub(super) fn workspace_job(&mut self, job: Job) {
        if !matches!(self.screen, Screen::SignedIn(_)) {
            return;
        }
        let Some(account) = self.take_account(Pending::Workspaces) else {
            return;
        };
        self.navigate(Page::Home);
        self.result.request(
            (self.client.clone(), self.store.clone(), account, job),
            |(client, store, account, job)| {
                let update = job.run(&client, &account.token);
                if update.data.as_ref().is_err_and(|e| unauthorized(*e)) {
                    return Done::SignedOut(account.saved && store.clear().is_err());
                }
                match client.starred_boards(&account.token, 0) {
                    Err(e) if unauthorized(e) => {
                        Done::SignedOut(account.saved && store.clear().is_err())
                    }
                    result => {
                        Done::Workspace(account, Box::new(update), result.unwrap_or_default())
                    }
                }
            },
        );
    }

    pub(super) fn open_board_create(&mut self, workspace: Workspace) {
        self.navigate(Page::Boards);
        self.boards.apply(boards::Panel::Create(workspace));
    }

    pub(super) fn board_fetch(&mut self, target: boards::Target, fallback: Option<String>) {
        self.board_job(boards::Job::Fetch(target), fallback);
    }

    pub(super) fn board_job(&mut self, job: boards::Job, fallback: Option<String>) {
        if !matches!(self.screen, Screen::SignedIn(_)) {
            return;
        }
        let Some(account) = self.take_account(Pending::Boards) else {
            return;
        };
        let fallback = fallback.or_else(|| self.boards.workspace_id().map(str::to_owned));
        self.navigate(Page::Boards);
        self.result.request(
            (
                self.client.clone(),
                self.store.clone(),
                account,
                job,
                fallback,
            ),
            |(client, store, account, job, fallback)| {
                let update = job.run(&client, &account.token, fallback);
                if update.panel.as_ref().is_err_and(|e| unauthorized(*e)) {
                    Done::SignedOut(account.saved && store.clear().is_err())
                } else {
                    Done::Board(account, Box::new(update))
                }
            },
        );
    }

    fn profile_valid(&self, user: &User) -> bool {
        let name = self.profile_name.text.trim();
        name != user.display_name
            && (1..=80).contains(&name.chars().count())
            && !name.chars().any(char::is_control)
    }

    fn open_profile(&mut self) {
        self.navigate(Page::Settings);
        if let Screen::SignedIn(account) = &self.screen {
            self.profile_name = input(false);
            self.profile_name
                .text
                .clone_from(&account.user.display_name);
        }
        self.request_profile(None);
    }

    fn save_profile(&mut self) {
        if self.page == Page::Settings
            && matches!(&self.screen, Screen::SignedIn(a) if self.profile_valid(&a.user))
        {
            self.request_profile(Some(self.profile_name.text.trim().to_owned()));
        }
    }

    fn request_profile(&mut self, name: Option<String>) {
        let saving = name.is_some();
        let Some(account) = self.take_account(if saving {
            Pending::ProfileSave
        } else {
            Pending::ProfileLoad
        }) else {
            return;
        };
        self.result.request(
            (self.client.clone(), self.store.clone(), account, name),
            move |(client, store, account, name)| {
                let outcome = match name {
                    Some(name) => client.update_profile(&account.token, &name),
                    None => client.me(&account.token),
                }
                .and_then(|user| {
                    if user.id == account.user.id && user.email == account.user.email {
                        Ok(user)
                    } else {
                        Err(Error::InvalidResponse)
                    }
                });
                if outcome.as_ref().is_err_and(|e| unauthorized(*e)) {
                    Done::SignedOut(account.saved && store.clear().is_err())
                } else {
                    Done::Profile(account, outcome, saving)
                }
            },
        );
    }

    fn security_issue(&self) -> Option<FieldIssue> {
        let current = &self.current_password.text;
        let new = &self.password.text;
        if current.is_empty() {
            return Some(("security/current", "Enter your current password."));
        }
        if current.len() > 512 {
            return Some((
                "security/current",
                "Check your current password and try again.",
            ));
        }
        if let Some(error) = new_password_error(new) {
            return Some(("security/new", error));
        }
        if new == current {
            return Some((
                "security/new",
                "Choose a different password from your current one.",
            ));
        }
        confirmation_error(new, &self.confirm_password.text)
            .map(|error| ("security/confirm", error))
    }

    fn password_valid(&self) -> bool {
        !self.password_uncertain && self.security_issue().is_none()
    }

    fn change_password(&mut self) {
        if self.page != Page::Security
            || !matches!(self.confirm, Some(Confirm::PasswordChange))
            || !self.password_valid()
        {
            return;
        }
        let Some(account) = self.take_account(Pending::PasswordChange) else {
            return;
        };
        self.confirm = None;
        let current = Zeroizing::new(std::mem::take(&mut self.current_password.text));
        let next = Zeroizing::new(std::mem::take(&mut self.password.text));
        self.wipe();
        self.result.request(
            (
                self.client.clone(),
                self.store.clone(),
                account,
                current,
                next,
            ),
            |(client, store, account, current, next)| match client.change_password(
                &account.token,
                &current,
                &next,
            ) {
                Ok(()) => Done::PasswordChanged(account.saved && store.clear().is_err()),
                Err(e) if unauthorized(e) => {
                    Done::SignedOut(account.saved && store.clear().is_err())
                }
                Err(e) => Done::PasswordFailed(account, e),
            },
        );
    }

    fn list(&mut self) {
        let Some(account) = self.take_account(Pending::Sessions) else {
            return;
        };
        self.navigate(Page::Sessions);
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
        self.wipe();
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
        let signed_in = matches!(done, Done::SignedIn(_));
        self.apply_result(done);
        if signed_in {
            self.workspace_fetch(Target::Home(0));
        }
        true
    }

    fn apply_result(&mut self, done: Done) {
        self.logout_failed = false;
        if matches!(
            done,
            Done::NoSession | Done::LocalFailed | Done::SignedOut(_) | Done::PasswordChanged(_)
        ) {
            self.navigate(Page::Home);
            self.register = false;
            self.sessions = None;
            self.profile_name = input(false);
            self.workspaces = WorkspaceState::default();
            self.boards = BoardState::default();
            self.password_uncertain = false;
        }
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
                Screen::SignedOut
            }
            Done::Board(account, update) => {
                if let Some(stars) = update.stars {
                    self.boards.stars = stars;
                }
                match update.panel {
                    Ok(panel) => {
                        self.boards.apply(panel);
                        self.notice = update.notice;
                    }
                    Err(error) => {
                        if update.clear {
                            self.workspaces.back_from_error();
                            self.navigate(Page::Home);
                        } else if matches!(self.boards.panel, boards::Panel::None) {
                            self.navigate(Page::Home);
                        }
                        self.notice = if !update.notice.is_empty() {
                            update.notice
                        } else if matches!(error, Error::Http(409) | Error::Problem(409)) {
                            "This action conflicts with the board's state. Archived boards are read-only, and every board needs an admin."
                        } else {
                            message(error)
                        };
                    }
                }
                Screen::SignedIn(account)
            }
            Done::Workspace(account, update, stars) => {
                self.boards.stars = stars;
                match update.data {
                    Ok(data) => {
                        self.workspaces.apply(data, update.refreshed);
                        self.notice = update.notice;
                    }
                    Err(error) => {
                        let missing = matches!(error, Error::Http(404) | Error::Problem(404));
                        let forbidden = matches!(error, Error::Http(403) | Error::Problem(403));
                        if missing || forbidden || update.saved {
                            self.workspaces.back_from_error();
                            if let Some(list) = update.refreshed {
                                self.workspaces.list = list;
                            }
                        }
                        self.notice = if update.saved {
                            "Changes were saved, but the view could not be refreshed."
                        } else if missing {
                            "This workspace or invitation is no longer available."
                        } else if forbidden {
                            "Your workspace role does not allow that action."
                        } else if matches!(error, Error::Http(409) | Error::Problem(409)) {
                            "This action conflicts with current invitations or memberships. The last board admin cannot leave or be removed."
                        } else {
                            message(error)
                        };
                    }
                }
                Screen::SignedIn(account)
            }
            Done::Profile(mut account, outcome, saving) => {
                match outcome {
                    Ok(user) => {
                        self.profile_name = input(false);
                        self.profile_name.text.clone_from(&user.display_name);
                        account.user = user;
                        self.notice = if saving { "Profile saved." } else { "" };
                    }
                    Err(error) => self.notice = message(error),
                }
                Screen::SignedIn(account)
            }
            Done::PasswordChanged(clear_failed) => {
                self.notice = if clear_failed {
                    "Password changed and all sessions ended, but the saved credential could not be removed. Remove it in your system keyring."
                } else {
                    "Password changed. Sign in with your new password."
                };
                Screen::SignedOut
            }
            Done::PasswordFailed(account, error) => {
                self.notice = match error {
                    Error::Http(403) | Error::Problem(403) => "Current password is incorrect.",
                    Error::Http(422 | 429) | Error::Problem(422 | 429) => message(error),
                    _ => {
                        self.password_uncertain = true;
                        "Thread could not confirm whether the password changed. Sign out locally, then try signing in with the new password."
                    }
                };
                Screen::SignedIn(account)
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
                self.password_uncertain = false;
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

pub(super) fn button(
    key: impl Into<String>,
    title: &'static str,
    primary: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let style = if primary {
        ButtonStyle::Primary
    } else {
        ButtonStyle::Neutral
    };
    controls::button(&opencode(true), title, style)
        .key(key.into())
        .on_press(action)
}

pub(super) fn nav_button(
    key: impl Into<String>,
    title: &str,
    selected: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    controls::button(&opencode(true), title, ButtonStyle::Navigation { selected })
        .key(key.into())
        .on_press(action)
}
pub(super) fn title(value: &str) -> El {
    text(value).font(type_::TITLE).color(opencode(true).text)
}
pub(super) fn note(value: &str) -> El {
    text(value).font(type_::BODY).color(opencode(true).muted)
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

static EYE_BOLD: rune::Icon = rune::Icon {
    name: "password-eye-bold",
    view: 256.0,
    body: include_str!("../assets/icons/phosphor/eye-bold.svg.inc"),
};
static EYE_OFF_BOLD: rune::Icon = rune::Icon {
    name: "password-eye-off-bold",
    view: 256.0,
    body: include_str!("../assets/icons/phosphor/eye-slash-bold.svg.inc"),
};

pub(super) fn field(
    key: &'static str,
    label: &'static str,
    data: &TextEdit,
    edit: fn(&mut State) -> &mut TextEdit,
) -> El {
    const EYE_SIZE: f32 = 26.0;
    let t = opencode(true);
    let inset_eye = matches!(key, "auth/password" | "auth/confirm-password");
    let password = matches!(
        key,
        "auth/password"
            | "auth/confirm-password"
            | "security/current"
            | "security/new"
            | "security/confirm"
    );
    let input = text_input(data, rune::tok::TextStyle::new(14.0, 400.0).lh(20.0))
        .single_line()
        .align_y(rune::Align::Center)
        .caret_style(rune::CaretStyle::default().width(2.0))
        .key(key)
        .label(label)
        .color(t.text)
        .grow(1.)
        .shrink()
        .on_edit(edit)
        .on_submit(|s: &mut State, _| s.submit());
    let placeholder = match key {
        "auth/name" => "Your display name",
        "auth/email" => "name@example.com",
        "auth/password" => "Enter your password",
        "auth/confirm-password" | "security/confirm" => "Enter the password again",
        "security/current" => "Enter your current password",
        "security/new" => "Enter a new password",
        _ => "",
    };
    let input = if placeholder.is_empty() {
        input
    } else {
        input.placeholder(placeholder, t.muted)
    };
    let input = controls::field(&t, input);
    let input = if inset_eye {
        input.pr(EYE_SIZE + 10.)
    } else {
        input
    };
    let mut control = row().w_full().gap(6.).child(input);
    if password {
        let revealed = data.is_revealed();
        let glyph = match (inset_eye, revealed) {
            (true, false) => &EYE_BOLD,
            (true, true) => &EYE_OFF_BOLD,
            (false, false) => &EYE,
            (false, true) => &EYE_OFF,
        };
        let action = match (key, revealed) {
            ("auth/confirm-password" | "security/confirm", true) => "Hide password confirmation",
            ("auth/confirm-password" | "security/confirm", false) => "Show password confirmation",
            ("security/current", true) => "Hide current password",
            ("security/current", false) => "Show current password",
            ("security/new", true) => "Hide new password",
            ("security/new", false) => "Show new password",
            (_, true) => "Hide password",
            (_, false) => "Show password",
        };
        let icon = rune::icon(glyph, 18.).color(t.muted);
        let toggle = if inset_eye {
            controls::inset_icon_button(&t, action, icon)
                .size(EYE_SIZE, EYE_SIZE)
                .pin(
                    None,
                    Some((controls::FIELD_HEIGHT - EYE_SIZE) / 2.),
                    Some(4.),
                    None,
                )
        } else {
            controls::icon_button(&t, action, icon)
        };
        control = control.child(toggle.key(format!("{key}/visibility")).on_press(
            move |s: &mut State| {
                let field = edit(s);
                field.set_revealed(!field.is_revealed());
            },
        ));
    }
    col()
        .key(format!("{key}/field"))
        .gap(if key.starts_with("auth/") { 10. } else { 6. })
        .child(text(label).font(type_::LABEL).color(t.text))
        .child(control)
}
static THREAD_MARK: rune::Icon = rune::Icon {
    name: "thread-mark-light",
    view: 1024.,
    body: include_str!("../assets/icons/thread-mark-light.svg.inc"),
};

fn field_feedback(field: El, key: &str, issue: &FieldFeedback) -> El {
    let group = col()
        .key(format!("{key}/group"))
        .w_full()
        .gap(6.)
        .child(field);
    let Some((_, message)) = issue.submitted.filter(|(target, _)| *target == key) else {
        return group;
    };
    let feedback = note(message)
        .color(opencode(true).danger)
        .wrap()
        .w_full()
        .key(format!("{key}/feedback"));
    // Keep the same space until the next submission so the form stays put while editing.
    group.child(if issue.current.is_some_and(|(target, _)| target == key) {
        feedback.role("status")
    } else {
        feedback.opacity(0.).a11y_hidden()
    })
}

static TOAST_CLOSE: rune::Icon = rune::Icon {
    name: "toast-close",
    view: 256.,
    body: include_str!("../assets/icons/phosphor/x-bold.svg.inc"),
};

fn notice_toast(key: &'static str, message: &str) -> El {
    let t = opencode(true);
    let (top, bottom) = if key == "auth/notice" {
        (Some(16.), None)
    } else {
        (None, Some(32.))
    };
    row()
        .key(key)
        .pin(None, top, Some(16.), bottom)
        .w(272.)
        .padding(12.)
        .gap(12.)
        .center_y()
        .radius(controls::PANEL_RADIUS)
        .fill(t.layer)
        .border(1., t.border)
        .child(
            note(message)
                .color(t.text)
                .wrap()
                .grow(1.)
                .shrink()
                .min_w(0.)
                .role("status"),
        )
        .child(
            controls::inset_icon_button(
                &t,
                "Dismiss notification",
                rune::icon(&TOAST_CLOSE, 14.).color(t.muted),
            )
            .size(24., 24.)
            .key(format!("{key}/dismiss"))
            .on_press(State::clear_notice),
        )
}

fn signed_out(s: &State, compact: bool) -> El {
    let t = opencode(true);
    let (heading, prompt, switch, submit) = if s.register {
        (
            "Create your account",
            "Already have an account?",
            "Log in",
            "Create account",
        )
    } else {
        (
            "Log in to Thread",
            "Don't have an account?",
            "Sign up",
            "Log in",
        )
    };
    let header = col()
        .w_full()
        .center()
        .gap(if compact { 12. } else { 18. })
        .child(
            rune::icon(&THREAD_MARK, if compact { 42. } else { 48. })
                .key("auth/thread-mark")
                .a11y_hidden(),
        )
        .child(auth_heading(heading));
    let issue = &FieldFeedback {
        submitted: s.field_issue,
        current: s.field_issue.and_then(|_| s.auth_issue()),
    };
    let mut form = col().w_full().gap(if compact { 14. } else { 18. });
    if s.register {
        form = form.child(field_feedback(
            field("auth/name", "Display name", &s.name, |s| &mut s.name),
            "auth/name",
            issue,
        ));
    }
    form = form
        .child(field_feedback(
            field("auth/email", "Email", &s.email, |s| &mut s.email),
            "auth/email",
            issue,
        ))
        .child(field_feedback(
            field("auth/password", "Password", &s.password, |s| {
                &mut s.password
            }),
            "auth/password",
            issue,
        ));
    if s.register {
        form = form.child(field_feedback(
            field(
                "auth/confirm-password",
                "Confirm password",
                &s.confirm_password,
                |s| &mut s.confirm_password,
            ),
            "auth/confirm-password",
            issue,
        ));
    }
    form = form.child(button("auth/submit", submit, true, State::submit).h(controls::FIELD_HEIGHT));
    let footer = row().w_full().center().gap(4.).child(note(prompt)).child(
        controls::link_button(&t, switch)
            .key("auth/switch")
            .on_press(|s: &mut State| {
                s.wipe();
                s.notice = "";
                s.register = !s.register;
            }),
    );
    col()
        .w(320.)
        .shrink()
        .gap(if compact { 20. } else { 28. })
        .child(header)
        .child(form.child(footer))
}

fn auth_heading(heading: &str) -> El {
    row().w_full().center().child(
        text(heading)
            .key("auth/heading")
            .role("heading")
            .font(rune::tok::TextStyle::new(28., 700.).lh(36.))
            .color(opencode(true).text),
    )
}

fn recovery(keyring_unavailable: bool) -> El {
    let heading = if keyring_unavailable {
        "Keyring unavailable"
    } else {
        "Session not restored"
    };
    let mut actions = col().w_full().gap(18.).child(
        row()
            .w_full()
            .gap(12.)
            .child(
                button("auth/retry", "Retry", true, |s| s.restore(false))
                    .w(0.)
                    .grow(1.),
            )
            .child(
                button("auth/login", "Back to log in", false, |s| {
                    s.screen = Screen::SignedOut
                })
                .w(0.)
                .grow(1.),
            ),
    );
    if !keyring_unavailable {
        actions = actions.child(
            row().w_full().center().child(
                controls::link_button(&opencode(true), "Remove local session")
                    .key("auth/forget")
                    .on_press(State::forget),
            ),
        );
    }
    col()
        .w(320.)
        .shrink()
        .gap(28.)
        .child(auth_heading(heading))
        .child(actions)
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = opencode(true);
    let root = col().w_full().h_full().fill(t.background);
    if let Screen::SignedIn(account) = &s.screen {
        let root = root.child(shell(s, account));
        return if s.notice.is_empty() {
            root
        } else {
            root.child(notice_toast("shell/notice", s.notice))
        };
    }
    if matches!(s.screen, Screen::SignedOut) {
        let root = root
            .center()
            .child(signed_out(s, cx.window_size().1 < 560.));
        return if s.notice.is_empty() {
            root
        } else {
            root.child(notice_toast("auth/notice", s.notice))
        };
    }
    let panel = col()
        .key("auth/panel")
        .w(360.)
        .shrink()
        .gap(12.)
        .padding(16.)
        .radius(controls::PANEL_RADIUS)
        .fill(t.background)
        .border(1., t.border);
    let screen = match &s.screen {
        Screen::Starting => panel.child(title("Starting Thread")),
        Screen::Busy(stage) => panel.child(title(match stage { Pending::Initialize => "Checking saved credentials", Pending::Restore => "Restoring session", Pending::Register => "Creating account", Pending::SignIn => "Signing in", Pending::ProfileLoad => "Loading profile", Pending::ProfileSave => "Saving profile", Pending::Workspaces => "Contacting workspaces", Pending::Boards => "Contacting boards", Pending::PasswordChange => "Changing password", Pending::Sessions => "Checking sessions", Pending::SignOut => "Ending session" })),
        Screen::RestoreFailed => recovery(false),
        Screen::StorageFailed => recovery(true),
        Screen::SaveFailed(_) => panel.child(title("Session could not be saved")).child(note("Your keyring did not accept the credential. A memory-only session ends when Thread closes.")).child(button("auth/memory", "Continue in memory", true, |s| { if let Screen::SaveFailed(account) = std::mem::replace(&mut s.screen, Screen::SignedOut) { s.page = Page::Home; s.notice = ""; s.sessions = None; s.screen = Screen::SignedIn(account); s.workspace_fetch(Target::Home(0)); } })).child(button("auth/cancel", "Revoke and return", false, |s| s.action(None))),
        Screen::SignedOut | Screen::SignedIn(_) => unreachable!(),
    };
    root.center().child(screen)
}
fn shell(s: &State, account: &Account) -> El {
    let t = opencode(true);
    let user = &account.user;
    let sidebar = col()
        .w(190.)
        .h_full()
        .padding(controls::SHELL_INSET)
        .gap(4.)
        .child(title("Thread"))
        .child(nav_button(
            "nav/home",
            "Home",
            s.page == Page::Home && matches!(s.workspaces.panel, workspaces::Panel::Home(_)),
            |s| s.workspace_fetch(Target::Home(0)),
        ))
        .child(boards::sidebar(s))
        .child(workspaces::sidebar(s).grow(1.).shrink())
        .child(note("Settings"))
        .child(nav_button(
            "nav/settings",
            "Profile",
            s.page == Page::Settings,
            State::open_profile,
        ))
        .child(nav_button(
            "nav/security",
            "Security",
            s.page == Page::Security,
            |s| s.navigate(Page::Security),
        ))
        .child(nav_button(
            "nav/sessions",
            "Sessions",
            s.page == Page::Sessions,
            State::list,
        ))
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(avatar(&user.display_name))
                .child(note(&user.display_name).truncate()),
        )
        .child(nav_button("nav/logout", "Sign out", false, |s| {
            s.action(None)
        }));
    let mut content = col()
        .key(if s.confirm.is_some() {
            "shell/confirmation"
        } else {
            match s.page {
                Page::Home => "shell/home",
                Page::Boards => "shell/boards",
                Page::Settings => "shell/profile",
                Page::Security => "shell/security",
                Page::Sessions => "shell/sessions",
            }
        })
        .grow(1.)
        .h_full()
        .padding(16.)
        .gap(12.)
        .radius(controls::PANEL_RADIUS)
        .fill(t.background)
        .border(1., t.border)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if let Some(action) = &s.confirm {
        content = content.child(title(match action {
            Confirm::All => "Sign out all sessions?",
            Confirm::Revoke(..) => "Revoke this session?",
            Confirm::Local => "Sign out on this device only?",
            Confirm::PasswordChange => "Change password and sign out everywhere?",
        }));
        if matches!(action, Confirm::Local) {
            content = content.child(note("The remote session may remain valid."));
        }
        if matches!(action, Confirm::PasswordChange) {
            content = content.child(note("Every session, including this one, will end. You will need your new password to sign in again.").wrap());
        }
        let action = action.clone();
        content = content.child(
            row()
                .gap(8.)
                .child(button("confirm/yes", "Confirm", true, move |s| {
                    if matches!(action, Confirm::PasswordChange) {
                        s.change_password();
                    } else {
                        s.action(Some(action.clone()));
                    }
                }))
                .child(button("confirm/no", "Cancel", false, |s| s.confirm = None)),
        );
        return shell_layout(sidebar, content);
    }
    content = match s.page {
        Page::Home => content.child(workspaces::view(s, &user.id)),
        Page::Boards => content.child(boards::view(s)),
        Page::Settings => content.child(account_profile(s, user)),
        Page::Security => content.child(security_settings(s)),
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
                            .radius(controls::PANEL_RADIUS)
                            .fill(t.layer)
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
    shell_layout(sidebar, content)
}

fn shell_layout(sidebar: El, content: El) -> El {
    row()
        .key("shell")
        .w_full()
        .h_full()
        .padding(controls::SHELL_INSET)
        .gap(controls::SHELL_INSET)
        .fill(opencode(true).layer)
        .child(sidebar)
        .child(content)
}

pub(super) fn avatar(name: &str) -> El {
    let t = opencode(true);
    let initials: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    row()
        .size(32., 32.)
        .radius(16.)
        .center()
        .fill(t.accent)
        .child(text(initials).font(type_::LABEL).color(t.on_accent))
}

fn account_profile(s: &State, user: &User) -> El {
    let valid = s.profile_valid(user);
    let mut panel = col()
        .key("profile/account")
        .gap(12.)
        .child(title("My profile"))
        .child(note("Manage your personal information."))
        .child(
            row()
                .gap(8.)
                .center_y()
                .child(avatar(&user.display_name))
                .child(title(&user.display_name).truncate()),
        )
        .child(field(
            "profile/display-name",
            "Display name",
            &s.profile_name,
            |s| &mut s.profile_name,
        ))
        .child(title("Email address"))
        .child(note(&user.email).wrap_anywhere())
        .child(note(if user.email_verified {
            "Email verified. Email changes aren’t available yet."
        } else {
            "Email not verified. Email changes aren’t available yet."
        }));
    if !valid && s.profile_name.text.trim() != user.display_name {
        panel = panel.child(
            note("Enter 1–80 characters, without control characters.").key("profile/validation"),
        );
    }
    panel
        .child(controls::enabled(
            button("profile/save", "Save changes", true, State::save_profile),
            valid,
        ))
        .child(title("Account information"))
        .child(note(&format!(
            "Member since {}",
            user.created_at
                .split('T')
                .next()
                .unwrap_or(&user.created_at)
        )))
}

fn security_settings(s: &State) -> El {
    let panel = col()
        .key("security/settings")
        .gap(12.)
        .child(title("Security"))
        .child(note(
            "Changing your password signs you out of all sessions.",
        ));
    if s.password_uncertain {
        return panel.child(note("The result is unknown. Sign out locally and try the new password before attempting another change.")).child(button(
            "security/sign-out-local",
            "Sign out on this device",
            true,
            |s| s.confirm = Some(Confirm::Local),
        ));
    }
    let issue = &FieldFeedback {
        submitted: s.field_issue,
        current: s.field_issue.and_then(|_| s.security_issue()),
    };
    panel
        .child(field_feedback(
            field(
                "security/current",
                "Current password",
                &s.current_password,
                |s| &mut s.current_password,
            ),
            "security/current",
            issue,
        ))
        .child(field_feedback(
            field("security/new", "New password", &s.password, |s| {
                &mut s.password
            }),
            "security/new",
            issue,
        ))
        .child(field_feedback(
            field(
                "security/confirm",
                "Confirm new password",
                &s.confirm_password,
                |s| &mut s.confirm_password,
            ),
            "security/confirm",
            issue,
        ))
        .child(button("security/change", "Change password", true, |s| {
            s.field_issue = s.security_issue();
            if s.password_valid() {
                s.confirm = Some(Confirm::PasswordChange);
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state() -> State {
        State::new("http://127.0.0.1:8080".parse().unwrap())
    }

    #[test]
    fn password_policy_counts_unicode_only_when_setting_a_password() {
        assert_eq!(
            new_password_error(&"🔒".repeat(7)),
            Some("Use at least 8 characters.")
        );
        assert_eq!(new_password_error(&"🔒".repeat(8)), None);
        assert_eq!(new_password_error(&"🔒".repeat(128)), None);
        assert_eq!(
            new_password_error(&"🔒".repeat(129)),
            Some("Use 128 characters or fewer.")
        );
        let mut s = state();
        s.email.text = "fixture@example.test".into();
        s.password.text = "old".into();
        assert_eq!(s.auth_issue(), None);
        s.register = true;
        s.name.text = "Fixture".into();
        assert_eq!(
            s.auth_issue(),
            Some(("auth/password", "Use at least 8 characters."))
        );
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
        assert!(s.field_issue.is_some() && s.notice.is_empty());
        assert_eq!(
            s.auth_issue(),
            Some(("auth/confirm-password", "Enter your password again."))
        );
        assert!(!s.result.is_busy());
        s.wipe();
        s.apply_result(Done::Registered);
        assert!(!s.register && matches!(s.screen, Screen::SignedOut));
        assert!(s.password.text.is_empty() && s.confirm_password.text.is_empty());
        assert_eq!(s.email.text, "fixture@example.test");
    }

    #[test]
    fn profile_renders_at_minimum_window_size() {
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
        rt.state.navigate(Page::Settings);
        rt.state.profile_name.text = "Profile Fixture".into();
        rt.invalidate();
        rt.frame(0.016);
        assert!(rt.find("profile/account").is_some());
        assert!(rt.find("profile/display-name").is_some());
        assert!(!rt.state.profile_valid(match &rt.state.screen {
            Screen::SignedIn(a) => &a.user,
            _ => unreachable!(),
        }));
    }

    #[test]
    fn typing_email_after_validation_keeps_the_signup_form_still() {
        let mut state = state();
        state.screen = Screen::SignedOut;
        state.register = true;
        state.name.text = "Fixture".into();
        state.email.text = "demo".into();
        state.submit();
        let mut rt = rune::Runtime::new(
            state,
            view,
            (480., 508.),
            rune::Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.frame(0.0);
        let email = rt.find("auth/email").unwrap();
        let password = rt.find("auth/password").unwrap();
        let submit = rt.find("auth/submit").unwrap();
        rt.pointer_down(email.0, email.1);
        rt.pointer_up(email.0, email.1);
        rt.key(rune::KeyEvent::from(rune::Key::End));
        for (index, ch) in "@example.test".chars().enumerate() {
            rt.key(rune::KeyEvent::from(rune::Key::Text(ch.to_string())));
            rt.frame((index + 1) as f64 * 0.016);
            assert_eq!(rt.find("auth/email"), Some(email));
            assert_eq!(rt.find("auth/password"), Some(password));
            assert_eq!(rt.find("auth/submit"), Some(submit));
        }
        assert_eq!(rt.state.email.text, "demo@example.test");
        assert_eq!(
            rt.state.auth_issue(),
            Some(("auth/password", "Enter a password."))
        );
    }

    #[test]
    fn auth_switch_supports_keyboard_and_pointer() {
        let mut state = state();
        state.screen = Screen::SignedOut;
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
        assert!(rt.find("auth/name").is_none());
        for (index, key) in [
            "auth/email",
            "auth/password",
            "auth/password/visibility",
            "auth/submit",
            "auth/switch",
        ]
        .into_iter()
        .enumerate()
        {
            rt.key(rune::KeyEvent::from(rune::Key::Tab));
            rt.frame((index + 1) as f64 * 0.016);
            assert!(
                rt.elements()
                    .iter()
                    .any(|element| { element.key.as_deref() == Some(key) && element.focused })
            );
        }
        let space = rune::KeyEvent::from(rune::Key::Text(" ".into()));
        rt.key(space.clone());
        rt.key_up(space);
        rt.frame(0.096);
        assert!(rt.state.register);
        assert!(rt.find("auth/confirm-password").is_some());

        let (x, y) = rt.find("auth/switch").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.112);
        assert!(!rt.state.register);
        assert!(rt.find("auth/confirm-password").is_none());
    }

    #[test]
    fn password_icon_toggles_the_real_field() {
        let mut state = state();
        state.screen = Screen::SignedOut;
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
        for revealed in [true, false] {
            let (x, y) = rt.find("auth/password/visibility").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(0.016);
            assert_eq!(rt.state.password.is_revealed(), revealed);
        }
    }

    #[test]
    fn password_change_requires_confirmation_and_reports_keyring_cleanup_failure() {
        let mut s = state();
        s.navigate(Page::Security);
        s.current_password.text = "previous fixture password".into();
        s.password.text = "replacement fixture password".into();
        s.confirm_password.text.clone_from(&s.password.text);
        assert!(s.password_valid());
        s.change_password();
        assert!(!s.result.is_busy());
        s.apply_result(Done::PasswordChanged(true));
        assert!(matches!(s.screen, Screen::SignedOut));
        assert!(s.current_password.text.is_empty() && s.password.text.is_empty());
        assert!(s.notice.contains("could not be removed"));
    }

    #[test]
    fn failed_profile_save_preserves_draft_and_unknown_password_outcome_blocks_resubmission() {
        let mut s = state();
        let fixture = || Account {
            token: Token::new("A".repeat(43)).unwrap(),
            saved: false,
            user: User {
                id: "fixture".into(),
                email: "fixture@example.test".into(),
                display_name: "Original".into(),
                email_verified: false,
                created_at: "2026-12-29T12:00:00Z".into(),
            },
        };
        s.navigate(Page::Settings);
        s.profile_name.text = "Unsaved draft".into();
        s.apply_result(Done::Profile(fixture(), Err(Error::Network), true));
        assert_eq!(s.profile_name.text, "Unsaved draft");
        assert!(matches!(&s.screen, Screen::SignedIn(a) if a.user.display_name == "Original"));

        s.navigate(Page::Security);
        s.apply_result(Done::PasswordFailed(fixture(), Error::Timeout));
        s.current_password.text = "current fixture password".into();
        s.password.text = "replacement fixture password".into();
        s.confirm_password.text.clone_from(&s.password.text);
        s.confirm = Some(Confirm::PasswordChange);
        s.change_password();
        assert!(s.password_uncertain && !s.result.is_busy());
        assert!(s.notice.contains("could not confirm"));
    }

    #[test]
    fn workspace_requests_are_single_flight_and_access_loss_clears_selection() {
        use crate::workspaces::{Data, Panel};
        use thread_desktop::api::workspaces::{Role, Workspace};
        let mut s = state();
        let account = || Account {
            token: Token::new("A".repeat(43)).unwrap(),
            saved: false,
            user: User {
                id: "fixture".into(),
                email: "fixture@example.test".into(),
                display_name: "Fixture".into(),
                email_verified: false,
                created_at: String::new(),
            },
        };
        let workspace = |id: &str| Workspace {
            id: id.to_owned(),
            name: id.to_owned(),
            description: None,
            role: Role::Owner,
            member_count: 1,
        };
        s.workspaces
            .apply(Data::Detail(workspace("previous"), Vec::new()), None);
        s.screen = Screen::Busy(Pending::Workspaces);
        s.workspace_fetch(Target::Detail("third".into()));
        assert!(!s.result.is_busy());
        let result = |data| {
            Done::Workspace(
                account(),
                Box::new(Update {
                    data,
                    refreshed: None,
                    saved: false,
                    notice: "",
                }),
                Vec::new(),
            )
        };
        s.apply_result(result(Ok(Data::Detail(workspace("next"), Vec::new()))));
        assert_eq!(s.workspaces.active.as_ref().unwrap().id, "next");
        s.apply_result(result(Err(Error::Network)));
        assert_eq!(s.workspaces.active.as_ref().unwrap().id, "next");
        s.apply_result(result(Err(Error::Problem(404))));
        assert!(s.workspaces.active.is_none() && matches!(s.workspaces.panel, Panel::Home(0)));
        s.workspaces
            .apply(Data::Detail(workspace("private"), Vec::new()), None);
        s.apply_result(Done::SignedOut(false));
        assert!(s.workspaces.active.is_none() && s.workspaces.list.is_empty());
    }

    #[test]
    fn board_navigation_is_single_flight_and_revocation_drops_the_canvas() {
        use crate::boards::{Panel, Target};
        use thread_desktop::api::boards::{Background, Visibility};
        let mut s = state();
        let account = || Account {
            token: Token::new("A".repeat(43)).unwrap(),
            saved: false,
            user: User {
                id: "fixture".into(),
                email: "fixture@example.test".into(),
                display_name: "Fixture".into(),
                email_verified: false,
                created_at: String::new(),
            },
        };
        let space = Workspace {
            id: "workspace".into(),
            name: "Workspace".into(),
            description: None,
            role: thread_desktop::api::workspaces::Role::Member,
            member_count: 1,
        };
        let board = |id: &str| Board {
            id: id.into(),
            workspace_id: space.id.clone(),
            name: id.into(),
            description: None,
            visibility: Visibility::Private,
            background_color: Background::Slate,
            archived_at: None,
            can_manage: true,
            admin_count: 1,
            can_lifecycle: true,
            starred: true,
        };
        let result = |panel, clear| {
            Done::Board(
                account(),
                Box::new(boards::Update {
                    panel,
                    stars: None,
                    clear,
                    notice: "",
                }),
            )
        };
        s.navigate(Page::Boards);
        s.boards.apply(Panel::Canvas(space.clone(), board("old")));
        s.screen = Screen::Busy(Pending::Boards);
        s.board_fetch(Target::Open("superseding".into()), None);
        assert!(!s.result.is_busy());
        s.apply_result(result(
            Ok(Panel::Canvas(space.clone(), board("current"))),
            false,
        ));
        s.apply_result(result(Err(Error::Network), false));
        assert!(matches!(&s.boards.panel, Panel::Canvas(_, b) if b.id == "current"));
        s.apply_result(result(Err(Error::Problem(404)), true));
        assert!(matches!(s.boards.panel, Panel::None) && s.page == Page::Home);
        s.boards.stars.push(board("review"));
        s.apply_result(Done::SignedOut(false));
        assert!(s.boards.stars.is_empty());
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
