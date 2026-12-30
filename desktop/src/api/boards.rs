use super::{
    Client, Error, Token,
    workspaces::{Member, id},
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ureq::http::{Method, StatusCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Private,
    Workspace,
}

impl Visibility {
    pub fn label(self) -> &'static str {
        match self {
            Self::Private => "Private",
            Self::Workspace => "Workspace visible",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Background {
    Slate,
    Blue,
    Green,
    Violet,
    Amber,
}

impl Background {
    pub const ALL: [Self; 5] = [
        Self::Slate,
        Self::Blue,
        Self::Green,
        Self::Violet,
        Self::Amber,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Slate => "Slate",
            Self::Blue => "Blue",
            Self::Green => "Green",
            Self::Violet => "Violet",
            Self::Amber => "Amber",
        }
    }
}

#[derive(Clone, Deserialize)]
pub struct Board {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub background_color: Background,
    pub archived_at: Option<String>,
    pub can_manage: bool,
    pub admin_count: u64,
    pub can_lifecycle: bool,
    pub starred: bool,
}

#[derive(Deserialize)]
pub struct RecoveryBoard {
    pub id: String,
    pub archived: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BoardRole {
    Admin,
    Member,
}

#[derive(Clone, Serialize)]
pub struct BoardDraft {
    pub name: String,
    pub description: Option<String>,
    pub visibility: Visibility,
    pub background_color: Background,
}

#[derive(Clone)]
pub enum Mutation {
    Create(String, BoardDraft),
    Update(String, BoardDraft),
    Archive(String),
    Restore(String),
    Delete(String),
    Add(String, String, BoardRole),
    Role(String, String, BoardRole),
    Remove(String, String),
    Star(String, bool),
}

#[derive(Deserialize)]
struct Boards<T> {
    boards: Vec<T>,
}

fn board_path(board: &str) -> Result<String, Error> {
    Ok(format!("/api/v1/boards/{}", id(board)?))
}

impl Client {
    fn board_get<T: serde::de::DeserializeOwned>(
        &self,
        token: &Token,
        path: &str,
    ) -> Result<T, Error> {
        self.json(
            Method::GET,
            path,
            StatusCode::OK,
            None::<&()>,
            Some(token.text()),
        )
    }

    pub fn boards(
        &self,
        token: &Token,
        workspace: &str,
        archived: bool,
        offset: usize,
    ) -> Result<Vec<Board>, Error> {
        self.board_get::<Boards<Board>>(
            token,
            &format!(
                "/api/v1/workspaces/{}/boards?archived={archived}&offset={offset}",
                id(workspace)?
            ),
        )
        .map(|p| p.boards)
    }

    pub fn recoverable_boards(
        &self,
        token: &Token,
        workspace: &str,
        offset: usize,
    ) -> Result<Vec<RecoveryBoard>, Error> {
        self.board_get::<Boards<RecoveryBoard>>(
            token,
            &format!(
                "/api/v1/workspaces/{}/boards?scope=recovery&offset={offset}",
                id(workspace)?
            ),
        )
        .map(|p| p.boards)
    }

    pub fn starred_boards(&self, token: &Token, offset: usize) -> Result<Vec<Board>, Error> {
        self.board_get::<Boards<Board>>(
            token,
            &format!("/api/v1/users/me/starred-boards?offset={offset}"),
        )
        .map(|p| p.boards)
    }

    pub fn board(&self, token: &Token, board: &str) -> Result<Board, Error> {
        self.board_get(token, &board_path(board)?)
    }

    pub fn board_members(
        &self,
        token: &Token,
        board: &str,
        offset: usize,
    ) -> Result<Vec<Member>, Error> {
        #[derive(Deserialize)]
        struct Page {
            members: Vec<Member>,
        }
        self.board_get::<Page>(
            token,
            &format!("{}/members?offset={offset}", board_path(board)?),
        )
        .map(|p| p.members)
    }

    pub fn mutate_board(&self, token: &Token, action: Mutation) -> Result<Option<Board>, Error> {
        let body =
            |draft: BoardDraft| serde_json::to_value(draft).map_err(|_| Error::InvalidRequest);
        let (method, path, code, data) = match action {
            Mutation::Create(w, draft) => (
                Method::POST,
                format!("/api/v1/workspaces/{}/boards", id(&w)?),
                StatusCode::CREATED,
                Some(body(draft)?),
            ),
            Mutation::Update(b, draft) => (
                Method::PATCH,
                board_path(&b)?,
                StatusCode::OK,
                Some(body(draft)?),
            ),
            Mutation::Archive(b) => (
                Method::POST,
                format!("{}/archive", board_path(&b)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Restore(b) => (
                Method::POST,
                format!("{}/restore", board_path(&b)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Delete(b) => (
                Method::DELETE,
                board_path(&b)?,
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Add(b, u, role) => (
                Method::POST,
                format!("{}/members", board_path(&b)?),
                StatusCode::NO_CONTENT,
                Some(json!({"user_id":id(&u)?,"role":role})),
            ),
            Mutation::Role(b, u, role) => (
                Method::PATCH,
                format!("{}/members/{}", board_path(&b)?, id(&u)?),
                StatusCode::NO_CONTENT,
                Some(json!({"role":role})),
            ),
            Mutation::Remove(b, u) => (
                Method::DELETE,
                format!("{}/members/{}", board_path(&b)?, id(&u)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Star(b, on) => (
                if on { Method::PUT } else { Method::DELETE },
                format!("{}/star", board_path(&b)?),
                StatusCode::NO_CONTENT,
                None,
            ),
        };
        if code == StatusCode::NO_CONTENT {
            self.json::<()>(method, &path, code, data.as_ref(), Some(token.text()))?;
            Ok(None)
        } else {
            self.json(method, &path, code, data.as_ref(), Some(token.text()))
                .map(Some)
        }
    }
}
