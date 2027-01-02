# Install S-Cart without Docker

[Tiếng Việt](systemd_vi.md) · [日本語](systemd_ja.md) · [With Docker](docker.md) · [Not sure which one?](../getting-started.md)

S-Cart is one program. systemd runs it three times: as web server, as queue worker and as scheduler. PostgreSQL holds the data, the
queue, the cache and the sessions; nginx handles HTTPS. This takes more steps than Docker and uses less of the server.

## What you need

- A Linux server (x86-64) with systemd and glibc 2.34 or newer: Debian 12, Ubuntu 22.04, Rocky Linux 9, or later.
- PostgreSQL 15 or newer, nginx and `ca-certificates`. On Rocky Linux see [below](#rocky-linux). On Debian and Ubuntu: `sudo apt install postgresql nginx ca-certificates`.
  Ubuntu 22.04 has an older PostgreSQL; add the [PostgreSQL repository](https://www.postgresql.org/download/linux/ubuntu/).
- A domain name that points at the server, and ports 80 and 443 open.
- The archive of the version you want, from the [release page](https://github.com/gp247-official/s-cart-rust/releases):

  ```sh
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.2/s-cart-1.0.0-beta.2-linux-amd64.tar.gz
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.2/s-cart-1.0.0-beta.2-linux-amd64.tar.gz.sha256
  ```

  The number is the version; change it in the commands below if yours is different. To make the archive yourself: on a computer with Docker, 4 GB of memory and
  15 GB of free disk, go to the source of S-Cart, run these two commands, and copy the archive with its `.sha256` file to the server.

  ```sh
  docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
  sh deploy/systemd/bundle.sh
  ```

- To send e-mail: the server can reach the outside on port 465 or 587. Many VPS providers block them, see
  [how to check and open the port](../security/production.md#open-the-port-for-mail).

## Rocky Linux

Tried on Rocky Linux 9 with SELinux switched on; leave it on. AlmaLinux and Red Hat Enterprise Linux 9 should work the same way, but have not been tried.
Run these before the steps that follow:

```sh
sudo dnf module enable postgresql:16
sudo dnf install postgresql-server nginx ca-certificates
sudo postgresql-setup --initdb
sudo sed -i '0,/^host /s//host    scart           scart           127.0.0.1\/32            scram-sha-256\nhost /' /var/lib/pgsql/data/pg_hba.conf
sudo systemctl enable --now postgresql nginx
sudo setsebool -P httpd_can_network_connect on
sudo firewall-cmd --permanent --add-service=http --add-service=https
sudo firewall-cmd --reload
sudo mkdir -p /var/www/html
```

They install the packages, let S-Cart sign in to PostgreSQL with its password, let nginx reach S-Cart (SELinux forbids that otherwise, and visitors see
"502 Bad Gateway"), open the ports for visitors, and make the folder certbot uses.

## Install

1. Create the user and the folders. Programs are in `/opt/s-cart`, data in `/var/lib/s-cart`, settings in `/etc/s-cart`.

   ```sh
   sudo useradd --system --user-group --home-dir /var/lib/s-cart --shell /usr/sbin/nologin s-cart
   sudo install -d /opt/s-cart/releases
   sudo install -d -o s-cart -g s-cart -m 750 /var/lib/s-cart /var/lib/s-cart/storage /var/lib/s-cart/media
   sudo install -d -g s-cart -m 750 /etc/s-cart
   ```

2. Unpack the archive, and link the data and the settings into it.

   ```sh
   sha256sum --check s-cart-1.0.0-beta.2-linux-amd64.tar.gz.sha256
   sudo tar --extract --gzip --file s-cart-1.0.0-beta.2-linux-amd64.tar.gz --directory /opt/s-cart/releases
   cd /opt/s-cart/releases/s-cart-1.0.0-beta.2
   sudo ln -s /var/lib/s-cart/storage storage
   sudo ln -s /var/lib/s-cart/media public/data
   sudo ln -s /etc/s-cart/s-cart.env .env
   sudo ln -sfn /opt/s-cart/releases/s-cart-1.0.0-beta.2 /opt/s-cart/current
   ```

3. Create the settings file with new random keys and a database password. First type this line, with **your own domain** in place of `shop.example.com`:

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   Then run the commands below as they are. An existing file is never overwritten.

   ```sh
   cd /opt/s-cart/current
   sudo env LOG_LEVEL=error ./s-cart gp247:env-init --target systemd --url "https://$SHOP_DOMAIN" --output /etc/s-cart/s-cart.env
   sudo chown root:s-cart /etc/s-cart/s-cart.env
   sudo chmod 640 /etc/s-cart/s-cart.env
   ```

   If you mistyped the domain, type the `SHOP_DOMAIN=` line again, then correct the two places in the file that hold the address. The keys and passwords stay.

   ```sh
   sudo sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" /etc/s-cart/s-cart.env
   ```

   **Copy this file to a safe place outside the server.** Without its keys, the passwords and tokens saved in the database cannot be
   read again.

4. Create the database with the password from that file.

   ```sh
   sudo sed -n "s|^DATABASE_URL=postgres://scart:\(.*\)@.*|CREATE ROLE scart LOGIN PASSWORD '\1';|p" /etc/s-cart/s-cart.env \
     | sudo -u postgres psql
   sudo -u postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
   ```

5. Check the server, then install. The email address is where password reset links go.

   ```sh
   sudo -u s-cart ./s-cart gp247:install --check
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com
   ```

   The second command asks for confirmation, then prints the administrator's password **once**; the user name is `admin`. To choose the password
   yourself, run this in place of the second command. It asks for the password twice, and shows nothing while you type.

   ```sh
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   If the password is lost later, there is no need to install again: `sudo -u s-cart ./s-cart gp247:admin-password admin` makes a new one.

   The new site starts with a sample home page, an "About us" page, menu links and banners for you to edit in the admin
   area. To start empty, add `--no-sample-content`.

   Without a terminal (a script, CI, or a password piped to `--admin-password-stdin`) there is no one to
   answer, so the command stops with `confirmation_required`. Add `--force` there: it only skips the question, and still never
   reinstalls a site that is already installed.

6. Start the site, now and at every start of the server.

   ```sh
   sudo cp deploy/*.service deploy/*.target /etc/systemd/system/
   sudo systemctl daemon-reload
   sudo systemctl enable --now s-cart.target
   ```

7. Put nginx in front. Get a certificate first. This way is for Debian and Ubuntu; for other systems see [certbot](https://certbot.eff.org/).
   Certbot asks for your email address and whether you accept the terms of Let's Encrypt. It renews the certificate by itself.

   ```sh
   sudo apt install certbot
   sudo certbot certonly --webroot --webroot-path /var/www/html --domain shop.example.com --deploy-hook "systemctl reload nginx"
   ```

   Then replace the domain in the sample, in the certificate paths too.

   ```sh
   echo 'server 127.0.0.1:8000 max_fails=0; server 127.0.0.1:8001 max_fails=0 backup;' | sudo tee /etc/nginx/s-cart-upstream
   sudo cp deploy/nginx.conf.example /etc/nginx/conf.d/s-cart.conf
   sudo nano /etc/nginx/conf.d/s-cart.conf
   sudo nginx -t && sudo systemctl reload nginx
   ```

   With your own configuration, keep the line `proxy_set_header X-Forwarded-Host $host;`. The host decides which store is shown, and
   without this line a visitor can choose it.

8. Open `https://shop.example.com/gp247_admin` and sign in. If something looks wrong, run the check command. The worker and the scheduler
   report for the first time after a minute.

   ```sh
   sudo -u s-cart ./s-cart gp247:doctor
   ```

   **Turn on a way to pay before you sell.** A new shop has none, so nobody can place an order yet. In the admin area, open **Extensions** and press
   **Enable** on the line `CashPayment` (pay on delivery), or run:

   ```sh
   sudo -u s-cart ./s-cart gp247:ext-enable plugin CashPayment
   ```

   Before you open the shop, go through the [checklist](../security/index.md#checklist) of the security handbook.

Run every `gp247:` command as the user `s-cart` and in `/opt/s-cart/current`, or it will not find the settings.

## Settings

They are in `/etc/s-cart/s-cart.env`. After a change: `sudo systemctl restart s-cart.target`.

| Setting | Meaning |
|---|---|
| `APP_ENV`, `APP_DEBUG` | Keep `production` and `false`. Debugging shows secrets to visitors |
| `APP_URL` | Address of the site. It answers to this name and to the domains of its stores; any other, `www.` included, gets error 400. Forward `www.` to the address of the shop at your domain provider |
| `APP_KEY`, `GP247_SECRET_KEY` | Keys of this site. Never share them; change them only for a reason, by [these steps](../security/keys-and-accounts.md#changing-a-key) |
| `DATABASE_URL` | PostgreSQL. For a database on another machine, add `?sslmode=verify-full` |
| `CACHE_STORE`, `SESSION_DRIVER` | Keep `database`. Never `memory` or `file`: the three processes must share them |
| `GP247_CONTENT_CACHE` | Empty, or `redis` to keep copies of page content in Redis, plus `REDIS_URL=redis://:password@127.0.0.1:6379`. While Redis is down, pages are slower and everything keeps working |
| `GP247_SESSIONS_PER_MINUTE` | New visitors one address may start per minute, `120` by default, `0` for no limit. Past it pages still open, but a new visitor's cart is not kept. Raise it when many visitors come from behind one address |
| `SERVER_HOST`, `SERVER_PORT` | Where the web server listens. Keep `127.0.0.1`; only nginx should reach it |
| `GP247_TRUSTED_PROXIES` | Proxies allowed to say who a visitor is, separated by commas. Only nginx on this server by default |
| `MAIL_MAILER` | `log` sends nothing. The simplest is SMTP: leave this as it is and fill in the Email & SMTP page of the admin area (`gp247_admin/config/email`). To send with [Resend](https://resend.com) instead: `resend`, plus `RESEND_API_KEY` |
| `MAIL_FROM_ADDRESS`, `MAIL_FROM_NAME` | Sender of the e-mails, unless the admin area names another. A new site starts with `no-reply@` and its own domain |
| `SESSION_ENCRYPT` | `true` for a new site: names, addresses and carts of visitors cannot be read in the database. A change signs everybody out and empties the carts of guests |
| `APP_PREVIOUS_KEYS`, `GP247_SECRET_PREVIOUS_KEY` | Only when a key had to be replaced: the old one, so that what it encrypted can still be read. Then run `gp247:secret-rotate --execute` (without `--execute` it only shows what it would do), and remove `GP247_SECRET_PREVIOUS_KEY` once it has said that it is done |
| `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE` | Sign-in attempts and minutes: for one account from one address (`5,1`), for one address (`20,1`), for one account from everywhere (`30,15`) |
| `LOG_LEVEL` | How much the server log tells. `warning` on a new site; use `info` or `debug` only while you look for a fault |
| `GP247_ADMIN_PREFIX` | Path of the admin area, `gp247_admin` by default. To choose another, add this line before you install: the permissions of your staff are written with that path |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` lets the managers of other stores send over a mail server in your private network. Off by default |
| `GP247_LIBRARY_API`, `GP247_API_LICENSE` | `GP247_LIBRARY_API=off` switches the extension library off. `GP247_API_LICENSE` connects the site to it without the admin area |

<!-- recheck: settings -->

Put a value that contains `$` in single quotes. Behind Cloudflare, also tell nginx who the visitor is with its `real_ip` module.

Security headers (protection against clickjacking, HTTPS only, …) are chosen in the admin area under System config › Security headers; `GP247_SECURITY_HEADERS=0` switches them all off in an emergency. See [Security headers](../security/headers.md).

The operation log (System config › Log access) keeps who changed what in the admin area, and what was refused, for 365 days; failed sign-ins (System config › Login failures) are kept for 30 days. The scheduler removes older rows every day **for good**, so back up the database first if you need them longer. `GP247_ADMIN_LOG_KEEP_DAYS` (at least 90) and `GP247_LOGIN_FAILURE_KEEP_DAYS` change the time, `GP247_ADMIN_LOG=0` stops the operation log. What administrators type about customers (names, addresses, email) is part of the log; passwords and keys never are, and `GP247_ADMIN_LOG_EXCEPT=field1,field2` masks more fields.

Notifications (the bell in the admin area) are removed too: 90 days after they were read, and after 365 days at the latest; `GP247_NOTICE_READ_KEEP_DAYS` and `GP247_NOTICE_KEEP_DAYS` change that (at least 7).

Templates and declarative plugins you install run apart from the site, in processes of their own: a bad one loses its own page, never the shop. They start when a page needs one, at most one per processor (`GP247_THEME_WORKERS`), and end after five minutes without work, about 30 MB each and at most `GP247_THEME_MEMORY_MB` (128, plus up to 64 MB for deeply nested pages). `gp247:doctor` tells under `template_sandbox` whether they start.

The bell learns of a new order within two seconds over a connection the page keeps open (`<admin>/notice/stream`, server-sent events). Caddy and nginx pass it on as configured here; a proxy or CDN of your own must not buffer responses of type `text/event-stream` nor close a connection that has been quiet for 15 seconds. When it does, the bell asks once a minute instead. It rests when nobody has touched the page for half of `SESSION_LIFETIME`, an hour at most, so that a page left open does not keep an administrator signed in.

**System alerts** (System config › System alerts, administrators only) show what the site's own checks found: missing HTTPS, a reverse proxy the site was not told about, signs of password guessing, a stopped worker, unreadable secrets, and more. The scheduler checks every five minutes; `gp247:doctor` runs the same checks on the command line. The caches of the site are refreshed under System config › Performance & cache; nothing there signs anyone out.

**Product search** keeps up with the catalog by itself: the worker indexes what you save, and every hour the scheduler does again what failed. `sudo -u s-cart ./s-cart gp247:shop-search-index --status` tells how many products wait; without `--status` it builds the index again, while visitors go on searching the old one.

### Files at the root of the address (`ads.txt`, verification files, `favicon.ico`)

Copy the file to `/opt/s-cart/current/public`; no restart is needed. The file `ads.txt` there gets the address `/ads.txt`. Every release has a `public` folder of its
own, so copy your files to the new one when you update. Names may contain unaccented letters, digits, dots, hyphens and underscores. Every store of the site shares the file.
`robots.txt` and the sitemaps are made by the site itself: edit them in the admin area, under SEO › Meta & JSON-LD and SEO › Sitemap.xml.

## Update

The shop stays open while it is updated. The new version starts beside the old one on port 8001, visitors move to it, and nobody sees
an error page. Updating adds what the new version needs and keeps everything you changed.

Copy the new archive and its `.sha256` file to the server, then take the script out of the archive and run it:

```sh
sha256sum --check s-cart-1.0.0-beta.2-linux-amd64.tar.gz.sha256
tar --extract --gzip --file s-cart-1.0.0-beta.2-linux-amd64.tar.gz s-cart-1.0.0-beta.2/deploy
sudo sh s-cart-1.0.0-beta.2/deploy/site.sh upgrade s-cart-1.0.0-beta.2-linux-amd64.tar.gz
```

The script does the rest, in this order: it checks and unpacks the archive, asks the new version what it will change, backs up the
database, updates the data, opens the home page of the new version to be sure it works, and only then moves visitors. That takes a few
minutes and about 150 MB of memory more.

- **When something fails**, the script stops and says what to do. Visitors stay on the version that worked. After an interruption,
  such as a lost connection, run the same command again: it goes on where it was.
- **Backups** go to `/var/backups/s-cart` when the tables change. The script never deletes them, nor old versions in
  `/opt/s-cart/releases`, so remove old ones yourself. Backups hold the database only; pictures and settings are under
  [Back up](#back-up).
- **When an update has to delete some of the old data**, the script stops before it changes anything and says what would be lost. Such an update cannot be
  taken back without the backup. To accept it, add `--accept-breaking`. If it then fails, get a repaired
  version and run the script again with it, or [restore the backup](#restore-the-backup-of-an-update).
- **When the database is on another machine**, back it up there and add `--backup-confirmed`. The script notes that you did.
- Files you added to `public` yourself (`ads.txt`, …) must be copied to the new version; the script shows the old folder at the end.
- An administrator who has a page open at that moment may have to reload it once.

Do not run `migrate` or `migrate:fresh` yourself: they ask for no backup, and the second one deletes the whole shop.

Pages are not shown inside a frame on another domain. If you need to embed the shop elsewhere, see [when to switch a header off](../security/headers.md#when-to-switch-one-off).

### Go back to the version before

```sh
sudo sh /opt/s-cart/current/deploy/site.sh rollback
```

Visitors are on the version before within a minute, without an error page. The data stays as it is, with the orders that came in
since; the version before works with it. You can go back one version, once, and not after an update that gave up data. With `status`
instead of `rollback`, the script tells whether there is a way back.

### Security updates of the server

Install the security updates of the server itself as usual (`apt upgrade`, or `dnf upgrade` on Rocky Linux), PostgreSQL and nginx included.

## Back up

An update copies the database before it changes the tables, on the same server and without pictures and settings. That does not
replace your own backups, and S-Cart makes no others. These commands put everything in a folder only you can read. Copy it to another machine: it
holds your customers' data and the keys of the site. Sign-ins are left out: after a restore, everybody signs in again.

```sh
(
set -e
umask 077
dir=~/s-cart-backup/$(date +%Y-%m-%d-%H%M%S)
mkdir -p "$dir"
sudo -u postgres pg_dump --format=custom --exclude-table-data=sessions --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$dir/database.dump"
sudo tar --create --gzip --directory /var/lib/s-cart storage media > "$dir/files.tar.gz"
sudo cat /etc/s-cart/s-cart.env > "$dir/settings.env"
sudo -u postgres pg_restore --list < "$dir/database.dump" > /dev/null && echo "Backup made: $dir"
)
```

Without the line "Backup made" the backup is no good: read the error above it and do it again. Every run makes a new folder named after the date and time, so
it never writes over an older one; remove those that are too old yourself.

To run it every night, save the commands in the file `/root/s-cart-backup.sh` (`sudo nano /root/s-cart-backup.sh`), and add this line with `sudo crontab -e`:

```text
30 2 * * * sh /root/s-cart-backup.sh
```

These backups are made by root, so they are in `/root/s-cart-backup` and not in your own folder. Look there the next morning:
`sudo ls /root/s-cart-backup`.

To restore on a new server, use the archive of **the same version or a newer one**: do steps 1 and 2; copy the old settings file to
`/etc/s-cart/s-cart.env` and run the two commands `chown` and `chmod` of step 3; do step 4; and instead of step 5 run these. The first line is the folder
of the backup you choose. When it is in `/root`, run `sudo -i` and `cd /` first, because only root can read it:

```sh
dir=~/s-cart-backup/2026-12-27-023000
sudo -u postgres pg_restore --dbname=scart --exit-on-error < "$dir/database.dump"
sudo tar --extract --gzip --directory /var/lib/s-cart < "$dir/files.tar.gz"
cd /opt/s-cart/current
sudo -u s-cart ./s-cart gp247:update
```

Continue with step 6. Try a restore once before you need it.

### Restore the backup of an update

Only when an update gave data up and went wrong, so that `rollback` is refused. **Everything that happened in the shop since the
update is lost: orders, customers, changes.** If you can get a repaired version, take that way instead. The shop is closed while
these commands run.

The backup and the version it belongs to are noted in `/opt/s-cart/.upgrade`. First make sure that the backup can be read, while the shop
is still open; without its answer, stop here:

```sh
sudo cat "$(sudo cat /opt/s-cart/.upgrade/backup)" | sudo -u postgres pg_restore --list > /dev/null && echo "The backup can be read."
```

Then:

```sh
sudo systemctl stop s-cart-web s-cart-web-next s-cart-worker s-cart-scheduler
sudo -u postgres psql --command='ALTER DATABASE scart RENAME TO scart_before_restore'
sudo -u postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
sudo cat "$(sudo cat /opt/s-cart/.upgrade/backup)" | sudo -u postgres pg_restore --dbname=scart --exit-on-error
sudo ln -sfn "$(sudo cat /opt/s-cart/.upgrade/backup_of)" /opt/s-cart/current
sudo cp /opt/s-cart/current/deploy/*.service /opt/s-cart/current/deploy/*.target /etc/systemd/system/
sudo systemctl daemon-reload
sudo rm -r /opt/s-cart/.upgrade
echo 'server 127.0.0.1:8000 max_fails=0; server 127.0.0.1:8001 max_fails=0 backup;' | sudo tee /etc/nginx/s-cart-upstream
sudo systemctl reload nginx
sudo systemctl start s-cart-web s-cart-worker s-cart-scheduler
```

Run them one after another, and stop when one shows an error.

If you updated with `--backup-confirmed`, the script has no backup file, only a note of what you confirmed. After the first command
(`systemctl stop`), restore your own backup on the database server instead of the three commands that follow, then go on from
`ln -sfn`.

If the restore itself shows an error, the shop can go on as it was. Nothing was lost yet:

```sh
sudo -u postgres psql --command='ALTER DATABASE scart RENAME TO scart_failed_restore'
sudo -u postgres psql --command='ALTER DATABASE scart_before_restore RENAME TO scart'
sudo systemctl start s-cart-web s-cart-worker s-cart-scheduler
```

The database as it was before stays on the server under the name `scart_before_restore`; look there for orders that came in
meanwhile, and delete it yourself when you no longer need it.

With another `SERVER_PORT` than 8000 in the settings, use it instead of 8000. If `s-cart-web-next` was running before you stopped
it (`status` names an interrupted update), start it as well when you go back to how it was.

## Everyday commands

```sh
systemctl status 's-cart-*'
sudo journalctl --unit s-cart-web --since "1 hour ago"
sudo systemctl restart s-cart.target      # waits for running jobs, up to 4 minutes
sudo -u s-cart ./s-cart gp247:doctor
sudo -u s-cart ./s-cart gp247:admin-password admin
```

| What you see | What to do |
|---|---|
| "This site is not installed yet" | Run `gp247:install` (step 5). The page disappears by itself |
| `couldn't connect to database postgres` | The command was not run in `/opt/s-cart/current`, so the settings were not found |
| nginx answers "502 Bad Gateway" | The web server does not run: `sudo journalctl --unit s-cart-web`. On Rocky Linux, when it does run: `sudo setsebool -P httpd_can_network_connect on` |
| `gp247:install --check` says that the database is `unreachable` | On Rocky Linux, PostgreSQL does not take passwords until you add the line for `scart`, see [Rocky Linux](#rocky-linux) |
| ``version `GLIBC_2.34' not found`` | The server is too old for this archive; use Docker or a newer system |
