<p align="center"><img src="public/s-cart/logo.png" alt="S-Cart" width="240"></p>

# S-Cart Rust

[English](README.md) · [日本語](README.ja.md)

S-Cart Rust là phần mềm bán hàng trực tuyến mã nguồn mở, miễn phí, xây dựng trên GP247 và Laravel for Rust. Bạn có đủ một cửa hàng trực tuyến và trang
quản trị trong một chương trình duy nhất, chạy trên máy chủ của mình.

> **Đây là bản beta.** Hãy dùng để thử, hoặc cho một cửa hàng mới, nhỏ, có người rành kỹ thuật hỗ trợ và được sao lưu mỗi ngày. Bản 1.0 sẽ ra khi chính Laravel for Rust lên 1.0. Những gì chưa có được ghi ở
> [ghi chú phát hành](docs/releases/beta.vi.md).

## Có gì trong này

| Mảng | Tính năng |
|---|---|
| Cửa hàng | Sản phẩm có tuỳ chọn, danh mục, thương hiệu, tìm kiếm, giỏ hàng, đặt hàng, tài khoản khách, yêu thích và so sánh |
| Bán hàng | Đơn hàng kèm tồn kho và lịch sử, báo cáo bán hàng, yêu cầu thanh toán, trả tiền khi nhận hàng, phí giao đồng giá, thuế |
| Quốc tế | Nhiều ngôn ngữ và tiền tệ; giao diện có sẵn tiếng Anh, tiếng Việt và tiếng Nhật |
| Nội dung và SEO | Trang nội dung, banner, menu, khối bố cục, sitemap, chuyển hướng, dữ liệu có cấu trúc |
| Trang quản trị | Vai trò và quyền, nhật ký thao tác, cảnh báo hệ thống, thư viện tệp |
| Tiện ích mở rộng | Giao diện và plugin cài từ trang quản trị, chỉ nhận gói có chữ ký tin cậy |
| Vận hành | Cập nhật không phải đóng cửa hàng, quay lại bản trước bằng một lệnh, có sẵn lệnh tự kiểm site |

S-Cart Rust dành cho site mới, chạy trên VPS hoặc máy chủ riêng. Nó không chạy trên shared hosting và không có công cụ chuyển site S-Cart PHP sang.

## Cài đặt

Bạn cần một máy chủ Linux (x86-64) có Docker và một tên miền. Tóm tắt:

1. Lấy mã nguồn và image dựng sẵn từ [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases). Cho tới khi bản beta đầu tiên ra, trang này còn
   trống và bạn tự build image; hướng dẫn có sẵn lệnh.
2. Tạo file cấu hình bằng một lệnh; khoá và mật khẩu được tạo sẵn cho bạn.
3. Chạy lệnh cài rồi khởi động site. Site tự xin chứng chỉ HTTPS.

Đủ các lệnh nằm ở [hướng dẫn Docker](docs/install/docker.vi.md). Không dùng Docker thì theo [hướng dẫn systemd](docs/install/systemd.vi.md). Chưa biết
chọn cách nào, cần máy chủ cỡ nào? Đọc [Bắt đầu](docs/getting-started.vi.md).

## Phát triển

Bạn cần Rust, Node.js và Docker. Sau khi [chuẩn bị lần đầu](docs/development.vi.md#chạy-lần-đầu), một lệnh chạy mọi thứ:

```sh
npm run dev
```

Rồi mở <http://localhost:8000>. Trang [Dành cho lập trình viên](docs/development.vi.md) nói về cách chuẩn bị, chạy test và mã nằm ở đâu.

## Tài liệu

| Trang | Tiếng Việt | English |
|---|---|---|
| Bắt đầu | [Đọc](docs/getting-started.vi.md) | [Read](docs/getting-started.en.md) |
| Cài bằng Docker | [Đọc](docs/install/docker.vi.md) | [Read](docs/install/docker.en.md) |
| Cài không dùng Docker | [Đọc](docs/install/systemd.vi.md) | [Read](docs/install/systemd.en.md) |
| Sổ tay bảo mật | [Đọc](docs/security/index.vi.md) | [Read](docs/security/index.en.md) |
| Dành cho lập trình viên | [Đọc](docs/development.vi.md) | [Read](docs/development.en.md) |
| Ghi chú bản beta | [Đọc](docs/releases/beta.vi.md) | [Read](docs/releases/beta.en.md) |

## Bảo mật

Tìm thấy lỗ hổng? Hãy gửi email tới **support@gp247.net** thay vì đăng công khai. Xem [SECURITY.md](SECURITY.md).

## Giấy phép

S-Cart Rust là phần mềm mã nguồn mở theo [giấy phép MIT](LICENSE.md). Trong đó có mã của các dự án khác, xem
[danh sách bên thứ ba](docs/third-party-notices.md).
