use thread_desktop::{
    api::{Client, Error},
    config::Backend,
};

#[test]
#[ignore = "requires an explicitly configured local Blood test service"]
fn live_readiness() {
    let backend = Backend::from_env()
        .unwrap()
        .expect("set THREAD_BACKEND_URL");
    let expected = match std::env::var("THREAD_EXPECT_READINESS").as_deref() {
        Ok("ready") => Ok(()),
        Ok("unavailable") => Err(Error::Problem(503)),
        Ok("offline") => Err(Error::Network),
        Ok("timeout") => Err(Error::Timeout),
        _ => panic!("set THREAD_EXPECT_READINESS to ready, unavailable, offline, or timeout"),
    };
    assert_eq!(Client::new(backend).ready(), expected);
}
