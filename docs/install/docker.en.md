# Install S-Cart with Docker

[Tiếng Việt](docker.vi.md) · [日本語](docker.ja.md) · [Without Docker (systemd)](systemd.en.md) · [Not sure which one?](../getting-started.en.md)

One Compose file starts everything a shop needs on one server: the web server, a queue worker, a scheduler, PostgreSQL, Redis,
and Caddy in front, which obtains and renews the HTTPS certificate by itself.

## What you need

- A Linux server (x86-64) you can sign in to, with [Docker Engine](https://docs.docker.com/engine/install/) 25 or newer and its
  Compose plugin 2.24 or newer. Sign in as `root`, or with an account that may use Docker (`docker ps` gives no error).
- 4 GB of memory and 15 GB of free disk. That is to **build** the image; the running site needs far less, about 250 MB of memory
  when idle.
- A domain name whose `A` record points at the server, and ports 80 and 443 open. Do not add an `AAAA` (IPv6) record: Docker hides
  the addresses of IPv6 visitors, so the limits on failed sign-ins would count all of them as one person.
- To send e-mail: the server can reach the outside on port 465 or 587. Many VPS providers block them, see
  [how to check and open the port](../security/production.en.md#open-the-port-for-mail).

## Install

1. Get the source, which holds the Compose file and the scripts, and the ready-made image.

   ```sh
   git clone https://github.com/gp247-official/s-cart-rust.git s-cart
   cd s-cart
   docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1
   docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1 s-cart:local
   ```

   The number is the version; the newest one is on the [release page](https://github.com/gp247-official/s-cart-rust/releases).

   To build the image yourself instead of the two `docker` lines, run the command below. On a server with 2 processors and 4 GB of memory, expect about an
   hour plus the downloads.

   ```sh
   docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
   ```

   `CARGO_JOBS=1` keeps a small server from running out of memory: about 2.8 GB have to be free. With 8 GB of memory or more, leave it out; the build is quicker then.
   Do not build by hand while another shop runs on the same server: without enough memory the system would shut that shop down.

2. Create the settings file. First type this line, with **your own domain** in place of `shop.example.com`:

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   Then run the command below as it is. The file gets new random keys and passwords, and an existing one is never overwritten.

   ```sh
   docker run --rm --user "$(id -u):$(id -g)" --env LOG_LEVEL=error --volume "$PWD/deploy/docker:/out" \
     s-cart:local gp247:env-init --url "https://$SHOP_DOMAIN" --output /out/.env
   ```

   If you mistyped the domain, type the `SHOP_DOMAIN=` line again, then correct the three places in the file that hold the address. The keys and passwords stay.

   ```sh
   sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^SCART_SITE_ADDRESS=.*|SCART_SITE_ADDRESS=https://$SHOP_DOMAIN|" \
     -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" deploy/docker/.env
   ```

   **Copy `deploy/docker/.env` to a safe place outside the server.** Without its keys, the passwords and tokens saved in the
   database cannot be read again.

3. Check the server, install, and start. The email address is where password reset links go.

   ```sh
   cd deploy/docker
   docker compose run --rm web gp247:install --check
   docker compose run --rm web gp247:install --admin-email you@example.com
   docker compose up -d --wait
   ```

   The second command asks for confirmation, then prints the administrator's password **once**; the user name is `admin`. To choose the password
   yourself, run this in place of the second command. It asks for the password twice, and shows nothing while you type.

   ```sh
   docker compose run --rm web gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   If the password is lost later, there is no need to install again: `docker compose exec web s-cart gp247:admin-password admin` makes a new one.

   The new site starts with a sample home page, an "About us" page, menu links and banners for you to edit in the admin
   area. To start empty, add `--no-sample-content`.

   Without a terminal (a script, CI, `docker compose exec -T`, or a password piped to `--admin-password-stdin`) there is no one to
   answer, so the command stops with `confirmation_required`. Add `--force` there: it only skips the question, and still never
   reinstalls a site that is already installed.

4. Open `https://shop.example.com/gp247_admin` and sign in. If something looks wrong, run the check command:

   ```sh
   docker compose exec web s-cart gp247:doctor
   ```

   **Turn on a way to pay before you sell.** A new shop has none, so nobody can place an order yet. In the admin area, open **Extensions** and press
   **Enable** on the line `CashPayment` (pay on delivery), or run:

   ```sh
   docker compose exec web s-cart gp247:ext-enable plugin CashPayment
   ```

   Before you open the shop, go through the [checklist](../security/index.en.md#checklist) of the security handbook.

Every command below is run in `deploy/docker`.

### Try it on your own computer

In step 2, skip the `SHOP_DOMAIN=` line and write `--url http://localhost:8080` in the command after it. The site then answers at that address, without HTTPS; the admin area is at
`http://localhost:8080/gp247_admin`. On Windows, run the commands in WSL (Ubuntu, for example), not in PowerShell. You still have to build once, as on a
server. If port 443 is taken, set
`SCART_HTTPS_PORT=127.0.0.1:8443` in `.env`.

## Settings

They are in `deploy/docker/.env`. After a change, run `docker compose up -d --wait`.

| Setting | Meaning |
|---|---|
| `APP_URL` | Address of the site |
| `APP_KEY`, `GP247_SECRET_KEY` | Keys of this site. Never share them; change them only for a reason, by [these steps](../security/keys-and-accounts.en.md#changing-a-key) |
| `SCART_SITE_ADDRESS` | Addresses Caddy answers, without a port. For several domains, separate them with a comma and a space. Each has to be the one in `APP_URL` or the domain of one of your stores: any other gets error 400. That goes for `www.` too; forward it to the address of the shop at your domain provider |
| `SCART_HTTP_PORT`, `SCART_HTTPS_PORT` | Ports on this server, 80 and 443 by default. `127.0.0.1:8080` makes a port reachable from the server only. Without `127.0.0.1` it is open to the Internet even if a firewall such as ufw blocks it, because Docker goes around it |
| `SCART_DB_PASSWORD` | Password of the database. It is set when the database is first created; changing it here later only locks the site out |
| `SCART_REDIS_PASSWORD` | Password of Redis |
| `SCART_REDIS_MEMORY` | Memory for copies of page content, `512mb` by default. When it is full, the oldest unused ones are dropped. Redis holds nothing else: while it is down, pages are slower and everything keeps working |
| `SCART_INSTANCE`, `SCART_NETWORK` | See [Several sites on one server](#several-sites-on-one-server) |
| `SCART_UPSTREAM_PROXIES` | See [Behind Cloudflare or another proxy](#behind-cloudflare-or-another-proxy) |
| `MAIL_MAILER` | `log` sends nothing. The simplest is SMTP: leave this as it is and fill in the Email & SMTP page of the admin area (`gp247_admin/config/email`). To send with [Resend](https://resend.com) instead: `resend`, plus `RESEND_API_KEY` |
| `MAIL_FROM_ADDRESS`, `MAIL_FROM_NAME` | Sender of the e-mails, unless the admin area names another. A new site starts with `no-reply@` and its own domain |
| `SESSION_ENCRYPT` | `true` for a new site: names, addresses and carts of visitors cannot be read in the database. A change signs everybody out and empties the carts of guests |
| `APP_PREVIOUS_KEYS`, `GP247_SECRET_PREVIOUS_KEY` | Only when a key had to be replaced: the old one, so that what it encrypted can still be read. Then run `gp247:secret-rotate --execute` (without `--execute` it only shows what it would do), and remove `GP247_SECRET_PREVIOUS_KEY` once it has said that it is done |
| `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE` | Sign-in attempts and minutes: for one account from one address (`5,1`), for one address (`20,1`), for one account from everywhere (`30,15`) |
| `GP247_SESSIONS_PER_MINUTE` | New visitors one address may start per minute, `120` by default, `0` for no limit. Past it pages still open, but a new visitor's cart is not kept. Raise it when many visitors come from behind one address |
| `LOG_LEVEL` | How much the server log tells. `warning` on a new site; use `info` or `debug` only while you look for a fault |
| `GP247_ADMIN_PREFIX` | Path of the admin area, `gp247_admin` by default. To choose another, add this line before you install: the permissions of your staff are written with that path |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` lets the managers of other stores send over a mail server in your private network. Off by default |
| `GP247_LIBRARY_API`, `GP247_API_LICENSE` | `GP247_LIBRARY_API=off` switches the extension library off. `GP247_API_LICENSE` connects the site to it without the admin area |

<!-- recheck: settings -->

The site always runs as production with debugging off, whatever the file says. Put a value that contains `$` in single quotes.

Security headers (protection against clickjacking, HTTPS only, …) are chosen in the admin area under System config › Security headers; `GP247_SECURITY_HEADERS=0` switches them all off in an emergency. See [Security headers](../security/headers.en.md).

The operation log (System config › Log access) keeps who changed what in the admin area, and what was refused, for 365 days; failed sign-ins (System config › Login failures) are kept for 30 days. The scheduler removes older rows every day **for good**, so back up the database first if you need them longer. `GP247_ADMIN_LOG_KEEP_DAYS` (at least 90) and `GP247_LOGIN_FAILURE_KEEP_DAYS` change the time, `GP247_ADMIN_LOG=0` stops the operation log. What administrators type about customers (names, addresses, email) is part of the log; passwords and keys never are, and `GP247_ADMIN_LOG_EXCEPT=field1,field2` masks more fields.

Notifications (the bell in the admin area) are removed too: 90 days after they were read, and after 365 days at the latest; `GP247_NOTICE_READ_KEEP_DAYS` and `GP247_NOTICE_KEEP_DAYS` change that (at least 7).

Templates and declarative plugins you install run apart from the site, in processes of their own: a bad one loses its own page, never the shop. They start when a page needs one, at most one per processor (`GP247_THEME_WORKERS`), and end after five minutes without work, about 30 MB each and at most `GP247_THEME_MEMORY_MB` (128, plus up to 64 MB for deeply nested pages). `gp247:doctor` tells under `template_sandbox` whether they start.

The bell learns of a new order within two seconds over a connection the page keeps open (`<admin>/notice/stream`, server-sent events). Caddy and nginx pass it on as configured here; a proxy or CDN of your own must not buffer responses of type `text/event-stream` nor close a connection that has been quiet for 15 seconds. When it does, the bell asks once a minute instead. It rests when nobody has touched the page for half of `SESSION_LIFETIME`, an hour at most, so that a page left open does not keep an administrator signed in.

**System alerts** (System config › System alerts, administrators only) show what the site's own checks found: missing HTTPS, a reverse proxy the site was not told about, signs of password guessing, a stopped worker, unreadable secrets, and more. The scheduler checks every five minutes; `gp247:doctor` runs the same checks on the command line. The caches of the site are refreshed under System config › Performance & cache; nothing there signs anyone out.

**Product search** keeps up with the catalog by itself: the worker indexes what you save, and every hour the scheduler does again what failed. `docker compose exec web s-cart gp247:shop-search-index --status` tells how many products wait; without `--status` it builds the index again, while visitors go on searching the old one.

### Files at the root of the address (`ads.txt`, verification files, `favicon.ico`)

Put the file in the `public` folder of the source code, then run `docker compose build` and `docker compose up -d --wait`. The file
`public/ads.txt` gets the address `/ads.txt`, and `git pull` leaves files you added alone. Names may contain unaccented letters, digits, dots, hyphens and underscores. Every
store of the site shares the file. `robots.txt` and the sitemaps are made by the site itself: edit them in the admin area, under SEO › Meta & JSON-LD and SEO › Sitemap.xml.

## Update

The shop stays open while it is updated. The new version starts beside the old one, visitors move to it, and nobody sees an error
page. Updating adds what the new version needs and keeps everything you changed.

```sh
git pull
docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2
docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2 s-cart:new
sh site.sh upgrade --image s-cart:new
```

Put the number of the new version in both `docker` lines. To build it on this server instead, run `git pull`, then `sh site.sh upgrade`.

The script does the rest, in this order: it builds the new version if you gave it no image, asks it what it will change, backs up the database, updates the
data, opens the home page of the new version to be sure it works, and only then moves visitors. A build takes as long as at the
installation; the rest takes a few minutes. During that time a second web server runs, about 150 MB of memory more.

When it builds on a server with less than 8 GB of memory, it builds one part at a time, and where too little memory is free it builds nothing and says so.
Then build on another computer and send the image over, which also spares the shop the work:

```sh
docker save s-cart:local | gzip | ssh you@server 'gunzip | docker load && docker tag s-cart:local s-cart:new'
```

and on the server run `sh site.sh upgrade --image s-cart:new`.

- **When something fails**, the script stops and says what to do. Visitors stay on the version that worked. After an interruption,
  such as a lost connection, run the same command again: it goes on where it was.
- **Backups** go to `deploy/docker/backups` when the tables change. The script never deletes them, so remove old ones yourself. They
  hold the database only; pictures and settings are under [Back up](#back-up).
- **When an update has to delete some of the old data**, the script stops before it changes anything and says what would be lost. Such an update cannot be
  taken back without the backup. To accept it, run `sh site.sh upgrade --accept-breaking`. If it then fails, get a repaired
  version and run the script again with it, or [restore the backup](#restore-the-backup-of-an-update).
- An administrator who has a page open at that moment may have to reload it once.

If the script says that the settings of PostgreSQL, Redis or Caddy changed too, run the command it shows at a quiet hour: the shop is
unavailable for a few seconds then.

Use `site.sh` rather than the commands behind it. Do not run `migrate` or `migrate:fresh` yourself: they ask for no backup, and the
second one deletes the whole shop.

Pages are not shown inside a frame on another domain. If you need to embed the shop elsewhere, see [when to switch a header off](../security/headers.en.md#embedding).

### Go back to the version before

```sh
sh site.sh rollback
```

Visitors are on the version before within a minute, without an error page. The data stays as it is, with the orders that came in
since; the version before works with it. You can go back one version, once, and not after an update that gave up data. `sh site.sh
status` tells whether there is a way back.

### Security patches between versions

PostgreSQL, Redis, Caddy and the system libraries get patches of their own. Once a month, and whenever one of them announces a security
fix, run at a quiet hour:

```sh
sh site.sh upgrade
docker compose pull --ignore-buildable
docker compose up -d --wait
```

The first command rebuilds S-Cart on patched system libraries without interrupting the shop; the last one restarts PostgreSQL, Redis and
Caddy, which takes a few seconds. `docker compose up --build` is not enough: it keeps the old base images. To see what runs now, use `docker compose exec postgres postgres --version` and `docker compose exec proxy caddy version`. Old images then take up space; `docker image prune` removes those nothing uses.

PostgreSQL stays at version 17. A new major version cannot read the old files, so do not change it in `compose.yaml` without
moving the data with a dump.

## Back up

An update copies the database before it changes the tables, on the same server and without pictures and settings. That does not
replace your own backups, and S-Cart makes no others. These commands put everything in a folder only you can read. Copy it to another machine, and
keep it out of Git: it holds your customers' data and the keys of the site. Sign-ins are left out: after a restore, everybody signs
in again.

```sh
(
set -e
umask 077
dir=~/s-cart-backup/$(date +%Y-%m-%d-%H%M%S)
mkdir -p "$dir"
docker compose exec -T postgres pg_dump --username=scart --format=custom --exclude-table-data=sessions --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --create --gzip --directory /app storage public/data > "$dir/files.tar.gz"
cp .env "$dir/settings.env"
docker compose exec -T postgres pg_restore --list < "$dir/database.dump" > /dev/null && echo "Backup made: $dir"
)
```

Without the line "Backup made" the backup is no good: read the error above it and do it again. Every run makes a new folder named after the date and time, so
it never writes over an older one; remove those that are too old yourself.

To run it every night, save the commands in the file `~/s-cart-backup.sh`, with a first line that goes to your `deploy/docker` folder with `cd`, and add this line with `crontab -e`:

```text
30 2 * * * sh ~/s-cart-backup.sh
```

To restore on a new server, build the image of **the same version or a newer one**, put the settings file back as `deploy/docker/.env`, and run these
commands before anything else is installed. The first line is the folder of the backup you choose:

```sh
dir=~/s-cart-backup/2026-12-27-023000
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore --username=scart --dbname=scart --exit-on-error < "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --extract --gzip --directory /app < "$dir/files.tar.gz"
docker compose run --rm web gp247:update
docker compose up -d --wait
```

Try a restore once before you need it.

> **Danger:** `docker compose down` keeps the data, but `docker compose down -v` and `docker volume prune -a` **delete the whole
> shop**. Nothing brings it back except a backup.

### Restore the backup of an update

Only when an update gave data up and went wrong, so that `rollback` is refused. **Everything that happened in the shop since the
update is lost: orders, customers, changes.** If you can get a repaired version, take that way instead. The shop is closed while
these commands run.

The backup and the version it belongs to are noted in `.upgrade`. First make sure that the backup can be read, while the shop
is still open; without its answer, stop here:

```sh
docker compose exec -T postgres pg_restore --list < "$(cat .upgrade/backup)" > /dev/null && echo "The backup can be read."
```

Then:

```sh
docker compose --profile upgrade stop web web-next worker scheduler
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart RENAME TO scart_before_restore'
docker compose exec -T --user postgres postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
docker compose exec -T postgres pg_restore --username=scart --dbname=scart --exit-on-error < "$(cat .upgrade/backup)"
docker tag "$(cat .upgrade/backup_of)" s-cart:local
rm -rf .upgrade switch/next
docker compose up -d --wait
```

Run them one after another, and stop when one shows an error.

If the restore itself shows an error, the shop can go on as it was. Nothing was lost yet:

```sh
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart RENAME TO scart_failed_restore'
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart_before_restore RENAME TO scart'
docker compose start web worker scheduler
```

If `web-next` was running too when you stopped the shop (`sh site.sh status` tells of an interrupted update), also run
`docker compose --profile upgrade start web-next`.

The database as it was before stays on the server under the name `scart_before_restore`; look there for orders that came in
meanwhile, and delete it yourself when you no longer need it. With another `SCART_INSTANCE` than `local`, put it in place of
`local` above.

## Several sites on one server

Give each site its own copy of the repository and its own `.env`, with different values for the settings below. Do this before
installing: a site whose `SCART_INSTANCE` changes later starts empty, with its data left behind under the old name.

```sh
SCART_INSTANCE=second-shop
SCART_NETWORK=172.30.48
SCART_HTTP_PORT=127.0.0.1:8082
SCART_HTTPS_PORT=127.0.0.1:8445
```

Then build that site's own image with `docker compose build`. Each site has one, so updating one shop leaves the others as they are.
Count about 250 MB of memory for every site, more when it is busy.

Only one program can use ports 80 and 443, so a proxy of your own stands in front and passes each domain to its site, as described
next. For nginx, start from [this sample](../../deploy/systemd/nginx.conf.example): put the port of the site (`127.0.0.1:8082`) in
`upstream` instead of the `include` line, and remove the `/build/` block.

## Behind Cloudflare or another proxy

Caddy believes nobody about who a visitor is, unless you list the proxies in front of it. Without the list, every visitor seems to
come from the proxy, and a few failed sign-ins block everyone. If pages load without styles and the browser speaks of "mixed
content", or links start with `http://`, the list or `X-Forwarded-Proto` is missing too.

- **Cloudflare**: set `SCART_UPSTREAM_PROXIES` to [Cloudflare's addresses](https://www.cloudflare.com/ips/), separated by spaces and
  in double quotes, and choose the encryption mode "Full (strict)".
- **A proxy on this server**: bind the ports to `127.0.0.1` as above, then set `SCART_UPSTREAM_PROXIES` to the first address of
  `SCART_NETWORK` (`172.30.47.1` unless you changed it). Use `http://shop.example.com` for `SCART_SITE_ADDRESS` and keep `https://` in
  `APP_URL`. The proxy must pass on `Host` unchanged and set `X-Forwarded-For` and `X-Forwarded-Proto` itself.
- **Both, Cloudflare in front of your own proxy**: list every layer, as in
  `SCART_UPSTREAM_PROXIES="172.30.47.1 173.245.48.0/20 103.21.244.0/22"` and so on with the rest of Cloudflare's addresses.

List only proxies you control or trust. Whoever is on the list can claim to be any visitor.

## Everyday commands

```sh
docker compose ps                      # every service should be "healthy"
docker compose logs --since 1h web     # also: worker, scheduler, proxy, postgres, redis
docker compose exec web s-cart gp247:doctor
docker compose exec web s-cart gp247:admin-password admin
docker compose stop                    # waits for running jobs, up to 4 minutes
docker compose up -d --wait
```

| What you see | What to do |
|---|---|
| "This site is not installed yet" | Run `gp247:install` (step 3). The page disappears by itself |
| `create the settings file with gp247:env-init first` or `.env not found` | Do step 2, and run the command in `deploy/docker` |
| The browser warns about the certificate | The domain does not point at this server yet, or port 80 or 443 is closed. `docker compose logs proxy` says which |
| `Pool overlaps with other one on this address space` | Choose another `SCART_NETWORK`, such as `172.30.60` |
| The site is empty after a `docker compose` command | It may have been run in another folder or with another `SCART_INSTANCE`. The files `deploy/compose.dev.yaml` and `compose.test.yaml` are for developers: they start separate databases and never touch the site. Stop them, then run `docker compose up -d --wait` in `deploy/docker` |
| A worker or scheduler is "unhealthy" | `docker compose logs worker`, then `docker compose restart worker` |
| The build stops with `signal: 9, SIGKILL` | Not enough memory: build with `CARGO_JOBS=1`, or on a larger machine |
| The shop went down during a build and stays down | The system ended it for lack of memory. Once the build is stopped, run `docker compose up -d --wait` |
