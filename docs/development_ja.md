# 開発者向けガイド

[English](development.md) · [Tiếng Việt](development_vi.md) · [はじめに](getting-started_ja.md)

S-Cart Rust を自分のパソコンで動かし、コードを変えられるようにするためのページです。実際のショップを開く場合は
[はじめに](getting-started_ja.md)をご覧ください。

## 先に入れるもの

- [Rust](https://rustup.rs)。正しいバージョンは `rust-toolchain.toml` に書かれていて、`rustup` が自動でダウンロードします。
- C コンパイラー。Windows では Build Tools for Visual Studio、Linux では `build-essential` です。
- Node.js 22.18、24.11、または 26 以降。
- PostgreSQL を動かすための Docker。自分で用意した PostgreSQL でも構いません。

`target` フォルダーは何 GB にもなります。最初のビルドは、2 回目以降よりずっと長くかかります。

## 最初の準備

コマンドはすべて、**ソースコードの一番上のフォルダーで**実行してください。プログラムは、いまいるフォルダーの `.env`、`public`、`resources` を読み、`storage` に
書き込みます。ほかの場所では設定が見つかりません。

1. フロントエンドのライブラリを入れ、データベースを起動します。

   ```sh
   npm ci
   docker compose -f deploy/compose.dev.yaml up -d --wait
   ```

2. `.env` と 2 つの鍵を作ります。

   ```sh
   cp .env.example .env
   cargo run -- key:generate
   cargo run -- gp247:secret-key
   ```

   2 番目のコマンドは、`APP_KEY` を自動で書き込みます。3 番目は鍵を表示するだけなので、`GP247_SECRET_KEY` の行に自分で写してください。

3. `.env` で、いま起動したデータベースを指定します。見本のファイルの値とは違います。

   ```ini
   DATABASE_URL=postgres://scart_dev:scart_dev@127.0.0.1:55433/scart_dev
   ```

4. 最初のデータを入れてから、起動します。

   ```sh
   cargo run -- gp247:install --admin-email you@example.com
   npm run dev
   ```

   最初のコマンドは確認を求め、管理者のパスワードを一度だけ表示します。

5. <http://localhost:8000> を開きます。管理画面は <http://localhost:8000/gp247_admin> です。

## つまずきやすいところ

| 起きること | 理由と、すること |
|---|---|
| `127.0.0.1:8000` がエラー 400 になる | どのストアを表示するかはアドレスの名前で決まるので、`APP_URL` と同じ名前でなければなりません。`localhost` を開いてください |
| `crates/` の変更が反映されない | `npm run dev` が自動で再起動するのは、`src/`、`database/`、`Cargo.toml`、`Cargo.lock`、`.env` が変わったときだけです。Ctrl+C で止めて、もう一度起動してください |
| 定期的な処理が動かず、`gp247:doctor` が `scheduler` を警告する | `npm run dev` が動かすのは Web サーバー、キュー、Vite で、**スケジューラーは含みません**。必要なときは、別のウィンドウで `cargo run -- schedule:work` を実行してください |
| Windows で、`cargo run` が `s-cart.exe` に書き込めない | そのファイルを `npm run dev` が使っています。先に止めるか、`target/debug/s-cart.exe` を直接実行してください |
| `npm run dev` なしでは管理画面が表示されない | フロントエンドがまだビルドされていません。`npm run build` を実行してください |
| 「This site is not installed yet」と表示される | 手順 4 を行っていないか、`DATABASE_URL` が別のデータベースを指しています |

## デバッグビルドとリリースビルド

| | コマンド | プログラムファイル |
|---|---|---|
| デバッグ：ビルドは速く、動作は遅い | `cargo build` | `target/debug/s-cart` |
| リリース：ビルドは遅く、動作は速い | `cargo build --release` | `target/release/s-cart` |

Windows では、ファイル名の最後に `.exe` が付きます。`npm run dev` のキューは `target/queue` にビルドするので、2 つのプロセスが同じファイルを取り合うことは
ありません。速さをデバッグビルドで測らないでください。

1 つのファイルがすべてを行います。引数がなければ Web サーバーになり、`queue:work`、`schedule:work`、`gp247:` のコマンドは引数として渡します。
`s-cart list` で一覧を表示できます。

単独で動くリリースビルドには、ビルド済みのフロントエンドが必要です。

```sh
npm run build
cargo build --release
```

## 新しいコードを取り込んだあと

先に `npm run dev` を止め、終わったらもう一度起動してください。更新は動いているキューを止めますし、Windows ではプログラムファイルがロックされています。

```sh
npm ci
cargo run -- gp247:update
```

`gp247:update` は、新しいマイグレーションを実行し、新しいバージョンの文章、権限、設定を足します。何度実行しても問題なく、管理画面で変えた内容は
残ります。

## コードを送る前の確認

テストは、メモリ上に置いた専用のデータベースを使います。名前が `scart_test` で始まらないデータベースでは動きません。
`cargo test-all` には [cargo-nextest](https://nexte.st) が必要です。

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

## コードの場所

| フォルダー | 中身 |
|---|---|
| `src/` | アプリケーション。各クレートを組み合わせます |
| `crates/core` | 管理画面、権限、設定、拡張機能、コマンド |
| `crates/front` | コンテンツ、テンプレート、SEO |
| `crates/shop` | 商品、カート、注文、顧客、決済、配送 |
| `crates/mcp` | MCP サーバー。AI エージェントが、管理者のトークンを使ってショップの情報を調べます |
| `extensions/` | 付属のプラグイン |
| `templates/GP247Front` | ショップの標準デザイン |
| `deploy/` | Docker、systemd、更新スクリプト |

クレートに触れずにメールやメンテナンスページを変えるには、同じパスのファイルを `resources/views/vendor/shop/` か `resources/views/vendor/front/` に
置きます。この 2 つのクレートの CSS と JavaScript は、`public/vendor/shop/` か `public/vendor/front/` に置きます。ショップの画面は
テンプレートのもので、この方法では置き換えられません。

S-Cart Rust は [Laravel for Rust](https://laravel.com/rust/docs) で作られています。ルート、モデル、キューについての疑問の多くは、そのドキュメントで解決します。

コメントには、`@aidlc-story US-…` や `ADR-…` のような印があります。メンテナーがこのリポジトリの外に置いている設計メモを指すもので、なくてもコードは
読めます。そのまま残し、新しいものを作らないでください。

## バージョンをパッケージにする

```sh
CARGO_JOBS=2 sh deploy/package.sh
```

イメージをビルドし、空のお試しサイトにインストールし、イメージと Docker を使わないサーバー用のアーカイブを、それぞれの `.sha256` ファイルと一緒に `packages/` に
書き出します。何も公開せず、お試しサイトは最後に消します。更新と、前のバージョンに戻すことも試すには、パソコンにある以前のバージョンのイメージ名を
渡します。例：`sh deploy/package.sh packages s-cart:before`

バージョンは 1 か所、`Cargo.toml` の `[workspace.package]` にあります。ベータ版は `1.0.0-beta.1`、完成版は `1.0.0` のように書きます。

## 片付け

`docker compose -f deploy/compose.dev.yaml down` はデータベースを止め、データは残します。`-v` を付けると、パソコンにあるサイトの**データがすべて
消えます**。
