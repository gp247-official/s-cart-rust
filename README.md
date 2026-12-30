<p align="center"><img src="public/s-cart/logo.png" alt="S-Cart" width="240"></p>

# S-Cart Rust

[Tiếng Việt](README.vi.md) · [日本語](README.ja.md)

S-Cart Rust is free, open-source e-commerce software built on GP247 and Laravel for Rust. You get a complete online shop and an admin area in
one single program that runs on your own server.

> **This is a beta.** Use it to try things out, or for a new, small shop with somebody technical at hand and a backup every day. Version 1.0 comes when Laravel for Rust itself reaches 1.0. See the
> [release notes](docs/releases/beta.en.md) for what is not there yet.

## What is in it

| Area | Features |
|---|---|
| Shop | Products with options, categories, brands, search, cart, checkout, customer accounts, wish list and comparison |
| Selling | Orders with stock and history, sales reports, payment requests, cash on delivery, flat-rate shipping, taxes |
| International | Several languages and currencies; the interface comes in English, Vietnamese and Japanese |
| Content and SEO | Pages, banners, menus, layout blocks, sitemap, redirects, structured data |
| Admin area | Roles and permissions, operation log, system alerts, media library |
| Extensions | Templates and plugins you install from the admin area, accepted only with a trusted signature |
| Running it | Updates without closing the shop, one command back to the version before, a built-in check of the site |

S-Cart Rust is for new sites on a VPS or a server of your own. It does not run on shared hosting and has no tool to move an S-Cart PHP site over.

## Install

You need a Linux server (x86-64) with Docker, and a domain name. In short:

1. Get the source code and the ready-made image from the [release page](https://github.com/gp247-official/s-cart-rust/releases). Until the first beta is out, the page is empty and
   you build the image yourself; the guide has the command.
2. Create the settings file with one command; keys and passwords are made for you.
3. Run the installer and start the site. It obtains the HTTPS certificate by itself.

The [Docker guide](docs/install/docker.en.md) has every command. Without Docker, follow the [systemd guide](docs/install/systemd.en.md). Not sure
which one, or how large a server you need? Read [Getting started](docs/getting-started.en.md).

## Develop

You need Rust, Node.js and Docker. After the [first setup](docs/development.en.md#the-first-run), one command runs everything:

```sh
npm run dev
```

Then open <http://localhost:8000>. [For developers](docs/development.en.md) explains the setup, the tests and where the code is.

## Documentation

| Page | English | Tiếng Việt |
|---|---|---|
| Getting started | [Read](docs/getting-started.en.md) | [Đọc](docs/getting-started.vi.md) |
| Install with Docker | [Read](docs/install/docker.en.md) | [Đọc](docs/install/docker.vi.md) |
| Install without Docker | [Read](docs/install/systemd.en.md) | [Đọc](docs/install/systemd.vi.md) |
| Security handbook | [Read](docs/security/index.en.md) | [Đọc](docs/security/index.vi.md) |
| For developers | [Read](docs/development.en.md) | [Đọc](docs/development.vi.md) |
| Release notes of the beta | [Read](docs/releases/beta.en.md) | [Đọc](docs/releases/beta.vi.md) |

## Security

Found a vulnerability? Please write to **support@gp247.net** instead of opening a public issue. See [SECURITY.md](SECURITY.md).

## License

S-Cart Rust is open-source software under the [MIT license](LICENSE.md). It contains the work of others; see the
[third-party notices](docs/third-party-notices.md).
