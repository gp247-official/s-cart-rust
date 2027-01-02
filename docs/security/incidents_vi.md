# Cập nhật và xử lý sự cố

[English](incidents.md) · [日本語](incidents_ja.md) · [Sổ tay bảo mật](index_vi.md)

Trang này cho biết cách giữ site luôn được vá, và làm gì trước, làm gì sau khi nghi có người xâm nhập.

Các lệnh `gp247:` viết gọn; phần đầu của lệnh tuỳ cách cài xem ở [Khoá, sao lưu và tài khoản](keys-and-accounts_vi.md).

## Cài bản vá

| Thứ cần vá | Docker | systemd |
|---|---|---|
| S-Cart | `git pull`, rồi `sh site.sh upgrade` ([chi tiết](../install/docker_vi.md#cập-nhật)) | Tạo gói của bản mới, chép lên, chạy `site.sh upgrade` ([chi tiết](../install/systemd_vi.md#cập-nhật)) |
| PostgreSQL, Redis, proxy | `docker compose pull --ignore-buildable`, rồi `docker compose up -d --wait` ([chi tiết](../install/docker_vi.md#bản-vá-bảo-mật-giữa-hai-phiên-bản)) | Cập nhật gói của hệ điều hành |
| Hệ điều hành | Cập nhật gói của hệ điều hành | Như bên trái |
| Tiện ích đã cài | Trang quản trị › Tiện ích mở rộng | Như bên trái |

Mỗi tháng làm một lần, và làm ngay khi có thông báo vá bảo mật. Cập nhật S-Cart không làm cửa hàng ngừng bán, và quay lại bản trước được bằng một lệnh.

Bản mới có ở [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases). Muốn nhận email khi có bản mới: đăng nhập GitHub, mở [trang dự án](https://github.com/gp247-official/s-cart-rust) rồi chọn **Watch › Custom › Releases**.

Chỉ cài tiện ích từ người bạn tin. Mỗi khoá trong **Tiện ích mở rộng › Khoá tin cậy** là một người được phép đưa tiện ích vào cửa hàng của bạn, nên khi thêm khoá bạn phải nhập lại mật khẩu của mình.

## Khi nghi bị xâm nhập

Dấu hiệu: có tài khoản quản trị lạ, cài đặt tự đổi, chuông báo tệp của một tiện ích bị sửa hoặc mất chữ ký, rất nhiều lần đăng nhập sai, khách kêu nhận được email lạ.

Làm **theo thứ tự**. Đừng xoá gì trước khi có bản sao: bạn sẽ cần nó để biết chuyện gì đã xảy ra.

1. **Giữ lại bằng chứng.** Sao lưu database, tệp và cấu hình ngay bây giờ vào **một thư mục mới**, đừng ghi đè bản sao lưu cũ: bản cũ có thể là bản sạch
   cuối cùng. Lưu cả nhật ký máy chủ:

   ```sh
   docker compose logs --no-color > incident.log                              # Docker
   sudo journalctl --unit 's-cart-*' --since "7 days ago" > incident.log      # systemd
   ```

2. **Đóng cửa hàng** nếu khách có thể bị hại: trang quản trị › Cấu hình hệ thống › Thông tin website, bật bảo trì cho từng cửa hàng. Khách thấy trang bảo trì, bạn vẫn vào
   được trang quản trị. Link thanh toán và lời báo của dịch vụ ngoài vẫn chạy; muốn đóng hẳn thì `docker compose stop` hoặc
   `sudo systemctl stop s-cart.target`.
3. **Giành lại tài khoản.** Đặt lại mật khẩu của mọi quản trị viên bằng `gp247:admin-password <tên>`; lệnh này đăng xuất họ ở mọi nơi. Khoá tài khoản bạn
   không nhận ra. Xem lại ai đang có vai trò Administrator.
4. **Tìm chuyện đã xảy ra.** Xem **Nhật ký truy cập** (ai sửa gì, từ địa chỉ nào) và **Đăng nhập sai**. Chạy `gp247:doctor`, chú ý `extension_integrity`,
   `trusted_proxies` và `secret_decryptable`.
5. **Tắt thứ đáng ngờ.** Tắt tiện ích lạ hoặc bị sửa. Thu hồi khoá ký không còn tin ở **Khoá tin cậy**.
6. **Đổi khoá và mật khẩu** theo bảng dưới. File cấu hình đã lộ thì coi như lộ tất cả.
7. **Cập nhật** S-Cart và hệ điều hành lên bản mới nhất.
8. **Mở lại cửa hàng**, và theo dõi sát trong vài tuần.

Nếu kẻ xâm nhập vào được **chính máy chủ** (SSH, tài khoản root), đừng dọn dẹp máy đó. Dựng máy chủ mới, khôi phục bản sao lưu có trước khi bị xâm nhập,
đổi mọi khoá, rồi mới chuyển tên miền sang.

Dữ liệu khách bị lộ thì luật ở nhiều nước buộc bạn báo cho khách và cơ quan quản lý trong thời hạn ngắn. Hãy hỏi người am hiểu luật nơi bạn bán hàng.

## Lộ từng loại khoá

| Thứ bị lộ | Kẻ có nó làm được gì | Việc cần làm |
|---|---|---|
| `APP_KEY` | Giả link xác nhận email; có thêm một bản database thì giả được cả phiên đăng nhập | [Đổi khoá](keys-and-accounts_vi.md#đổi-app_key) ngay, **không** ghi khoá cũ vào `APP_PREVIOUS_KEYS`. Mọi người phải đăng nhập lại |
| `GP247_SECRET_KEY` | Đọc được các bí mật đã lưu, nếu có thêm database hoặc bản sao lưu | [Đổi khoá](keys-and-accounts_vi.md#đổi-gp247_secret_key), rồi đổi từng bí mật: mật khẩu SMTP, khoá dịch vụ ngoài, khoá của plugin |
| Mật khẩu database | Đọc và sửa mọi dữ liệu, nếu kết nối tới được database | [Đổi mật khẩu](keys-and-accounts_vi.md#đổi-mật-khẩu-database). Kiểm lại rằng database không mở ra Internet |
| Mật khẩu SMTP, khoá Resend | Gửi thư mang tên cửa hàng của bạn | Đổi ở nhà cung cấp mail trước, rồi nhập cái mới vào trang quản trị hoặc file cấu hình |
| Khoá của một dịch vụ ngoài (thanh toán, vận chuyển) | Giả lời báo của dịch vụ đó | Lấy khoá mới từ nhà cung cấp rồi nhập ngay ở **Tiện ích mở rộng**. Chưa có khoá mới thì gỡ dịch vụ; chỉ tắt là chưa đủ, vì lời báo về khoản tiền đang chờ vẫn được nhận |
| Khoá ký tiện ích của bạn hoặc của nhà phát hành bạn đã thêm | Tạo tiện ích mà site của bạn tin | Thu hồi ở **Khoá tin cậy** hoặc bằng `gp247:ext-key-revoke <mã khoá>`, rồi kiểm các tiện ích đã cài từ khoá đó |
| Khoá ký của thư viện tiện ích GP247 | Như trên | Khi GP247 thông báo khoá bị lộ: chặn nó ngay ở **Khoá tin cậy**, hoặc bằng `gp247:ext-key-revoke <mã khoá>` (xem mã bằng `gp247:ext-key-list`), rồi cập nhật S-Cart. Chặn rồi thì không mở lại được ở màn đó, nên chỉ làm khi có thông báo |
| Một bản sao lưu | Có đủ mọi thứ ở trên | Đổi tất cả các khoá trong bảng này, và mật khẩu của mọi quản trị viên |

## Báo lỗ hổng của S-Cart

Bạn tìm thấy lỗ hổng trong S-Cart thì gửi email tới **support@gp247.net**, kèm phiên bản và cách gây ra lỗi. Đừng đăng công khai trước khi có bản vá.
