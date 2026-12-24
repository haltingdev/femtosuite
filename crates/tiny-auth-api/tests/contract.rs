//! Contract checks for tiny-auth-api.

use tiny_auth_api::*;

#[test]
fn email_plausibility() {
    for ok in ["a@example.com", "first.last+tag@sub.example.co.uk", "x@b.de"] {
        assert!(is_plausible_email(ok), "{ok}");
    }
    for bad in ["", "a", "@example.com", "a@", "a@b", "a@@b.com", "a b@c.de", "a@b..de", "a@-b.de", "<a@b.de>", "a@b.de,c@d.de"] {
        assert!(!is_plausible_email(bad), "{bad}");
    }
}

#[test]
fn invite_locale_format_is_validated() {
    let mut input = InviteInput { email: "a@example.com".to_string(), name: String::new(), locale: None, role: None };
    assert!(input.validate().is_ok());
    for ok in ["en", "de", "de-CH", "pt-BR"] {
        input.locale = Some(ok.to_string());
        assert!(input.validate().is_ok(), "{ok}");
    }
    for bad in ["", "de_CH", "deutsch!", "a b", &"x".repeat(36)] {
        input.locale = Some(bad.to_string());
        let err = input.validate().unwrap_err();
        assert_eq!(err.code, "locale-invalid", "{bad}");
        assert_eq!(err.args[0], ("value".to_string(), bad.to_string()));
    }
}

/// An invitation names the role it grants (ADR 59); none means member.
#[test]
fn invite_role_is_one_of_the_roles() {
    let mut input = InviteInput { email: "a@example.com".to_string(), name: String::new(), locale: None, role: None };
    assert!(input.validate().is_ok());
    for ok in ROLES {
        input.role = Some(ok.to_string());
        assert!(input.validate().is_ok(), "{ok}");
    }
    for bad in ["", "owner", "Admin", " guest"] {
        input.role = Some(bad.to_string());
        assert_eq!(input.validate().unwrap_err().code, "role-invalid", "{bad}");
    }
}
