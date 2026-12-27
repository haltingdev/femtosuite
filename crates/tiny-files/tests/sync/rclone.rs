//! The real client: rclone, at the version DriveCraft bundles, keeps a
//! folder in sync the way DriveCraft does. Run with `scripts/ci.sh sync`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{boot_with, temp, Device, World};
use tiny_files::Limits;

/// One computer with a synced folder.
struct Computer {
    rclone: PathBuf,
    folder: PathBuf,
    state: PathBuf,
    env: Vec<(&'static str, String)>,
}

impl Computer {
    async fn new(name: &str, d: &Device) -> Self {
        let rclone = PathBuf::from(std::env::var_os("TINY_TEST_RCLONE").expect("TINY_TEST_RCLONE: run scripts/ci.sh sync"));
        let (folder, state) = (temp(&format!("{name}-folder")), temp(&format!("{name}-state")));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        let obscured = std::process::Command::new(&rclone).args(["obscure", &d.password]).output().unwrap();
        let env = vec![
            ("RCLONE_CONFIG", state.join("none.conf").display().to_string()),
            ("RCLONE_CONFIG_TINY_TYPE", "webdav".into()),
            ("RCLONE_CONFIG_TINY_VENDOR", "nextcloud".into()),
            ("RCLONE_CONFIG_TINY_URL", format!("{}/remote.php/dav/files/{}", d.base, d.user)),
            ("RCLONE_CONFIG_TINY_USER", "whoever".into()),
            ("RCLONE_CONFIG_TINY_PASS", String::from_utf8(obscured.stdout).unwrap().trim().into()),
            // rclone's default is 10 MiB: several parts with less content.
            ("RCLONE_CONFIG_TINY_NEXTCLOUD_CHUNK_SIZE", "256Ki".into()),
        ];
        let c = Self { rclone, folder, state, env };
        assert!(c.bisync(&["--resync"]).await.0, "the first sync");
        c
    }

    /// Whether it went well, and what rclone said.
    async fn bisync(&self, more: &[&str]) -> (bool, String) {
        let out = tokio::process::Command::new(&self.rclone)
            .envs(self.env.iter().map(|(k, v)| (*k, v)))
            .args(["bisync", &self.folder.display().to_string(), "tiny:", "--workdir", &self.state.display().to_string()])
            .args([
                "--compare",
                "size,modtime,checksum",
                "--create-empty-src-dirs",
                "--conflict-resolve",
                "newer",
                "--conflict-loser",
                "num",
            ])
            .args(["--resilient", "--recover", "--max-delete", "100", "--retries", "1", "--low-level-retries", "1", "-v"])
            .args(more)
            .output()
            .await
            .unwrap();
        (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
    }

    async fn sync(&self) {
        let (ok, said) = self.bisync(&[]).await;
        assert!(ok, "{said}");
    }

    /// Write a file whose time differs from that of any before.
    fn write(&self, path: &str, content: &[u8], minutes_ago: u64) {
        let path = self.folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, content).unwrap();
        let at = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * minutes_ago);
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
    }

    fn rename(&self, from: &str, to: &str) {
        std::fs::rename(self.folder.join(from), self.folder.join(to)).unwrap();
    }

    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            for e in std::fs::read_dir(at).unwrap() {
                let path = e.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    out.insert(path.strip_prefix(root).unwrap().display().to_string(), std::fs::read(&path).unwrap());
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.folder, &self.folder, &mut out);
        out
    }
}

/// Number and version of a live file.
async fn file(w: &World, name: &str) -> (i64, i64) {
    sqlx::query_as("SELECT id, version FROM files WHERE name = ? AND deleted_at IS NULL").bind(name).fetch_one(&w.state.pool).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs rclone: scripts/ci.sh sync"]
async fn two_computers_stay_in_sync() {
    let w = boot_with("rclone", Limits::with_max_bytes(3_000_000)).await;
    let person = w.person("vera@example.test", "member").await;
    let d = w.connect(&person).await;
    d.status("MKCOL", "Docs").await;
    d.put("Docs/from the web.txt", "web").await;
    let laptop = Computer::new("laptop", &d).await;
    let desk = Computer::new("desk", &w.connect(&person).await).await;
    assert_eq!(laptop.files()["Docs/from the web.txt"], b"web");

    // New, changed, large, empty, with names that need care.
    let large: Vec<u8> = (0..1_000_000u32).map(|n| (n % 253) as u8).collect();
    laptop.write("Docs/offer.txt", b"one", 50);
    laptop.write("Docs/Sub/Müller & Co #1 100%.txt", b"special", 50);
    laptop.write("Docs/Sub/empty.txt", b"", 50);
    laptop.write("Docs/large.bin", &large, 50);
    laptop.sync().await;
    laptop.write("Docs/offer.txt", b"two", 40);
    laptop.sync().await;
    desk.sync().await;
    assert_eq!(desk.files(), laptop.files());
    assert_eq!(desk.files()["Docs/large.bin"], large);
    let (offer, special) = (file(&w, "offer.txt").await, file(&w, "Müller & Co #1 100%.txt").await);
    assert_eq!(offer.1, 2);

    // A renamed file and a renamed folder stay what they are (S9, S11).
    laptop.rename("Docs/offer.txt", "Docs/offer sent.txt");
    laptop.rename("Docs/Sub", "Docs/Customers");
    laptop.sync().await;
    assert_eq!(file(&w, "offer sent.txt").await, offer);
    assert_eq!(file(&w, "Müller & Co #1 100%.txt").await, special);
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM files WHERE deleted_at IS NOT NULL").await, 0);
    assert_eq!(w.one::<i64>("SELECT COUNT(*) FROM folders").await, 2, "no folder left over");
    laptop.rename("Docs/offer sent.txt", "Docs/Offer sent.txt");
    laptop.sync().await;
    assert_eq!(file(&w, "Offer sent.txt").await, offer);
    desk.sync().await;
    assert_eq!(desk.files(), laptop.files());

    // Changed on both sides: both contents are still there.
    laptop.write("Docs/plan.txt", b"plan", 30);
    laptop.sync().await;
    desk.sync().await;
    laptop.write("Docs/plan.txt", b"from the laptop", 20);
    desk.write("Docs/plan.txt", b"from the desk", 10);
    laptop.sync().await;
    desk.sync().await;
    laptop.sync().await;
    assert_eq!(desk.files(), laptop.files());
    let plans: Vec<_> = laptop.files().into_iter().filter(|(n, _)| n.contains("plan")).map(|(_, c)| c).collect();
    assert!(plans.contains(&b"from the laptop".to_vec()) && plans.contains(&b"from the desk".to_vec()), "{plans:?}");

    // A deleted folder is one thing in the trash, and restorable.
    std::fs::remove_dir_all(laptop.folder.join("Docs/Customers")).unwrap();
    laptop.sync().await;
    desk.sync().await;
    assert_eq!(desk.files(), laptop.files());
    let trash = tiny_files::db::trashed_folders(&w.state.pool, 30, |_| true).await.unwrap();
    assert_eq!(trash.iter().map(|t| (t.folder.name.as_str(), t.files)).collect::<Vec<_>>(), [("Customers", 2)]);
    assert!(tiny_files::db::trashed(&w.state.pool, 30).await.unwrap().is_empty());
    tiny_files::db::restore_folder(&w.state.pool, trash[0].folder.id).await.unwrap();
    laptop.sync().await;
    assert_eq!(laptop.files()["Docs/Customers/Müller & Co #1 100%.txt"], b"special");

    // Nothing left to do: a sync without changes changes nothing.
    let before = w.tree().await;
    laptop.sync().await;
    desk.sync().await;
    assert_eq!(w.tree().await, before);
}

/// What goes wrong stops the sync; no side loses anything.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs rclone: scripts/ci.sh sync"]
async fn errors_cost_nothing_on_either_side() {
    let w = boot_with("rclone-errors", Limits::with_max_bytes(400_000)).await;
    let d = w.vera().await;
    // rclone takes two empty sides for a mistake.
    d.put("first.txt", "first").await;
    let c = Computer::new("errors", &d).await;
    for n in 0..5 {
        c.write(&format!("Docs/{n}.txt"), format!("content {n}").as_bytes(), 50);
    }
    c.sync().await;
    let (here, online) = (c.files(), w.tree().await);

    // The database fails while listing: nothing is taken for deleted.
    w.run("ALTER TABLE files RENAME COLUMN size TO size_gone").await;
    assert!(!c.bisync(&[]).await.0);
    assert_eq!(c.files(), here);
    w.run("ALTER TABLE files RENAME COLUMN size_gone TO size").await;
    c.sync().await;
    assert_eq!((c.files(), w.tree().await), (here.clone(), online.clone()));

    // A change that is too large, in one piece and in parts: refused, and
    // the file online stays (S10).
    for size in [400_001, 1_000_000] {
        c.write("Docs/1.txt", &vec![b'x'; size], 20);
        assert!(!c.bisync(&[]).await.0);
        assert_eq!(w.tree().await, online);
        assert_eq!(d.get("Docs/1.txt").await, "content 1");
        assert_eq!(c.files()["Docs/1.txt"].len(), size);
    }
    c.write("Docs/1.txt", b"small again", 10);
    let (ok, said) = c.bisync(&[]).await;
    if !ok {
        // rclone may ask for a fresh start after an error.
        assert!(c.bisync(&["--resync"]).await.0, "{said}");
    }
    assert_eq!(d.get("Docs/1.txt").await, "small again");
    assert_eq!(file(&w, "1.txt").await.1, 2, "one more version, no other file");
}
