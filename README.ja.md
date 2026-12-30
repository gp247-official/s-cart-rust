<p align="center"><img src="public/s-cart/logo.png" alt="S-Cart" width="240"></p>

# S-Cart Rust

[English](README.md) · [Tiếng Việt](README.vi.md)

S-Cart Rust は、GP247 と Laravel for Rust で構築された無料のオープンソース EC ソフトウェアです。オンラインショップと管理画面のすべてが
1 つのプログラムにまとまっており、自分のサーバーで動かせます。

> **これはベータ版です。** お試し用、または技術に詳しい人が身近にいて毎日バックアップを取れる、新しく小さなショップでお使いください。
> バージョン 1.0 は、Laravel for Rust が 1.0 になった時点で公開します。まだない機能は
> [リリースノート](docs/releases/beta.ja.md)をご覧ください。

## できること

| 分野 | 機能 |
|---|---|
| ショップ | オプション付き商品、カテゴリ、ブランド、検索、カート、購入手続き、会員アカウント、お気に入り、比較 |
| 販売 | 在庫と履歴を含む注文管理、売上レポート、支払い依頼、代金引換、定額配送、税 |
| 国際化 | 複数の言語と通貨。画面は英語、ベトナム語、日本語に対応 |
| コンテンツと SEO | ページ、バナー、メニュー、レイアウトブロック、サイトマップ、リダイレクト、構造化データ |
| 管理画面 | ロールと権限、操作ログ、システム警告、メディアライブラリ |
| 拡張機能 | テンプレートとプラグインを管理画面からインストール。信頼できる署名があるものだけを受け付けます |
| 運用 | ショップを閉じずに更新、コマンド 1 つで前のバージョンに戻す、サイトの自己診断 |

S-Cart Rust は、VPS または自分のサーバーに新しく作るサイト向けです。共有サーバーでは動きません。S-Cart PHP のサイトを移行するツールもありません。

## インストール

Docker が入った Linux サーバー（x86-64）とドメイン名が必要です。おおまかな流れは次のとおりです。

1. [リリースページ](https://github.com/gp247-official/s-cart-rust/releases)から、ソースコードと完成済みのイメージを取得します。最初のベータ版が出るまで
   ページは空なので、イメージは自分でビルドします。コマンドはガイドにあります。
2. コマンド 1 つで設定ファイルを作ります。鍵とパスワードは自動で作られます。
3. インストーラーを実行し、サイトを起動します。HTTPS 証明書は自動で取得されます。

すべてのコマンドは [Docker ガイド](docs/install/docker.ja.md)にあります。Docker を使わない場合は
[systemd ガイド（英語）](docs/install/systemd.en.md)をご覧ください。どちらを選ぶか、どのくらいのサーバーが必要か迷ったら、
[はじめに](docs/getting-started.ja.md)をお読みください。

## 開発

Rust、Node.js、Docker が必要です。[最初の準備（英語）](docs/development.en.md#the-first-run)が済んだら、次のコマンドですべてが動きます。

```sh
npm run dev
```

<http://localhost:8000> を開いてください。準備、テスト、コードの場所は[開発者向けガイド（英語）](docs/development.en.md)で説明しています。

## ドキュメント

| ページ | 日本語 | English |
|---|---|---|
| はじめに | [読む](docs/getting-started.ja.md) | [Read](docs/getting-started.en.md) |
| Docker でインストール | [読む](docs/install/docker.ja.md) | [Read](docs/install/docker.en.md) |
| Docker を使わずにインストール | — | [Read](docs/install/systemd.en.md) |
| セキュリティハンドブック | — | [Read](docs/security/index.en.md) |
| 開発者向けガイド | — | [Read](docs/development.en.md) |
| ベータ版のリリースノート | [読む](docs/releases/beta.ja.md) | [Read](docs/releases/beta.en.md) |

## セキュリティ

脆弱性を見つけた場合は、公開の Issue を作らずに **support@gp247.net** までご連絡ください。詳しくは [SECURITY.md（英語）](SECURITY.md)をご覧ください。

## ライセンス

S-Cart Rust は [MIT ライセンス](LICENSE.md)のオープンソースソフトウェアです。第三者の成果物を含みます。
[第三者ライセンスの一覧（英語）](docs/third-party-notices.md)をご覧ください。
