# Khoá, sao lưu và tài khoản

[English](keys-and-accounts.md) · [日本語](keys-and-accounts_ja.md) · [Sổ tay bảo mật](index_vi.md)

Trang này giúp bạn không mất khoá, không mất dữ liệu, và chỉ để đúng người vào trang quản trị.

Các lệnh `gp247:` và `key:generate` dưới đây viết gọn. Hãy thêm phần đầu tuỳ cách cài:

| Cách cài | Viết trước lệnh | Đứng ở thư mục |
|---|---|---|
| Docker | `docker compose exec web s-cart` | `deploy/docker` |
| systemd | `sudo -u s-cart ./s-cart` | `/opt/s-cart/current` |

## Hai khoá của site

Cả hai nằm trong file cấu hình và **chỉ ở đó**. Database không có bản nào.

| Khoá | Bảo vệ gì | Mất hoặc bị đổi thì sao |
|---|---|---|
| `APP_KEY` | Phiên đăng nhập, cookie, link đặt lại mật khẩu và link xác nhận email | Mọi người bị đăng xuất, khách chưa đăng nhập mất giỏ hàng, link đã gửi hết hiệu lực, email đang chờ gửi không gửi được. Không mất dữ liệu cửa hàng |
| `GP247_SECRET_KEY` | Bí mật lưu trong database: mật khẩu SMTP, khoá dịch vụ ngoài, khoá của plugin | Không đọc lại được các bí mật đó; phải nhập lại từng cái |

Khi chuyển máy chủ hoặc khôi phục, **dùng lại file cấu hình cũ**, đừng tạo file mới.

## Cần sao lưu gì

S-Cart chỉ tự sao lưu database ngay trước lần cập nhật có đổi bảng, và để trên cùng máy chủ. Ngoài ra **không có sao lưu tự động nào**.

| Thứ | Có gì | Nằm ở đâu: Docker | Nằm ở đâu: systemd |
|---|---|---|---|
| Database | Sản phẩm, đơn hàng, khách, cài đặt | Volume `postgres` | PostgreSQL trên máy chủ |
| Tệp | Ảnh, tài liệu, tiện ích đã cài | Volume `storage` và `media` | `/var/lib/s-cart` |
| File cấu hình | Hai khoá, mật khẩu database | `deploy/docker/.env` | `/etc/s-cart/s-cart.env` |

Lệnh sao lưu và khôi phục có trong hướng dẫn cài: [Docker](../install/docker_vi.md#sao-lưu), [systemd](../install/systemd_vi.md#sao-lưu). Ở đó có cả cách cho
chạy mỗi đêm. Hãy nhớ ba điều:

1. Để ít nhất một bản **ngoài máy chủ**. Máy hỏng hoặc bị xâm nhập thì bản nằm cùng máy cũng mất.
2. Bản sao lưu có dữ liệu khách và khoá của site. Hãy mã hoá nó hoặc để ở nơi chỉ bạn vào được.
3. **Thử khôi phục** trên một máy khác, ít nhất mỗi quý một lần.

## Đổi khoá

Chỉ đổi khi khoá đã lộ hoặc có lý do rõ ràng.

- **Trước khi đổi**: sao lưu.
- **Khi sửa file cấu hình**: sửa dòng có sẵn, đừng thêm dòng thứ hai cùng tên. Có hai dòng thì khoá cũ có thể vẫn được dùng.
- **Sau khi đổi**: chép lại file cấu hình ra ngoài máy chủ và làm một bản sao lưu mới. Giữ file cấu hình cũ cùng các bản sao lưu cũ, vì chúng chỉ đọc được bằng
  khoá cũ.

### Đổi `APP_KEY`

1. Tạo khoá mới. Lệnh chỉ in ra, không sửa file.

   ```sh
   key:generate --show
   ```

2. Trong file cấu hình, ghi khoá mới vào `APP_KEY`.
   - **Khoá cũ đã lộ**: để trống `APP_PREVIOUS_KEYS`. Ghi khoá cũ vào đó là vẫn chấp nhận nó.
   - Đổi vì lý do khác: ghi khoá cũ vào `APP_PREVIOUS_KEYS` để không ai bị đăng xuất.
3. Khởi động lại site: `docker compose up -d --wait`, hoặc `sudo systemctl restart s-cart.target`.

### Đổi `GP247_SECRET_KEY`

1. Tạo khoá mới. Lệnh chỉ in ra, không sửa file.

   ```sh
   gp247:secret-key
   ```

2. Trong file cấu hình, chuyển khoá cũ sang `GP247_SECRET_PREVIOUS_KEY` và ghi khoá mới vào `GP247_SECRET_KEY`. Khởi động lại site.
3. Xem trước, rồi mã hoá lại các bí mật bằng khoá mới.

   ```sh
   gp247:secret-rotate
   gp247:secret-rotate --execute
   ```

4. Khi lệnh báo đã xong và không còn bí mật nào không đọc được, xoá dòng `GP247_SECRET_PREVIOUS_KEY` rồi khởi động lại lần nữa.

Nếu khoá cũ đã lộ, đổi khoá là chưa đủ: hãy đổi luôn các bí mật mà nó từng bảo vệ, xem [lộ từng loại khoá](incidents_vi.md#lộ-từng-loại-khoá).

### Đổi mật khẩu database

1. Đặt mật khẩu mới. Lệnh hỏi hai lần và không hiện chữ bạn gõ. Chỉ dùng chữ và số, vì mật khẩu này nằm trong một địa chỉ.

   ```sh
   docker compose exec --user postgres postgres psql --command='\password scart'   # Docker
   sudo -u postgres psql --command='\password scart'                               # systemd
   ```

2. Ghi mật khẩu đó vào `SCART_DB_PASSWORD` (Docker) hoặc vào `DATABASE_URL` (systemd), rồi khởi động lại site.

Giữa hai bước site có thể báo lỗi, nên hãy làm lúc vắng khách.

## Mật khẩu và đăng nhập

- Khi cài, S-Cart tạo mật khẩu quản trị ngẫu nhiên và in một lần. Không có mật khẩu mặc định nào.
- Mật khẩu quản trị viên dài ít nhất 12 ký tự, khách hàng ít nhất 8. Đổi ở **Cấu hình hệ thống › Chính sách mật khẩu**.
- Giới hạn đăng nhập sai: 5 lần mỗi phút cho một tài khoản từ một địa chỉ, 20 lần mỗi phút cho một địa chỉ, 30 lần trong 15 phút cho một tài khoản từ
  mọi nơi. Đổi bằng `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE`.
- Quên mật khẩu quản trị: dùng link ở trang đăng nhập nếu site gửi được mail, hoặc chạy lệnh dưới đây. Lệnh in mật khẩu mới và đăng xuất tài khoản đó ở mọi nơi.

  ```sh
  gp247:admin-password admin
  ```

- Chưa có xác thực hai bước. Muốn chặt hơn, và bạn có Cloudflare hoặc proxy riêng đứng trước site, hãy giới hạn ở đó những địa chỉ được mở trang
  quản trị.

## Nhân viên và quyền

Quản lý ở **Quyền hạn người dùng** trong trang quản trị. Chỉ administrator thêm được người và đổi được quyền.

Hai việc chỉ administrator làm được, dù người khác có quyền gì: cài đặt gửi thư (ai chọn máy chủ thư thì đọc được thư đặt lại mật khẩu) và khối bố cục HTML thô (mã của khối chạy trong trình duyệt của mọi khách).

Lưu những thứ sau thì phải nhập lại mật khẩu của chính bạn, để người ngồi vào trình duyệt bạn đang mở không làm được: tài khoản, vai trò, quyền, cài đặt gửi thư,
khoá tin cậy, đăng ký dịch vụ ngoài hoặc đổi khoá và địa chỉ của dịch vụ, nội dung của khối HTML thô. Mỗi phút được thử sáu lần, tính chung; quá số đó
form giữ nguyên nội dung bạn đã nhập và báo phải chờ bao lâu.

| Vai trò có sẵn | Làm được gì | Dành cho |
|---|---|---|
| Administrator | Mọi thứ | Chủ site; càng ít người càng tốt |
| Group only View | Xem, không sửa | Kế toán, người theo dõi |
| Content Manager | Thông tin cửa hàng và thư viện tệp | Người đăng nội dung; thêm quyền khi cần |

- Mỗi người một tài khoản. Dùng chung thì nhật ký không cho biết ai làm.
- Bắt đầu từ ít quyền, thiếu thì thêm. Người chưa được cấp quyền sẽ bị từ chối, và lần bị từ chối được ghi lại.
- Quyền sửa thông tin cửa hàng, cấu hình, thư viện tệp và quyền trả tiền ra chỉ nên cấp cho người bạn tin.
- Có người nghỉ: khoá tài khoản của họ trong **Người dùng** ngay hôm đó, rồi đổi các mật khẩu họ từng biết, như hộp thư hay cổng thanh toán.
<!-- recheck: roles -->

## Theo dõi

| Màn hình | Cho biết |
|---|---|
| Cấu hình hệ thống › Cảnh báo hệ thống | Điều gì đang sai trên site |
| Cấu hình hệ thống › Nhật ký truy cập | Ai đã sửa gì, lần nào bị từ chối; giữ 365 ngày |
| Cấu hình hệ thống › Đăng nhập sai | Tên và địa chỉ nào đang bị thử; giữ 30 ngày |
