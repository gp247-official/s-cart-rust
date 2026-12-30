# Bắt đầu với S-Cart Rust

[English](getting-started.en.md) · [日本語](getting-started.ja.md)

Trang này trả lời những câu người mới hay hỏi trước khi cài. Đọc xong bạn biết nên chọn cách cài nào và cần máy chủ ra sao.

## Vài từ sẽ gặp

| Từ | Nghĩa |
|---|---|
| Build | Biến mã nguồn thành chương trình chạy được |
| Image | Gói chương trình dành cho Docker |
| PostgreSQL | Nơi lưu sản phẩm, đơn hàng, khách hàng |
| Redis | Bộ nhớ tạm giúp trang nhanh hơn |
| Caddy, nginx | Cửa trước của site: nhận khách và lo HTTPS. Loại chương trình này gọi chung là proxy |
| systemd | Phần của Linux giữ cho chương trình luôn chạy |

## Tải gì, nặng bao nhiêu

S-Cart là **một chương trình duy nhất**, không cần cài PHP, Node.js hay Rust trên máy chủ để chạy.

| Thứ | Cỡ | Ghi chú |
|---|---|---|
| Mã nguồn | dưới 20 MB | Từ [GitHub](https://github.com/gp247-official/s-cart-rust); dùng Docker thì cần để có file Compose và các script |
| Image Docker | tải về 80 MB, chiếm khoảng 320 MB trên đĩa | Chưa tính PostgreSQL, Redis và Caddy |
| Gói cài cho systemd | khoảng 50 MB | Từ [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases) |
| File chương trình trên Linux | khoảng 100 MB | Nằm trong image và trong gói cài cho systemd |

Lúc build cần tải thêm bộ công cụ và thư viện, nên hãy chừa 15 GB đĩa. Các cỡ trên đo ở một bản thử trước đây và có thể khác chút ít.

## Dùng Docker hay chạy trực tiếp

| | Docker | Chạy trực tiếp (systemd) |
|---|---|---|
| Hợp với | Phần lớn mọi người | Người quen quản trị Linux |
| Bạn cài sẵn | Docker | PostgreSQL và nginx; thêm một máy khác có Docker để tạo gói cài |
| HTTPS | Tự xin, tự gia hạn | Bạn tự làm, ví dụ bằng certbot |
| PostgreSQL, Redis | Có sẵn trong bộ cài | PostgreSQL bạn tự cài; Redis không bắt buộc |
| Tài nguyên | Nhiều hơn một chút | Ít hơn |
| Cập nhật | Hai lệnh | Tạo gói mới, chép lên máy chủ, chạy script |
| Quay lại bản trước | Một lệnh | Một lệnh |

Chưa chắc thì chọn **Docker**. Cả hai chạy cùng một chương trình và có đủ chức năng như nhau.

- [Cài bằng Docker](install/docker.vi.md)
- [Cài không dùng Docker](install/systemd.vi.md)

## Phải sửa gì trong `.env`

Thường là **không gì cả**. Lệnh `gp247:env-init` trong hướng dẫn cài tạo sẵn file này với địa chỉ site của bạn, cùng các khoá và mật khẩu
ngẫu nhiên. Bạn chỉ cần:

1. Đưa đúng địa chỉ site cho lệnh đó, bắt đầu bằng `https://`.
2. Chép file ra một nơi an toàn ngoài máy chủ.

Ngoại lệ hay gặp nhất: tên miền chạy qua **Cloudflare** hoặc một proxy khác thì phải khai proxy đó, nếu không vài lần đăng nhập sai sẽ khoá tất cả mọi người.
Xem [Đứng sau Cloudflare hoặc proxy khác](install/docker.vi.md#đứng-sau-cloudflare-hoặc-proxy-khác).

Đừng dùng `.env.example` cho máy chủ: file đó dành cho máy của lập trình viên. Máy chủ gửi mail SMTP được đặt trong trang quản trị, không phải trong
`.env`. Ý nghĩa từng biến nằm trong hướng dẫn cài; giá trị nào ảnh hưởng tới an toàn thì xem [Cấu hình an toàn](security/production.vi.md).

## Có cần nginx không

- **Docker**: không. Bộ cài đã có Caddy làm việc đó. Chỉ cần proxy riêng khi máy chủ có nhiều site dùng chung cổng 80 và 443.
- **Chạy trực tiếp**: có. nginx nhận HTTPS rồi chuyển cho S-Cart. File mẫu có sẵn trong gói cài.

## VPS cỡ nào

Build tốn hơn chạy rất nhiều, nên hãy tính riêng hai việc.

| | CPU | RAM | Đĩa |
|---|---|---|---|
| Build trên chính VPS | 2, mất khoảng 1 giờ | 4 GB | 15 GB trống |
| Chạy, khi vắng khách | gần như không dùng | khoảng 250 MB cho cả bộ Docker | tuỳ số ảnh và đơn hàng |

Cỡ nhỏ nhất chúng tôi khuyên dùng hiện nay: **2 CPU và 4 GB RAM**, chạy Linux x86-64. Với cách cài không dùng Docker, bạn build trên máy khác rồi chép gói
lên, nên VPS nhỏ hơn có thể đủ, nhưng **chúng tôi chưa thử** VPS 1 hay 2 GB RAM, và cũng chưa thử máy chủ ARM.

Thời gian build đo trên một máy chủ ảo đúng cỡ đó.

Về tốc độ: cũng trên máy chủ đó, với 10.000 sản phẩm và 3–5 lượt xem mỗi giây, 95% số trang của cửa hàng được trả lời trong 22–60 mili giây, chưa tính đường
truyền internet.

## Bản Windows `s-cart.exe` dùng để làm gì

Để **phát triển và chạy thử** trên máy Windows. File này có khi bạn tự build trên Windows; nó cần PostgreSQL và phải chạy từ thư mục mã nguồn. Cửa
hàng thật chạy trên máy chủ Linux: hướng dẫn cài, script cập nhật và phần bảo vệ tiến trình đều dành cho Linux.

Chỉ muốn xem thử trên máy của mình thì dùng Docker Desktop, theo mục [Chạy thử trên máy của bạn](install/docker.vi.md#chạy-thử-trên-máy-của-bạn). Trên
Windows, các lệnh đó chạy trong WSL chứ không phải PowerShell, và vẫn phải build một lần (4 GB RAM, 15 GB đĩa).

## Chuyển từ S-Cart PHP sang được không

Không. S-Cart Rust dành cho site mới và không có công cụ chuyển dữ liệu từ S-Cart PHP. Site PHP cứ tiếp tục dùng bản PHP.

## Đi tiếp đâu

| Bạn muốn | Xem |
|---|---|
| Cài cửa hàng | [Docker](install/docker.vi.md) · [systemd](install/systemd.vi.md) |
| Giữ cửa hàng an toàn | [Sổ tay bảo mật](security/index.vi.md) |
| Sửa mã, viết plugin | [Dành cho lập trình viên](development.vi.md) |
| Biết bản beta có gì, chưa có gì | [Ghi chú bản beta](releases/beta.vi.md) |
