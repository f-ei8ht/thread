use super::{Client, Error};
use serde::Deserialize;
use ureq::http::{Method, StatusCode};

#[derive(Deserialize)]
struct Readiness {
    status: Status,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Ok,
}

impl Client {
    pub fn ready(&self) -> Result<(), Error> {
        let Readiness { status: Status::Ok } =
            self.json::<Readiness>(Method::GET, "/readyz", StatusCode::OK, None::<&()>, None)?;
        Ok(())
    }
}
