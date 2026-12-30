# Docker で S-Cart をインストールする

[English](docker.en.md) · [Tiếng Việt](docker.vi.md) · [Docker を使わない（systemd、英語）](systemd.en.md) · [迷ったら](../getting-started.ja.md)

1 つの Compose ファイルが、ショップに必要なものすべてを 1 台のサーバーで動かします。Web サーバー、キューワーカー、スケジューラー、PostgreSQL、Redis、
そして前に立つ Caddy です。Caddy は HTTPS 証明書を自動で取得・更新します。

## 必要なもの

- サインインできる Linux サーバー（x86-64）。[Docker Engine](https://docs.docker.com/engine/install/) 25 以降と、Compose プラグイン 2.24 以降。
  `root` か、Docker を使えるアカウントでサインインしてください（`docker ps` がエラーにならないこと）。
- メモリ 4 GB と、ディスクの空き 15 GB。これはイメージを**ビルドする**ための量です。動いているサイトはずっと少なく、待機中はメモリ約 250 MB です。
- `A` レコードがサーバーを指すドメイン名と、開いている 80 番と 443 番のポート。`AAAA`（IPv6）レコードは追加しないでください。Docker は IPv6 の訪問者の
  アドレスを隠すため、サインイン失敗の制限が全員を 1 人として数えてしまいます。
- メールを送る場合：サーバーから外の 465 番または 587 番ポートに接続できること。多くの VPS 事業者が最初は閉じています。
  [ポートの確認と開け方（英語）](../security/production.en.md#open-the-port-for-mail)をご覧ください。

## インストール

1. ソース（Compose ファイルとスクリプトを含みます）と、完成済みのイメージを取得します。

   ```sh
   git clone https://github.com/gp247-official/s-cart-rust.git s-cart
   cd s-cart
   docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1
   docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1 s-cart:local
   ```

   数字はバージョンです。最新版は[リリースページ](https://github.com/gp247-official/s-cart-rust/releases)で確認できます。

   自分でビルドする場合は、2 つの `docker` の行の代わりに次のコマンドを実行します。CPU 2 つ、メモリ 4 GB のサーバーで、約 1 時間とダウンロードの時間がかかります。

   ```sh
   docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
   ```

   `CARGO_JOBS=1` は、小さなサーバーのメモリ不足を防ぎます。約 2.8 GB の空きメモリが必要です。メモリが 8 GB 以上あれば外してください。ビルドが速くなります。
   同じサーバーで別のショップが動いている間は、手動でビルドしないでください。メモリが足りないと、システムがそのショップを停止させます。

2. 設定ファイルを作ります。まず、`shop.example.com` を**自分のドメイン**に変えて、次の行を入力します。

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   続けて、次のコマンドをそのまま実行します。新しい鍵とパスワードが自動で書き込まれ、すでにあるファイルは上書きされません。

   ```sh
   docker run --rm --user "$(id -u):$(id -g)" --env LOG_LEVEL=error --volume "$PWD/deploy/docker:/out" \
     s-cart:local gp247:env-init --url "https://$SHOP_DOMAIN" --output /out/.env
   ```

   ドメインを間違えたら、`SHOP_DOMAIN=` の行を正しく入力し直し、ファイルの中でアドレスが入っている 3 か所を直します。鍵とパスワードは変わりません。

   ```sh
   sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^SCART_SITE_ADDRESS=.*|SCART_SITE_ADDRESS=https://$SHOP_DOMAIN|" \
     -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" deploy/docker/.env
   ```

   **`deploy/docker/.env` を、サーバーの外の安全な場所にコピーしてください。** この鍵がないと、データベースに保存したパスワードやトークンを二度と読めません。

3. サーバーを確認し、インストールして起動します。メールアドレスは、パスワード再設定リンクの送り先です。

   ```sh
   cd deploy/docker
   docker compose run --rm web gp247:install --check
   docker compose run --rm web gp247:install --admin-email you@example.com
   docker compose up -d --wait
   ```

   2 番目のコマンドは確認を求めたあと、管理者のパスワードを**一度だけ**表示します。ユーザー名は `admin` です。自分でパスワードを決めるには、2 番目の代わりに次のコマンドを
   実行します。パスワードを 2 回聞かれ、入力中は画面に何も表示されません。

   ```sh
   docker compose run --rm web gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   あとでパスワードをなくしても、入れ直す必要はありません。`docker compose exec web s-cart gp247:admin-password admin` で新しいパスワードを作れます。

   新しいサイトには、見本のトップページ、「About us」ページ、メニュー、バナーが入っています。管理画面で編集してください。空の状態で始めるには
   `--no-sample-content` を付けます。

   端末がない場合（スクリプト、CI、`docker compose exec -T`、パイプでパスワードを渡すとき）は答える人がいないので、コマンドは `confirmation_required`
   で止まります。そのときは `--force` を付けてください。質問を飛ばすだけで、インストール済みのサイトを入れ直すことはありません。

4. `https://shop.example.com/gp247_admin` を開いてサインインします。おかしなところがあれば、診断コマンドを実行してください。

   ```sh
   docker compose exec web s-cart gp247:doctor
   ```

   **販売を始める前に、支払い方法を有効にしてください。** 新しいショップでは何も有効になっていないので、まだ注文できません。管理画面で**拡張機能**を開き、
   `CashPayment`（代金引換）の行の**有効にする**を押すか、次のコマンドを実行します。

   ```sh
   docker compose exec web s-cart gp247:ext-enable plugin CashPayment
   ```

   ショップを公開する前に、セキュリティハンドブックの[チェックリスト（英語）](../security/index.en.md#checklist)を確認してください。

以下のコマンドは、すべて `deploy/docker` で実行します。

### 自分のパソコンで試す

手順 2 では `SHOP_DOMAIN=` の行を飛ばし、次のコマンドに `--url http://localhost:8080` と書きます。サイトはそのアドレスで、HTTPS なしで応答します。管理画面は `http://localhost:8080/gp247_admin` です。
Windows では、コマンドを PowerShell ではなく WSL（Ubuntu など）で実行してください。サーバーと同じように、一度はビルドが必要です。443 番ポートが使用中なら、
`.env` に `SCART_HTTPS_PORT=127.0.0.1:8443` を書きます。

## 設定

`deploy/docker/.env` にあります。変えたあとは `docker compose up -d --wait` を実行します。

| 設定 | 意味 |
|---|---|
| `APP_URL` | サイトのアドレス |
| `APP_KEY`、`GP247_SECRET_KEY` | このサイトの鍵。人に渡さないでください。変えるのは理由があるときだけで、[この手順（英語）](../security/keys-and-accounts.en.md#changing-a-key)で行います |
| `SCART_SITE_ADDRESS` | Caddy が応答するアドレス。ポートは書きません。複数のドメインは、コンマと空白で区切ります。どのドメインも、`APP_URL` のものか、いずれかのストアのドメインでなければなりません。それ以外はエラー 400 になります。`www.` も同じです。ドメイン事業者の設定で、ショップのアドレスへ転送してください |
| `SCART_HTTP_PORT`、`SCART_HTTPS_PORT` | サーバーのポート。初期値は 80 と 443。`127.0.0.1:8080` と書くとサーバーの中からだけ接続できます。`127.0.0.1` がないと、ufw などのファイアウォールで閉じていてもインターネットに公開されます。Docker がファイアウォールを通らないためです |
| `SCART_DB_PASSWORD` | データベースのパスワード。データベースを最初に作るときに決まります。あとからここだけ変えると、サイトが接続できなくなります |
| `SCART_REDIS_PASSWORD` | Redis のパスワード |
| `SCART_REDIS_MEMORY` | ページ内容の写しに使うメモリ。初期値は `512mb`。いっぱいになると、使われていない古いものから消えます。Redis に入るのはこれだけなので、止まってもページが遅くなるだけで、すべて動き続けます |
| `SCART_INSTANCE`、`SCART_NETWORK` | [1 台のサーバーに複数のサイト](#1-台のサーバーに複数のサイト)をご覧ください |
| `SCART_UPSTREAM_PROXIES` | [Cloudflare などのプロキシを使う場合](#cloudflare-などのプロキシを使う場合)をご覧ください |
| `MAIL_MAILER` | `log` は何も送りません。いちばん簡単なのは SMTP です。ここは変えずに、管理画面のメールと SMTP のページ（`gp247_admin/config/email`）に入力します。[Resend](https://resend.com) で送る場合は `resend` とし、`RESEND_API_KEY` も書きます |
| `MAIL_FROM_ADDRESS`、`MAIL_FROM_NAME` | メールの差出人。管理画面で別の差出人を決めた場合はそちらが優先されます。新しいサイトでは、自分のドメインの `no-reply@` です |
| `SESSION_ENCRYPT` | 新しいサイトでは `true`。訪問者の名前、住所、カートをデータベースから読めなくします。変えると全員がサインアウトし、ゲストのカートが空になります |
| `APP_PREVIOUS_KEYS`、`GP247_SECRET_PREVIOUS_KEY` | 鍵を取り替えたときだけ使います。古い鍵を書くと、それで暗号化したものをまだ読めます。そのあと `gp247:secret-rotate --execute` を実行し（`--execute` がなければ、何をするか表示するだけです）、完了と表示されたら `GP247_SECRET_PREVIOUS_KEY` を消します |
| `GP247_LOGIN_THROTTLE`、`GP247_LOGIN_IP_THROTTLE`、`GP247_LOGIN_ACCOUNT_THROTTLE` | サインインの回数と分数。1 つのアドレスから 1 つのアカウントへ（`5,1`）、1 つのアドレスから（`20,1`）、すべての場所から 1 つのアカウントへ（`30,15`） |
| `GP247_SESSIONS_PER_MINUTE` | 1 つのアドレスから 1 分間に受け付ける新しい訪問者の数。初期値は `120`、`0` は無制限。超えてもページは開きますが、新しい訪問者のカートは保存されません。多くの訪問者が 1 つのアドレスから来る場合は増やしてください |
| `LOG_LEVEL` | サーバーログの詳しさ。新しいサイトでは `warning`。`info` や `debug` は、問題を調べる間だけ使ってください |
| `GP247_ADMIN_PREFIX` | 管理画面のパス。初期値は `gp247_admin`。変える場合は、インストールの前にこの行を足してください。スタッフの権限がこのパスで記録されるためです |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` にすると、他の店舗の管理者が、社内ネットワークのメールサーバーから送れます。初期値は無効 |
| `GP247_LIBRARY_API`、`GP247_API_LICENSE` | `GP247_LIBRARY_API=off` で拡張機能ライブラリを切ります。`GP247_API_LICENSE` は、管理画面を使わずにサイトをライブラリにつなぎます |

<!-- recheck: settings -->

ファイルに何が書かれていても、サイトは常に本番モードで、デバッグを切って動きます。`$` を含む値は、シングルクォートで囲んでください。

ログの保存期間、通知、テンプレートの動く仕組み、システム警告、商品検索などの細かい説明は、[英語版の「Settings」](docker.en.md#settings)にあります。

### アドレスの直下に置くファイル（`ads.txt`、確認用ファイル、`favicon.ico`）

ファイルをソースコードの `public` フォルダーに置き、`docker compose build` と `docker compose up -d --wait` を実行します。`public/ads.txt` のアドレスは `/ads.txt` になります。
自分で足したファイルは `git pull` をしても残ります。名前に使えるのは、英字、数字、ドット、ハイフン、下線です。サイトのすべての店舗で共通です。`robots.txt` とサイトマップはサイトが
自動で作るので、管理画面の SEO で編集してください。

## 更新

更新中もショップは開いたままです。新しいバージョンが古いバージョンの横で起動し、訪問者がそちらへ移ります。エラーページは表示されません。更新は必要なものを足すだけで、
変更した内容はすべて残ります。

```sh
git pull
docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2
docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2 s-cart:new
sh site.sh upgrade --image s-cart:new
```

2 つの `docker` の行の数字を、新しいバージョンに変えてください。このサーバーでビルドする場合は、`git pull` の後に `sh site.sh upgrade` を実行します。

あとはスクリプトが順に進めます。イメージを渡さなかった場合は新しいバージョンをビルドし、何を変えるか確認し、データベースをバックアップし、データを更新し、新しいバージョンのトップページが開くことを確かめてから、
訪問者を移します。ビルドする場合はインストールのときと同じ時間がかかり、残りは数分です。その間は 2 つ目の Web サーバーが動き、メモリを約 150 MB 多く使います。

メモリが 8 GB 未満のサーバーでビルドするときは、1 つずつ順にコンパイルします。空きメモリが足りない場合は、何もビルドせずにそのことを知らせます。その場合は別のパソコンでビルドし、
イメージを送ってください。ショップの負担も減ります。

```sh
docker save s-cart:local | gzip | ssh you@server 'gunzip | docker load && docker tag s-cart:local s-cart:new'
```

サーバーでは `sh site.sh upgrade --image s-cart:new` を実行します。

- **失敗したとき**は、スクリプトが止まり、何をすればよいか表示します。訪問者は動いていたバージョンのままです。接続が切れるなどで中断したら、同じコマンドをもう一度実行してください。
  続きから進みます。
- **バックアップ**は、テーブルが変わるときに `deploy/docker/backups` に作られます。スクリプトは消さないので、古いものは自分で消してください。入っているのはデータベースだけです。
  画像と設定は[バックアップ](#バックアップ)をご覧ください。
- **更新が古いデータの一部を消す必要があるとき**は、何も変えずに止まり、失われるものを表示します。この種の更新は、バックアップなしでは元に戻せません。受け入れる場合は
  `sh site.sh upgrade --accept-breaking` を実行します。それが失敗したら、修正版を入手してもう一度実行するか、[バックアップを復元（英語）](docker.en.md#restore-the-backup-of-an-update)してください。
- そのとき管理画面を開いていた人は、ページを一度読み込み直す必要があるかもしれません。

PostgreSQL、Redis、Caddy の設定も変わったと表示されたら、すいている時間に、表示されたコマンドを実行してください。その間、ショップは数秒止まります。

中のコマンドを直接使わず、`site.sh` を使ってください。`migrate` や `migrate:fresh` を自分で実行しないでください。バックアップを求めませんし、後者はショップ全体を消します。

### 前のバージョンに戻す

```sh
sh site.sh rollback
```

1 分以内に、エラーページなしで、訪問者が前のバージョンに戻ります。その間に入った注文を含め、データはそのままです。戻せるのは 1 つ前まで、1 回だけで、データを消した更新のあとは戻せません。
戻せるかどうかは `sh site.sh status` でわかります。

### バージョンの間のセキュリティ修正

PostgreSQL、Redis、Caddy、システムライブラリにも修正が出ます。月に 1 回と、セキュリティ修正が発表されたときに、すいている時間に実行してください。

```sh
sh site.sh upgrade
docker compose pull --ignore-buildable
docker compose up -d --wait
```

最初のコマンドは、ショップを止めずに、修正済みのシステムライブラリで S-Cart を作り直します。最後のコマンドは PostgreSQL、Redis、Caddy を再起動し、数秒かかります。
`docker compose up --build` では足りません。古い基本イメージが残るためです。使われなくなった古いイメージは `docker image prune` で消せます。

PostgreSQL はバージョン 17 のままにしてください。新しいメジャーバージョンは古いファイルを読めないので、データをダンプで移さずに `compose.yaml` を変えないでください。

## バックアップ

更新時に作られるのは、テーブルを変える前のデータベースの写しだけです。同じサーバーに置かれ、画像と設定は入りません。自分のバックアップの代わりにはならず、S-Cart が他に作るものもありません。
次のコマンドは、自分だけが読めるフォルダーにすべてをまとめます。別のマシンにコピーし、Git には入れないでください。顧客のデータとサイトの鍵が入っています。サインインの状態は含まないので、
復元後は全員がサインインし直します。

```sh
(
set -e
umask 077
dir=~/s-cart-backup/$(date +%Y-%m-%d-%H%M%S)
mkdir -p "$dir"
docker compose exec -T postgres pg_dump --username=scart --format=custom --exclude-table-data=sessions --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --create --gzip --directory /app storage public/data > "$dir/files.tar.gz"
cp .env "$dir/settings.env"
docker compose exec -T postgres pg_restore --list < "$dir/database.dump" > /dev/null && echo "Backup made: $dir"
)
```

「Backup made」の行が出なければ、そのバックアップは使えません。上のエラーを読んで、やり直してください。実行するたびに日時の名前で新しいフォルダーを作るので、古いものを上書きしません。
古くなったものは自分で消してください。

毎晩実行するには、コマンドを `~/s-cart-backup.sh` に保存し、最初の行に `cd` で自分の `deploy/docker` フォルダーに移る行を書きます。そして `crontab -e` で次の行を足します。

```text
30 2 * * * sh ~/s-cart-backup.sh
```

新しいサーバーに復元するには、**同じかより新しいバージョン**のイメージをビルドし、設定ファイルを `deploy/docker/.env` に戻してから、ほかに何も入れる前に次のコマンドを実行します。
最初の行は、選んだバックアップのフォルダーです。

```sh
dir=~/s-cart-backup/2026-12-27-023000
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore --username=scart --dbname=scart --exit-on-error < "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --extract --gzip --directory /app < "$dir/files.tar.gz"
docker compose run --rm web gp247:update
docker compose up -d --wait
```

必要になる前に、一度復元を試しておいてください。

> **危険：** `docker compose down` ではデータが残りますが、`docker compose down -v` と `docker volume prune -a` は**ショップ全体を消します**。
> バックアップ以外に元に戻す方法はありません。

データを消した更新が失敗し、`rollback` もできないときの手順は、[英語版](docker.en.md#restore-the-backup-of-an-update)をご覧ください。

## 1 台のサーバーに複数のサイト

サイトごとにリポジトリの写しと `.env` を用意し、次の設定を別の値にします。インストールの前に行ってください。あとから `SCART_INSTANCE` を変えるとサイトは空で始まり、データは古い名前のほうに残ります。

```sh
SCART_INSTANCE=second-shop
SCART_NETWORK=172.30.48
SCART_HTTP_PORT=127.0.0.1:8082
SCART_HTTPS_PORT=127.0.0.1:8445
```

次に `docker compose build` で、そのサイトのイメージを作ります。イメージはサイトごとに別なので、1 つのショップを更新しても他は変わりません。サイト 1 つにつきメモリ約 250 MB、混んでいるときはそれ以上を
見込んでください。

80 番と 443 番のポートを使えるプログラムは 1 つだけです。前に自分のプロキシを置き、次の節のようにドメインごとにサイトへ渡します。nginx の場合は[この見本](../../deploy/systemd/nginx.conf.example)
から始めてください。`upstream` の `include` の行をサイトのポート（`127.0.0.1:8082`）に変え、`/build/` のブロックを消します。

## Cloudflare などのプロキシを使う場合

Caddy は、前にあるプロキシを設定に書かない限り、訪問者が誰かという情報を信じません。書かないと全員がプロキシから来たように見え、サインインに数回失敗しただけで全員が入れなくなります。
ページのデザインが崩れてブラウザーが「mixed content」と表示するときや、リンクが `http://` で始まるときも、この設定か `X-Forwarded-Proto` が足りません。

- **Cloudflare**：`SCART_UPSTREAM_PROXIES` に [Cloudflare のアドレス](https://www.cloudflare.com/ips/)を空白区切りで書き、ダブルクォートで囲みます。暗号化モードは「Full (strict)」を選びます。
- **同じサーバーのプロキシ**：上のようにポートを `127.0.0.1` に限定し、`SCART_UPSTREAM_PROXIES` に `SCART_NETWORK` の最初のアドレス（変えていなければ `172.30.47.1`）を書きます。
  `SCART_SITE_ADDRESS` は `http://shop.example.com` とし、`APP_URL` は `https://` のままにします。プロキシは `Host` をそのまま渡し、`X-Forwarded-For` と `X-Forwarded-Proto` を自分で設定する必要があります。
- **両方（自分のプロキシの前に Cloudflare）**：すべての層を書きます。`SCART_UPSTREAM_PROXIES="172.30.47.1 173.245.48.0/20 103.21.244.0/22"` のように、Cloudflare の残りのアドレスも続けます。

自分で管理しているか、信頼できるプロキシだけを書いてください。ここに書かれた相手は、どの訪問者にもなりすませます。

## 日々のコマンド

```sh
docker compose ps                      # すべて "healthy" であること
docker compose logs --since 1h web     # ほかに worker, scheduler, proxy, postgres, redis
docker compose exec web s-cart gp247:doctor
docker compose exec web s-cart gp247:admin-password admin
docker compose stop                    # 実行中の処理を最大 4 分待ちます
docker compose up -d --wait
```

| 表示 | すること |
|---|---|
| "This site is not installed yet" | `gp247:install` を実行（手順 3）。このページは自動で消えます |
| `create the settings file with gp247:env-init first` または `.env not found` | 手順 2 を行い、コマンドを `deploy/docker` で実行 |
| ブラウザーが証明書を警告する | ドメインがまだこのサーバーを指していないか、80 番または 443 番のポートが閉じています。`docker compose logs proxy` でわかります |
| `Pool overlaps with other one on this address space` | `SCART_NETWORK` を `172.30.60` など別の値に変更 |
| `docker compose` のあとサイトが空になった | 別のフォルダーか、別の `SCART_INSTANCE` で実行した可能性があります。`deploy/compose.dev.yaml` と `compose.test.yaml` は開発者用で、別のデータベースを起動し、サイトには触れません。それらを止めて、`deploy/docker` で `docker compose up -d --wait` を実行してください |
| ワーカーまたはスケジューラーが "unhealthy" | `docker compose logs worker` を見てから `docker compose restart worker` |
| ビルドが `signal: 9, SIGKILL` で止まる | メモリ不足です。`CARGO_JOBS=1` でビルドするか、より大きなマシンを使ってください |
| ビルド中にショップが止まり、そのまま戻らない | メモリ不足のため、システムが停止させました。ビルドを止めてから `docker compose up -d --wait` を実行してください |
