# Release notes: S-Cart Rust beta

[Tiếng Việt](beta_vi.md) · [日本語](beta_ja.md) · [Getting started](../getting-started.md)

**1.0.0-beta.2**, 2 January 2027. The archives and their SHA-256 checksums are on the [release page](https://github.com/gp247-official/s-cart-rust/releases); the image is
`ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2`. Built on Laravel for Rust 0.7.0; reads extension manifests of version 1.

## What is new in 1.0.0-beta.2

**Please update soon if your shop runs 1.0.0-beta.1:** this version fixes a security problem around changing passwords.

- **REST API**: applications read products, sign customers in, keep a cart and place orders; an ERP follows what changes and writes order statuses, prices and stock;
  webhooks tell another system about it. [Start here](https://github.com/gp247-official/rust-docs/blob/main/api/api-quickstart.md).
- **MCP server**: AI agents such as Claude look things up in your shop and, when you allow it, change a few things after showing you what they will do.
  [Connect an agent](https://github.com/gp247-official/rust-docs/blob/main/mcp/mcp-quickstart.md).
- **Hidden prices stay hidden** for products that were in the cart before you hid the prices.
- **Guides in Japanese** for installing without Docker, for security and for developers.

What is on after you install or update:

| Part | At first | Where to switch it |
|---|---|---|
| API for visitors and customers | On | Screen **API manager** |
| API for administrators and ERPs | Off | Screen **API manager** |
| Ordering through the API | Off | Screen **API manager** |
| MCP server | Off | Screen **MCP Server** |

### Updating from 1.0.0-beta.1

Follow [Updating with Docker](../install/docker.md#update) or [without Docker](../install/systemd.md#update). Your shop stays open. Afterwards check two things:

- **Nightly backup without Docker.** The old guide put the backup script where it only worked if you were signed in as root, so there may be no backups at all. Look
  whether yours exist, and set the script up again as the [guide](../install/systemd.md#back-up) says now.
- **A `compose.yaml` or service file of your own.** The worker now starts with `queue:work --queue=default,webhooks`. Without the second name, webhooks are not sent.
  The update does this for you when you use the files that come with S-Cart.

The update script tells you when Caddy, Redis or PostgreSQL has to be restarted.

## What beta means

This version can run a shop from start to finish, but it is young, and the framework below it, Laravel for Rust, is a beta as well. Version 1.0 comes when
Laravel for Rust reaches 1.0.

- **Use it** to try things out, or for a new, small shop with somebody technical at hand.
- **Do not yet** trust it with a large shop you cannot stop for a while.
- **Back up every day.** From one version to the next you update with one command.

## Requirements

- A Linux server on x86-64, best with 2 CPUs and 4 GB of memory. ARM servers are not supported yet.
- Docker 25 or newer; or systemd, PostgreSQL 15 or newer, and nginx.
- A new site. There is no tool to bring data over from S-Cart PHP.

## What is in it

- **Shop**: products with options, categories, brands, search, cart, checkout, customer accounts, wish list, comparison.
- **Selling**: orders, stock, order history, payment ledger, payment requests, taxes.
- **Sales reports**: orders per day for a month, order value per month for 13 months, revenue of completed orders in each currency, the ten best-selling products.
  The main figures are on the first page of the admin area. Everybody sees only the stores and the areas they have permission for.
- **Content**: pages, banners, menus, layout blocks, editor, file library, SEO.
- **Admin area** in English, Vietnamese and Japanese; roles and permissions; operation log; system alerts.
- **Connections**: REST API, webhooks, MCP server for AI agents.
- **Extensions** installed from the admin area, accepted only with a trusted signature.
- **Updates without closing the shop**, and one command back to the version before.

Included, turn them on when you need them:

| Extension | Version | What for |
|---|---|---|
| GP247Front | 1.1.1 | Default look of the shop |
| Cash payment | 1.0.0 | Paying when the goods arrive |
| Shipping Standard | 1.0.0 | One flat fee, free above an amount |
| Vietnam Address | 1.0.0 | Choosing provinces and wards of Vietnam |
| Google reCAPTCHA | 1.0.0 | Keeping robots off the forms |
| Product Rating & Review | 1.0.0 | Customers rate products |

## What is missing

| Missing | Until then |
|---|---|
| Automatic backups | Run the backup commands every night, as the [installation guide](../install/docker.md#back-up) tells |
| Tools to export and delete a customer's personal data | Handle each request by hand; think about it if the law where you sell asks for more |
| Several stores on one site | Install one site for each store |
| Marketplace with several vendors | — |
| Exporting or deleting a customer account through the API | Handle the request by hand |
| Plugins with code of their own (WASM) | Use declarative plugins or an external service |
| Two-step sign-in for administrators | Long passwords; with Cloudflare or a proxy of your own, limit there who may open the admin area |
| Discount codes and other amounts a plugin adds to an order | — |
| Images and archives for ARM | Use an x86-64 server |

## Good to know

- **Pages are not shown in a frame on another domain.** That keeps other websites from embedding your pages to trick customers into clicking. If you embed your shop elsewhere on purpose, see
  [when to switch a header off](../security/headers.md#when-to-switch-one-off).
- **Installing from the online marketplace has not been tried with the public marketplace yet.** Installing an extension from its file has.
- **A new site sends no e-mail yet.** Set the mail server in the admin area and [check the port for mail](../security/production.md#open-the-port-for-mail).
- **The site only answers to its own domain**, the one in `APP_URL` or of one of its stores. Opening it by IP address does not work: the browser warns about the
  certificate, or the site answers with error 400.
- **Background work starts again by itself after a failure.** Work that was under way when the server went down runs again after about 5 minutes, work that was
  lost from the queue after 15–20 minutes.
- **Limits for IPv6 count a whole `/64` network**, usually one household or office, not one computer.
- **A day in the reports follows UTC**: in Vietnam it runs from 7 in the morning to 7 the next morning.
- **The chart of order value is not the money received.** It adds up the orders placed, without canceled and failed ones, in the base currency.
- **A price so small that it becomes 0** in a currency means the product is not sold in that currency.

## Speed

Compared with S-Cart PHP 3.19.0 on the same virtual server, 2 CPUs and 4 GB of memory, with 10,000 products and 100,000 orders:

| | S-Cart Rust | S-Cart PHP |
|---|---|---|
| Home page, 95% of the visits are faster than | 22 ms | 168 ms |
| Category page | 60 ms | 357 ms |
| Product page | 39 ms | 214 ms |
| Search | 58 ms | 297 ms |
| Orders placed per second | 10.7 | 1.1 |

Measured on 29 December 2026 at a cloud provider, from a second server in the same network, so without the way through the internet. The PHP edition was tuned
before measuring.

## Reporting problems

Tell us on [GitHub Issues](https://github.com/gp247-official/s-cart-rust/issues). Send security problems to **support@gp247.net** and do not publish them.
