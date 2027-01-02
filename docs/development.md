# For developers

[Tiếng Việt](development_vi.md) · [日本語](development_ja.md) · [Getting started](getting-started.md)

This page gets S-Cart Rust running on your computer so that you can change the code. For a real shop, see
[Getting started](getting-started.md).

## What to install first

- [Rust](https://rustup.rs). `rust-toolchain.toml` names the right version and `rustup` downloads it by itself.
- A C compiler. On Windows that is Build Tools for Visual Studio, on Linux `build-essential`.
- Node.js 22.18, 24.11, or 26 and newer.
- Docker, for PostgreSQL. A PostgreSQL of your own works too.

The `target` folder grows to many GB, and the first build takes much longer than the next ones.

## The first run

Run every command **from the root of the source code**. The program reads `.env`, `public` and `resources` and writes to `storage` in the
folder you are in; anywhere else it does not find its settings.

1. Install the frontend libraries and start the database.

   ```sh
   npm ci
   docker compose -f deploy/compose.dev.yaml up -d --wait
   ```

2. Create `.env` and the two keys.

   ```sh
   cp .env.example .env
   cargo run -- key:generate
   cargo run -- gp247:secret-key
   ```

   The second command writes `APP_KEY` itself. The third only prints a key; copy it to the line `GP247_SECRET_KEY`.

3. In `.env`, point to the database you just started. The value of the sample file does not match it.

   ```ini
   DATABASE_URL=postgres://scart_dev:scart_dev@127.0.0.1:55433/scart_dev
   ```

4. Install the first data, then start.

   ```sh
   cargo run -- gp247:install --admin-email you@example.com
   npm run dev
   ```

   The first command asks for confirmation and prints the administrator's password once.

5. Open <http://localhost:8000>; the admin area is at <http://localhost:8000/gp247_admin>.

## Where people stumble

| You see | Why, and what to do |
|---|---|
| `127.0.0.1:8000` answers with error 400 | The name in the address decides which store is shown, so it has to be the one of `APP_URL`. Open `localhost` |
| A change in `crates/` has no effect | `npm run dev` restarts by itself only when `src/`, `database/`, `Cargo.toml`, `Cargo.lock` or `.env` changes. Stop it with Ctrl+C and start it again |
| Scheduled tasks do not run, `gp247:doctor` warns about `scheduler` | `npm run dev` runs the web server, the queue and Vite, **not the scheduler**. When you need it, open another window and run `cargo run -- schedule:work` |
| On Windows, `cargo run` cannot write `s-cart.exe` | That file is running in `npm run dev`. Stop it first, or call `target/debug/s-cart.exe` directly |
| The admin area does not show without `npm run dev` | There is no built frontend yet. Run `npm run build` |
| "This site is not installed yet" | Step 4 is missing, or `DATABASE_URL` points at another database |

## Debug and release

| | Command | Program file |
|---|---|---|
| Debug: quick to build, slow to run | `cargo build` | `target/debug/s-cart` |
| Release: slow to build, quick to run | `cargo build --release` | `target/release/s-cart` |

On Windows the file ends in `.exe`. The queue of `npm run dev` builds into `target/queue`, so that the two processes do not fight over one
file. Do not measure speed with a debug build.

One file does everything: without an argument it is the web server; `queue:work`, `schedule:work` and the `gp247:` commands are arguments.
`s-cart list` shows them all.

A release build that runs on its own needs the built frontend:

```sh
npm run build
cargo build --release
```

## After pulling new code

Stop `npm run dev` first and start it again afterwards: the update makes a running queue stop, and on Windows the program file is locked.

```sh
npm ci
cargo run -- gp247:update
```

`gp247:update` runs new migrations and adds the texts, permissions and settings of the new version. You can repeat it, and it keeps what you
changed in the admin area.

## Checks before you send code

The tests use a database of their own that lives in memory. They refuse any database whose name does not start with `scart_test`.
`cargo test-all` needs [cargo-nextest](https://nexte.st).

```sh
cp .env.testing.example .env.testing
docker compose -f deploy/compose.test.yaml up -d --wait
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test-all --no-fail-fast
npm run types:check
npm run check
npm test
```

## Where the code is

| Folder | What it holds |
|---|---|
| `src/` | The application: puts the crates together |
| `crates/core` | Admin area, permissions, settings, extensions, commands |
| `crates/front` | Content, templates, SEO |
| `crates/shop` | Products, cart, orders, customers, payment, shipping |
| `crates/mcp` | The MCP server: AI agents look things up in the shop with a token of an administrator |
| `extensions/` | Bundled plugins |
| `templates/GP247Front` | Default look of the shop |
| `deploy/` | Docker, systemd, the update script |

To change an e-mail or the maintenance page without touching a crate, put a file with the same path in `resources/views/vendor/shop/` or
`resources/views/vendor/front/`. CSS and JavaScript files of these two crates go in `public/vendor/shop/` or `public/vendor/front/`. The
screens of the shop belong to the template and are not replaced this way.

S-Cart Rust is built with [Laravel for Rust](https://laravel.com/rust/docs), which answers most questions about routes, models or queues.

Comments carry marks such as `@aidlc-story US-…` or `ADR-…`. They point at the design notes the maintainers keep outside this repository;
you can read the code without them. Leave them where they are, and do not make up new ones.

## Pack a version

```sh
CARGO_JOBS=2 sh deploy/package.sh
```

This builds the image, installs it on an empty trial site, and writes the image and the archive for servers without Docker to `packages/`,
each with its `.sha256` file. It publishes nothing, and removes the trial site afterwards. To try updating and going back as well, name an
image of an earlier version that is on your computer: `sh deploy/package.sh packages s-cart:before`.

The version is in one place, `[workspace.package]` of `Cargo.toml`: `1.0.0-beta.1` for a beta, `1.0.0` for a finished version.

## Cleaning up

`docker compose -f deploy/compose.dev.yaml down` stops the database and keeps the data. With `-v` it **deletes all data** of the site on your
computer.
