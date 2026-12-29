use thread_desktop::{api::Token, credentials::Credentials};

#[test]
#[ignore = "requires an unlocked OS keyring and an unused fixture port"]
fn os_keyring_round_trip_is_scoped_to_backend_origin() {
    let a = Credentials::new("http://127.0.0.1:59107".parse().unwrap());
    let alias = Credentials::new("http://127.0.0.1:59107/".parse().unwrap());
    let b = Credentials::new("http://127.0.0.1:59108".parse().unwrap());
    assert!(a.load().unwrap().is_none());
    assert!(b.load().unwrap().is_none());
    a.save(&Token::new("A".repeat(43)).unwrap()).unwrap();
    let found = alias.load();
    let isolated = b.load();
    a.clear().unwrap();
    assert!(found.unwrap().is_some());
    assert!(isolated.unwrap().is_none());
    assert!(alias.load().unwrap().is_none());
}

#[test]
fn rejects_noncanonical_session_tokens() {
    assert!(Token::new("A".repeat(43)).is_ok());
    assert!(Token::new(format!("{}B", "A".repeat(42))).is_err());
    assert!(Token::new(format!("{}=", "A".repeat(42))).is_err());
    assert!(Token::new("A".repeat(42)).is_err());
}
