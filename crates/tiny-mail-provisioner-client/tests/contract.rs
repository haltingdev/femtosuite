//! Client and fake service against the contract
//! (docs/spec/mail-provisioner.md).

use tiny_mail_provisioner_client::api::*;
use tiny_mail_provisioner_client::fake::Fake;
use tiny_mail_provisioner_client::{Provisioner, ServiceError};

const PASSWORD: &str = "abcdefghijklmnopqrstuA-1";

async fn start(limit: Option<u32>) -> (Fake, String, Provisioner) {
    let fake = Fake::default();
    fake.add_org("one", limit);
    let url = fake.serve().await.unwrap();
    let client = Provisioner::new(&url, "one").unwrap();
    (fake, url, client)
}

fn refused(code: &str) -> ServiceError {
    ServiceError::Refused(code.into())
}

#[tokio::test]
async fn from_a_domain_to_an_address_and_back() {
    let (fake, _, c) = start(Some(1)).await;
    let d = c.connect_domain("example.com").await.unwrap();
    assert_eq!((d.state.as_str(), d.reason.as_deref()), (STATE_PENDING, Some(REASON_OWNERSHIP)));
    assert_eq!(d.records.len(), 1, "nothing but the proof before it was found");
    assert_eq!(c.create_address("example.com", "anna").await.unwrap_err(), refused(ERR_DOMAIN_NOT_READY));

    fake.prove("one", "example.com");
    assert_eq!(c.check_domain("example.com").await.unwrap().state, STATE_READY);
    assert_eq!(c.connect_domain("example.com").await.unwrap().state, STATE_READY, "asking twice is harmless");

    let a = c.create_address("example.com", "anna").await.unwrap();
    assert_eq!((a.state.as_str(), a.password.as_str(), a.login.as_deref()), (STATE_READY, PASSWORD_NONE, Some("anna@example.com")));
    assert_eq!(c.create_address("example.com", "anna").await.unwrap(), a);
    assert_eq!(c.create_address("example.com", "ben").await.unwrap_err(), refused(ERR_LIMIT_REACHED));
    assert_eq!(c.status().await.unwrap().addresses, Quota { limit: Some(1), used: 1 });

    assert_eq!(c.set_password("example.com", "anna", "short").await.unwrap_err(), refused(ERR_INVALID));
    assert_eq!(c.set_password("example.com", "anna", PASSWORD).await.unwrap().password, PASSWORD_SET);
    assert_eq!(fake.password("anna@example.com").as_deref(), Some(PASSWORD));

    assert_eq!(c.disconnect_domain("example.com").await.unwrap_err(), refused(ERR_DOMAIN_HAS_ADDRESSES));
    c.delete_address("example.com", "anna").await.unwrap();
    c.disconnect_domain("example.com").await.unwrap();
    assert!(c.domains().await.unwrap().is_empty());
}

#[tokio::test]
async fn orgs_dont_see_each_other() {
    let (fake, url, one) = start(None).await;
    fake.add_org("two", None);
    let two = Provisioner::new(&url, "two").unwrap();
    let mine = one.connect_domain("example.com").await.unwrap();
    let theirs = two.connect_domain("example.com").await.unwrap();
    assert_ne!(mine.records[0].value, theirs.records[0].value, "a proof made for one org doesn't serve another");
    fake.prove("one", "example.com");
    one.check_domain("example.com").await.unwrap();
    one.create_address("example.com", "anna").await.unwrap();

    assert_eq!(two.check_domain("example.com").await.unwrap().state, STATE_PENDING, "nothing is said before the proof");
    fake.prove("two", "example.com");
    assert_eq!(two.check_domain("example.com").await.unwrap_err(), refused(ERR_DOMAIN_TAKEN));
    assert!(two.addresses("example.com").await.unwrap().is_empty());
    assert_eq!(two.delete_address("example.com", "anna").await.unwrap_err(), refused(ERR_NOT_FOUND));

    // Once the first org lets go, the domain is free.
    one.delete_address("example.com", "anna").await.unwrap();
    one.disconnect_domain("example.com").await.unwrap();
    assert_eq!(two.check_domain("example.com").await.unwrap().state, STATE_READY);
}

#[tokio::test]
async fn a_refused_token_is_not_tried_again_at_once() {
    let (fake, url, _) = start(None).await;
    let c = Provisioner::new(&url, "wrong").unwrap();
    assert!(matches!(c.status().await, Err(ServiceError::Unavailable(_))));
    let asked = fake.requests();
    assert!(matches!(c.domains().await, Err(ServiceError::Unavailable(_))));
    assert_eq!(fake.requests(), asked);
}

#[tokio::test]
async fn a_service_that_is_down_is_asked_again() {
    let (fake, _, c) = start(None).await;
    fake.set_down(true);
    assert!(matches!(c.status().await, Err(ServiceError::Unavailable(_))));
    fake.set_down(false);
    assert_eq!(c.status().await.unwrap().contract, CONTRACT);
}

#[test]
fn the_token_travels_encrypted() {
    for ok in
        ["https://mail.example.com", "https://mail.example.com/api/", "http://127.0.0.1:1", "http://localhost", "http://provisioner:80"]
    {
        assert!(Provisioner::new(ok, "t").is_ok(), "{ok}");
    }
    for bad in ["http://mail.example.com", "http://127.evil.example", "http://192.0.2.1", "ftp://localhost", "mail.example.com", ""] {
        assert!(Provisioner::new(bad, "t").is_err(), "{bad}");
    }
}
