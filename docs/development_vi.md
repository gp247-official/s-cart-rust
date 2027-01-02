# Dành cho lập trình viên

[English](development.md) · [日本語](development_ja.md) · [Bắt đầu](getting-started_vi.md)

Trang này giúp bạn chạy S-Cart Rust trên máy mình để sửa mã. Muốn dựng cửa hàng thật thì xem [Bắt đầu](getting-started_vi.md).

## Cần cài sẵn

- [Rust](https://rustup.rs). Phiên bản đúng ghi trong `rust-toolchain.toml` và được `rustup` tự tải.
- Trình biên dịch C. Trên Windows là Build Tools for Visual Studio; trên Linux là `build-essential`.
- Node.js 22.18, 24.11 hoặc từ 26 trở lên.
- Docker, để có PostgreSQL. Bạn cũng có thể dùng PostgreSQL cài sẵn trên máy.

Thư mục `target` sẽ lớn tới nhiều GB, và lần build đầu lâu hơn hẳn các lần sau.

## Chạy lần đầu

Mọi lệnh chạy **từ thư mục gốc của mã nguồn**. Chương trình đọc `.env`, `public`, `resources` và ghi vào `storage` theo thư mục đang đứng;
chạy ở chỗ khác thì nó không thấy cấu hình.

1. Cài thư viện giao diện và khởi động database.

   ```sh
   npm ci
   docker compose -f deploy/compose.dev.yaml up -d --wait
   ```

2. Tạo `.env` và hai khoá.

   ```sh
   cp .env.example .env
   cargo run -- key:generate
   cargo run -- gp247:secret-key
   ```

   Lệnh thứ hai tự ghi `APP_KEY`. Lệnh thứ ba chỉ in ra một khoá; bạn chép nó vào dòng `GP247_SECRET_KEY`.

3. Trong `.env`, trỏ tới database vừa khởi động. Giá trị có sẵn trong file mẫu không khớp với nó.

   ```ini
   DATABASE_URL=postgres://scart_dev:scart_dev@127.0.0.1:55433/scart_dev
   ```

4. Cài dữ liệu ban đầu, rồi chạy.

   ```sh
   cargo run -- gp247:install --admin-email you@example.com
   npm run dev
   ```

   Lệnh đầu hỏi xác nhận và in mật khẩu quản trị một lần duy nhất.

5. Mở <http://localhost:8000>, trang quản trị ở <http://localhost:8000/gp247_admin>.

## Những chỗ dễ vấp

| Bạn thấy | Vì sao, và cách làm |
|---|---|
| Mở `127.0.0.1:8000` bị trả lỗi 400 | Tên trong địa chỉ quyết định cửa hàng nào được hiện, nên phải đúng với `APP_URL`. Mở bằng `localhost` |
| Sửa mã trong `crates/` mà không thấy đổi | `npm run dev` chỉ tự khởi động lại khi `src/`, `database/`, `Cargo.toml`, `Cargo.lock` hoặc `.env` đổi. Dừng bằng Ctrl+C rồi chạy lại |
| Việc theo lịch không chạy, `gp247:doctor` cảnh báo `scheduler` | `npm run dev` chạy web server, hàng đợi và Vite, **không chạy bộ lập lịch**. Cần thì mở thêm một cửa sổ và chạy `cargo run -- schedule:work` |
| Trên Windows, `cargo run` báo không ghi được `s-cart.exe` | File đó đang chạy trong `npm run dev`. Dừng nó trước, hoặc gọi thẳng `target/debug/s-cart.exe` |
| Trang quản trị không hiện khi không chạy `npm run dev` | Chưa có giao diện đã build. Chạy `npm run build` |
| "This site is not installed yet" | Chưa làm bước 4, hoặc `DATABASE_URL` trỏ sang database khác |

## Debug và release

| | Lệnh | File chương trình |
|---|---|---|
| Debug: build nhanh, chạy chậm | `cargo build` | `target/debug/s-cart` |
| Release: build lâu, chạy nhanh | `cargo build --release` | `target/release/s-cart` |

Trên Windows file có đuôi `.exe`. Hàng đợi của `npm run dev` build vào `target/queue`, để hai tiến trình không tranh nhau một file. Đừng đo tốc độ
bằng bản debug.

Một file chạy mọi việc: không có tham số thì là web server; `queue:work`, `schedule:work` và các lệnh `gp247:` là tham số. `s-cart list`
liệt kê tất cả.

Bản release chạy một mình cần giao diện đã build:

```sh
npm run build
cargo build --release
```

## Khi kéo mã mới về

Dừng `npm run dev` trước, xong thì chạy lại: lệnh cập nhật làm hàng đợi đang chạy tự tắt, và trên Windows file chương trình đang bị khoá.

```sh
npm ci
cargo run -- gp247:update
```

`gp247:update` chạy migration mới và thêm nhãn, quyền, cấu hình của bản mới. Chạy lại nhiều lần không sao, và nó giữ nguyên những gì bạn đã
sửa trong trang quản trị.

## Kiểm tra trước khi gửi mã

Test dùng một database riêng, chỉ nằm trong bộ nhớ. Chúng từ chối chạy trên database nào có tên không bắt đầu bằng `scart_test`. `cargo test-all` cần
[cargo-nextest](https://nexte.st).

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

## Mã nằm ở đâu

| Thư mục | Có gì |
|---|---|
| `src/` | Ứng dụng: ghép các crate lại với nhau |
| `crates/core` | Trang quản trị, quyền, cấu hình, tiện ích mở rộng, các lệnh |
| `crates/front` | Nội dung, giao diện, SEO |
| `crates/shop` | Sản phẩm, giỏ hàng, đơn hàng, khách hàng, thanh toán, vận chuyển |
| `crates/mcp` | Máy chủ MCP: AI agent tra cứu cửa hàng bằng token của quản trị viên |
| `extensions/` | Plugin đi kèm |
| `templates/GP247Front` | Giao diện cửa hàng mặc định |
| `deploy/` | Docker, systemd, script cập nhật |

Muốn đổi email hoặc trang bảo trì mà không đụng vào crate: đặt file cùng đường dẫn ở `resources/views/vendor/shop/` hoặc
`resources/views/vendor/front/`. File CSS, JavaScript của hai crate này thì đặt ở `public/vendor/shop/` hoặc `public/vendor/front/`. Các màn của cửa
hàng thuộc về giao diện (template), không thay theo cách này.

S-Cart Rust dùng [Laravel for Rust](https://laravel.com/rust/docs); phần lớn câu hỏi về route, model hay hàng đợi có câu trả lời ở đó.

Chú thích trong mã có các dấu như `@aidlc-story US-…` hay `ADR-…`. Chúng trỏ tới ghi chép thiết kế mà nhóm phát triển giữ ngoài repo này; không có
chúng vẫn đọc được mã. Hãy để nguyên và đừng tự đặt dấu mới.

## Đóng gói một phiên bản

```sh
CARGO_JOBS=2 sh deploy/package.sh
```

Lệnh này build image, cài thử lên một site trống, rồi ghi image và gói cho máy chủ không dùng Docker vào `packages/`, mỗi thứ kèm file `.sha256`. Nó
không đăng gì lên mạng, và tự xoá site thử khi xong. Muốn thử cả cập nhật và quay lại thì ghi thêm tên một image phiên bản trước đang có trên máy:
`sh deploy/package.sh packages s-cart:before`.

Số phiên bản nằm ở một chỗ, `[workspace.package]` của `Cargo.toml`: `1.0.0-beta.1` cho bản beta, `1.0.0` cho bản hoàn chỉnh.

## Dọn dẹp

`docker compose -f deploy/compose.dev.yaml down` dừng database và giữ dữ liệu. Thêm `-v` thì **xoá hết dữ liệu** của site trên máy bạn.
