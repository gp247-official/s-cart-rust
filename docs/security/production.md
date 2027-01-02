# Safe settings

[Tiếng Việt](production_vi.md) · [日本語](production_ja.md) · [Security handbook](index.md)

This page tells which settings affect safety, what goes wrong when they are wrong, and how to check your site in 5 minutes.

The settings file is `deploy/docker/.env` with Docker and `/etc/s-cart/s-cart.env` with systemd. `gp247:env-init` already wrote the right value
for almost every line below; the table lets you check them, and tells what happens when somebody changes them.

## Setting, value, if it is wrong

| Setting | Right value on a server | If it is wrong |
|---|---|---|
| `APP_ENV` | `production`, in lower case | The site does not take itself for a live site and warns less. Docker: always right, whatever the file says |
| `APP_DEBUG` | `false` | Error pages show settings and source code to visitors. Docker: always right |
| `APP_URL` | The real address, starting with `https://` | Sign-in cookies travel unencrypted; links in e-mails point to the wrong place; a domain that is neither here nor in a store does not open the site |
| `APP_KEY` | A key of this site only, made by `gp247:env-init` | Missing: every page fails. Leaked: change it at once, see [when a key leaked](incidents.md#when-a-key-leaked) |
| `GP247_SECRET_KEY` | A key of this site only, different from `APP_KEY` | Missing or wrong: the SMTP password and other saved keys cannot be read |
| `SESSION_ENCRYPT` | `true` | Whoever reads the database reads the names, addresses and carts in the sessions of visitors |
| `SESSION_SECURE_COOKIE` | Leave it out; it is right by itself when `APP_URL` is `https://` | `false`: the sign-in cookie also travels over HTTP |
| `LOG_LEVEL` | `warning` | `info`, `debug`: the log grows large and may hold data of customers |
| `CACHE_STORE`, `SESSION_DRIVER` | `database` (Docker: already set) | `memory`: the processes do not see each other, and sign-in limits and locks stop working |
| `SCART_UPSTREAM_PROXIES` (Docker) | Addresses of the proxies **in front of** Caddy; empty without one | Missing: all visitors look like one person, and a few failed sign-ins lock everybody out. Too many: visitors can fake their address |
| `GP247_TRUSTED_PROXIES` (systemd) | `127.0.0.1`, the nginx on the same machine | As above. The site refuses `*` |
| `SERVER_HOST` (systemd) | `127.0.0.1` | `0.0.0.0`: visitors get in directly, past nginx and HTTPS |
| `SCART_HTTP_PORT`, `SCART_HTTPS_PORT` (Docker) | `80` and `443`; behind a proxy of your own `127.0.0.1:<port>` | The port is open to the Internet even if the firewall blocks it, because Docker goes around the firewall |
| `GP247_SECURITY_HEADERS` | Leave it out | `0`: every [security header](headers.md) is off. For emergencies only, and not for long |
| `GP247_ADMIN_LOG` | Leave it out | `0`: nobody can tell who changed what |

Who can read the file matters too: only the owner of the site, never Git, never the `public` folder. Do not copy `.env.example` to a server; it
turns debugging on and is meant for a developer's computer.

## Check your site in 5 minutes

1. **Ask the site.** This command only reads, it changes nothing.

   ```sh
   docker compose exec web s-cart gp247:doctor --probe-headers   # Docker, in deploy/docker
   sudo -u s-cart ./s-cart gp247:doctor --probe-headers          # systemd, in /opt/s-cart/current
   ```

   Read the `warn` lines as well. The command still ends with "No blocking problem found" while there are warnings; only a `fail` line makes it
   report an error.

2. **Open the `http://` address of the site.** The browser has to move to `https://` by itself, without a warning about the certificate.
3. **Open `https://<your domain>/.env`.** It has to be a "not found" page.
4. **Go to the admin area › System config › System alerts.** These are the same checks in your language, with a button to where you fix them.
5. **Configuration › Email & SMTP: send a test e-mail.** If it does not arrive, links to reset a password do not arrive either.

### Reading the answer of `gp247:doctor`

| Line | When it warns |
|---|---|
| `database`, `storage_writable` | The database does not answer, or the data folder cannot be written to. The site does not work until this is fixed |
| `installed` | The installation is not finished, or migrations wait after an update |
| `app_key`, `secret_key`, `app_url`, `app_env`, `app_debug` | See the table above |
| `https` | `APP_URL` is not `https://`, or the sign-in cookie also travels over HTTP |
| `trusted_proxies` | There is a proxy you did not name; the line gives its address. Add it only if it really is your proxy |
| `cache_store`, `cache_connection` | The cache is of the wrong kind, or does not answer |
| `content_cache` | Redis does not answer. Pages are slower, everything else works |
| `queue_worker`, `scheduler` | A background process has stopped: e-mails and clean-up are waiting. Right after installing, give it a few minutes |
| `secret_decryptable` | Some secrets cannot be read any more, usually because `GP247_SECRET_KEY` was changed. See [the keys](keys-and-accounts.md#the-two-keys-of-the-site) |
| `password_policy` | Administrators may choose passwords of fewer than 12 characters |
| `login_failures` | Many failed sign-ins in a day; somebody may be guessing passwords |
| `mail_delivery` | The site cannot send e-mail |
| `security_headers`, `source_maps` | Headers are switched off, or the build gives away the source of the frontend |
| `extension_integrity` | Files of a running extension were changed or no longer carry a trusted signature. Take it seriously, see [when you suspect a break-in](incidents.md#when-you-suspect-a-break-in) |
| `template_sandbox`, `extension_storage_writable` | Templates and plugins you added are not shown, or cannot be installed |
| `extension_services` | An external service does not answer or needs a look |

The other lines are about installed extensions and the contents of the shop, such as SEO, search and ways to pay; each says what to do.
<!-- recheck: new lines of the doctor -->

## Open the port for mail

S-Cart calls **out** to the mail server on port **465** (encrypted from the start, choose SSL) or **587** (switches to encryption, choose TLS). No
port has to be opened from the outside for this. With an SMTP account, S-Cart always insists on an encrypted connection.

Check it on the server, with the name of your mail server:

```sh
timeout 5 bash -c '</dev/tcp/smtp.example.com/587' && echo open
```

- It says `open`: the port is open. If mail still does not go out, look at the account and the sender's address.
- It says nothing, or an error: try the other port. When both are blocked it is usually the VPS provider; ask them to open one. Check your
  firewall too if it blocks outgoing traffic.
- Port 25 is for mail servers talking to each other and is blocked almost everywhere; do not use it.

If no port can be opened, send through [Resend](https://resend.com), which works over HTTPS: write `MAIL_MAILER=resend` and
`RESEND_API_KEY` in the settings file and restart the site.
