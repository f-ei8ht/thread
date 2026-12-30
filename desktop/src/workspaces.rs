use crate::{
    auth::{State, avatar, button, field, input, nav_button, note, title},
    boards, controls,
    theme::opencode,
};
use rune::{El, ScrollSpec, TextEdit, col, row};
use thread_desktop::api::{
    Client, Error, Token,
    boards::Board,
    workspaces::{Incoming, Member, Mutation, Outgoing, PAGE_SIZE, Role, Workspace},
};

#[derive(Clone)]
pub(super) enum Target {
    Home(usize),
    Detail(String),
    Settings(String),
    Members(String, usize),
    Outgoing(String, usize),
    Incoming(usize),
}

pub(super) enum Job {
    Fetch(Target),
    Change(Mutation, Option<Target>),
}

pub(super) enum Data {
    Home(Vec<Workspace>, usize),
    Detail(Workspace, Vec<Board>),
    Settings(Workspace),
    Members(Workspace, Vec<Member>, usize),
    Outgoing(Workspace, Vec<Outgoing>, usize),
    Incoming(Vec<Incoming>, usize),
}

pub(super) struct Update {
    pub data: Result<Data, Error>,
    pub refreshed: Option<Vec<Workspace>>,
    pub saved: bool,
    pub notice: &'static str,
}

impl Job {
    pub fn run(self, client: &Client, token: &Token) -> Update {
        let mut update = match self {
            Self::Fetch(target) => Update {
                data: fetch(target, client, token),
                refreshed: None,
                saved: false,
                notice: "",
            },
            Self::Change(action, target) => {
                let notice = if matches!(action, Mutation::Invite(..)) {
                    "Request received. Eligible Thread accounts will see the invitation in their inbox."
                } else {
                    "Workspace updated."
                };
                match client.workspace_mutation(token, action) {
                    Ok(workspace) => {
                        let data = match target {
                            Some(target) => fetch(target, client, token),
                            None => workspace
                                .map(|w| Data::Detail(w, Vec::new()))
                                .ok_or(Error::InvalidResponse),
                        };
                        Update {
                            data,
                            refreshed: None,
                            saved: true,
                            notice,
                        }
                    }
                    Err(error) => Update {
                        data: Err(error),
                        refreshed: None,
                        saved: false,
                        notice: "",
                    },
                }
            }
        };
        let invalidated = matches!(
            update.data,
            Err(Error::Http(403 | 404) | Error::Problem(403 | 404))
        );
        if invalidated || (update.saved && !matches!(update.data, Ok(Data::Home(..)))) {
            match client.workspaces(token, 0) {
                Ok(list) => update.refreshed = Some(list),
                Err(error @ (Error::Http(401) | Error::Problem(401))) => update.data = Err(error),
                Err(_) => (),
            }
        }
        update
    }
}

fn fetch(target: Target, client: &Client, token: &Token) -> Result<Data, Error> {
    Ok(match target {
        Target::Home(offset) => Data::Home(client.workspaces(token, offset)?, offset),
        Target::Detail(id) => Data::Detail(
            client.workspace(token, &id)?,
            client.boards(token, &id, false, 0)?,
        ),
        Target::Settings(id) => Data::Settings(client.workspace(token, &id)?),
        Target::Members(id, offset) => Data::Members(
            client.workspace(token, &id)?,
            client.members(token, &id, offset)?,
            offset,
        ),
        Target::Outgoing(id, offset) => Data::Outgoing(
            client.workspace(token, &id)?,
            client.outgoing(token, &id, offset)?,
            offset,
        ),
        Target::Incoming(offset) => Data::Incoming(client.incoming(token, offset)?, offset),
    })
}

pub(super) enum Panel {
    Home(usize),
    Create,
    Detail,
    Settings,
    Members(Vec<Member>, usize),
    Outgoing(Vec<Outgoing>, usize),
    Incoming(Vec<Incoming>, usize),
    Invite,
}

pub(super) struct WorkspaceState {
    pub list: Vec<Workspace>,
    pub active: Option<Workspace>,
    boards: Vec<Board>,
    pub panel: Panel,
    name: TextEdit,
    description: TextEdit,
    email: TextEdit,
    invite_role: Role,
    confirm: Option<(&'static str, Mutation, Target)>,
}

impl Default for WorkspaceState {
    fn default() -> Self {
        Self {
            list: Vec::new(),
            active: None,
            boards: Vec::new(),
            panel: Panel::Home(0),
            name: input(false),
            description: input(false),
            email: input(false),
            invite_role: Role::Member,
            confirm: None,
        }
    }
}

impl WorkspaceState {
    pub fn apply(&mut self, data: Data, refreshed: Option<Vec<Workspace>>) {
        self.active = None;
        self.boards.clear();
        self.confirm = None;
        self.name = input(false);
        self.description = input(false);
        self.email = input(false);
        if let Some(list) = refreshed {
            self.list = list;
        }
        self.panel = match data {
            Data::Home(items, offset) => {
                self.list = items;
                Panel::Home(offset)
            }
            Data::Detail(w, boards) => {
                self.active = Some(w);
                self.boards = boards;
                Panel::Detail
            }
            Data::Settings(w) => {
                self.name.text.clone_from(&w.name);
                self.description.text = w.description.clone().unwrap_or_default();
                self.active = Some(w);
                Panel::Settings
            }
            Data::Members(w, items, offset) => {
                self.active = Some(w);
                Panel::Members(items, offset)
            }
            Data::Outgoing(w, items, offset) => {
                self.active = Some(w);
                Panel::Outgoing(items, offset)
            }
            Data::Incoming(items, offset) => Panel::Incoming(items, offset),
        };
    }

    pub fn back_from_error(&mut self) {
        *self = Self::default();
    }
}

pub(super) fn sidebar(s: &State) -> El {
    let p = &s.workspaces;
    let mut list = col()
        .key("workspace/sidebar-list")
        .gap(4.)
        .grow(1.)
        .shrink()
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    for w in &p.list {
        let id = w.id.clone();
        list = list.child(nav_button(
            format!("workspace/switch/{id}"),
            &w.name,
            p.active.as_ref().is_some_and(|current| current.id == id) && s.showing_workspaces(),
            move |s| s.workspace_fetch(Target::Detail(id.clone())),
        ));
    }
    col()
        .key("workspace/sidebar")
        .gap(4.)
        .child(note("WORKSPACES"))
        .child(list)
        .child(nav_button(
            "nav/invitations",
            "Invitations",
            s.showing_workspaces() && matches!(p.panel, Panel::Incoming(..)),
            |s| s.workspace_fetch(Target::Incoming(0)),
        ))
}

pub(super) fn view(s: &State, user_id: &str) -> El {
    let state = &s.workspaces;
    let key = if state.confirm.is_some() {
        "workspace/confirmation"
    } else {
        match state.panel {
            Panel::Home(_) => "workspace/home",
            Panel::Detail => "workspace/overview",
            Panel::Settings => "workspace/settings-page",
            Panel::Members(..) => "workspace/members-page",
            Panel::Outgoing(..) => "workspace/outgoing-page",
            Panel::Incoming(..) => "workspace/incoming-page",
            Panel::Create => "workspace/create-page",
            Panel::Invite => "workspace/invite-page",
        }
    };
    let mut content = col().key(key).gap(12.);
    if let Some((prompt, action, target)) = &state.confirm {
        let (action, target) = (action.clone(), target.clone());
        return content.child(title(prompt).wrap()).child(
            row()
                .gap(8.)
                .child(button("workspace/confirm", "Confirm", true, move |s| {
                    s.workspaces.confirm = None;
                    s.workspace_job(Job::Change(action.clone(), Some(target.clone())));
                }))
                .child(button("workspace/cancel", "Cancel", false, |s| {
                    s.workspaces.confirm = None
                })),
        );
    }
    match &state.panel {
        Panel::Home(offset) => {
            content = content
                .child(title("Your workspaces"))
                .child(note("Organize your projects and collaborate with your team.").wrap())
                .child(button("workspace/create", "Create workspace", true, |s| {
                    s.workspaces.name = input(false);
                    s.workspaces.description = input(false);
                    s.workspaces.panel = Panel::Create;
                    s.clear_notice();
                }))
                .child(link("workspace/refresh", "Refresh", Target::Home(*offset)));
            if state.list.is_empty() {
                content = content.child(
                    note("No workspaces on this page. Create one or check your invitations.")
                        .key("workspace/empty")
                        .wrap(),
                );
            }
            for w in &state.list {
                let panel = col()
                    .key(format!("workspace/card/{}", w.id))
                    .gap(6.)
                    .padding(12.)
                    .radius(controls::PANEL_RADIUS)
                    .fill(opencode(true).layer)
                    .child(
                        row()
                            .gap(8.)
                            .center_y()
                            .child(avatar(&w.name))
                            .child(title(&w.name).truncate()),
                    )
                    .child(workspace_role(w))
                    .child(note(w.description.as_deref().unwrap_or("")).wrap_anywhere())
                    .child(link(
                        format!("workspace/open/{}", w.id),
                        "Open workspace",
                        Target::Detail(w.id.clone()),
                    ));
                content = content.child(panel);
            }
            content.child(pager(*offset, state.list.len(), Target::Home))
        }
        Panel::Incoming(items, offset) => {
            content = content.child(title("Invitations")).child(link(
                "workspace/reload-inbox",
                "Refresh",
                Target::Incoming(*offset),
            ));
            if items.is_empty() {
                content =
                    content.child(note("No pending invitations.").key("workspace/inbox-empty"));
            }
            for item in items {
                let (accept, decline) = (item.id.clone(), item.id.clone());
                content = content.child(
                    col()
                        .key(format!("workspace/incoming/{}", item.id))
                        .gap(6.)
                        .child(title(&item.workspace_name).wrap())
                        .child(
                            note(&format!(
                                "From {} · {} · Expires {}",
                                item.inviter,
                                item.role.label(),
                                date(&item.expires_at)
                            ))
                            .wrap(),
                        )
                        .child(
                            row()
                                .gap(8.)
                                .child(button(
                                    format!("workspace/accept/{}", item.id),
                                    "Accept",
                                    true,
                                    move |s| {
                                        s.workspace_job(Job::Change(
                                            Mutation::Reply(accept.clone(), true),
                                            Some(Target::Incoming(0)),
                                        ))
                                    },
                                ))
                                .child(button(
                                    format!("workspace/decline/{}", item.id),
                                    "Decline",
                                    false,
                                    move |s| {
                                        s.workspace_job(Job::Change(
                                            Mutation::Reply(decline.clone(), false),
                                            Some(Target::Incoming(0)),
                                        ))
                                    },
                                )),
                        ),
                );
            }
            content.child(pager(*offset, items.len(), Target::Incoming))
        }
        Panel::Create => content.child(editor(s, None)),
        _ => {
            let Some(w) = &state.active else {
                return content.child(note("Select a workspace to continue."));
            };
            content = content
                .child(title(&w.name).wrap())
                .child(workspace_role(w))
                .child(
                    row()
                        .gap(8.)
                        .child(link(
                            "workspace/detail",
                            "Overview",
                            Target::Detail(w.id.clone()),
                        ))
                        .child(link(
                            "workspace/members",
                            "Members",
                            Target::Members(w.id.clone(), 0),
                        ))
                        .child(link(
                            "workspace/settings",
                            "Settings",
                            Target::Settings(w.id.clone()),
                        )),
                );
            match &state.panel {
                Panel::Detail => content
                    .child(
                        note(w.description.as_deref().unwrap_or("No description.")).wrap_anywhere(),
                    )
                    .child(boards::workspace_preview(w, &state.boards)),
                Panel::Settings => content.child(editor(s, Some(w))),
                Panel::Members(items, offset) => {
                    content.child(member_page(w, items, *offset, user_id))
                }
                Panel::Outgoing(items, offset) => content.child(outgoing_page(w, items, *offset)),
                Panel::Invite => content.child(invite_form(s, w)),
                _ => content,
            }
        }
    }
}

fn workspace_role(w: &Workspace) -> El {
    let unit = if w.member_count == 1 {
        "member"
    } else {
        "members"
    };
    note(&format!("{} {unit} · {}", w.member_count, w.role.label()))
}

fn link(key: impl Into<String>, label: &'static str, target: Target) -> El {
    button(key, label, false, move |s| {
        s.workspace_fetch(target.clone())
    })
}

fn pager(offset: usize, count: usize, target: impl Fn(usize) -> Target) -> El {
    let mut bar = row().key("workspace/pager").gap(8.);
    if offset >= PAGE_SIZE {
        bar = bar.child(link(
            "workspace/previous",
            "Previous",
            target(offset - PAGE_SIZE),
        ));
    }
    if count == PAGE_SIZE && offset < 1_000_000 {
        bar = bar.child(link("workspace/next", "Next", target(offset + PAGE_SIZE)));
    }
    bar
}

fn date(timestamp: &str) -> &str {
    timestamp.split('T').next().unwrap_or(timestamp)
}

fn editor(s: &State, workspace: Option<&Workspace>) -> El {
    let mut panel = col()
        .key("workspace/editor")
        .gap(10.)
        .child(title(if workspace.is_some() {
            "Workspace settings"
        } else {
            "Create workspace"
        }));
    let state = &s.workspaces;
    let id = workspace.map(|w| w.id.clone());
    if workspace.is_none_or(|w| w.role.manages()) {
        let name = state.name.text.trim();
        let description = state.description.text.trim();
        let valid = (1..=80).contains(&name.chars().count())
            && !name.chars().any(char::is_control)
            && description.chars().count() <= 1000
            && workspace.is_none_or(|w| {
                w.name != name || w.description.as_deref().unwrap_or("") != description
            });
        panel = panel
            .child(field("workspace/name", "Name", &state.name, |s| {
                &mut s.workspaces.name
            }))
            .child(field(
                "workspace/description",
                "Description (optional)",
                &state.description,
                |s| &mut s.workspaces.description,
            ))
            .child(
                note("Use 1–80 characters for the name and up to 1,000 for the description.")
                    .wrap(),
            )
            .child(controls::enabled(
                button(
                    "workspace/save",
                    if workspace.is_some() {
                        "Save changes"
                    } else {
                        "Create workspace"
                    },
                    true,
                    move |s| {
                        let name = s.workspaces.name.text.trim().to_owned();
                        let desc = s.workspaces.description.text.trim();
                        let desc = (!desc.is_empty()).then(|| desc.to_owned());
                        s.workspace_job(match &id {
                            Some(id) => Job::Change(
                                Mutation::Edit(id.clone(), name, desc),
                                Some(Target::Settings(id.clone())),
                            ),
                            None => Job::Change(Mutation::Create(name, desc), None),
                        });
                    },
                ),
                valid,
            ));
    }
    match workspace {
        Some(w) if w.role == Role::Owner => panel.child(confirm_action(
            "workspace/delete",
            "Delete workspace",
            "Delete this workspace, its boards, memberships, and invitations? This cannot be undone.",
            Mutation::Delete(w.id.clone()),
            Target::Home(0),
        )),
        Some(w) => panel.child(confirm_action(
            "workspace/leave",
            "Leave workspace",
            "Leave this workspace?",
            Mutation::Leave(w.id.clone()),
            Target::Home(0),
        )),
        None => panel.child(link("workspace/cancel-create", "Cancel", Target::Home(0))),
    }
}

fn confirm_action(
    key: impl Into<String>,
    label: &'static str,
    prompt: &'static str,
    action: Mutation,
    target: Target,
) -> El {
    button(key, label, false, move |s| {
        s.workspaces.confirm = Some((prompt, action.clone(), target.clone()))
    })
}

fn member_page(w: &Workspace, items: &[Member], offset: usize, user_id: &str) -> El {
    let mut page = col()
        .key("workspace/member-list")
        .gap(10.)
        .child(title("Members"));
    if w.role.manages() {
        page = page.child(
            row()
                .key("workspace/invitation-actions")
                .gap(8.)
                .child(button("workspace/new-invite", "Invite member", true, |s| {
                    s.workspaces.email = input(false);
                    s.workspaces.invite_role = Role::Member;
                    s.workspaces.panel = Panel::Invite;
                    s.clear_notice();
                }))
                .child(link(
                    "workspace/outgoing",
                    "Pending invitations",
                    Target::Outgoing(w.id.clone(), 0),
                )),
        );
    }
    for member in items {
        let user = &member.user_id;
        let target = Target::Members(w.id.clone(), offset);
        let mut card = col()
            .key(format!("workspace/member/{user}"))
            .gap(6.)
            .padding(8.)
            .fill(opencode(true).layer)
            .radius(controls::PANEL_RADIUS)
            .child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(avatar(&member.display_name))
                    .child(title(&member.display_name).truncate()),
            )
            .child(
                note(&format!(
                    "{} · Joined {}",
                    member.role.label(),
                    date(&member.joined_at)
                ))
                .wrap(),
            );
        if user != user_id && member.role != Role::Owner {
            if w.role == Role::Owner || (w.role == Role::Admin && member.role == Role::Member) {
                card = card.child(confirm_action(
                    format!("workspace/remove/{user}"),
                    "Remove member",
                    "Remove this member from the workspace?",
                    Mutation::Remove(w.id.clone(), user.clone()),
                    target.clone(),
                ));
            }
            if w.role == Role::Owner {
                let (label, role) = if member.role == Role::Member {
                    ("Promote to admin", Role::Admin)
                } else {
                    ("Demote to member", Role::Member)
                };
                card = card
                    .child(confirm_action(
                        format!("workspace/role/{user}"),
                        label,
                        "Change this member’s role?",
                        Mutation::SetRole(w.id.clone(), user.clone(), role),
                        target.clone(),
                    ))
                    .child(confirm_action(
                        format!("workspace/transfer/{user}"),
                        "Transfer ownership",
                        "Transfer ownership to this member? You will become an admin.",
                        Mutation::Transfer(w.id.clone(), user.clone()),
                        target,
                    ));
            }
        }
        page = page.child(card);
    }
    page.child(pager(offset, items.len(), |n| {
        Target::Members(w.id.clone(), n)
    }))
}

fn outgoing_page(w: &Workspace, items: &[Outgoing], offset: usize) -> El {
    let mut page = col()
        .key("workspace/outbox")
        .gap(10.)
        .child(title("Pending invitations"));
    if items.is_empty() {
        page = page.child(note("No pending invitations.").key("workspace/outbox-empty"));
    }
    for item in items {
        page = page.child(
            col()
                .key(format!("workspace/pending/{}", item.id))
                .gap(6.)
                .child(title(&item.recipient).wrap())
                .child(
                    note(&format!(
                        "{} · Expires {}",
                        item.role.label(),
                        date(&item.expires_at)
                    ))
                    .wrap(),
                )
                .child(confirm_action(
                    format!("workspace/revoke/{}", item.id),
                    "Revoke invitation",
                    "Revoke this invitation?",
                    Mutation::Revoke(w.id.clone(), item.id.clone()),
                    Target::Outgoing(w.id.clone(), offset),
                )),
        );
    }
    page.child(pager(offset, items.len(), |n| {
        Target::Outgoing(w.id.clone(), n)
    }))
}

fn invite_form(s: &State, w: &Workspace) -> El {
    let state = &s.workspaces;
    let mut form = col()
        .key("workspace/invite-form")
        .gap(10.)
        .child(title("Invite a Thread user"))
        .child(
            note("Use the exact email address. Invitations appear inside Thread, not by email.")
                .wrap(),
        )
        .child(field(
            "workspace/invite-email",
            "Email address",
            &state.email,
            |s| &mut s.workspaces.email,
        ))
        .child(note(&format!("Role: {}", state.invite_role.label())));
    if w.role == Role::Owner {
        form = form.child(
            row()
                .gap(8.)
                .child(button(
                    "workspace/choose-member",
                    "Member",
                    state.invite_role == Role::Member,
                    |s| s.workspaces.invite_role = Role::Member,
                ))
                .child(button(
                    "workspace/choose-admin",
                    "Admin",
                    state.invite_role == Role::Admin,
                    |s| s.workspaces.invite_role = Role::Admin,
                )),
        );
    }
    let id = w.id.clone();
    let email = state.email.text.trim();
    form.child(controls::enabled(
        button("workspace/send-invite", "Invite", true, move |s| {
            s.workspace_job(Job::Change(
                Mutation::Invite(
                    id.clone(),
                    s.workspaces.email.text.trim().to_owned(),
                    s.workspaces.invite_role,
                ),
                Some(Target::Outgoing(id.clone(), 0)),
            ));
        }),
        email.len() <= 254 && email.contains('@'),
    ))
    .child(link(
        "workspace/cancel-invite",
        "Cancel",
        Target::Members(w.id.clone(), 0),
    ))
}
