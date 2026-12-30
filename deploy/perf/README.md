# Load tests

How fast a site answers and how much it can take, on made-up data that is the same every time. Run them before a release, or before
and after a change, on a machine that does nothing else. **Never aim them at a shop in use:** they place real orders.

| File | What it does |
|---|---|
| `generate.mjs` | Writes products, customers and orders as CSV files. The same arguments give the same files |
| `load.sh` | Puts those files into the database of a test site. It refuses a site whose `SCART_INSTANCE` does not begin with `perf` |
| `limits.yaml` | Holds the whole test site, its database included, to the processors of a small server |
| `shop.js` | The visitors ([k6](https://k6.io)): pages, a complete purchase, lists of the admin area |

## Prepare a test site

1. Build the image, and copy `compose.yaml`, `Caddyfile` and `switch` from `deploy/docker`, and `limits.yaml`, to an empty folder.
   Go there and follow the [installation guide](../../docs/install/docker.en.md) from step 2, with `--url http://localhost:8091`.
   Before you install, add to `.env`:

   ```sh
   SCART_INSTANCE=perf
   SCART_NETWORK=172.30.91
   SCART_HTTP_PORT=127.0.0.1:8091
   SCART_HTTPS_PORT=127.0.0.1:8491
   SCART_UPSTREAM_PROXIES=172.30.91.0/24
   COMPOSE_FILE=compose.yaml:limits.yaml
   COMPOSE_PATH_SEPARATOR=:
   ```

   The image needs the name `s-cart:perf`. `SCART_UPSTREAM_PROXIES` lets the test say that every visitor has an address of their own,
   because a shop counts sign-ins and orders by address.

2. Write the data and load it. 10,000 products and 100,000 orders take a few seconds; `--products 100000 --lines 10` makes a large
   shop.

   ```sh
   node <source>/deploy/perf/generate.mjs --products 10000 --orders 100000 --out data
   sh <source>/deploy/perf/load.sh data
   ```

3. Switch payment and delivery off in the shop settings, so that a purchase needs no plugin. Then rebuild the product search in the
   admin area (Shop › Product search) and restart the site: `docker compose restart web redis`.

## Measure

```sh
docker run --rm -i --network perf-prod_front --cpuset-cpus 8-15 \
  -e SHOP=http://localhost:8091 -e TARGET=172.30.91.250:80 -e WHAT=category -e RATE=12 \
  grafana/k6 run -q - < deploy/perf/shop.js
```

It prints one line: requests per second, median, P95, P99 and the longest wait in milliseconds, and how many answers were wrong. A
run with `wrong` or `dropped` above 0 does not count.

| Setting | Meaning |
|---|---|
| `WHAT` | `home`, `category`, `product`, `search`, `buy`, `admin-orders`, `admin-products` |
| `RATE` | Visitors that begin every second, whether or not the site keeps up: **how long people wait** |
| `VISITORS` | Without `RATE`: this many go on without a pause: **how much the site can take** |
| `SECONDS` | Length, 60 |
| `PRODUCTS` | Number of products that were generated, 10000 |
| `ADMIN_PASSWORD` | For the lists of the admin area |

Give k6 other processors than the site has. Repeat every run three times and take the middle one; when they differ by more than a tenth,
something else was running. Numbers of two machines cannot be compared with each other.

When you are done, `docker compose down -v` **in the folder of the test site** removes it with its data.
