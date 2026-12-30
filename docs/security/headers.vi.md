# Header bảo mật

[English](headers.en.md) · [日本語](headers.ja.md) · [Sổ tay bảo mật](index.vi.md)

Cùng với mỗi trang, S-Cart gửi kèm vài chỉ dẫn cho trình duyệt của khách để chặn các kiểu tấn công thường gặp. Chúng hoạt
động mà không cần cấu hình web server, và bạn đổi được trong trang quản trị ở **Cấu hình hệ thống › Header bảo mật** (chỉ Administrator).
Cấu hình áp dụng cho toàn site, kể cả mọi cửa hàng.

## Từng header làm gì

| Header | Nói đơn giản | Site cài mới |
|---|---|---|
| `X-Frame-Options: SAMEORIGIN` | Website khác không thể nhúng trang của bạn vào khung để lừa khách bấm. Trang của chính bạn vẫn nhúng được. | Bật |
| `X-Content-Type-Options: nosniff` | Trình duyệt chỉ coi mỗi tệp đúng kiểu site khai, nên tệp được tải lên không thể chạy như mã script. | Bật |
| `Referrer-Policy: strict-origin-when-cross-origin` | Khi khách bấm liên kết sang site khác, site đó chỉ biết tên miền của bạn, không biết địa chỉ đầy đủ của trang. Công cụ thống kê vẫn thấy khách đến từ đâu. | Bật |
| `Permissions-Policy` | Không script nào trên trang được xin camera, micro hay vị trí, trừ khi một tiện ích đã cài cần đến (màn cấu hình liệt kê). | Bật |
| `Strict-Transport-Security` (HSTS) | Trình duyệt đã vào site một lần thì chỉ mở site qua HTTPS. | Tắt |

Trang web nhận đủ các header trên. Kết quả API và JSON khác chỉ nhận `X-Content-Type-Options` và `Referrer-Policy`; tệp tải
về, ảnh, stylesheet và script chỉ nhận `X-Content-Type-Options`.

## Khi nào nên tắt

<a name="embedding"></a>
- **Site của bạn phải được nhúng vào khung trên tên miền khác** (công cụ dựng landing page, ứng dụng nhúng cửa hàng): tắt
  *Chặn nhúng site vào trang khác*. Các header còn lại giữ nguyên.
- Một tiện ích hay script ngừng hoạt động và tài liệu của nó nêu tên một header ở đây: chỉ tắt đúng header đó.

## HSTS an toàn

HSTS không gỡ được khỏi trình duyệt đã nhận: chúng từ chối HTTP thường cho tới hết thời hạn, kể cả khi bạn tắt HSTS. Vì vậy:

1. Chỉ bật khi HTTPS chạy trên mọi trang và địa chỉ site (`APP_URL`) bắt đầu bằng `https://`. Nếu không, màn cấu hình không
   cho bật.
2. Bắt đầu với **5 phút**. Sau vài ngày không có vấn đề, tăng dần: 1 ngày, 1 tuần, 1 tháng, 6 tháng, 1 năm, tối đa 2 năm.
3. *Áp cả mọi tên miền con* đưa quy tắc tới mọi tên miền con của bạn, kể cả của cửa hàng và dịch vụ khác. Chỉ chọn khi
   tất cả đều có HTTPS.
4. *Preload* xin các hãng trình duyệt đưa tên miền vào sẵn trong trình duyệt. Cần mọi tên miền con và tối thiểu 1 năm, và gỡ
   một tên miền khỏi danh sách đó mất nhiều tháng. Phần lớn cửa hàng không cần.

Header chỉ được gửi với request đến qua HTTPS. Site đứng sau proxy hay bộ cân bằng tải thì khai địa chỉ của nó ở
`GP247_TRUSTED_PROXIES` (Docker: `SCART_UPSTREAM_PROXIES`) để site biết khách dùng HTTPS.

## Tắt khẩn cấp

Nếu một header làm hỏng trang quản trị và bạn không vào được màn cấu hình, đặt biến này trong môi trường của site rồi khởi
động lại:

```sh
GP247_SECURITY_HEADERS=0
```

Ứng dụng khi đó không gửi header bảo mật nào, bất kể màn cấu hình chọn gì. Màn cấu hình và `gp247:doctor` báo biến đang được
đặt. Gỡ biến khi đã xử lý xong sự cố và khởi động lại lần nữa.

## Khi web server hoặc CDN đã gửi sẵn

Ứng dụng không bao giờ gửi một header lần thứ hai và không đổi header đã có trên response. Nhưng nó không thấy header do web
server, proxy hay CDN thêm **sau** nó: khi đó trình duyệt có thể nhận một header hai lần, hoặc header bạn đã tắt vẫn tới. Hãy
gỡ header đó ở web server, proxy hay CDN, hoặc tắt nó trên màn cấu hình.

Bộ Docker (Caddy) không thêm header bảo mật nào. Mẫu nginx cho systemd chỉ thêm `X-Content-Type-Options` cho các tệp đã build
mà nginx tự phục vụ (`/build/`).

## Kiểm tra khách thực sự nhận gì

```sh
docker compose exec web s-cart gp247:doctor --probe-headers   # Docker
sudo -u s-cart ./s-cart gp247:doctor --probe-headers          # systemd, trong /opt/s-cart/current
```

Không có `--probe-headers`, `gp247:doctor` chỉ báo header đang tắt, biến tắt khẩn cấp, HSTS khi địa chỉ site không phải `https://`, và source map còn sót trong
tệp đã build. Với `--probe-headers`, lệnh còn gọi tới địa chỉ site và so header thực sự nhận được với cấu hình: thiếu, gửi
hai lần, giá trị khác, hoặc vẫn được gửi dù đã tắt. Nếu từ máy chủ không gọi được tới site, lệnh báo không kiểm được; đó không
phải lỗi của site.
