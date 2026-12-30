use crate::{
    auth::{State, avatar, button, field, input, nav_button, note, title},
    controls,
    theme::opencode,
};
use rune::{Color, El, ScrollSpec, TextEdit, col, row};
use thread_desktop::api::{
    Client, Error, Token,
    boards::{Background, Board, BoardDraft, BoardRole, Mutation, RecoveryBoard, Visibility},
    workspaces::{Member, PAGE_SIZE, Role, Workspace},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shelf {
    Active,
    Archived,
    Recovery,
}

#[derive(Clone)]
pub(super) enum Target {
    Workspace(String, Shelf, usize),
    Favorites(usize),
    Open(String),
    Settings(String),
    Members(String, usize),
    Candidates(String, usize),
}

pub(super) enum Job {
    Fetch(Target),
    Change(Mutation, Option<Target>),
}

pub(super) enum Panel {
    None,
    Shelf(Workspace, Shelf, Vec<Board>, usize),
    Recovery(Workspace, Vec<RecoveryBoard>, usize),
    Favorites(Vec<Board>, usize),
    Canvas(Workspace, Board),
    Create(Workspace),
    Settings(Workspace, Board),
    Members(Workspace, Board, Vec<Member>, usize),
    Candidates(Workspace, Board, Vec<Member>, usize),
}

pub(super) struct Update {
    pub panel: Result<Panel, Error>,
    pub stars: Option<Vec<Board>>,
    pub notice: &'static str,
    pub clear: bool,
}

fn status(error: Error, code: u16) -> bool {
    matches!(error, Error::Http(s) | Error::Problem(s) if s == code)
}

impl Job {
    pub fn run(self, client: &Client, token: &Token, fallback: Option<String>) -> Update {
        let (panel, changed, mut notice) = match self {
            Self::Fetch(target) => (fetch(target, client, token), false, ""),
            Self::Change(action, target) => match client.mutate_board(token, action) {
                Ok(board) => {
                    let result = match (target, board) {
                        (Some(target), _) => fetch(target, client, token),
                        (None, Some(b)) => client
                            .workspace(token, &b.workspace_id)
                            .map(|w| Panel::Canvas(w, b)),
                        _ => Err(Error::InvalidResponse),
                    };
                    (result, true, "Board updated.")
                }
                Err(error) => (Err(error), false, ""),
            },
        };
        let mut panel = panel;
        let inaccessible = panel
            .as_ref()
            .is_err_and(|e| status(*e, 404) || status(*e, 403));
        let clear = inaccessible || (changed && panel.is_err());
        if inaccessible {
            notice = if changed {
                "Board updated. It is no longer accessible."
            } else {
                "This board or action is no longer available."
            };
            if let Some(workspace) = fallback {
                panel = fetch(
                    Target::Workspace(workspace, Shelf::Active, 0),
                    client,
                    token,
                );
            }
        } else if changed && panel.is_err() {
            notice = "The change was saved, but the board could not be refreshed.";
        }
        let stars = if panel.as_ref().is_err_and(|e| status(*e, 401)) {
            None
        } else {
            match client.starred_boards(token, 0) {
                Ok(stars) => Some(stars),
                Err(e) if status(e, 401) => {
                    panel = Err(e);
                    None
                }
                Err(_) => None,
            }
        };
        Update {
            panel,
            stars,
            notice,
            clear,
        }
    }
}

fn fetch(target: Target, client: &Client, token: &Token) -> Result<Panel, Error> {
    Ok(match target {
        Target::Workspace(id, Shelf::Recovery, offset) => Panel::Recovery(
            client.workspace(token, &id)?,
            client.recoverable_boards(token, &id, offset)?,
            offset,
        ),
        Target::Workspace(id, shelf, offset) => Panel::Shelf(
            client.workspace(token, &id)?,
            shelf,
            client.boards(token, &id, shelf == Shelf::Archived, offset)?,
            offset,
        ),
        Target::Favorites(offset) => {
            Panel::Favorites(client.starred_boards(token, offset)?, offset)
        }
        Target::Open(id) => {
            let b = client.board(token, &id)?;
            Panel::Canvas(client.workspace(token, &b.workspace_id)?, b)
        }
        Target::Settings(id) => {
            let b = client.board(token, &id)?;
            Panel::Settings(client.workspace(token, &b.workspace_id)?, b)
        }
        Target::Members(id, offset) => {
            let b = client.board(token, &id)?;
            Panel::Members(
                client.workspace(token, &b.workspace_id)?,
                b,
                client.board_members(token, &id, offset)?,
                offset,
            )
        }
        Target::Candidates(id, offset) => {
            let b = client.board(token, &id)?;
            let w = client.workspace(token, &b.workspace_id)?;
            let candidates = client.eligible_board_members(token, &w.id, &id, offset)?;
            Panel::Candidates(w, b, candidates, offset)
        }
    })
}

pub(super) struct BoardState {
    pub panel: Panel,
    pub stars: Vec<Board>,
    name: TextEdit,
    description: TextEdit,
    visibility: Visibility,
    color: Background,
    confirm: Option<(String, Mutation, Target)>,
}

impl Default for BoardState {
    fn default() -> Self {
        Self {
            panel: Panel::None,
            stars: Vec::new(),
            name: input(false),
            description: input(false),
            visibility: Visibility::Private,
            color: Background::Slate,
            confirm: None,
        }
    }
}

impl BoardState {
    pub fn workspace_id(&self) -> Option<&str> {
        match &self.panel {
            Panel::Shelf(w, ..)
            | Panel::Recovery(w, ..)
            | Panel::Canvas(w, ..)
            | Panel::Create(w)
            | Panel::Settings(w, ..)
            | Panel::Members(w, ..)
            | Panel::Candidates(w, ..) => Some(&w.id),
            Panel::None | Panel::Favorites(..) => None,
        }
    }

    pub fn apply(&mut self, panel: Panel) {
        self.name = input(false);
        self.description = input(false);
        self.visibility = Visibility::Private;
        self.color = Background::Slate;
        self.confirm = None;
        if let Panel::Settings(_, b) = &panel {
            self.name.text.clone_from(&b.name);
            self.description.text = b.description.clone().unwrap_or_default();
            self.visibility = b.visibility;
            self.color = b.background_color;
        }
        self.panel = panel;
    }

    fn draft(&self) -> Option<BoardDraft> {
        let name = self.name.text.trim();
        let desc = self.description.text.trim();
        ((1..=80).contains(&name.chars().count())
            && !name.chars().any(char::is_control)
            && desc.chars().count() <= 1000)
            .then(|| BoardDraft {
                name: name.to_owned(),
                description: (!desc.is_empty()).then(|| desc.to_owned()),
                visibility: self.visibility,
                background_color: self.color,
            })
    }
}

fn color(background: Background) -> Color {
    Color::srgb(match background {
        Background::Slate => 0x303741,
        Background::Blue => 0x254572,
        Background::Green => 0x245039,
        Background::Violet => 0x4c3864,
        Background::Amber => 0x664925,
    })
}

pub(super) fn sidebar(s: &State) -> El {
    let mut nav = col().key("boards/sidebar").gap(4.).child(nav_button(
        "boards/favorites",
        "Starred boards",
        false,
        |s| s.board_fetch(Target::Favorites(0), None),
    ));
    if !s.boards.stars.is_empty() {
        let mut items = col()
            .key("boards/sidebar-items")
            .gap(4.)
            .h((s.boards.stars.len().min(3) as f32) * 32.)
            .scroll(ScrollSpec {
                stick_bottom: false,
            });
        for board in &s.boards.stars {
            let (id, workspace) = (board.id.clone(), board.workspace_id.clone());
            items = items.child(nav_button(
                format!("board/starred/{id}"),
                &board.name,
                false,
                move |s| s.board_fetch(Target::Open(id.clone()), Some(workspace.clone())),
            ));
        }
        nav = nav.child(items);
    }
    nav
}

pub(super) fn workspace_preview(w: &Workspace, boards: &[Board]) -> El {
    col()
        .key("boards/workspace-preview")
        .gap(10.)
        .child(title("Boards"))
        .child(shelf_actions(w, Shelf::Active))
        .child(grid(boards, Some(&w.id), Shelf::Active, 0))
        .child(if boards.len() == PAGE_SIZE {
            link(
                "boards/browse",
                "Browse all boards",
                Target::Workspace(w.id.clone(), Shelf::Active, 0),
                &w.id,
            )
        } else {
            col()
        })
}

pub(super) fn view(s: &State) -> El {
    let b = &s.boards;
    if let Some((message, action, target)) = &b.confirm {
        let (action, target) = (action.clone(), target.clone());
        return col()
            .key("board/confirm-page")
            .gap(12.)
            .child(title(message).wrap())
            .child(
                row()
                    .gap(8.)
                    .child(button("board/confirm", "Confirm", true, move |s| {
                        s.boards.confirm = None;
                        s.board_job(Job::Change(action.clone(), Some(target.clone())), None);
                    }))
                    .child(button("board/cancel-confirmation", "Cancel", false, |s| {
                        s.boards.confirm = None
                    })),
            );
    }
    match &b.panel {
        Panel::None => col()
            .child(title("Boards"))
            .child(note("Choose a workspace to browse its boards.")),
        Panel::Shelf(w, shelf, boards, offset) => col()
            .key("boards/shelf")
            .gap(12.)
            .child(workspace_header(w))
            .child(title(if *shelf == Shelf::Archived {
                "Archived boards"
            } else {
                "Boards"
            }))
            .child(shelf_actions(w, *shelf))
            .child(grid(boards, Some(&w.id), *shelf, *offset))
            .child(pager(
                *offset,
                boards.len(),
                |n| Target::Workspace(w.id.clone(), *shelf, n),
                &w.id,
            )),
        Panel::Recovery(w, boards, offset) => recovery_view(w, boards, *offset),
        Panel::Favorites(boards, offset) => col()
            .key("boards/starred-page")
            .gap(12.)
            .child(title("Starred boards"))
            .child(grid(boards, None, Shelf::Active, *offset))
            .child(pager(*offset, boards.len(), Target::Favorites, "")),
        Panel::Canvas(w, b) => canvas(w, b),
        Panel::Create(w) => editor(s, w, None),
        Panel::Settings(w, b) => editor(s, w, Some(b)),
        Panel::Members(w, b, members, offset) => member_view(w, b, members, *offset),
        Panel::Candidates(w, b, candidates, offset) => candidate_view(w, b, candidates, *offset),
    }
}

fn link(key: impl Into<String>, label: &'static str, target: Target, workspace: &str) -> El {
    let workspace = (!workspace.is_empty()).then(|| workspace.to_owned());
    button(key, label, false, move |s| {
        s.board_fetch(target.clone(), workspace.clone())
    })
}

fn workspace_header(w: &Workspace) -> El {
    let id = w.id.clone();
    col()
        .key("boards/workspace-header")
        .gap(6.)
        .child(title(&w.name).wrap())
        .child(button(
            "boards/back-workspace",
            "Workspace overview",
            false,
            move |s| s.workspace_fetch(crate::workspaces::Target::Detail(id.clone())),
        ))
}

fn shelf_actions(w: &Workspace, shelf: Shelf) -> El {
    let mut actions = col().key("boards/shelf-actions").gap(6.);
    if shelf != Shelf::Active {
        actions = actions.child(link(
            "boards/active",
            "Active boards",
            Target::Workspace(w.id.clone(), Shelf::Active, 0),
            &w.id,
        ));
    } else {
        let space = w.clone();
        actions = actions.child(
            row()
                .gap(8.)
                .child(button("boards/create", "Create board", true, move |s| {
                    s.open_board_create(space.clone())
                }))
                .child(link(
                    "boards/archived",
                    "Archived boards",
                    Target::Workspace(w.id.clone(), Shelf::Archived, 0),
                    &w.id,
                )),
        );
    }
    if w.role.manages() && shelf != Shelf::Recovery {
        actions = actions.child(link(
            "boards/recovery",
            "Private board recovery",
            Target::Workspace(w.id.clone(), Shelf::Recovery, 0),
            &w.id,
        ));
    }
    actions
}

fn grid(boards: &[Board], workspace: Option<&str>, shelf: Shelf, offset: usize) -> El {
    let mut grid = col().key("boards/grid").gap(10.);
    if workspace.is_some() && shelf == Shelf::Active && boards.iter().any(|b| b.starred) {
        let mut starred = col()
            .key("boards/starred-section")
            .gap(6.)
            .child(title("Starred here"));
        for b in boards.iter().filter(|b| b.starred) {
            let (id, workspace) = (b.id.clone(), b.workspace_id.clone());
            starred = starred.child(nav_button(
                format!("boards/featured/{id}"),
                &b.name,
                false,
                move |s| {
                    s.board_fetch(Target::Open(id.clone()), Some(workspace.clone()));
                },
            ));
        }
        grid = grid
            .child(starred)
            .child(title("All boards").key("boards/all-title"));
    }
    if boards.is_empty() {
        return grid.child(
            note(if shelf == Shelf::Archived {
                "No archived boards."
            } else {
                "No boards on this page."
            })
            .key("boards/empty"),
        );
    }
    for (i, group) in boards.chunks(2).enumerate() {
        let mut tiles = row().key(format!("boards/row/{i}")).gap(8.);
        for board in group {
            let target = workspace.map_or(Target::Favorites(offset), |id| {
                Target::Workspace(id.to_owned(), shelf, offset)
            });
            let mut card = col()
                .key(format!("boards/card/{}", board.id))
                .grow(1.)
                .shrink()
                .gap(6.)
                .padding(8.)
                .radius(controls::PANEL_RADIUS)
                .fill(color(board.background_color))
                .child(title(&board.name).truncate())
                .child(note(board.visibility.label()))
                .child(
                    link(
                        format!("board/open/{}", board.id),
                        "Open board",
                        Target::Open(board.id.clone()),
                        &board.workspace_id,
                    )
                    .label(format!("Open board {}", board.name)),
                );
            if board.archived_at.is_none() {
                card = card.child(star_button(board, target));
            }
            tiles = tiles.child(card);
        }
        grid = grid.child(tiles);
    }
    grid
}

fn star_button(board: &Board, target: Target) -> El {
    let (id, workspace, next) = (board.id.clone(), board.workspace_id.clone(), !board.starred);
    button(
        format!("board/star/{id}"),
        if next { "Star" } else { "Unstar" },
        false,
        move |s| {
            s.board_job(
                Job::Change(Mutation::Star(id.clone(), next), Some(target.clone())),
                Some(workspace.clone()),
            );
        },
    )
    .label(format!(
        "{} {}",
        if next { "Star" } else { "Unstar" },
        board.name
    ))
}

fn heading(w: &Workspace, b: &Board) -> El {
    let page = Target::Workspace(
        w.id.clone(),
        if b.archived_at.is_some() {
            Shelf::Archived
        } else {
            Shelf::Active
        },
        0,
    );
    let mut nav = row()
        .gap(8.)
        .child(link(
            "board/canvas",
            "Board",
            Target::Open(b.id.clone()),
            &w.id,
        ))
        .child(link(
            "board/members",
            "Members",
            Target::Members(b.id.clone(), 0),
            &w.id,
        ));
    if b.can_manage || b.can_lifecycle {
        nav = nav.child(link(
            "board/settings",
            "Board settings",
            Target::Settings(b.id.clone()),
            &w.id,
        ));
    }
    let mut head = col()
        .key("board/header")
        .gap(8.)
        .child(link("board/back-boards", "Back to boards", page, &w.id))
        .child(note(&format!("{} · {}", w.name, b.visibility.label())).truncate())
        .child(title(&b.name).wrap())
        .child(nav);
    if b.archived_at.is_some() {
        head = head.child(note("Archived · Read-only").key("board/read-only"));
    }
    head
}

fn canvas(w: &Workspace, b: &Board) -> El {
    let mut view = col().key("board/canvas-page").gap(12.).child(heading(w, b));
    if b.archived_at.is_none() {
        view = view.child(star_button(b, Target::Open(b.id.clone())));
    }
    view.child(
        row()
            .key("board/content")
            .w_full()
            .h(230.)
            .padding(12.)
            .radius(controls::PANEL_RADIUS)
            .fill(color(b.background_color))
            .child(
                col()
                    .gap(8.)
                    .child(title(if b.archived_at.is_some() {
                        "This board is archived"
                    } else {
                        "Your board is ready"
                    }))
                    .child(
                        note(
                            b.description
                                .as_deref()
                                .unwrap_or("Lists and cards are not available yet."),
                        )
                        .wrap_anywhere(),
                    ),
            ),
    )
}

fn editor(s: &State, w: &Workspace, board: Option<&Board>) -> El {
    let b = &s.boards;
    let mut view = col().key("board/editor").gap(10.);
    if let Some(board) = board {
        view = view.child(heading(w, board)).child(title("Board settings"));
    } else {
        view = view.child(workspace_header(w)).child(title("Create board"));
    }
    if board.is_none_or(|board| board.can_manage && board.archived_at.is_none()) {
        let mut visibility = row().gap(8.);
        for (key, value) in [
            ("board/private", Visibility::Private),
            ("board/workspace-visible", Visibility::Workspace),
        ] {
            visibility = visibility.child(button(
                key,
                value.label(),
                b.visibility == value,
                move |s| s.boards.visibility = value,
            ));
        }
        let mut palette = row().gap(5.);
        for value in Background::ALL {
            palette = palette.child(
                button(
                    format!("board/color/{}", value.label()),
                    value.label(),
                    b.color == value,
                    move |s| s.boards.color = value,
                )
                .fill(color(value)),
            );
        }
        let id = board.map(|b| b.id.clone());
        let parent = w.id.clone();
        let valid = b.draft().is_some_and(|draft| {
            board.is_none_or(|old| {
                draft.name != old.name
                    || draft.description != old.description
                    || draft.visibility != old.visibility
                    || draft.background_color != old.background_color
            })
        });
        view = view
            .child(field("board/name", "Name", &b.name, |s| &mut s.boards.name))
            .child(field(
                "board/description",
                "Description (optional)",
                &b.description,
                |s| &mut s.boards.description,
            ))
            .child(note("Visibility"))
            .child(visibility)
            .child(
                note(if b.visibility == Visibility::Private {
                    "Only explicit board members can open this board."
                } else {
                    "All current workspace members will be able to open this board."
                })
                .wrap(),
            )
            .child(note(&format!("Background: {}", b.color.label())))
            .child(palette)
            .child(controls::enabled(
                button(
                    "board/save",
                    if board.is_some() {
                        "Save changes"
                    } else {
                        "Create board"
                    },
                    true,
                    move |s| {
                        if let Some(draft) = s.boards.draft() {
                            let job = match &id {
                                Some(id) => Job::Change(
                                    Mutation::Update(id.clone(), draft),
                                    Some(Target::Settings(id.clone())),
                                ),
                                None => Job::Change(Mutation::Create(parent.clone(), draft), None),
                            };
                            s.board_job(job, Some(parent.clone()));
                        }
                    },
                ),
                valid,
            ));
    }
    match board {
        Some(b) if b.can_lifecycle => {
            view.child(lifecycle_actions(w, &b.id, b.archived_at.is_some(), false))
        }
        None => view.child(link(
            "board/cancel-create",
            "Cancel",
            Target::Workspace(w.id.clone(), Shelf::Active, 0),
            &w.id,
        )),
        _ => view,
    }
}

fn confirm(
    key: impl Into<String>,
    label: &'static str,
    prompt: impl Into<String>,
    mutation: Mutation,
    target: Target,
) -> El {
    let prompt = prompt.into();
    button(key, label, false, move |s| {
        s.boards.confirm = Some((prompt.clone(), mutation.clone(), target.clone()))
    })
}

fn lifecycle_actions(w: &Workspace, id: &str, archived: bool, recovery: bool) -> El {
    let after = if recovery {
        Target::Workspace(w.id.clone(), Shelf::Recovery, 0)
    } else {
        Target::Settings(id.to_owned())
    };
    let deletion = Target::Workspace(
        w.id.clone(),
        if recovery {
            Shelf::Recovery
        } else {
            Shelf::Archived
        },
        0,
    );
    let mut actions = row().key(format!("board/lifecycle/{id}")).gap(8.);
    if archived {
        actions = actions
            .child(confirm(
                format!("board/restore/{id}"),
                "Restore",
                "Restore this board to the active list?",
                Mutation::Restore(id.to_owned()),
                after,
            ))
            .child(confirm(
                format!("board/delete/{id}"),
                "Permanently delete",
                "Permanently delete this archived board? This cannot be undone.",
                Mutation::Delete(id.to_owned()),
                deletion,
            ));
    } else {
        actions = actions.child(confirm(
            format!("board/archive/{id}"),
            "Archive",
            "Archive this board and make it read-only?",
            Mutation::Archive(id.to_owned()),
            after,
        ));
    }
    actions
}

fn member_view(w: &Workspace, b: &Board, members: &[Member], offset: usize) -> El {
    let active_admin = b.can_manage && b.archived_at.is_none();
    let mut list = col()
        .key("board/member-page")
        .gap(10.)
        .child(heading(w, b))
        .child(title("Explicit board members"));
    list = list.child(note(if b.visibility == Visibility::Workspace { "Other workspace members have access without appearing here. Removing an explicit member does not remove inherited access." } else { "Only these workspace members can open this private board." }).wrap());
    if active_admin {
        list = list.child(link(
            "board/add-member",
            "Add workspace member",
            Target::Candidates(b.id.clone(), 0),
            &w.id,
        ));
    }
    for member in members {
        let user = &member.user_id;
        let role = if member.role == Role::Admin {
            BoardRole::Member
        } else {
            BoardRole::Admin
        };
        let mut card = col()
            .key(format!("board/member/{user}"))
            .gap(6.)
            .padding(8.)
            .radius(controls::PANEL_RADIUS)
            .fill(opencode(true).layer)
            .child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(avatar(&member.display_name))
                    .child(title(&member.display_name).truncate()),
            )
            .child(note(&format!(
                "{} · Joined {}",
                member.role.label(),
                member
                    .joined_at
                    .split('T')
                    .next()
                    .unwrap_or(&member.joined_at)
            )));
        if active_admin && !(member.role == Role::Admin && b.admin_count == 1) {
            let target = Target::Members(b.id.clone(), offset);
            card = card.child(
                row()
                    .gap(8.)
                    .child(confirm(
                        format!("board/role/{user}"),
                        if member.role == Role::Admin {
                            "Demote to member"
                        } else {
                            "Promote to admin"
                        },
                        format!("Change the board role for {}?", member.display_name),
                        Mutation::Role(b.id.clone(), user.clone(), role),
                        target.clone(),
                    ))
                    .child(confirm(
                        format!("board/remove/{user}"),
                        "Remove",
                        format!("Remove {} from this board?", member.display_name),
                        Mutation::Remove(b.id.clone(), user.clone()),
                        target,
                    )),
            );
        }
        if active_admin && member.role == Role::Admin && b.admin_count == 1 {
            card = card
                .child(note("Add another admin before removing or demoting this admin.").wrap());
        }
        list = list.child(card);
    }
    list.child(pager(
        offset,
        members.len(),
        |n| Target::Members(b.id.clone(), n),
        &w.id,
    ))
}

fn candidate_view(w: &Workspace, b: &Board, items: &[Member], offset: usize) -> El {
    let mut list = col()
        .key("board/candidate-page")
        .gap(8.)
        .child(heading(w, b))
        .child(title("Add an existing workspace member"));
    if !b.can_manage || b.archived_at.is_some() {
        return list.child(note("This board no longer accepts membership changes."));
    }
    list = list.child(
        note("Choose a person and their board role. Existing memberships cannot be added twice.")
            .wrap(),
    );
    if items.is_empty() {
        list = list.child(note("No eligible members on this page.").key("board/candidates-empty"));
    }
    for user in items {
        let row = row()
            .key(format!("board/candidate-actions/{}", user.user_id))
            .gap(6.);
        let mut actions = row;
        for (label, key, role) in [
            ("Add member", "member", BoardRole::Member),
            ("Add admin", "admin", BoardRole::Admin),
        ] {
            let (board, workspace, user_id) = (b.id.clone(), w.id.clone(), user.user_id.clone());
            actions = actions.child(
                button(
                    format!("board/add/{key}/{user_id}"),
                    label,
                    false,
                    move |s| {
                        s.board_job(
                            Job::Change(
                                Mutation::Add(board.clone(), user_id.clone(), role),
                                Some(Target::Members(board.clone(), 0)),
                            ),
                            Some(workspace.clone()),
                        );
                    },
                )
                .label(format!("{label}: {}", user.display_name)),
            );
        }
        list = list.child(
            col()
                .key(format!("board/candidate/{}", user.user_id))
                .gap(4.)
                .child(title(&user.display_name).truncate())
                .child(actions),
        );
    }
    list.child(pager(
        offset,
        items.len(),
        |n| Target::Candidates(b.id.clone(), n),
        &w.id,
    ))
}

fn recovery_view(w: &Workspace, boards: &[RecoveryBoard], offset: usize) -> El {
    let mut page = col().key("boards/recovery-page").gap(10.).child(workspace_header(w)).child(title("Private board recovery"))
        .child(note("Workspace managers may archive, restore, or delete private boards without opening them. Only board IDs and archive status are shown.").wrap())
        .child(shelf_actions(w, Shelf::Recovery));
    if boards.is_empty() {
        page = page.child(note("No private boards require recovery.").key("boards/recovery-empty"));
    }
    for b in boards {
        page = page.child(
            col()
                .key(format!("boards/recover/{}", b.id))
                .gap(6.)
                .child(note(&b.id).wrap_anywhere())
                .child(note(if b.archived { "Archived" } else { "Active" }))
                .child(lifecycle_actions(w, &b.id, b.archived, true)),
        );
    }
    page.child(pager(
        offset,
        boards.len(),
        |n| Target::Workspace(w.id.clone(), Shelf::Recovery, n),
        &w.id,
    ))
}

fn pager(offset: usize, count: usize, target: impl Fn(usize) -> Target, workspace: &str) -> El {
    let mut bar = row().key("boards/pager").gap(8.);
    if offset >= PAGE_SIZE {
        bar = bar.child(link(
            "boards/previous",
            "Previous",
            target(offset - PAGE_SIZE),
            workspace,
        ));
    }
    if count == PAGE_SIZE && offset < 1_000_000 {
        bar = bar.child(link(
            "boards/next",
            "Next",
            target(offset + PAGE_SIZE),
            workspace,
        ));
    }
    bar
}
