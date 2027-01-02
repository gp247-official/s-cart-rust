# Docker を使わずに S-Cart をインストールする

[English](systemd.md) · [Tiếng Việt](systemd_vi.md) · [Docker を使う](docker_ja.md) · [迷ったら](../getting-started_ja.md)

S-Cart は 1 つのプログラムです。systemd が、それを Web サーバー、キューワーカー、スケジューラーとして 3 つ動かします。データ、キュー、キャッシュ、セッションは
PostgreSQL が保存し、HTTPS は nginx が担当します。Docker より手順は多くなりますが、サーバーの資源は少なくて済みます。

## 必要なもの

- systemd と glibc 2.34 以降を備えた Linux サーバー（x86-64）。Debian 12、Ubuntu 22.04、Rocky Linux 9、またはそれ以降。
- PostgreSQL 15 以降、nginx、`ca-certificates`。Rocky Linux の場合は[下の節](#rocky-linux)をご覧ください。Debian と Ubuntu では `sudo apt install postgresql nginx ca-certificates` を実行します。
  Ubuntu 22.04 の PostgreSQL は古いので、[PostgreSQL のリポジトリ](https://www.postgresql.org/download/linux/ubuntu/)を追加してください。
- サーバーを指すドメイン名と、開いている 80 番と 443 番のポート。
- 使いたいバージョンのアーカイブ。[リリースページ](https://github.com/gp247-official/s-cart-rust/releases)からダウンロードします。

  ```sh
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.1/s-cart-1.0.0-beta.1-linux-amd64.tar.gz
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.1/s-cart-1.0.0-beta.1-linux-amd64.tar.gz.sha256
  ```

  数字はバージョンです。違うバージョンを使う場合は、以下のコマンドの数字も変えてください。アーカイブを自分で作る場合は、Docker が入った、メモリ 4 GB、ディスクの空き
  15 GB のパソコンで S-Cart のソースのフォルダーに移り、次の 2 つのコマンドを実行します。できたアーカイブを、`.sha256` ファイルと一緒にサーバーへコピーします。

  ```sh
  docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
  sh deploy/systemd/bundle.sh
  ```

- メールを送る場合：サーバーから外の 465 番または 587 番ポートに接続できること。多くの VPS 事業者が閉じています。
  [ポートの確認と開け方](../security/production_ja.md#メール用のポートを開ける)をご覧ください。

## Rocky Linux

SELinux を有効にした Rocky Linux 9 で確認しています。SELinux は有効のままにしてください。AlmaLinux と Red Hat Enterprise Linux 9 でも同じように動くはずですが、まだ試していません。
次のコマンドを、以降の手順の前に実行します。

```sh
sudo dnf module enable postgresql:16
sudo dnf install postgresql-server nginx ca-certificates
sudo postgresql-setup --initdb
sudo sed -i '0,/^host /s//host    scart           scart           127.0.0.1\/32            scram-sha-256\nhost /' /var/lib/pgsql/data/pg_hba.conf
sudo systemctl enable --now postgresql nginx
sudo setsebool -P httpd_can_network_connect on
sudo firewall-cmd --permanent --add-service=http --add-service=https
sudo firewall-cmd --reload
sudo mkdir -p /var/www/html
```

これらのコマンドは、パッケージをインストールし、S-Cart がパスワードで PostgreSQL にサインインできるようにし、nginx から S-Cart への接続を許可し（許可しないと SELinux が止め、訪問者には
「502 Bad Gateway」と表示されます）、訪問者用のポートを開け、certbot が使うフォルダーを作ります。

## インストール

1. ユーザーとフォルダーを作ります。プログラムは `/opt/s-cart`、データは `/var/lib/s-cart`、設定は `/etc/s-cart` に置きます。

   ```sh
   sudo useradd --system --user-group --home-dir /var/lib/s-cart --shell /usr/sbin/nologin s-cart
   sudo install -d /opt/s-cart/releases
   sudo install -d -o s-cart -g s-cart -m 750 /var/lib/s-cart /var/lib/s-cart/storage /var/lib/s-cart/media
   sudo install -d -g s-cart -m 750 /etc/s-cart
   ```

2. アーカイブを展開し、データと設定へのリンクを作ります。

   ```sh
   sha256sum --check s-cart-1.0.0-beta.1-linux-amd64.tar.gz.sha256
   sudo tar --extract --gzip --file s-cart-1.0.0-beta.1-linux-amd64.tar.gz --directory /opt/s-cart/releases
   cd /opt/s-cart/releases/s-cart-1.0.0-beta.1
   sudo ln -s /var/lib/s-cart/storage storage
   sudo ln -s /var/lib/s-cart/media public/data
   sudo ln -s /etc/s-cart/s-cart.env .env
   sudo ln -sfn /opt/s-cart/releases/s-cart-1.0.0-beta.1 /opt/s-cart/current
   ```

3. 新しいランダムな鍵とデータベースのパスワードが入った設定ファイルを作ります。まず、`shop.example.com` を**自分のドメイン**に変えて、次の行を入力します。

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   続けて、次のコマンドをそのまま実行します。すでにあるファイルは上書きされません。

   ```sh
   cd /opt/s-cart/current
   sudo env LOG_LEVEL=error ./s-cart gp247:env-init --target systemd --url "https://$SHOP_DOMAIN" --output /etc/s-cart/s-cart.env
   sudo chown root:s-cart /etc/s-cart/s-cart.env
   sudo chmod 640 /etc/s-cart/s-cart.env
   ```

   ドメインを間違えたら、`SHOP_DOMAIN=` の行を正しく入力し直し、ファイルの中でアドレスが入っている 2 か所を直します。鍵とパスワードは変わりません。

   ```sh
   sudo sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" /etc/s-cart/s-cart.env
   ```

   **このファイルを、サーバーの外の安全な場所にコピーしてください。** この鍵がないと、データベースに保存したパスワードやトークンを二度と
   読めません。

4. そのファイルにあるパスワードで、データベースを作ります。

   ```sh
   sudo sed -n "s|^DATABASE_URL=postgres://scart:\(.*\)@.*|CREATE ROLE scart LOGIN PASSWORD '\1';|p" /etc/s-cart/s-cart.env \
     | sudo -u postgres psql
   sudo -u postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
   ```

5. サーバーを確認してから、インストールします。メールアドレスは、パスワード再設定リンクの送り先です。

   ```sh
   sudo -u s-cart ./s-cart gp247:install --check
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com
   ```

   2 番目のコマンドは確認を求めたあと、管理者のパスワードを**一度だけ**表示します。ユーザー名は `admin` です。自分でパスワードを決めるには、2 番目の代わりに次のコマンドを
   実行します。パスワードを 2 回聞かれ、入力中は画面に何も表示されません。

   ```sh
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   あとでパスワードをなくしても、入れ直す必要はありません。`sudo -u s-cart ./s-cart gp247:admin-password admin` で新しいパスワードを作れます。

   新しいサイトには、見本のトップページ、「About us」ページ、メニュー、バナーが入っています。管理画面で編集してください。空の状態で始めるには
   `--no-sample-content` を付けます。

   端末がない場合（スクリプト、CI、パイプで `--admin-password-stdin` にパスワードを渡すとき）は答える人がいないので、コマンドは `confirmation_required`
   で止まります。そのときは `--force` を付けてください。質問を飛ばすだけで、インストール済みのサイトを入れ直すことはありません。

6. サイトを起動します。サーバーの起動時にも自動で始まるようになります。

   ```sh
   sudo cp deploy/*.service deploy/*.target /etc/systemd/system/
   sudo systemctl daemon-reload
   sudo systemctl enable --now s-cart.target
   ```

7. S-Cart の手前に nginx を置きます。まず証明書を取得します。次の方法は Debian と Ubuntu 用です。ほかのシステムでは [certbot](https://certbot.eff.org/) のサイトをご覧ください。
   certbot は、メールアドレスと、Let's Encrypt の利用規約に同意するかどうかを聞きます。証明書は自動で更新されます。

   ```sh
   sudo apt install certbot
   sudo certbot certonly --webroot --webroot-path /var/www/html --domain shop.example.com --deploy-hook "systemctl reload nginx"
   ```

   次に、見本のファイルのドメインを自分のものに変えます。証明書のパスの中も忘れずに変えてください。

   ```sh
   echo 'server 127.0.0.1:8000 max_fails=0; server 127.0.0.1:8001 max_fails=0 backup;' | sudo tee /etc/nginx/s-cart-upstream
   sudo cp deploy/nginx.conf.example /etc/nginx/conf.d/s-cart.conf
   sudo nano /etc/nginx/conf.d/s-cart.conf
   sudo nginx -t && sudo systemctl reload nginx
   ```

   自分の設定を使う場合は、`proxy_set_header X-Forwarded-Host $host;` の行を残してください。どのストアを表示するかはホスト名で決まります。この行がないと、
   訪問者が自由に選べてしまいます。

8. `https://shop.example.com/gp247_admin` を開いてサインインします。おかしなところがあれば、診断コマンドを実行してください。ワーカーとスケジューラーが最初に
   報告するまで、1 分ほどかかります。

   ```sh
   sudo -u s-cart ./s-cart gp247:doctor
   ```

   **販売を始める前に、支払い方法を有効にしてください。** 新しいショップでは何も有効になっていないので、まだ注文できません。管理画面で**拡張機能**を開き、
   `CashPayment`（代金引換）の行の**有効にする**を押すか、次のコマンドを実行します。

   ```sh
   sudo -u s-cart ./s-cart gp247:ext-enable plugin CashPayment
   ```

   ショップを公開する前に、セキュリティハンドブックの[チェックリスト](../security/index_ja.md#チェックリスト)を確認してください。

`gp247:` のコマンドは、すべて `s-cart` ユーザーで、`/opt/s-cart/current` で実行してください。そうしないと設定が見つかりません。

## 設定

`/etc/s-cart/s-cart.env` にあります。変えたあとは `sudo systemctl restart s-cart.target` を実行します。

| 設定 | 意味 |
|---|---|
| `APP_ENV`、`APP_DEBUG` | `production` と `false` のままにします。デバッグを有効にすると、秘密の値が訪問者に見えます |
| `APP_URL` | サイトのアドレス。サイトは、この名前とストアのドメインにだけ応答します。`www.` を含め、それ以外はエラー 400 になります。`www.` は、ドメイン事業者の設定でショップのアドレスへ転送してください |
| `APP_KEY`、`GP247_SECRET_KEY` | このサイトの鍵。人に渡さないでください。変えるのは理由があるときだけで、[この手順](../security/keys-and-accounts_ja.md#鍵を変える)で行います |
| `DATABASE_URL` | PostgreSQL の接続先。データベースが別のマシンにある場合は `?sslmode=verify-full` を付けます |
| `CACHE_STORE`、`SESSION_DRIVER` | `database` のままにします。`memory` や `file` は使わないでください。3 つのプロセスで共有する必要があるためです |
| `GP247_CONTENT_CACHE` | 空、または `redis`。`redis` にするとページ内容の写しを Redis に置きます。その場合は `REDIS_URL=redis://:password@127.0.0.1:6379` も書きます。Redis が止まるとページは遅くなりますが、すべて動き続けます |
| `GP247_SESSIONS_PER_MINUTE` | 1 つのアドレスから 1 分間に受け付ける新しい訪問者の数。初期値は `120`、`0` は無制限。超えてもページは開きますが、新しい訪問者のカートは保存されません。多くの訪問者が 1 つのアドレスから来る場合は増やしてください |
| `SERVER_HOST`、`SERVER_PORT` | Web サーバーが待ち受ける場所。`127.0.0.1` のままにします。接続できるのは nginx だけにしてください |
| `GP247_TRUSTED_PROXIES` | 訪問者がだれかを伝えてよいプロキシ。コンマで区切ります。初期値は、このサーバーの nginx だけです |
| `MAIL_MAILER` | `log` は何も送りません。いちばん簡単なのは SMTP です。ここは変えずに、管理画面の「メール & SMTP」のページ（`gp247_admin/config/email`）に入力します。[Resend](https://resend.com) で送る場合は `resend` とし、`RESEND_API_KEY` も書きます |
| `MAIL_FROM_ADDRESS`、`MAIL_FROM_NAME` | メールの差出人。管理画面で別の差出人を決めた場合はそちらが優先されます。新しいサイトでは、自分のドメインの `no-reply@` です |
| `SESSION_ENCRYPT` | 新しいサイトでは `true`。訪問者の名前、住所、カートをデータベースから読めなくします。変えると全員がサインアウトし、ゲストのカートが空になります |
| `APP_PREVIOUS_KEYS`、`GP247_SECRET_PREVIOUS_KEY` | 鍵を取り替えたときだけ使います。古い鍵を書くと、それで暗号化したものをまだ読めます。そのあと `gp247:secret-rotate --execute` を実行し（`--execute` がなければ、何をするか表示するだけです）、完了と表示されたら `GP247_SECRET_PREVIOUS_KEY` を消します |
| `GP247_LOGIN_THROTTLE`、`GP247_LOGIN_IP_THROTTLE`、`GP247_LOGIN_ACCOUNT_THROTTLE` | サインインの回数と分数。1 つのアドレスから 1 つのアカウントへ（`5,1`）、1 つのアドレスから（`20,1`）、すべての場所から 1 つのアカウントへ（`30,15`） |
| `LOG_LEVEL` | サーバーログの詳しさ。新しいサイトでは `warning`。`info` や `debug` は、問題を調べる間だけ使ってください |
| `GP247_ADMIN_PREFIX` | 管理画面のパス。初期値は `gp247_admin`。変える場合は、インストールの前にこの行を足してください。スタッフの権限がこのパスで記録されるためです |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` にすると、他のストアの管理者が、社内ネットワークのメールサーバーから送れます。初期値は無効 |
| `GP247_LIBRARY_API`、`GP247_API_LICENSE` | `GP247_LIBRARY_API=off` で拡張機能ライブラリを切ります。`GP247_API_LICENSE` は、管理画面を使わずにサイトをライブラリにつなぎます |

<!-- recheck: settings -->

`$` を含む値は、シングルクォートで囲んでください。Cloudflare の後ろにある場合は、nginx の `real_ip` モジュールで、訪問者がだれかを nginx にも伝えてください。

セキュリティヘッダー（クリックジャッキングの防止、HTTPS だけの接続など）は、管理画面の システム設定 › セキュリティヘッダー で選びます。緊急時は `GP247_SECURITY_HEADERS=0` ですべて止められます。[セキュリティヘッダー](../security/headers_ja.md)をご覧ください。

操作ログ（システム設定 › アクセスログ）は、管理画面でだれが何を変え、何が拒否されたかを 365 日間保存します。サインインの失敗（システム設定 › ログイン失敗）は 30 日間です。スケジューラーが、それより古いものを毎日**完全に**消します。もっと長く残したい場合は、先にデータベースをバックアップしてください。期間は `GP247_ADMIN_LOG_KEEP_DAYS`（90 以上）と `GP247_LOGIN_FAILURE_KEEP_DAYS` で変えられ、`GP247_ADMIN_LOG=0` で操作ログを止められます。管理者が入力した顧客の情報（名前、住所、メールアドレス）はログに入ります。パスワードと鍵は決して入りません。`GP247_ADMIN_LOG_EXCEPT=field1,field2` で、伏せる項目を増やせます。

通知（管理画面のベル）も自動で消えます。読んでから 90 日後、遅くとも 365 日後です。`GP247_NOTICE_READ_KEEP_DAYS` と `GP247_NOTICE_KEEP_DAYS` で変えられます（7 以上）。

インストールしたテンプレートと宣言型プラグインは、サイトとは別のプロセスで動きます。問題のあるものがあっても、影響はそのページだけで、ショップは止まりません。プロセスはページが必要としたときに始まり、プロセッサー 1 つにつき最大 1 つ（`GP247_THEME_WORKERS`）、5 分間仕事がなければ終わります。1 つあたりのメモリは約 30 MB で、上限は `GP247_THEME_MEMORY_MB` です（128。入れ子の深いページではさらに最大 64 MB）。起動できるかどうかは、`gp247:doctor` の `template_sandbox` でわかります。

ベルは、ページが開いたままにしている接続（`<admin>/notice/stream`、Server-Sent Events）を通じて、新しい注文を 2 秒以内に知らせます。このガイドどおりに設定した Caddy と nginx は、そのまま通します。自分のプロキシや CDN を使う場合は、`text/event-stream` の応答をためないこと、15 秒間静かな接続を切らないことが必要です。そうでない場合、ベルは 1 分に 1 回の確認に切り替わります。`SESSION_LIFETIME` の半分（最長 1 時間）の間ページに触れる人がいなければ、ベルは休みます。開いたままのページのせいで、管理者がサインインし続けることはありません。

**システムアラート**（システム設定 › システムアラート、管理者のみ）には、サイト自身の確認で見つかったものが表示されます。HTTPS がない、設定に書いていないプロキシがある、パスワードを試されている様子がある、ワーカーが止まった、秘密の値を読めない、などです。スケジューラーが 5 分ごとに確認し、`gp247:doctor` はコマンドラインで同じ確認をします。サイトのキャッシュは システム設定 › パフォーマンスとキャッシュ で更新できます。そこでの操作でサインアウトされる人はいません。

**商品検索**は、自動で商品の変更に追いつきます。保存したものはワーカーが索引に入れ、失敗したものはスケジューラーが 1 時間ごとにやり直します。`sudo -u s-cart ./s-cart gp247:shop-search-index --status` で、待っている商品の数がわかります。`--status` を付けないと索引を作り直します。その間も、訪問者は古い索引で検索できます。

### アドレスの直下に置くファイル（`ads.txt`、確認用ファイル、`favicon.ico`）

ファイルを `/opt/s-cart/current/public` にコピーします。再起動は要りません。`ads.txt` を置くと、アドレスは `/ads.txt` になります。`public` フォルダーはリリースごとに別なので、更新したら
自分のファイルを新しいほうへコピーしてください。名前に使えるのは、アクセント記号のない英字、数字、ドット、ハイフン、下線です。サイトのすべてのストアで共通です。
`robots.txt` とサイトマップはサイトが自動で作ります。管理画面の SEO › Meta & JSON-LD と SEO › Sitemap.xml で編集してください。

## 更新

更新中もショップは開いたままです。新しいバージョンが古いバージョンの横で 8001 番ポートを使って起動し、訪問者がそちらへ移ります。エラーページは
表示されません。更新は必要なものを足すだけで、変更した内容はすべて残ります。

新しいアーカイブと `.sha256` ファイルをサーバーにコピーし、アーカイブからスクリプトを取り出して実行します。

```sh
sha256sum --check s-cart-1.0.0-beta.2-linux-amd64.tar.gz.sha256
tar --extract --gzip --file s-cart-1.0.0-beta.2-linux-amd64.tar.gz s-cart-1.0.0-beta.2/deploy
sudo sh s-cart-1.0.0-beta.2/deploy/site.sh upgrade s-cart-1.0.0-beta.2-linux-amd64.tar.gz
```

あとはスクリプトが順に進めます。アーカイブを確認して展開し、新しいバージョンが何を変えるかを確認し、データベースをバックアップし、データを更新し、新しいバージョンのトップページが
開くことを確かめてから、訪問者を移します。数分かかり、その間はメモリを約 150 MB 多く使います。

- **失敗したとき**は、スクリプトが止まり、何をすればよいか表示します。訪問者は動いていたバージョンのままです。接続が切れるなどで中断したら、
  同じコマンドをもう一度実行してください。続きから進みます。
- **バックアップ**は、テーブルが変わるときに `/var/backups/s-cart` に作られます。スクリプトは、バックアップも `/opt/s-cart/releases` の古いバージョンも
  消さないので、古いものは自分で消してください。入っているのはデータベースだけです。画像と設定は
  [バックアップ](#バックアップ)をご覧ください。
- **更新が古いデータの一部を消す必要があるとき**は、何も変えずに止まり、失われるものを表示します。この種の更新は、バックアップなしでは元に
  戻せません。受け入れる場合は `--accept-breaking` を付けます。それが失敗したら、修正版を入手してもう一度実行するか、
  [バックアップを復元](#更新のバックアップを復元する)してください。
- **データベースが別のマシンにあるとき**は、そちらでバックアップを取り、`--backup-confirmed` を付けます。スクリプトは、確認済みであることを記録します。
- 自分で `public` に足したファイル（`ads.txt` など）は、新しいバージョンへコピーする必要があります。古いフォルダーの場所は、スクリプトが最後に表示します。
- そのとき管理画面を開いていた人は、ページを一度読み込み直す必要があるかもしれません。

`migrate` や `migrate:fresh` を自分で実行しないでください。バックアップを求めませんし、後者はショップ全体を消します。

ページは、別のドメインのフレームの中には表示されません。ショップをほかの場所に埋め込む必要がある場合は、[オフにする場合](../security/headers_ja.md#オフにする場合)をご覧ください。

### 前のバージョンに戻す

```sh
sudo sh /opt/s-cart/current/deploy/site.sh rollback
```

1 分以内に、エラーページなしで、訪問者が前のバージョンに戻ります。その間に入った注文を含め、データはそのままで、前のバージョンでも使えます。戻せるのは 1 つ前まで、
1 回だけで、データを消した更新のあとは戻せません。`rollback` の代わりに `status` と書くと、戻せるかどうかがわかります。

### サーバーのセキュリティ更新

サーバーそのもののセキュリティ更新は、いつもどおりに行います（`apt upgrade`、Rocky Linux では `dnf upgrade`）。PostgreSQL と nginx も含みます。

## バックアップ

更新時に作られるのは、テーブルを変える前のデータベースの写しだけです。同じサーバーに置かれ、画像と設定は入りません。自分のバックアップの代わりにはならず、
S-Cart が他に作るものもありません。次のコマンドは、自分だけが読めるフォルダーにすべてをまとめます。別のマシンにコピーしてください。
顧客のデータとサイトの鍵が入っています。サインインの状態は含まないので、復元後は全員がサインインし直します。

```sh
(
set -e
umask 077
dir=~/s-cart-backup/$(date +%Y-%m-%d-%H%M%S)
mkdir -p "$dir"
sudo -u postgres pg_dump --format=custom --exclude-table-data=sessions --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$dir/database.dump"
sudo tar --create --gzip --directory /var/lib/s-cart storage media > "$dir/files.tar.gz"
sudo cat /etc/s-cart/s-cart.env > "$dir/settings.env"
sudo -u postgres pg_restore --list < "$dir/database.dump" > /dev/null && echo "Backup made: $dir"
)
```

「Backup made」の行が出なければ、そのバックアップは使えません。上のエラーを読んで、やり直してください。実行するたびに日時の名前で新しいフォルダーを作るので、
古いものを上書きしません。古くなったものは自分で消してください。

毎晩実行するには、コマンドを `/root/s-cart-backup.sh` に保存し（`sudo nano /root/s-cart-backup.sh`）、`sudo crontab -e` で次の行を足します。

```text
30 2 * * * sh /root/s-cart-backup.sh
```

このバックアップは root が作るので、自分のフォルダーではなく `/root/s-cart-backup` に置かれます。翌朝、できているか確かめてください：
`sudo ls /root/s-cart-backup`

新しいサーバーに復元するには、**同じかより新しいバージョン**のアーカイブを使います。まず手順 1 と 2 を行います。次に、古い設定ファイルを `/etc/s-cart/s-cart.env` に
コピーし、手順 3 の `chown` と `chmod` の 2 つのコマンドを実行します。手順 4 を行い、手順 5 の代わりに次のコマンドを実行します。最初の行は、選んだバックアップの
フォルダーです。`/root` の中にある場合は root しか読めないので、先に `sudo -i` と `cd /` を実行します。

```sh
dir=~/s-cart-backup/2026-12-27-023000
sudo -u postgres pg_restore --dbname=scart --exit-on-error < "$dir/database.dump"
sudo tar --extract --gzip --directory /var/lib/s-cart < "$dir/files.tar.gz"
cd /opt/s-cart/current
sudo -u s-cart ./s-cart gp247:update
```

続きは手順 6 からです。必要になる前に、一度復元を試しておいてください。

### 更新のバックアップを復元する

データを消した更新が失敗し、`rollback` もできないときだけ使います。**更新のあとにショップで起きたことは、注文、顧客、変更を含めてすべて
失われます。** 修正版を入手できる場合は、そちらを選んでください。コマンドを実行している間、ショップは
閉じます。

バックアップと、それに対応するバージョンは、`/opt/s-cart/.upgrade` に記録されています。まず、ショップが開いているうちに、バックアップを読めることを
確かめます。次のコマンドで「The backup can be read.」と表示されなければ、ここで止めてください。

```sh
sudo cat "$(sudo cat /opt/s-cart/.upgrade/backup)" | sudo -u postgres pg_restore --list > /dev/null && echo "The backup can be read."
```

次に、以下を実行します。

```sh
sudo systemctl stop s-cart-web s-cart-web-next s-cart-worker s-cart-scheduler
sudo -u postgres psql --command='ALTER DATABASE scart RENAME TO scart_before_restore'
sudo -u postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
sudo cat "$(sudo cat /opt/s-cart/.upgrade/backup)" | sudo -u postgres pg_restore --dbname=scart --exit-on-error
sudo ln -sfn "$(sudo cat /opt/s-cart/.upgrade/backup_of)" /opt/s-cart/current
sudo cp /opt/s-cart/current/deploy/*.service /opt/s-cart/current/deploy/*.target /etc/systemd/system/
sudo systemctl daemon-reload
sudo rm -r /opt/s-cart/.upgrade
echo 'server 127.0.0.1:8000 max_fails=0; server 127.0.0.1:8001 max_fails=0 backup;' | sudo tee /etc/nginx/s-cart-upstream
sudo systemctl reload nginx
sudo systemctl start s-cart-web s-cart-worker s-cart-scheduler
```

1 つずつ実行し、エラーが出たらそこで止めてください。

`--backup-confirmed` を付けて更新した場合、スクリプトが持っているのは確認の記録だけで、バックアップのファイルはありません。最初のコマンド（`systemctl stop`）のあと、
続く 3 つのコマンドの代わりに、データベースのサーバーで自分のバックアップを復元し、`ln -sfn` から
続けてください。

復元そのものがエラーになった場合、まだ何も失われていません。次のコマンドで、ショップを元の状態に戻して再開できます。

```sh
sudo -u postgres psql --command='ALTER DATABASE scart RENAME TO scart_failed_restore'
sudo -u postgres psql --command='ALTER DATABASE scart_before_restore RENAME TO scart'
sudo systemctl start s-cart-web s-cart-worker s-cart-scheduler
```

復元前のデータベースは、`scart_before_restore` という名前でサーバーに残ります。更新してから復元するまでに入った注文はそこで確かめ、不要になったら自分で消して
ください。

設定の `SERVER_PORT` を 8000 以外にしている場合は、8000 の代わりにその値を使います。止める前に `s-cart-web-next` が動いていた場合（`status` が更新の中断を
示します）は、元の状態に戻すときに、それも起動してください。

## 日々のコマンド

```sh
systemctl status 's-cart-*'
sudo journalctl --unit s-cart-web --since "1 hour ago"
sudo systemctl restart s-cart.target      # 実行中の処理を最大 4 分待ちます
sudo -u s-cart ./s-cart gp247:doctor
sudo -u s-cart ./s-cart gp247:admin-password admin
```

| 表示 | すること |
|---|---|
| "This site is not installed yet" | `gp247:install` を実行（手順 5）。このページは自動で消えます |
| `couldn't connect to database postgres` | コマンドを `/opt/s-cart/current` で実行しなかったため、設定が見つかっていません |
| nginx が "502 Bad Gateway" を返す | Web サーバーが動いていません。`sudo journalctl --unit s-cart-web` を見てください。Rocky Linux で動いているのに出る場合は `sudo setsebool -P httpd_can_network_connect on` を実行します |
| `gp247:install --check` がデータベースを `unreachable` と表示する | Rocky Linux の PostgreSQL は、`scart` の行を足すまでパスワードを受け付けません。[Rocky Linux](#rocky-linux) をご覧ください |
| ``version `GLIBC_2.34' not found`` | サーバーがこのアーカイブには古すぎます。Docker か、より新しいシステムを使ってください |
