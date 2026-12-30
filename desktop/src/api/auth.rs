use super::{Client, Error};
use serde::{Deserialize, Serialize};
use ureq::http::{Method, StatusCode};
use zeroize::Zeroizing;

pub struct Token(Zeroizing<String>);
impl Token {
    pub fn new(value: String) -> Result<Self, Error> {
        let value = Zeroizing::new(value);
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
        if value.len() != 43
            || !value.bytes().all(|b| alphabet.contains(&b))
            || !alphabet
                .iter()
                .step_by(4)
                .any(|b| *b == value.as_bytes()[42])
        {
            return Err(Error::InvalidResponse);
        }
        Ok(Self(value))
    }
    pub(crate) fn text(&self) -> &str {
        &self.0
    }
}
#[derive(Deserialize)]
pub struct User {
    pub id: String,
    pub email: String,
    pub display_name: String,
    pub email_verified: bool,
    pub created_at: String,
}
#[derive(Deserialize)]
struct Issued {
    token: String,
    token_type: String,
    expires_at: String,
    user: Identity,
}
#[derive(Deserialize)]
struct Identity {
    id: String,
    email: String,
}
#[derive(Serialize)]
struct Login<'a> {
    email: &'a str,
    password: &'a str,
}
#[derive(Serialize)]
struct Registration<'a> {
    email: &'a str,
    password: &'a str,
    display_name: &'a str,
}
#[derive(Deserialize)]
pub struct Session {
    pub id: String,
    pub current: bool,
    pub user_agent: Option<String>,
    pub created_at: String,
    pub expires_at: String,
}
#[derive(Deserialize)]
struct Sessions {
    sessions: Vec<Session>,
}
impl Client {
    pub fn register(&self, email: &str, password: &str, name: &str) -> Result<User, Error> {
        self.json(
            Method::POST,
            "/api/v1/auth/register",
            StatusCode::CREATED,
            Some(&Registration {
                email,
                password,
                display_name: name,
            }),
            None,
        )
    }
    pub fn sign_in(&self, email: &str, password: &str) -> Result<(Token, User), Error> {
        let issued: Issued = self.json(
            Method::POST,
            "/api/v1/auth/token",
            StatusCode::OK,
            Some(&Login { email, password }),
            None,
        )?;
        let token = Token::new(issued.token)?;
        if issued.token_type != "Bearer" || !issued.expires_at.ends_with('Z') {
            return Err(Error::InvalidResponse);
        }
        let user = self.me(&token)?;
        if user.id != issued.user.id || user.email != issued.user.email {
            return Err(Error::InvalidResponse);
        }
        Ok((token, user))
    }
    pub fn me(&self, token: &Token) -> Result<User, Error> {
        self.json(
            Method::GET,
            "/api/v1/users/me",
            StatusCode::OK,
            None::<&()>,
            Some(token.text()),
        )
    }
    pub fn update_profile(&self, token: &Token, name: &str) -> Result<User, Error> {
        self.json(
            Method::PATCH,
            "/api/v1/users/me",
            StatusCode::OK,
            Some(&serde_json::json!({ "display_name": name })),
            Some(token.text()),
        )
    }
    pub fn change_password(&self, token: &Token, current: &str, next: &str) -> Result<(), Error> {
        #[derive(Serialize)]
        struct PasswordChange<'a> {
            current_password: &'a str,
            new_password: &'a str,
        }
        self.json(
            Method::POST,
            "/api/v1/auth/change-password",
            StatusCode::NO_CONTENT,
            Some(&PasswordChange {
                current_password: current,
                new_password: next,
            }),
            Some(token.text()),
        )
    }
    pub fn sessions(&self, token: &Token) -> Result<Vec<Session>, Error> {
        self.json::<Sessions>(
            Method::GET,
            "/api/v1/auth/sessions",
            StatusCode::OK,
            None::<&()>,
            Some(token.text()),
        )
        .map(|x| x.sessions)
    }
    pub fn logout(&self, token: &Token, all: bool) -> Result<(), Error> {
        self.json(
            Method::POST,
            if all {
                "/api/v1/auth/logout-all"
            } else {
                "/api/v1/auth/logout"
            },
            StatusCode::NO_CONTENT,
            None::<&()>,
            Some(token.text()),
        )
    }
    pub fn revoke(&self, token: &Token, id: &str) -> Result<(), Error> {
        if id.len() != 36
            || !id.bytes().enumerate().all(|(i, b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            })
        {
            return Err(Error::InvalidResponse);
        }
        self.json(
            Method::DELETE,
            &format!("/api/v1/auth/sessions/{id}"),
            StatusCode::NO_CONTENT,
            None::<&()>,
            Some(token.text()),
        )
    }
}
