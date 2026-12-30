# Writing storefront templates

A storefront template is a **data-only package**: Jinja views, prebuilt assets and a manifest. It contains no
code, so installing one can never run anything on the server. Templates render with a sandboxed Jinja engine
(MiniJinja) that only offers the functions, filters and variables listed on this page.

## Package layout

```
gp247.json      manifest
views/          layout.html, screen/*.html, account/*.html, auth/*.html, common/*.html, components/*.html, blocks/*.html
public/         prebuilt CSS, JavaScript, images and fonts
lang/           optional texts of the template, `<locale>.json` (needs the permission `lang`)
```

Allowed files: `gp247.json`, `views/**/*.html`, `lang/**/*.json` and `public/**` with the extensions
`css js mjs map png jpg jpeg gif webp avif svg ico woff woff2 ttf otf json txt`. Paths use only letters, digits,
`_ . / -`, no segment may start with a dot, and symbolic links are refused. Limits: 2000 files, 2 MB per file,
20 MB per package, 8 directory levels. A package that breaks any rule is refused as a whole.

## Manifest

```json
{
  "configKey": "MyTheme",
  "name": "My Theme",
  "version": "1.0.0",
  "auth": "Author",
  "jinja": {
    "dataMap": "1",
    "screens": ["screen/home", "screen/page_detail", "screen/notfound"],
    "blocks": ["banner_image"],
    "options": [{"key": "primary_color", "type": "color", "label": "theme.primary_color", "default": "#2563eb"}]
  }
}
```

- `configKey`: a letter, then 1–63 letters, digits, `_` or `-`. `version`: `MAJOR.MINOR[.PATCH]`.
- `jinja` is required; a package without it is not a template for this platform.
- `dataMap`: the data map major version the template targets; the current and the previous one are accepted.
- `screens`: the screens the template provides (each must exist under `views/`). Screens it does not list come
  from the platform base screens.
- `blocks`: block views the template ships under `views/blocks/<name>.html`.
- `permissions`: what the template asks the shop's administrator to approve before it runs. A template that runs script
  in the shopper's browser must list `"storefront.scripts"`: a `.js` / `.mjs` file, or a view with `<script>`,
  `<iframe>`, `<object>`, `<embed>`, `<base>`, `<meta http-equiv>`, an `on…=` handler or a `javascript:` address, even
  inside a comment. Copies of the platform pages carry such script. Without it the package is refused; an update that
  adds it waits for a new approval.
- `options`: `text`, `color`, `select` (with `choices`), `boolean` or `number`; their values reach views as
  `theme.options.<key>`. `label` is a translation key: one of the platform, or one of your own written
  `ext.<configKey>.<name>` in every `lang/<locale>.json` of the package; other keys in those files are left out.

## Installation checks

A package is copied into the storage and that copy is checked before it is installed: manifest, files, every
view compiles, the screen views and the layout only read names the data map provides for that screen, every
screen view (declared or not) renders with the data map's sample data, and every block view renders with the
common variables and an empty `block_data`. An installed version never changes: publish a new version to update
a template (`1.2` and `1.2.0` are the same version). A new version takes effect at once.

## Screen resolution

Each file is looked up in the template first, then in the platform base screens. A screen the template lacks
renders from the base screens inside the template's `layout.html`; a screen that exists nowhere renders
`screen/notfound.html` with status 404. If a template screen fails in production, the page is rendered again
from the base screens and the error is logged. The base screens use neutral `gp247-*` classes; load
`{{ asset('gp247-components.css') }}` (sample styles) or define those classes in your own CSS.

## Escaping

Every printed value is HTML-escaped, and `{% autoescape false %}` does not change that. There is no `safe`
filter: only fields whose name ends in `_html` (for example `page.content_html`) carry markup the storefront
already sanitized, and they print as is.

## Functions

| Function | Use |
|---|---|
| `t` | `t('front.home')`, `t('key', name=value)`: text in the visitor's language |
| `route` | `route('front.home')`, `route('name', arg)`: URL of a storefront route a crate published; any other name is an error |
| `asset` | `asset('css/app.css')`: URL of a file under the template's `public/` (marked with its contents, `?id=…`, so it is cached for a year and a changed file reaches visitors at once), else of the base screens' file, else an empty string |
| `csrf_field` | `csrf_field()`: the hidden CSRF field of the visitor's session, for every POST form |
| `range` | `range(n)`, `range(a, b)`: number sequences |
| `dict` | `dict(a=1)`: builds a mapping |
| `namespace` | `namespace(count=0)`: a mutable holder for loops |

Framework helpers such as `config`, `env`, `session`, `old`, `url`, `vite`, `debug` or `request` do not exist.

## Filters

`abs`, `attr`, `batch`, `bool`, `chain`, `count`, `d`, `default`, `dictsort`, `first`, `float`, `format`, `groupby`, `indent`, `int`, `items`, `join`, `last`, `length`, `lines`, `list`, `lower`, `map`, `max`, `min`, `reject`, `replace`, `reverse`, `round`, `select`, `slice`, `sort`, `split`, `string`, `sum`, `title`, `tojson`, `trim`, `unique`, `upper`, `urlencode`, `zip`, `e`, `escape`, `money`.

`money` formats an amount (`"15.00"`) in the currency the visitor is viewing: `{{ product.price_final|money }}`;
`|money(space=true)` puts a space between the amount and the symbol.

Filters are bounded so that one call cannot exhaust the server: a filter refuses a sequence of more than 100 000
items, a size argument (`batch`, `slice`, `indent`, the `tojson` indent, a `format` width or precision) above
1 000, a `*` width in `format`, and a `join`, `replace` or `indent` result above 16 MB. Lists and maps nested
more than 64 levels cannot be printed or serialized.

## Tests

`boolean`, `defined`, `eq`, `equalto`, `escaped`, `even`, `false`, `filter`, `float`, `ge`, `gt`, `in`, `integer`, `iterable`, `le`, `lower`, `lt`, `mapping`, `ne`, `none`, `number`, `odd`, `safe`, `sameas`, `sequence`, `string`, `test`, `true`, `upper`.

## Blocks and hooks

- Layout positions: print `{{ blocks.header }}`, `{{ blocks.top }}`, `{{ blocks.left }}`, `{{ blocks.center }}`,
  `{{ blocks.right }}`, `{{ blocks.bottom }}`, `{{ blocks.footer }}` in `layout.html`. Administrators place
  blocks per position and page; a position without blocks prints nothing. A block view comes from the
  template's `views/blocks/<name>.html` first, then from the plugin that registered it.
- `placed_blocks` lists the names of the block views placed on the page. A screen that prints the same content itself
  leaves out what is listed, or it shows twice: a home page skips `banners` when `banner_image` is there and
  `block_data.<name>` when `<name>` is. A layout prints every position it wants
  administrators to use: a block placed at a position the layout leaves out does not show anywhere.
- The platform has the block views `banner_image` and `welcome`; a template may replace them, a plugin names its own
  blocks differently.
- Hooks: print `{{ hooks.shop_product_detail_bottom }}` (receives `product`) and
  `{{ hooks.shop_order_detail_bottom }}` (receives `order`) where plugins may add content. A hook nobody uses
  prints nothing; a failing plugin part is left out.
- A part of a declarative plugin also reads `plugin`: `plugin.key`, `plugin.version` and `plugin.config.<name>`, the
  settings its manifest declares under `admin.config` with the values of the store (the defaults until something is
  saved; a `number` is a number, a `bool` is true or false). Secret settings are not there. Settings are always printed
  as text. Offer a `select` for a value that ends up in a link or in CSS: escaping HTML does not make those safe.
  In such a part `asset()` finds the files in the plugin's own `public/`, else the platform's, never the template's.
  `config` without `plugin.` stays the public settings of the store.
- A drop-down menu: `<details name="my-menu" data-gp247-menu>` with a `<summary>`. It opens without a script, and menus
  with the same `name` never stay open together. Load `{{ asset('gp247-menus.js') }}` with `defer` on the page to close
  an open one with Escape or a click elsewhere (permission `storefront.scripts`).
- A file your CSS points to with `url(…)` has no mark in its address: browsers ask the server before using their copy.
- Address fields are a shared partial: `common/shop_address_fields.html`. Print it with
  `{% include "common/shop_address_fields.html" %}` where the form asks for an address; it reads `address_block`, which the
  screens with an address have. Do not write the fields yourself: which ones there are, their order, which are required and
  which are lists depends on the country and on the address plugins, and the server expects the hidden `<field>_code` inputs.
  The partial brings its script, works without it, and has classes to style: `gp247-addr-field`, `gp247-addr-input`,
  `gp247-addr-button`, `gp247-addr-error`, `gp247-addr-hint`. A template with address fields of its own is reported by
  `gp247:doctor` as `address_block`.

## Limits

One render may run a bounded number of instructions (`GP247_THEME_FUEL`, default 50 000, about twenty times the
heaviest base screen, at most 1 000 000), nest 64 levels, produce 5 MB (`GP247_THEME_MAX_OUTPUT`) and take 2
seconds (`GP247_THEME_TIMEOUT_MS`). A template needing more can be served by raising these settings.

A template you install, and every storefront part of a declarative plugin, renders in a process of its own, apart from
the server: `GP247_THEME_WORKERS` processes (default one per CPU) with `GP247_THEME_MEMORY_MB` of memory each (default
128, from 64 to 4096; the process needs about 30 of them itself). They start when a page first needs one, work for one
template each and end after five minutes without work.

- A page that uses more memory, or more time than allowed, ends its process: that visitor sees a short error page, the
  rest of the site goes on and the next page gets a new process.
- After three such failures within five minutes, visitors get the page without the plugin parts, and if it fails that way
  too, the platform's base screen. Five minutes later the page gets a new try.
- A page may ask for at most 2 000 different addresses with `route()` and `asset()`.
- The check at installation works the same way: a package that breaks the limits is refused.
- When every process is busy and the short queue is full, the page answers 503 at once instead of waiting.

Templates delivered with the product render on threads of the server (`GP247_THEME_WORKERS` of them), with the limits of
the first paragraph. `gp247:doctor` tells under `template_sandbox` whether the processes start. An application built on
these crates starts them from its own binary: `main` calls
`gp247_front::frontend_template_dev::run_sandbox_process()` before anything else, as S-Cart does.

Package assets are served by the storefront's routes: an application that turns them off
(`GP247_FRONT_ROUTES=false`) mounts the front crate's routes, or its own `/theme-assets` and `/plugin-assets` routes,
itself.

## Data map

Every screen receives the **common** variables plus its own. `C` common, `S` screen, `D` present only when its
condition holds (test it with `is defined`). The names `blocks`, `hooks`, `placed_blocks`, `theme` and `__gp247` are reserved.

### Common variables

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `store` | C | object |  | Current store: id, name, title, description, logo_url, icon_url, email, phone, address, locale |
| `config` | C | map |  | Public configuration values (allowlisted keys) |
| `languages` | C | list |  | Active languages: code, name, icon_url, url, is_current |
| `currency` | C | object |  | Display currency: code, name, symbol, url |
| `currencies` | C | list |  | Active currencies: code, name, symbol, url |
| `links` | C | list |  | Menu and footer links: title, url, target, group |
| `pages` | C | list |  | Published pages: title, url |
| `banners` | C | list |  | Banners: title, image_url, url, target, kind |
| `features` | C | map |  | Feature switches (name -> bool) |
| `is_logged_in` | C | bool |  | Whether a customer is signed in |
| `flash_messages` | C | list |  | Messages of the previous request: kind, text |
| `form` | C | object |  | Refused form of the previous request: `errors{field: [text]}`, `old{field: value}`; never a password |
| `is_rtl` | C | bool |  | Whether the current language is right to left |
| `customer` | D | object | logged_in | Signed-in customer: name, email |
| `categories_tree` | D | list | shop | Category tree: name, url, children |
| `brands` | D | list | shop | Brands: name, url, image_url |
| `cart_summary` | D | object | shop | Cart: count, total |
| `wishlist_summary` | D | object | shop | Wish list: count (products of this store) |
| `compare_summary` | D | object | shop | Comparison list: count (products of this store) |
| `commerce_events` | D | list | events | Commerce events of the page (`view_item`, `add_to_cart`…): allowlisted fields, no personal data; the base layout prints them as JSON, the platform never sends them |
| `seo` | D | object | seo | Head decided by the platform: `title`, `description`, `keywords`, `robots`, `canonical`, `og{type,title,description,url,image}`, `twitter{card,title,description,image}`, `alternates[{hreflang,href}]`, `verification{google,bing}`, `jsonld[]`; print it with `common/meta_head.html` (each JSON-LD block with `tojson`) and never compute canonical, robots or hreflang in a template |

### F01 — `screen/home.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `keyword` | S | string|null |  | Meta keywords |
| `description` | S | string|null |  | Meta description |
| `storeId` | S | string |  | Current store id |
| `contentHome` | S | object|null |  | Home page record (title, content_html, SEO fields) |
| `layout_page` | S | string |  | Layout key |
| `block_data` | S | object |  | Data of the blocks other crates contribute (`block_data.<block>`, e.g. `shop_product_home.products`); the base home renders `blocks/<block>.html` for each |

### F02 — `screen/page_detail.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `description` | S | string|null |  | Meta description |
| `keyword` | S | string|null |  | Meta keywords |
| `page` | S | object |  | Page: title, alias, url, image_url, description, keyword, content_html |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `og_image` | D | string|null | image | Open Graph image URL |

### F03 — `screen/front_search.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `itemsList` | S | paginator |  | Results (pages and products), paginated |
| `layout_page` | S | string |  | Layout key |
| `filter_sort` | S | object |  | Current sort: sort, order, per_page |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |

### F04 — `screen/notfound.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `msg` | D | string|null | message | Specific message |

### S01 — `screen/shop_product_list.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `keyword` | S | string|null |  | Meta keywords |
| `description` | S | string|null |  | Meta description |
| `products` | S | paginator |  | Products, paginated |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `filter_sort` | S | object |  | Current filter and sort: sort choice `value`, `sort`, `order`, `per_page`, `price` (the range as `min__max`), `price_min`, `price_max`, `brand` |
| `category` | D | object|null | category | Category when filtered by category |
| `brand` | D | object|null | brand | Brand when filtered by brand |
| `shop_script_url` | S | string |  | storefront.js of the base screens (Rust appendix B12a) |
| `sort_choices` | S | list |  | Sort options of the filter bar: value, label, selected (Rust appendix B12a) |
| `filter_brands` | S | list |  | Brands to filter by: name, url, selected (Rust appendix B12a) |

### S02 — `screen/shop_product_detail.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `description` | S | string|null |  | Meta description |
| `keyword` | S | string|null |  | Meta keywords |
| `productId` | S | string |  | Product id |
| `product` | S | object |  | Product with prepared fields (url, image_url, price_final, allow_sale, attribute_groups...); tags: name, url (Rust appendix B16c) |
| `productRelation` | S | list |  | Related products |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `og_image` | D | string|null | image | Open Graph image URL |
| `shop_script_url` | S | string |  | storefront.js of the base screens (Rust appendix B12a) |
| `cart_add_url` | S | string |  | Action of the add-to-cart form, POST with CSRF (Rust appendix B12a) |

### S03 — `screen/shop_search.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `products` | S | paginator |  | Products found |
| `filter_sort` | S | object |  | Current filter and sort: sort choice `value`, `sort`, `order`, `per_page`, `price` (the range as `min__max`), `price_min`, `price_max`, `brand` |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `shop_script_url` | S | string |  | storefront.js of the base screens (Rust appendix B12a) |
| `sort_choices` | S | list |  | Sort options of the filter bar: value, label, selected (Rust appendix B12a) |
| `search_keyword` | D | string | keyword | Normalized search keyword, when the visitor searched (Rust appendix B12a) |

### S04 — `screen/shop_cart.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `cart` | S | object |  | Cart: items (id, name, url, image_url, qty, price, subtotal, options), count, subtotal, total |
| `attributesGroup` | S | list |  | Attribute groups used to show chosen options |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `items_by_store` | S | list |  | Lines by store, each ordered on its own: store {id, name}, items, subtotal |
| `shop_script_url` | S | string |  | storefront.js of the base screens (Rust appendix B12a) |
| `cart_urls` | S | object |  | Cart form actions: add, update, remove, clear — POST with CSRF (Rust appendix B12a) |

### S05 — `screen/shop_checkout.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `cartItem` | S | list |  | Lines: id, sku, name, url, image_url, qty, price, subtotal, options {group, value, add_price, slug} |
| `storeCheckout` | S | object |  | Checkout session data |
| `shippingMethod` | S | list |  | Deliveries offered (shipping step): key, title, value, text, eta, selected |
| `paymentMethod` | S | list |  | Ways to pay (payment step): key, title, note (plain text), image, selected |
| `totalMethod` | S | list |  | Total modules (tax, discount...) |
| `dataTotal` | S | list |  | Figures so far: code (subtotal, tax, shipping, discount, other_fee, total), title, value, text |
| `shippingAddress` | S | object |  | Address answered so far: name, text and each column |
| `countries` | S | list |  | Countries: code, name |
| `attributesGroup` | S | list |  | Attribute groups used to show chosen options |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `addressList` | D | list | logged_in | Saved addresses (address step): id, name, text, is_default, selected, use_url |
| `captcha_html` | D | html | captcha | Captcha markup (sanitized) |
| `step` | S | string |  | Open step: address, shipping, payment, confirm |
| `steps` | S | list |  | Steps of this order: code, title, url, done, current |
| `comment` | S | string |  | Comment of the shopper |
| `checkout_urls` | S | object |  | Form targets and links: process, place, cart |
| `fields` | S | list |  | Fields about the person (address step): name, label, type, required, value, options |
| `address_block` | S | object |  | Address block (address step), printed by common/shop_address_fields.html |
| `address_from` | S | string|null |  | Saved address the form was filled from |
| `can_save_address` | S | boolean |  | Whether the address can be saved in the address book |

### S06 — `screen/shop_checkout_confirm.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `cartItem` | S | list |  | Lines: id, sku, name, url, image_url, qty, price, subtotal, options {group, value, add_price, slug} |
| `dataTotal` | S | list |  | Figures: code (subtotal, tax, shipping, discount, other_fee, total), title, value, text |
| `paymentMethodData` | S | object|null |  | Chosen way to pay: key, title, note, image |
| `shippingMethodData` | S | object|null |  | Chosen delivery: key, title, value, text, eta |
| `shippingAddress` | S | object |  | Address of the order: name, text and each column |
| `attributesGroup` | S | list |  | Attribute groups used to show chosen options |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `step` | S | string |  | Open step: address, shipping, payment, confirm |
| `steps` | S | list |  | Steps of this order: code, title, url, done, current |
| `comment` | S | string |  | Comment of the shopper |
| `checkout_urls` | S | object |  | Form targets and links: process, place, cart |
| `checkout_token` | S | string |  | Send back with the order form as `checkout_token` |
| `quote_mark` | S | string |  | Send back with the order form as `quote_mark` |
| `captcha_html` | S | html|null |  | Captcha markup when the store guards this form |

### S07 — `screen/shop_order_success.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `orderInfo` | S | object |  | Order: id, created_at, status {id, name}, payment_status {id, name}, shipping_status {id, name}, currency, items, totals, total, received, balance, address {name, phone, email, company, text}, payment_method, shipping_method, comment, tracking [{code, url}], can_pay, awaiting, pay_url. Amounts are printed in the currency of the order |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |

### S08 — `screen/shop_wishlist.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `wishlist` | S | object |  | Wish list: items (product cards, in the order added), count |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `shop_script_url` | S | string |  | storefront.js of the base screens |

### S09 — `screen/shop_compare.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `compare` | S | object |  | Comparison list: items (product cards, in the order added), count, max |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `shop_script_url` | S | string |  | storefront.js of the base screens |

Product cards of every screen carry `in_wishlist` and `in_compare`. The base partial `components/shop_product_lists.html`
prints the "add" and "remove" forms of both lists (`route('cart.wishlist_add')`, `cart.wishlist_remove`, `cart.compare_add`, …);
all changes are POST forms with `csrf_field()`, and a list page passes `region` so a script gets the page back.

### S10 — `screen/shop_item_list.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `itemsList` | S | list |  | Categories or brands: name, url, image_url |
| `keyword` | S | string|null |  | Meta keywords |
| `description` | S | string|null |  | Meta description |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |

### S11 — `screen/shop_payment_request.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `payee` | S | string |  | Store that is paid |
| `request` | S | object |  | What is paid: description, party_name, amount (still owed), currency, expires_at |
| `state` | S | string |  | payable, awaiting, settled, cancelled, expired, closed |
| `state_text` | S | string |  | The state in words |
| `gateways` | S | list |  | Gateways the payer can choose while payable: key, title |
| `error` | S | string|null |  | Why the last attempt failed |
| `pay_url` | S | string |  | Form target; send `gateway` |
| `order_url` | S | string|null |  | Page of the order, when this visitor may open it |

### A01 — `account/index.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `customer` | S | object |  | Signed-in customer: id, name, first_name, last_name, email, phone, company |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |

### A02 — `account/order_list.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `orders` | S | paginator |  | Orders of the customer, newest first: id, created_at, total, status {id, name}, payment_status {id, name}, url |
| `statusOrder` | S | list |  | Order statuses |
| `customer` | S | object |  | Signed-in customer |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |
| `pagination` | S | object |  | Pages of the list, for common/pagination.html: current, last, pages, previous_url, next_url |

### A03 — `account/order_detail.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `order` | S | object |  | Order: id, created_at, status {id, name}, payment_status {id, name}, shipping_status {id, name}, currency, items, totals, total, received, balance, address {name, phone, email, company, text}, payment_method, shipping_method, comment, tracking [{code, url}], can_pay, awaiting, pay_url. Amounts are printed in the currency of the order |
| `statusOrder` | S | list |  | Order statuses |
| `statusShipping` | S | list |  | Shipping statuses |
| `countries` | S | list |  | Countries |
| `attributesGroup` | S | list |  | Attribute groups used to show chosen options |
| `customer` | S | object |  | Signed-in customer |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |

### A04 — `account/address_list.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `addresses` | S | list |  | Saved addresses: id, name, phone, text, is_default, edit_url |
| `countries` | S | list |  | Countries |
| `customer` | S | object |  | Signed-in customer |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |
| `address_form` | S | object|null |  | Set on the pages adding or changing an address: action, is_default, is_new |
| `fields` | D | list | address_form | Fields the shop's settings show: name, label, type, required, value, options |
| `address_block` | D | object | address_form | Address block, printed by common/shop_address_fields.html |

### A05 — `account/change_infomation.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `customer` | S | object |  | Signed-in customer |
| `countries` | S | list |  | Countries |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `customFields` | D | list|null | custom_fields | Custom fields configured for customers |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |
| `fields` | S | list |  | Fields the shop's settings show: name, label, type, required, value, options |
| `address_block` | S | object |  | Address block, printed by common/shop_address_fields.html |

### A06 — `account/change_password.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `customer` | S | object |  | Signed-in customer |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |
| `account_urls` | S | object |  | Links and form targets: index, profile, profile_post, password, password_post, orders, addresses, address_add, address_delete, logout |

### A07 — `account/verify.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `customer` | S | object |  | Customer to verify |
| `auth_urls` | S | object |  | Links and form targets: login, login_post, register, register_post, forgot, forgot_post, reset_post, verify_post, logout |

### U01 — `auth/login.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `layout_page` | S | string |  | Layout key |
| `auth_urls` | S | object |  | Links and form targets: login, login_post, register, register_post, forgot, forgot_post, reset_post, verify_post, logout |

### U02 — `auth/register.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `layout_page` | S | string |  | Layout key |
| `captcha_html` | D | html | captcha | Captcha markup (sanitized) |
| `auth_urls` | S | object |  | Links and form targets: login, login_post, register, register_post, forgot, forgot_post, reset_post, verify_post, logout |
| `fields` | S | list |  | Fields the shop's settings show: name, label, type, required, value, options |
| `address_block` | S | object |  | Address block, printed by common/shop_address_fields.html |
| `customFields` | S | list |  | Custom fields configured for customers: code, name, label, option, required, value, choices, errors |

### U03 — `auth/forgot.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `layout_page` | S | string |  | Layout key |
| `auth_urls` | S | object |  | Links and form targets: login, login_post, register, register_post, forgot, forgot_post, reset_post, verify_post, logout |
| `mail_is_on` | S | boolean |  | Whether the store sends messages |
| `captcha_html` | D | html | captcha | Captcha markup (sanitized) |

### U04 — `auth/shop_reset.html`

| Variable | Tag | Type | Condition | Description |
|---|---|---|---|---|
| `title` | S | string |  | Page title |
| `token` | S | string|null |  | Reset token from the URL (hidden field `token`) |
| `layout_page` | S | string |  | Layout key |
| `breadcrumbs` | S | list |  | Navigation trail: title, url (last item has an empty url) |

## Coming from Blade

| Blade | In a Jinja template | Note |
|---|---|---|
| `GP247TemplatePath` | — | Views resolve through the active package, then the platform base screens; include by name (`common/breadcrumb.html`). |
| `GP247TemplateFile` | — | `asset(path)` finds files of the active package. |
| `modelBanner` | `banners` | Prepared list instead of a model instance. |
| `modelPage` | `pages` | Prepared list instead of a model instance. |
| `modelLink` | `links` | Prepared list instead of a model instance. |
| `modelProduct` | `screen fields, block_data.<block>` | Product data is prepared per screen and per block. |
| `modelCategory` | `categories_tree` | Prepared tree, present when the shop is installed. |
| `modelBrand` | `brands` | Prepared list, present when the shop is installed. |
| `modelOrder` | — | No storefront view uses it. |
| `gp247_languages` | `languages` | Same data, shorter name, with switch URLs. |
| `gp247_store_info()` | `store` | Prepared store fields. |
| `gp247_get_config()` | `config` | Only public keys are passed. |
| `gp247_language_render()` | `t(key, **params)` | Translation function of the sandbox. |
| `gp247_clean()` | `*_html fields` | Handlers sanitize HTML; templates print `*_html` fields as they are. |
| `gp247_get_image()` | `image_url, thumb_url` | Prepared absolute URLs with defaults. |
| `gp247_currency_format()` | `\|money` | Filter on amounts already converted to the display currency. |
| `Auth::guard('shop')` | `is_logged_in, customer` | Prepared sign-in state. |
| `session flash` | `flash_messages` | Prepared list of kind and text. |
| `viewCaptcha` | `captcha_html` | Captcha markup, sanitized. |
| `ShopProduct methods` | `allow_sale, url, image_url, thumb_url, price, price_final, price_old, percent_discount, attribute_groups` | Computed fields instead of method calls. |
| `gp247_render_block()` | `blocks.<position>` | Blocks are rendered before the screen. |
| `gp247_render_plugin_hook()` | `hooks.<name>` | Hook partials are rendered before the screen. |
| `csrf_field()` | `csrf_field()` | Same function name. |
| `auth_urls` | S | object |  | Links and form targets: login, login_post, register, register_post, forgot, forgot_post, reset_post, verify_post, logout |
