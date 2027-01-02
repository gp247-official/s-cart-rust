# Cấu hình an toàn

[English](production.md) · [日本語](production_ja.md) · [Sổ tay bảo mật](index_vi.md)

Trang này cho biết giá trị nào trong file cấu hình ảnh hưởng tới an toàn, sai thì sao, và cách tự kiểm site trong 5 phút.

File cấu hình là `deploy/docker/.env` nếu dùng Docker, `/etc/s-cart/s-cart.env` nếu dùng systemd. `gp247:env-init` đã ghi sẵn giá trị đúng cho gần
hết các dòng dưới đây; bảng này để bạn kiểm lại, và để biết điều gì xảy ra khi ai đó đổi chúng.

## Biến, giá trị, nếu sai

| Biến | Giá trị đúng trên máy chủ | Nếu sai |
|---|---|---|
| `APP_ENV` | `production`, viết thường | Site không coi mình là site thật nên bớt cảnh báo. Docker: luôn đúng, không phụ thuộc file |
| `APP_DEBUG` | `false` | Trang lỗi cho khách thấy cấu hình và mã nguồn. Docker: luôn đúng |
| `APP_URL` | Địa chỉ thật, bắt đầu bằng `https://` | Cookie đăng nhập đi qua đường không mã hoá; link trong email trỏ sai; tên miền không có trong đây hoặc trong một cửa hàng thì không vào được |
| `APP_KEY` | Khoá riêng của site, do `gp247:env-init` tạo | Thiếu: mọi trang đều lỗi. Lộ: phải đổi ngay, xem [lộ từng loại khoá](incidents_vi.md#lộ-từng-loại-khoá) |
| `GP247_SECRET_KEY` | Khoá riêng của site, khác `APP_KEY` | Thiếu hoặc sai: không đọc được mật khẩu SMTP và các khoá đã lưu |
| `SESSION_ENCRYPT` | `true` | Ai đọc được database thì đọc được tên, địa chỉ, giỏ hàng của khách trong phiên |
| `SESSION_SECURE_COOKIE` | Không cần ghi; tự đúng khi `APP_URL` là `https://` | `false`: cookie đăng nhập đi cả qua HTTP |
| `LOG_LEVEL` | `warning` | `info`, `debug`: nhật ký phình to và có thể chứa dữ liệu của khách |
| `CACHE_STORE`, `SESSION_DRIVER` | `database` (Docker: đã đặt sẵn) | `memory`: các tiến trình không thấy nhau, giới hạn đăng nhập và khoá mất tác dụng |
| `SCART_UPSTREAM_PROXIES` (Docker) | Địa chỉ các proxy đứng **trước** Caddy; để trống nếu không có | Thiếu: mọi khách trông như một người, vài lần đăng nhập sai là khoá tất cả. Thừa: khách giả được địa chỉ của mình |
| `GP247_TRUSTED_PROXIES` (systemd) | `127.0.0.1`, tức nginx trên cùng máy | Như trên. Site không nhận `*` |
| `SERVER_HOST` (systemd) | `127.0.0.1` | `0.0.0.0`: khách vào thẳng, bỏ qua nginx và HTTPS |
| `SCART_HTTP_PORT`, `SCART_HTTPS_PORT` (Docker) | `80` và `443`; có proxy riêng thì `127.0.0.1:<cổng>` | Cổng mở ra Internet kể cả khi tường lửa đang chặn, vì Docker đi vòng qua tường lửa |
| `GP247_SECURITY_HEADERS` | Không cần ghi | `0`: tắt mọi [header bảo mật](headers_vi.md). Chỉ dùng tạm khi khẩn cấp |
| `GP247_ADMIN_LOG` | Không cần ghi | `0`: không còn biết ai đã sửa gì |

Quyền đọc file cũng quan trọng: chỉ chủ site đọc được, không đưa vào Git, không để trong thư mục `public`. Đừng chép `.env.example` lên máy chủ; nó bật
debug và dành cho máy của lập trình viên.

## Tự kiểm trong 5 phút

1. **Hỏi site.** Lệnh này chỉ đọc, không sửa gì.

   ```sh
   docker compose exec web s-cart gp247:doctor --probe-headers   # Docker, trong deploy/docker
   sudo -u s-cart ./s-cart gp247:doctor --probe-headers          # systemd, trong /opt/s-cart/current
   ```

   Hãy đọc cả các dòng `warn`. Lệnh vẫn kết thúc bằng "No blocking problem found" khi còn cảnh báo; chỉ dòng `fail` mới làm nó báo lỗi.

2. **Mở `http://` của site.** Trình duyệt phải tự chuyển sang `https://` và không cảnh báo chứng chỉ.
3. **Mở `https://<tên miền>/.env`.** Phải là trang "không tìm thấy".
4. **Vào trang quản trị › Cấu hình hệ thống › Cảnh báo hệ thống.** Đây là cùng những kiểm tra đó, bằng ngôn ngữ của bạn, kèm nút tới chỗ sửa.
5. **Cấu hình › Email & SMTP: gửi một thư thử.** Không nhận được thì link đặt lại mật khẩu cũng không tới.

### Đọc kết quả của `gp247:doctor`

| Dòng | Khi có cảnh báo |
|---|---|
| `database`, `storage_writable` | Database không trả lời, hoặc thư mục dữ liệu không ghi được. Site không chạy được cho tới khi sửa |
| `installed` | Chưa cài xong, hoặc còn migration chờ chạy sau khi cập nhật |
| `app_key`, `secret_key`, `app_url`, `app_env`, `app_debug` | Xem bảng ở trên |
| `https` | `APP_URL` chưa phải `https://`, hoặc cookie đăng nhập đi cả qua HTTP |
| `trusted_proxies` | Có proxy chưa khai; dòng này nêu địa chỉ của nó. Chỉ thêm khi đó đúng là proxy của bạn |
| `cache_store`, `cache_connection` | Bộ nhớ đệm dùng sai loại, hoặc không trả lời |
| `content_cache` | Redis không trả lời. Trang chậm hơn, mọi thứ khác vẫn chạy |
| `queue_worker`, `scheduler` | Tiến trình nền đã dừng: email và việc dọn dẹp đang chờ. Ngay sau khi cài hãy đợi vài phút |
| `secret_decryptable` | Có bí mật không đọc được nữa, thường vì `GP247_SECRET_KEY` đã bị đổi. Xem [khoá](keys-and-accounts_vi.md#hai-khoá-của-site) |
| `password_policy` | Quản trị viên được phép đặt mật khẩu dưới 12 ký tự |
| `login_failures` | Nhiều lần đăng nhập sai trong một ngày, có thể ai đó đang dò mật khẩu |
| `mail_delivery` | Site không gửi được email |
| `security_headers`, `source_maps` | Header bị tắt, hoặc bản build lộ mã nguồn giao diện |
| `extension_integrity` | File của một tiện ích đang chạy bị sửa hoặc không còn chữ ký tin cậy. Hãy coi là nghiêm trọng, xem [khi nghi bị xâm nhập](incidents_vi.md#khi-nghi-bị-xâm-nhập) |
| `template_sandbox`, `extension_storage_writable` | Giao diện và plugin cài thêm không hiện, hoặc không cài được |
| `extension_services` | Một dịch vụ ngoài không trả lời hoặc cần xem lại |

Các dòng còn lại nói về tiện ích đã cài và nội dung cửa hàng, như SEO, tìm kiếm, cách thanh toán; dòng nào cũng nêu việc cần làm.
<!-- recheck: các dòng mới của doctor -->

## Mở cổng gửi mail

S-Cart gọi **ra ngoài** tới máy chủ mail ở cổng **465** (mã hoá ngay từ đầu, chọn SSL) hoặc **587** (chuyển sang mã hoá, chọn TLS). Bạn không cần
mở cổng nào từ ngoài vào cho việc này. Có tài khoản SMTP thì S-Cart luôn đòi đường truyền mã hoá.

Kiểm từ máy chủ, thay bằng máy chủ mail của bạn:

```sh
timeout 5 bash -c '</dev/tcp/smtp.example.com/587' && echo open
```

- Hiện `open`: cổng thông. Nếu vẫn không gửi được, xem lại tài khoản và địa chỉ người gửi.
- Không hiện gì hoặc báo lỗi: thử cổng còn lại. Cả hai đều bị chặn thì thường do nhà cung cấp VPS; hãy nhờ họ mở. Kiểm cả tường lửa nếu bạn có chặn
  chiều ra.
- Cổng 25 dành cho máy chủ mail nói chuyện với nhau và hầu như luôn bị chặn; đừng dùng.

Không mở được cổng nào thì gửi qua [Resend](https://resend.com): dịch vụ này dùng HTTPS. Ghi `MAIL_MAILER=resend` và `RESEND_API_KEY`
vào file cấu hình, rồi khởi động lại site.
