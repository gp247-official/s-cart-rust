# Sổ tay bảo mật

[English](index.md) · [日本語](index_ja.md) · [Bắt đầu](../getting-started_vi.md)

S-Cart tự lo một phần an toàn cho cửa hàng, phần còn lại chỉ bạn làm được. Trang này nói rõ ranh giới đó và có danh sách việc để bạn đánh dấu.

| Trang | Dùng khi |
|---|---|
| [Cấu hình an toàn](production_vi.md) | Vừa cài xong, hoặc muốn tự kiểm site trong 5 phút |
| [Khoá, sao lưu và tài khoản](keys-and-accounts_vi.md) | Thêm nhân viên, chuyển máy chủ, đổi khoá |
| [Cập nhật và xử lý sự cố](incidents_vi.md) | Có bản vá, hoặc nghi site bị xâm nhập |
| [Header bảo mật](headers_vi.md) | Trang bị nhúng, HSTS, tiện ích ngừng hoạt động |

## Ai lo việc gì

| Việc | S-Cart lo | Bạn lo |
|---|---|---|
| Đường truyền | Bộ Docker tự xin và gia hạn chứng chỉ | Trỏ tên miền, mở cổng 80 và 443. Với systemd: tự đặt chứng chỉ |
| Máy chủ | Chạy bằng tài khoản ít quyền; chỉ proxy nhận khách | Vá hệ điều hành, giữ kín SSH |
| Khoá và mật khẩu | Tạo khoá ngẫu nhiên trong file cấu hình; mã hoá các bí mật lưu trong database | Giữ một bản của file cấu hình ngoài máy chủ |
| Sao lưu | Chỉ sao lưu database trước lần cập nhật có đổi bảng | **Sao lưu đều đặn**, để ở máy khác, và thử khôi phục |
| Tài khoản | Chặn dò mật khẩu, ghi nhật ký, kiểm quyền từng thao tác | Mỗi người một tài khoản, chỉ cấp quyền cần dùng |
| Cập nhật | Cập nhật và quay lại bản trước bằng một lệnh | Theo dõi bản mới và chạy lệnh đó |
| Tiện ích mở rộng | Chỉ nhận gói có chữ ký tin cậy, hỏi bạn trước khi cấp quyền | Chọn nhà phát hành để tin |

## Lớp bảo vệ có sẵn và giới hạn của nó

| Lớp | Làm gì | Không làm được gì |
|---|---|---|
| Giới hạn đăng nhập | Chặn sau vài lần sai, tính theo tài khoản và theo địa chỉ | Không cứu được mật khẩu yếu hoặc đã lộ. **Chưa có xác thực hai bước** |
| Mật khẩu | Lưu dạng băm, không ai đọc lại được | Không biết mật khẩu đó đã bị lộ ở site khác hay chưa |
| Phân quyền | Kiểm ở máy chủ, chưa cấp thì từ chối | Không ngăn người đã được cấp quyền làm sai |
| Mã hoá bí mật | Mật khẩu SMTP, khoá dịch vụ… nằm trong database dưới dạng mã hoá | Không giúp được khi lộ cả database lẫn file cấu hình |
| Mã hoá phiên | Không đọc được tên, địa chỉ, giỏ hàng trong phiên của khách | Hồ sơ khách và đơn hàng vẫn đọc được bởi người đọc được database |
| Nhật ký thao tác | Ghi ai đã sửa gì và lần nào bị từ chối, che mật khẩu và khoá | Chỉ giữ 365 ngày; người vào được database xoá được |
| Header bảo mật | Chặn vài kiểu tấn công qua trình duyệt | Chưa có chính sách CSP cho cửa hàng |
| Tiện ích cài thêm | Kiểm chữ ký; giao diện và plugin khai báo chạy trong tiến trình riêng có giới hạn | Không đánh giá được ý định của nhà phát hành bạn đã tin |
| Dịch vụ ngoài | Ký mọi lời gọi hai chiều, ngắt khi lỗi liên tục | Dữ liệu đã gửi tới dịch vụ đó do họ giữ |
| Captcha | Chặn robot ở các form, khi bạn bật plugin Google reCAPTCHA | Mặc định tắt |

## Danh sách việc cần làm

**Ngay sau khi cài**

- [ ] Chép file cấu hình ra nơi an toàn ngoài máy chủ ([vì sao](keys-and-accounts_vi.md#hai-khoá-của-site))
- [ ] Cất mật khẩu quản trị vào trình quản lý mật khẩu
- [ ] Chạy `gp247:doctor` và đọc cả các dòng cảnh báo ([cách đọc](production_vi.md#tự-kiểm-trong-5-phút))
- [ ] Đặt máy chủ gửi mail và gửi một thư thử ([mở cổng](production_vi.md#mở-cổng-gửi-mail))

**Trước khi mở bán**

- [ ] `APP_URL` là `https://`, mở `http://` thì tự chuyển sang `https://`
- [ ] Nếu đứng sau Cloudflare hoặc proxy khác: đã khai proxy ([bảng](production_vi.md#biến-giá-trị-nếu-sai))
- [ ] Đã đặt lịch sao lưu và thử khôi phục một lần ([sao lưu](keys-and-accounts_vi.md#cần-sao-lưu-gì))
- [ ] Mỗi nhân viên một tài khoản, quyền vừa đủ ([phân quyền](keys-and-accounts_vi.md#nhân-viên-và-quyền))
- [ ] Bật captcha nếu form bị robot gửi

**Mỗi tháng**

- [ ] Cập nhật S-Cart, và hệ điều hành ([cách làm](incidents_vi.md#cài-bản-vá))
- [ ] Xem Cảnh báo hệ thống và Đăng nhập sai
- [ ] Kiểm bản sao lưu mới nhất còn đọc được

**Khi có thay đổi**

- [ ] Nhân viên nghỉ: khoá tài khoản ngay hôm đó, đổi các mật khẩu dùng chung
- [ ] Chuyển máy chủ: mang theo file cấu hình cũ, **không tạo khoá mới**
- [ ] Nghi bị xâm nhập: làm theo [trình tự này](incidents_vi.md#khi-nghi-bị-xâm-nhập)

## Lỗi hay gặp

| Lỗi | Hậu quả | Cách tránh |
|---|---|---|
| Chỉ sao lưu database, quên file cấu hình | Khôi phục xong nhưng không đọc được mật khẩu SMTP và các khoá | Sao lưu đủ ba thứ, xem [bảng](keys-and-accounts_vi.md#cần-sao-lưu-gì) |
| Tạo khoá mới trên site đang chạy | Mọi người bị đăng xuất; bí mật đã lưu không đọc được | Chỉ đổi khoá theo [trình tự](keys-and-accounts_vi.md#đổi-khoá) |
| Dùng `.env.example` trên máy chủ | Bật debug, trang lỗi lộ cấu hình | Tạo file bằng `gp247:env-init` |
| Chạy `docker compose down -v` | Xoá toàn bộ cửa hàng | Dùng `docker compose stop` hoặc `down` không có `-v` |
| Có bản sao lưu nhưng chưa từng thử | Đến lúc cần mới biết không dùng được | Thử khôi phục trên máy khác mỗi quý |
| Không khai proxy | Vài lần đăng nhập sai khoá mọi người | Khai theo [bảng](production_vi.md#biến-giá-trị-nếu-sai) |
| Cho nhân viên dùng chung tài khoản quản trị | Không biết ai làm gì, không khoá riêng được | Mỗi người một tài khoản |
<!-- recheck: table of layers -->
