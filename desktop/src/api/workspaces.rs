use super::{Client, Error, Token};
use serde::{Deserialize, Serialize};
use serde_json::json;
use ureq::http::{Method, StatusCode};

pub const PAGE_SIZE: usize = 50;
const ROOT: &str = "/api/v1/workspaces";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

impl Role {
    pub fn label(self) -> &'static str {
        match self {
            Self::Owner => "Owner",
            Self::Admin => "Admin",
            Self::Member => "Member",
        }
    }

    pub fn manages(self) -> bool {
        self != Self::Member
    }
}

#[derive(Clone, Deserialize)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub role: Role,
    pub member_count: u64,
}

#[derive(Deserialize)]
pub struct Member {
    pub user_id: String,
    pub display_name: String,
    pub role: Role,
    pub joined_at: String,
}

#[derive(Deserialize)]
pub struct Outgoing {
    pub id: String,
    pub recipient: String,
    pub role: Role,
    pub expires_at: String,
}

#[derive(Deserialize)]
pub struct Incoming {
    pub id: String,
    pub workspace_name: String,
    pub inviter: String,
    pub role: Role,
    pub expires_at: String,
}

#[derive(Clone)]
pub enum Mutation {
    Create(String, Option<String>),
    Edit(String, String, Option<String>),
    Delete(String),
    Leave(String),
    SetRole(String, String, Role),
    Remove(String, String),
    Transfer(String, String),
    Invite(String, String, Role),
    Revoke(String, String),
    Reply(String, bool),
}

pub(super) fn id(value: &str) -> Result<&str, Error> {
    if value.len() == 36
        && value.bytes().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    {
        Ok(value)
    } else {
        Err(Error::InvalidResponse)
    }
}

fn workspace_path(workspace: &str) -> Result<String, Error> {
    Ok(format!("{ROOT}/{}", id(workspace)?))
}

impl Client {
    fn workspace_get<T: serde::de::DeserializeOwned>(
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

    pub fn workspaces(&self, token: &Token, offset: usize) -> Result<Vec<Workspace>, Error> {
        #[derive(Deserialize)]
        struct Page {
            workspaces: Vec<Workspace>,
        }
        self.workspace_get::<Page>(token, &format!("{ROOT}?offset={offset}"))
            .map(|p| p.workspaces)
    }

    pub fn workspace(&self, token: &Token, workspace: &str) -> Result<Workspace, Error> {
        self.workspace_get(token, &workspace_path(workspace)?)
    }

    pub fn members(
        &self,
        token: &Token,
        workspace: &str,
        offset: usize,
    ) -> Result<Vec<Member>, Error> {
        self.filtered_members(token, workspace, offset, None)
    }

    pub fn eligible_board_members(
        &self,
        token: &Token,
        workspace: &str,
        board: &str,
        offset: usize,
    ) -> Result<Vec<Member>, Error> {
        self.filtered_members(token, workspace, offset, Some(id(board)?))
    }

    fn filtered_members(
        &self,
        token: &Token,
        workspace: &str,
        offset: usize,
        board: Option<&str>,
    ) -> Result<Vec<Member>, Error> {
        #[derive(Deserialize)]
        struct Page {
            members: Vec<Member>,
        }
        let mut path = format!("{}/members?offset={offset}", workspace_path(workspace)?);
        if let Some(board) = board {
            path.push_str("&eligible_board=");
            path.push_str(board);
        }
        self.workspace_get::<Page>(token, &path).map(|p| p.members)
    }

    pub fn outgoing(
        &self,
        token: &Token,
        workspace: &str,
        offset: usize,
    ) -> Result<Vec<Outgoing>, Error> {
        #[derive(Deserialize)]
        struct Page {
            invitations: Vec<Outgoing>,
        }
        self.workspace_get::<Page>(
            token,
            &format!("{}/invitations?offset={offset}", workspace_path(workspace)?),
        )
        .map(|p| p.invitations)
    }

    pub fn incoming(&self, token: &Token, offset: usize) -> Result<Vec<Incoming>, Error> {
        #[derive(Deserialize)]
        struct Page {
            invitations: Vec<Incoming>,
        }
        self.workspace_get::<Page>(
            token,
            &format!("/api/v1/users/me/invitations?offset={offset}"),
        )
        .map(|p| p.invitations)
    }

    pub fn workspace_mutation(
        &self,
        token: &Token,
        action: Mutation,
    ) -> Result<Option<Workspace>, Error> {
        let (method, path, expected, body) = match action {
            Mutation::Create(name, description) => (
                Method::POST,
                ROOT.into(),
                StatusCode::CREATED,
                Some(json!({"name":name,"description":description})),
            ),
            Mutation::Edit(w, name, description) => (
                Method::PATCH,
                workspace_path(&w)?,
                StatusCode::OK,
                Some(json!({"name":name,"description":description})),
            ),
            Mutation::Delete(w) => (
                Method::DELETE,
                workspace_path(&w)?,
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Leave(w) => (
                Method::POST,
                format!("{}/leave", workspace_path(&w)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::SetRole(w, u, role) => (
                Method::PATCH,
                format!("{}/members/{}", workspace_path(&w)?, id(&u)?),
                StatusCode::NO_CONTENT,
                Some(json!({"role":role})),
            ),
            Mutation::Remove(w, u) => (
                Method::DELETE,
                format!("{}/members/{}", workspace_path(&w)?, id(&u)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Transfer(w, u) => (
                Method::POST,
                format!("{}/transfer-ownership", workspace_path(&w)?),
                StatusCode::NO_CONTENT,
                Some(json!({"user_id":id(&u)?})),
            ),
            Mutation::Invite(w, email, role) => (
                Method::POST,
                format!("{}/invitations", workspace_path(&w)?),
                StatusCode::ACCEPTED,
                Some(json!({"email":email,"role":role})),
            ),
            Mutation::Revoke(w, i) => (
                Method::DELETE,
                format!("{}/invitations/{}", workspace_path(&w)?, id(&i)?),
                StatusCode::NO_CONTENT,
                None,
            ),
            Mutation::Reply(i, accept) => (
                Method::POST,
                format!(
                    "/api/v1/invitations/{}/{}",
                    id(&i)?,
                    if accept { "accept" } else { "decline" }
                ),
                StatusCode::NO_CONTENT,
                None,
            ),
        };
        if matches!(expected, StatusCode::OK | StatusCode::CREATED) {
            return self
                .json(method, &path, expected, body.as_ref(), Some(token.text()))
                .map(Some);
        }
        self.json::<serde_json::Value>(method, &path, expected, body.as_ref(), Some(token.text()))?;
        Ok(None)
    }
}
