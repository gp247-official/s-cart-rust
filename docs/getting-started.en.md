# Getting started with S-Cart Rust

[Tiếng Việt](getting-started.vi.md) · [日本語](getting-started.ja.md)

This page answers what newcomers ask before they install. After reading it you know which way of installing suits you and what server
you need.

## A few words you will meet

| Word | Meaning |
|---|---|
| Build | Turning the source code into a program that runs |
| Image | A program packed for Docker |
| PostgreSQL | Where products, orders and customers are kept |
| Redis | A temporary memory that makes pages quicker |
| Caddy, nginx | The front door of the site: receives visitors and takes care of HTTPS. Programs of this kind are called proxies |
| systemd | The part of Linux that keeps programs running |

## What to download, and how big it is

S-Cart is **one single program**. The server needs no PHP, Node.js or Rust to run it.

| What | Size | Note |
|---|---|---|
| Source code | under 20 MB | From [GitHub](https://github.com/gp247-official/s-cart-rust); with Docker you need it for the Compose file and the scripts |
| Docker image | 80 MB to download, about 320 MB on the disk | Without PostgreSQL, Redis and Caddy |
| Archive for systemd | about 50 MB | From the [release page](https://github.com/gp247-official/s-cart-rust/releases) |
| Program file on Linux | about 100 MB | Part of the image and of the archive for systemd |

The build downloads tools and libraries as well, so keep 15 GB of disk free. The sizes were measured on an earlier test version and may
differ a little.

## Docker, or directly on the server

| | Docker | Directly (systemd) |
|---|---|---|
| Suits | Most people | People used to running Linux servers |
| You install first | Docker | PostgreSQL and nginx; plus another computer with Docker to make the archive |
| HTTPS | Obtained and renewed for you | Yours to set up, for example with certbot |
| PostgreSQL, Redis | Included | You install PostgreSQL; Redis is optional |
| Resources | A little more | Less |
| Updating | Two commands | Make the new archive, copy it to the server, run the script |
| Going back a version | One command | One command |

If you are not sure, take **Docker**. Both run the same program with the same features.

- [Install with Docker](install/docker.en.md)
- [Install without Docker](install/systemd.en.md)

## What to change in `.env`

Usually **nothing**. The `gp247:env-init` command of the installation guide creates the file with the address of your site and new random
keys and passwords. You only need to:

1. Give that command the right address of your site, starting with `https://`.
2. Copy the file to a safe place outside the server.

The most common exception: when your domain goes through **Cloudflare** or another proxy, you have to declare that proxy, or a few failed sign-ins lock
everybody out. See [Behind Cloudflare or another proxy](install/docker.en.md#behind-cloudflare-or-another-proxy).

Do not use `.env.example` on a server: it is for a developer's computer. The SMTP mail server is set in the admin area, not in `.env`. The
installation guide explains every setting; for those that affect safety, see [Safe settings](security/production.en.md).

## Do I need nginx

- **Docker**: no. The stack brings Caddy, which does that job. You only need a proxy of your own when several sites on one server share
  ports 80 and 443.
- **Directly**: yes. nginx takes care of HTTPS and passes visitors on to S-Cart. The archive contains a sample file.

## What size of VPS

Building takes far more than running, so count the two apart.

| | CPU | Memory | Disk |
|---|---|---|---|
| Building on the VPS itself | 2, takes about an hour | 4 GB | 15 GB free |
| Running, with few visitors | hardly any | about 250 MB for the whole Docker stack | depends on your pictures and orders |

The smallest size we recommend for now: **2 CPUs and 4 GB of memory**, running Linux on x86-64. When you install without Docker, you build on another
computer and copy the archive over, so a smaller VPS may do, but **we have not tried** one with 1 or 2 GB of memory, nor an ARM server.

The build time was measured on a virtual server of that size.

As for speed: on the same server, with 10,000 products and 3–5 page views a second, 95% of the pages of the shop were answered within 22–60 milliseconds, not
counting the way through the internet.

## What the Windows file `s-cart.exe` is for

For **developing and trying things out** on Windows. You get it by building on Windows; it needs PostgreSQL and has to run from the source
folder. A real shop runs on a Linux server: the installation guides, the update script and the protection of the processes are all made
for Linux.

If you only want a look on your own computer, use Docker Desktop, see [Try it on your own computer](install/docker.en.md#try-it-on-your-own-computer). On
Windows those commands run in WSL, not in PowerShell, and you still have to build once (4 GB of memory, 15 GB of disk).

## Can I move over from S-Cart PHP

No. S-Cart Rust is for new sites and has no tool to bring data over from S-Cart PHP. PHP sites simply stay on the PHP edition.

## Where to go next

| You want to | See |
|---|---|
| Install a shop | [Docker](install/docker.en.md) · [systemd](install/systemd.en.md) |
| Keep the shop safe | [Security handbook](security/index.en.md) |
| Change the code, write a plugin | [For developers](development.en.md) |
| Know what the beta has and lacks | [Beta release notes](releases/beta.en.md) |
