# Keys, backups and accounts

[Tiếng Việt](keys-and-accounts_vi.md) · [日本語](keys-and-accounts_ja.md) · [Security handbook](index.md)

This page keeps you from losing keys and data, and lets only the right people into the admin area.

The `gp247:` and `key:generate` commands below are written short. Put this in front of them, depending on how you installed:

| Installed with | In front of the command | In the folder |
|---|---|---|
| Docker | `docker compose exec web s-cart` | `deploy/docker` |
| systemd | `sudo -u s-cart ./s-cart` | `/opt/s-cart/current` |

## The two keys of the site

Both are in the settings file and **nowhere else**. The database has no copy.

| Key | What it protects | If it is lost or changed |
|---|---|---|
| `APP_KEY` | Sign-ins, cookies, links to reset a password and to confirm an e-mail | Everybody is signed out, guests lose their carts, links already sent stop working, e-mails still waiting are not sent. No data of the shop is lost |
| `GP247_SECRET_KEY` | Secrets kept in the database: SMTP password, keys of external services and plugins | Those secrets cannot be read again; you have to enter each one anew |

When you move to another server or restore a backup, **use the old settings file**, do not make a new one.

## What to back up

S-Cart only backs up the database right before an update that changes tables, and keeps that on the same server. Apart from that, **nothing is
backed up for you**.

| What | What is in it | Where: Docker | Where: systemd |
|---|---|---|---|
| Database | Products, orders, customers, settings | Volume `postgres` | PostgreSQL of the server |
| Files | Pictures, documents, installed extensions | Volumes `storage` and `media` | `/var/lib/s-cart` |
| Settings file | The two keys, the database password | `deploy/docker/.env` | `/etc/s-cart/s-cart.env` |

The installation guides have the commands to back up and restore: [Docker](../install/docker.md#back-up),
[systemd](../install/systemd.md#back-up). They also tell how to run them every night. Remember three things:

1. Keep at least one copy **outside the server**. When the machine breaks or is broken into, copies on it are gone too.
2. A backup holds customer data and the keys of the site. Encrypt it, or keep it where only you can go.
3. **Try to restore it** on another machine, at least once a quarter.

## Changing a key

Only when a key leaked or for another clear reason.

- **Before**: back up.
- **While editing the settings file**: change the line that is there, do not add a second one with the same name. With two lines, the old key may stay in use.
- **Afterwards**: copy the settings file outside the server again and make a new backup. Keep the old settings file with the old backups, because they can only
  be read with the old key.

### Changing `APP_KEY`

1. Make a new key. The command only prints it and changes no file.

   ```sh
   key:generate --show
   ```

2. In the settings file, write the new key to `APP_KEY`.
   - **The old key leaked**: leave `APP_PREVIOUS_KEYS` empty. Putting the old key there means still accepting it.
   - Changed for another reason: write the old key to `APP_PREVIOUS_KEYS`, and nobody is signed out.
3. Restart the site: `docker compose up -d --wait`, or `sudo systemctl restart s-cart.target`.

### Changing `GP247_SECRET_KEY`

1. Make a new key. The command only prints it and changes no file.

   ```sh
   gp247:secret-key
   ```

2. In the settings file, move the old key to `GP247_SECRET_PREVIOUS_KEY` and write the new one to `GP247_SECRET_KEY`. Restart the site.
3. Look at what would happen, then encrypt the secrets again with the new key.

   ```sh
   gp247:secret-rotate
   gp247:secret-rotate --execute
   ```

4. Once the command says it is done and no secret is unreadable, remove the line `GP247_SECRET_PREVIOUS_KEY` and restart once more.

If the old key leaked, changing it is not enough: also change the secrets it protected, see
[when a key leaked](incidents.md#when-a-key-leaked).

### Changing the database password

1. Set the new password. The command asks twice and does not show what you type. Use letters and digits only, because this password is part of an
   address.

   ```sh
   docker compose exec --user postgres postgres psql --command='\password scart'   # Docker
   sudo -u postgres psql --command='\password scart'                               # systemd
   ```

2. Write that password to `SCART_DB_PASSWORD` (Docker) or into `DATABASE_URL` (systemd), then restart the site.

Between the two steps the site may show errors, so do it at a quiet hour.

## Passwords and signing in

- While installing, S-Cart makes a random password for the administrator and prints it once. There is no default password.
- Administrators need at least 12 characters, customers at least 8. Change it under **System config › Password policy**.
- Limits on failed sign-ins: 5 a minute for one account from one address, 20 a minute for one address, 30 in 15 minutes for one account from
  everywhere. Change them with `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE`.
- Forgot the administrator's password: use the link on the sign-in page if the site can send mail, or run the command below. It prints a new password
  and signs that account out everywhere.

  ```sh
  gp247:admin-password admin
  ```

- There is no two-step sign-in yet. To be stricter, and if Cloudflare or a proxy of your own stands in front of the site, limit there which
  addresses may open the admin area.

## Staff and permissions

Manage them under **User permission** in the admin area. Only administrators can add people and change permissions.

Two things are for administrators only, whatever permissions somebody else holds: the mail settings (whoever chooses the mail server can read password reset letters) and layout blocks of raw HTML (their code runs in every visitor's browser).

Saving these asks for your own password again, so somebody who sits down at your open browser cannot do it: an account, a role, a permission, the mail settings,
a trusted key, a new external service or its key and address, the content of a raw HTML block. Six tries a minute, counted together; after that the form keeps what
you typed and says how long to wait.

| Built-in role | What it may do | For |
|---|---|---|
| Administrator | Everything | The owner of the site; the fewer the better |
| Group only View | Look, not change | An accountant, someone who follows along |
| Content Manager | Store information and the file library | People who publish; add permissions as needed |

- One account per person. With a shared one the log does not tell who did it.
- Start with few permissions and add what is missing. Whoever lacks a permission is refused, and the refusal is recorded.
- Give the right to change store information, settings and the file library, and the right to pay money out, only to people you trust.
- Somebody leaves: lock their account under **Users** the same day, then change the passwords they knew, such as those of the mailbox or the payment
  provider.
<!-- recheck: roles -->

## Keeping an eye on things

| Screen | What it tells |
|---|---|
| System config › System alerts | What is wrong with the site right now |
| System config › Log access | Who changed what, and what was refused; kept for 365 days |
| System config › Login failures | Which names and addresses are being tried; kept for 30 days |
