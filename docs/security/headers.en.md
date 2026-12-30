# Security headers

[Tiếng Việt](headers.vi.md) · [日本語](headers.ja.md) · [Security handbook](index.en.md)

With every page, S-Cart sends a few instructions to the visitor's browser that block common attacks. They work without
any setting on the web server, and you can change them in the admin area under **System config › Security headers** (administrators
only). The settings apply to the whole site, every store included.

## What each header does

| Header | In plain words | On a new site |
|---|---|---|
| `X-Frame-Options: SAMEORIGIN` | Other websites cannot show your pages inside a frame to trick visitors into clicking. Your own pages still can. | On |
| `X-Content-Type-Options: nosniff` | Browsers treat each file only as the type the site declares, so an uploaded file cannot run as a script. | On |
| `Referrer-Policy: strict-origin-when-cross-origin` | When a visitor follows a link to another site, that site only learns your domain, not the full page address. Analytics still sees where visits come from. | On |
| `Permissions-Policy` | No script on your pages can ask for the camera, the microphone or the location, unless an installed extension needs one (the screen lists them). | On |
| `Strict-Transport-Security` (HSTS) | Browsers that visited once only open the site over HTTPS. | Off |

Pages get all of them. Answers of the API and other JSON get only `X-Content-Type-Options` and `Referrer-Policy`; downloads,
images, stylesheets and scripts only `X-Content-Type-Options`.

## When to switch one off

<a name="embedding"></a>
- **Your site must be shown inside a frame on another domain** (a landing page builder, an app that embeds the shop): switch
  off *Block embedding in other sites*. Everything else can stay on.
- An extension or a script stops working and its documentation names one of these headers: switch off that header only.

## HSTS, safely

HSTS cannot be taken back from browsers that already received it: they refuse plain HTTP until the period runs out, even if
you switch HSTS off. So:

1. Turn it on only when HTTPS works on every page, and the site address (`APP_URL`) starts with `https://`. The screen refuses
   it otherwise.
2. Start with **5 minutes**. After a few days without problems, raise it step by step: 1 day, 1 week, 1 month, 6 months, 1 year, up to 2 years.
3. *Also every subdomain* applies the rule to every subdomain of your domain, including those of other stores and services.
   Tick it only when all of them have HTTPS.
4. *Preload* asks browser makers to build your domain into the browser. It needs every subdomain and at least 1 year, and
   removing a domain from that list takes months. Most shops do not need it.

The header is only sent on requests that arrived over HTTPS. Behind a proxy or a load balancer, list it in
`GP247_TRUSTED_PROXIES` (Docker: `SCART_UPSTREAM_PROXIES`) so the site knows the visitor used HTTPS.

## Emergency switch

If a header breaks the admin area and you cannot reach the screen, set this in the environment of the site and restart it:

```sh
GP247_SECURITY_HEADERS=0
```

The application then sends no security header at all, whatever the screen says. The screen and `gp247:doctor` show that
the switch is set. Remove it once the problem is fixed, and restart again.

## When the web server or a CDN already sends them

The application never sends a header a second time and never changes one that is already on the response. It cannot see
headers that a web server, a proxy or a CDN adds **after** it, though: then the browser may receive a header twice, or a
header you switched off may still arrive. Either remove it from the web server, proxy or CDN, or switch it off on the screen.

The Docker stack (Caddy) adds no security header. The nginx example for systemd only adds `X-Content-Type-Options` to the
built files it serves itself (`/build/`).

## Check what visitors receive

```sh
docker compose exec web s-cart gp247:doctor --probe-headers   # Docker
sudo -u s-cart ./s-cart gp247:doctor --probe-headers          # systemd, in /opt/s-cart/current
```

Without `--probe-headers`, `gp247:doctor` only reports headers switched off, the emergency switch, HSTS without an `https://` site address, and source maps
left in the built files. With `--probe-headers`, it also asks the site address and compares the headers that really arrive
with the settings: missing, sent twice, another value, or still sent although switched off. If the site cannot be reached
from the server, it says it could not check; that is not an error of the site.
