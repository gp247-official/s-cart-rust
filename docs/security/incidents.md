# Updates and incidents

[Tiếng Việt](incidents_vi.md) · [日本語](incidents_ja.md) · [Security handbook](index.md)

This page tells how to keep the site patched, and what to do first and next when you suspect that somebody broke in.

The `gp247:` commands are written short; what goes in front of them is in [Keys, backups and accounts](keys-and-accounts.md).

## Installing patches

| What to patch | Docker | systemd |
|---|---|---|
| S-Cart | `git pull`, then `sh site.sh upgrade` ([details](../install/docker.md#update)) | Make the archive of the new version, copy it over, run `site.sh upgrade` ([details](../install/systemd.md#update)) |
| PostgreSQL, Redis, proxy | `docker compose pull --ignore-buildable`, then `docker compose up -d --wait` ([details](../install/docker.md#security-patches-between-versions)) | Update the packages of the operating system |
| Operating system | Update the packages of the operating system | Same as on the left |
| Installed extensions | Admin area › Extensions | Same as on the left |

Do it once a month, and at once when a security patch is announced. Updating S-Cart does not stop the shop, and one command takes you back to the
version before.

New versions are on the [release page](https://github.com/gp247-official/s-cart-rust/releases). To get an e-mail for each one, sign in to GitHub, open [the project](https://github.com/gp247-official/s-cart-rust) and choose **Watch › Custom › Releases**.

Only install extensions from people you trust. Every key under **Extensions › Trusted keys** is somebody who may bring extensions into your shop, so adding one asks for your password again.

## When you suspect a break-in

Signs: an administrator nobody knows, settings that change by themselves, an alert that files of an extension were changed or lost their signature, very many failed sign-ins, customers who
complain about strange e-mails.

Go **in this order**. Delete nothing before you have a copy: you will need it to learn what happened.

1. **Keep the evidence.** Back up the database, the files and the settings now into **a new folder**, and do not write over an older backup: it may be
   the last clean one. Save the server log
   too:

   ```sh
   docker compose logs --no-color > incident.log                              # Docker
   sudo journalctl --unit 's-cart-*' --since "7 days ago" > incident.log      # systemd
   ```

2. **Close the shop** if customers could be harmed: admin area › System config › Website information, turn on maintenance for every store. Customers see the
   maintenance page and you can still use the admin area. Payment links and messages of external services keep working; to close everything, use
   `docker compose stop` or `sudo systemctl stop s-cart.target`.
3. **Take the accounts back.** Reset the password of every administrator with `gp247:admin-password <name>`; it signs them out everywhere. Lock accounts you
   do not know. Look again at who has the Administrator role.
4. **Find out what happened.** Read **Log access** (who changed what, from which address) and **Login failures**. Run `gp247:doctor` and look at
   `extension_integrity`, `trusted_proxies` and `secret_decryptable`.
5. **Turn off what looks suspicious.** Turn off extensions that are unknown or were changed. Revoke signing keys you no longer trust under **Trusted keys**.
6. **Change keys and passwords** by the table below. If the settings file leaked, take everything in it as leaked.
7. **Update** S-Cart and the operating system to the latest version.
8. **Open the shop again**, and watch it closely for some weeks.

If the intruder got into **the server itself** (SSH, the root account), do not clean that machine up. Set up a new server, restore a backup from before the
break-in, change every key, and only then move the domain.

When customer data leaked, the law of many countries makes you tell customers and the authorities within a short time. Ask somebody who knows the law where
you sell.

## When a key leaked

| What leaked | What somebody can do with it | What to do |
|---|---|---|
| `APP_KEY` | Forge links that confirm an e-mail; with a copy of the database, sign-ins as well | [Change the key](keys-and-accounts.md#changing-app_key) at once, and do **not** put the old one in `APP_PREVIOUS_KEYS`. Everybody has to sign in again |
| `GP247_SECRET_KEY` | Read the saved secrets, given the database or a backup as well | [Change the key](keys-and-accounts.md#changing-gp247_secret_key), then change every secret: SMTP password, keys of external services and plugins |
| Database password | Read and change all data, if they can reach the database | [Change the password](keys-and-accounts.md#changing-the-database-password). Check again that the database is not open to the Internet |
| SMTP password, Resend key | Send letters in the name of your shop | Change it at the mail provider first, then enter the new one in the admin area or the settings file |
| Key of an external service (payment, shipping) | Forge messages of that service | Get a new key from the provider and enter it at once under **Extensions**. Without a new key, remove the service; turning it off is not enough, because messages about payments under way are still accepted |
| Signing key of your own extensions, or of a publisher you added | Make extensions your site trusts | Revoke it under **Trusted keys** or with `gp247:ext-key-revoke <key id>`, then check the extensions installed with that key |
| Signing key of the GP247 extension library | As above | When GP247 announces that the key leaked: block it at once under **Trusted keys**, or with `gp247:ext-key-revoke <key id>` (`gp247:ext-key-list` shows the id), then update S-Cart. It cannot be unblocked on that screen, so do it only after an announcement |
| A backup | Everything above | Change every key in this table, and the password of every administrator |

## Reporting a vulnerability in S-Cart

If you find a vulnerability in S-Cart, write to **support@gp247.net** with the version and how to reproduce it. Please do not publish it before there is a
patch.
