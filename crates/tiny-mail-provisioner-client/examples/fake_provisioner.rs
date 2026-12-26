//! The fake service on a fixed port, for looking at tiny-mail's address
//! pages without a provider. It creates no mailboxes.
//!
//!   cargo run -p tiny-mail-provisioner-client --features fake --example fake_provisioner
//!
//! Then start tiny-mail with TINY_MAIL_PROVISIONER_URL=http://127.0.0.1:3907
//! and TINY_MAIL_PROVISIONER_TOKEN=dev.

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let fake = tiny_mail_provisioner_client::fake::Fake::default();
    fake.add_org("dev", Some(5));
    fake.trust_everyone();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3907").await?;
    eprintln!("fake mail service on http://127.0.0.1:3907, token: dev");
    axum::serve(listener, fake.router()).await
}
