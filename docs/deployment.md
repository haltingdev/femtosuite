# Deploying the Tiny suite on a VPS

The suite runs as eleven containers on one machine: the ten apps plus
Caddy for TLS. All data lives in SQLite files on named Docker volumes,
so the target is a VPS with a persistent disk (ADR 27). Any Linux
VPS with Docker works.

## 1. The machine

- A small VPS (1–2 vCPU, 2 GB RAM is plenty) with Debian or Ubuntu.
- Docker Engine with the Compose plugin, **Compose 2.24 or newer**
  (the overlay uses `!reset`).
- Firewall: allow 22 (SSH), 80 and 443 (TCP) and 443/UDP (HTTP/3).
  Nothing else; the apps are not published.
- Keep automatic security updates on (`unattended-upgrades`).

## 2. DNS

Point ten records at the VPS (A, and AAAA if it has IPv6):

```
crm.<domain>  projects.<domain>  orders.<domain>  time.<domain>
wiki.<domain>  files.<domain>  mail.<domain>  calendar.<domain>  books.<domain>
auth.<domain>
```

`<domain>` should serve nothing but the suite, for example
`suite.example.com` (see "Give the suite a domain of its own" below).

Caddy requests the certificates on first start; the records must
resolve before that.

## 3. Configure and start

```bash
git clone <repo> /opt/tiny && cd /opt/tiny
cp deploy/env.example deploy/.env
chmod 600 deploy/.env
$EDITOR deploy/.env          # domain, secret, admin, SMTP, S3
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env up -d --build
```

Every page links the source of the running version at its foot (AGPL,
ADR 72). Put `GIT_SHA=$(git rev-parse HEAD)` in front of the compose
command so the link names the exact commit; without it the link goes to
the repository. If you run a changed version, set `TINY_SOURCE_URL` in
`deploy/.env` to where your source is.

tiny-files keeps its contents in a bucket at any S3-compatible object
storage (ADR 36). Set `TINY_FILES_S3_BUCKET`, the access key and
`TINY_FILES_S3_ENDPOINT` in `deploy/.env`; the endpoint is the
provider's S3 URL (e.g. `https://s3.example.com`) and has no default.

An empty variable counts as unset (ADR 73): `TINY_X=` in `deploy/.env`
means the default, the same as leaving the line out. A switch (`TINY_DEV`) is on only with `1`. For mail, set both
`TINY_SMTP_USER` and `TINY_SMTP_PASS` or neither: with one of them
empty the apps send without logging in.

The first admin (`TINY_ADMIN_EMAIL`) gets a sign-in mail. Further
users are invited from `https://auth.<domain>/admin`.

The session cookie and the language cookie are set for the whole
domain (`TINY_COOKIE_DOMAIN`), so one sign-in and one language switch
cover all the apps (ADR 23, 30). They are `Secure` because the public
URLs are https.

**Give the suite a domain of its own.** The browser sends the session
cookie to every host under `TINY_DOMAIN`, and whoever holds it is
signed in. A blog, a shop or a test site under the same domain receives
it with every request, and a weakness there is one in the suite. So
don't put the suite directly under a domain that serves anything else:
set `TINY_DOMAIN` to a name used for nothing but the suite, for example
`suite.example.com`, which gives `crm.suite.example.com`,
`auth.suite.example.com` and so on (ADR 76).

## 4. Updates

```bash
cd /opt/tiny && git pull
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env up -d --build
```

Migrations run on start. Take a backup first (below); migrations can't
be rolled back automatically.

An app that is stopped drains first (ADR 73): its health check
(`/api/v1/health`) answers 503 with `"status": "draining"` at once, it
keeps serving for 5 s, then stops accepting and lets running requests
finish for up to 15 s, waits up to 5 s for a mail that is being sent,
and gives back its background jobs' leases. The production overlay
gives a container 30 s to stop (`stop_grace_period`). If you stop the
apps another way, allow as long, or change the timing with
`TINY_SHUTDOWN_DELAY_SECS` and `TINY_SHUTDOWN_GRACE_SECS`. The 503
answers appear in the log as `response failed … 503`; during a stop
that is expected.

Migrations only add things: no `DROP` or `RENAME` of tables or columns,
and a new `NOT NULL` column needs a `DEFAULT`. That way the old and the
new release can run side by side on the same data during an update, and
a rollback means starting the old release again: it starts against a
database with newer migrations and skips the ones it doesn't know. A
test (`crates/tiny-core/tests/migrations_only_add.rs`) checks every
migration; one that must break the rule says so with a line
`-- only-add: exempt, <reason>` and needs a backup and downtime.

### Changing the stack secret

The apps accept a second secret, `TINY_STACK_SECRET_PREVIOUS`, but only
send `TINY_STACK_SECRET` (ADR 68). In `deploy/.env`:

1. Move the current secret to `TINY_STACK_SECRET_PREVIOUS` and put a new
   one (`openssl rand -hex 32`) in `TINY_STACK_SECRET`.
2. Start the stack as for an update. Calls between apps can fail for the
   seconds in which only some have restarted. To avoid that too, first
   run once with the *new* secret in `TINY_STACK_SECRET_PREVIOUS`, then
   swap the two.
3. Empty `TINY_STACK_SECRET_PREVIOUS` and start again. If the old secret
   had leaked, do this right away.

A secret shorter than 32 characters must be replaced before updating to
a version with ADR 68; the apps refuse to start with it.

## 5. Backups

The databases run in SQLite's WAL mode (ADR 60). Two things follow:

- A database is not just its `.db` file: recent writes are in the
  `-wal` file beside it. Never copy the `.db` file of a running app as
  a backup; use `deploy/backup.sh`.
- Everything that opens a database must run on this machine and see
  the same local volume. Don't put `/data` on a network file system
  (NFS, SMB), and don't run a second copy of an app on another machine
  against the same files.

`deploy/backup.sh` writes a consistent snapshot of each database with
`VACUUM INTO` (safe while the apps run) to `/var/backups/tiny`, checks
it with `PRAGMA integrity_check`, and keeps 14 days. Run it daily from
cron:

```
15 3 * * * cd /opt/tiny && deploy/backup.sh >> /var/log/tiny-backup.log 2>&1
```

The snapshots are readable only by the user the script runs as (the
folder is `0700`, the files `0600`); run whatever ships them as the same
user. The script reads the bucket settings from `deploy/.env` as plain
`KEY=value` lines and doesn't run the file as shell, so write values
there literally, without `$VAR` references.

Then copy `/var/backups/tiny` off the machine, for example with restic
or rclone to S3-compatible object storage.
A backup that only exists on the VPS doesn't help if the VPS is lost.
**Encrypt every copy that leaves the machine**: a snapshot holds
everything, from accounts and sessions to mail and invoices. restic
always encrypts; with rclone, put a `crypt` remote on top of the storage
remote and copy to that. Keep the key or password somewhere other than
the storage, or the backup can't be read back.
Also keep `deploy/.env` somewhere safe: without the stack secret and
SMTP credentials the restored stack won't start as before. That goes
double for `TINY_CRM_SECRET_KEY`: tiny-crm refuses to start with stored
mailbox passwords or a Brevo API key it can't decrypt, and without the
key every mailbox and Brevo have to be set up again (ADR 32). The same
holds for `TINY_CALENDAR_SECRET_KEY` and the calendars people keep
elsewhere (ADR 95), and for `TINY_BOOKS_SECRET_KEY` and the key of the
provider that reads receipts and the password of the mailbox they come
from (ADR 103, 104).

tiny-crm's snapshot includes the original mails (ADR 65).

**Updating from a version that kept them as files**: tiny-crm imports
the files in `/data/mail` in the background when it starts, and logs
`raw_mail.files_imported` with the count, or `raw_mail.missing` if a
file is gone. `backup.sh` no longer archives the folder. Keep it until
you are sure you won't go back to the older version, then check that
this prints `0` and delete the folder:

```bash
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env exec crm sqlite3 /data/tiny-crm.db "SELECT COUNT(*) FROM (SELECT raw_path FROM messages UNION SELECT raw_path FROM inbox_mails) WHERE raw_path <> '' AND raw_path NOT IN (SELECT path FROM raw_mails)"
```

**Restoring a crm snapshot from before that update**: restore the mail
archive of the same run (`tiny-crm-mail-<stamp>.tar.gz`) too; tiny-crm
imports it at the next start.

```bash
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env run --rm --user root --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER --entrypoint sh crm -c 'rm -rf /data/mail'
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env cp /var/backups/tiny/tiny-crm-mail-<stamp>.tar.gz crm:/data/mail.tar.gz
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env run --rm --user root --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER --entrypoint sh crm -c 'tar -C /data -xzf /data/mail.tar.gz && rm /data/mail.tar.gz && chown -R 10001:10001 /data/mail'
```

Mailboxes: tiny-crm connects out to the mail providers (IMAP 993 or
143, SMTP 587 or 465), so the VPS firewall must allow those outgoing
ports. Google and Microsoft mailboxes need an OAuth app in the org's
own tenant; see [the mailbox OAuth guide](guides/mailbox-oauth.md).

**Restore** one app (example: orders):

```bash
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env stop orders
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env cp /var/backups/tiny/tiny-orders-<stamp>.db orders:/data/tiny-orders.db
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env run --rm --user root --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER --entrypoint sh orders -c 'rm -f /data/tiny-orders.db-wal /data/tiny-orders.db-shm && chown 10001:10001 /data/tiny-orders.db'
docker compose -f docker-compose.yml -f deploy/compose.prod.yml --env-file deploy/.env up -d orders
```

The `chown` matters: `cp` writes the file as root, and the app runs as
uid 10001. The app containers run without any Linux capability
(`cap_drop: [ALL]` in `docker-compose.yml`), which also binds root in
them; the `--cap-add` options give these one-off repair commands back
what they need to change other users' files. Test a restore once,
before you need one.

## 6. Upgrading volumes created before the non-root image

Images built before ADR 27 ran as root, so existing volumes are owned
by root and the apps (now uid 10001) can't write to them. Fix the
ownership once:

```bash
for s in crm projects orders auth; do
  docker compose run --rm --user root --cap-add CHOWN --entrypoint chown "$s" -R 10001:10001 /data
done
```

## 7. Logs and audit

`docker compose logs -f auth` and so on. Writes are logged with the
caller as audit events (`request.write`, `user.role_changed`,
`user.removed`, `user.sessions_revoked`; ADR 24;
`device.added`, `device.removed`; ADR 83). An audit line carries
the field `log="audit"`, so `docker compose logs auth | grep
'log="audit"'` shows them; lines don't name the module they come from
(ADR 73). `TINY_LOG_FORMAT=json` in `deploy/.env` writes one JSON object
per line for a log collector; `RUST_LOG` sets the filter (default
`info`, e.g. `warn,audit=info`). Logs rotate at 5×10 MB per container;
ship them elsewhere if you need to keep them longer.
