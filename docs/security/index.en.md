# Security handbook

[Tiếng Việt](index.vi.md) · [Getting started](../getting-started.en.md)

S-Cart takes care of part of your shop's safety; the rest only you can do. This page draws the line and gives you a checklist.

| Page | Use it when |
|---|---|
| [Safe settings](production.en.md) | You just installed, or want to check your site in 5 minutes |
| [Keys, backups and accounts](keys-and-accounts.en.md) | You add staff, move to another server, change a key |
| [Updates and incidents](incidents.en.md) | There is a patch, or you suspect a break-in |
| [Security headers](headers.en.md) | A page is shown in a frame, HSTS, an extension stopped working |

## Who takes care of what

| Matter | S-Cart | You |
|---|---|---|
| Connection | The Docker stack obtains and renews the certificate | Point the domain, open ports 80 and 443. With systemd: set up the certificate |
| Server | Runs as an account with few rights; only the proxy receives visitors | Patch the operating system, keep SSH locked down |
| Keys and passwords | Makes random keys in the settings file; encrypts the secrets kept in the database | Keep a copy of the settings file outside the server |
| Backups | Only backs up the database before an update that changes tables | **Regular backups**, kept on another machine, and a trial restore |
| Accounts | Stops password guessing, keeps a log, checks permission for every action | One account per person, with only the rights they need |
| Updates | Updating and going back are one command | Watch for new versions and run that command |
| Extensions | Only accepts packages with a trusted signature, asks before giving rights | Choose which publishers to trust |

## What is built in, and where it ends

| Layer | What it does | What it cannot do |
|---|---|---|
| Sign-in limits | Stops after a few failures, counted by account and by address | Does not save a weak or leaked password. **There is no two-step sign-in yet** |
| Passwords | Kept as a hash nobody can read back | Does not know whether that password leaked from another site |
| Permissions | Checked on the server; what was not given is refused | Does not stop someone with the right from doing wrong |
| Encrypted secrets | SMTP password, service keys and the like are encrypted in the database | Does not help when both the database and the settings file leak |
| Encrypted sessions | Names, addresses and carts in the sessions of visitors cannot be read | Customer records and orders can still be read by whoever reads the database |
| Operation log | Records who changed what and what was refused, with passwords and keys masked | Kept for 365 days only; whoever gets into the database can delete it |
| Security headers | Stop some attacks through the browser | There is no content security policy (CSP) for the shop yet |
| Extensions you add | Signatures are checked; templates and declarative plugins run in limited processes of their own | Cannot judge the intentions of a publisher you chose to trust |
| External services | Every call is signed both ways, and stopped when it keeps failing | Data already sent to the service is in their hands |
| Captcha | Keeps robots off the forms when you turn on the Google reCAPTCHA plugin | Off by default |

## Checklist

**Right after installing**

- [ ] Copy the settings file to a safe place outside the server ([why](keys-and-accounts.en.md#the-two-keys-of-the-site))
- [ ] Keep the administrator's password in a password manager
- [ ] Run `gp247:doctor` and read the warnings too ([how](production.en.md#check-your-site-in-5-minutes))
- [ ] Set the mail server and send a test e-mail ([open the port](production.en.md#open-the-port-for-mail))

**Before you open the shop**

- [ ] `APP_URL` is `https://`, and `http://` moves to `https://` by itself
- [ ] Behind Cloudflare or another proxy: the proxy is declared ([table](production.en.md#setting-value-if-it-is-wrong))
- [ ] Backups are scheduled and one was restored as a trial ([backups](keys-and-accounts.en.md#what-to-back-up))
- [ ] One account per person, with just enough rights ([permissions](keys-and-accounts.en.md#staff-and-permissions))
- [ ] Turn on the captcha if robots fill in your forms

**Every month**

- [ ] Update S-Cart, and the operating system ([how](incidents.en.md#installing-patches))
- [ ] Look at System alerts and Login failures
- [ ] Check that the latest backup can be read

**When something changes**

- [ ] Somebody leaves: lock the account the same day, change shared passwords
- [ ] Moving to another server: take the old settings file along, **do not make new keys**
- [ ] You suspect a break-in: follow [these steps](incidents.en.md#when-you-suspect-a-break-in)

## Common mistakes

| Mistake | What happens | How to avoid it |
|---|---|---|
| Backing up the database but not the settings file | After a restore the SMTP password and other keys cannot be read | Back up all three things, see the [table](keys-and-accounts.en.md#what-to-back-up) |
| Making new keys on a running site | Everybody is signed out; saved secrets cannot be read | Change keys only by [these steps](keys-and-accounts.en.md#changing-a-key) |
| Using `.env.example` on a server | Debugging is on, and error pages give away settings | Create the file with `gp247:env-init` |
| Running `docker compose down -v` | Deletes the whole shop | Use `docker compose stop`, or `down` without `-v` |
| Having a backup nobody ever tried | You learn that it is useless when you need it | Try a restore on another machine every quarter |
| Not declaring the proxy | A few failed sign-ins lock everybody out | Declare it as in the [table](production.en.md#setting-value-if-it-is-wrong) |
| Staff sharing one administrator account | Nobody knows who did what, and nobody can be locked out alone | One account per person |
<!-- recheck: table of layers -->
