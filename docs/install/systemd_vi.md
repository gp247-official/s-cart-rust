# Cài S-Cart không dùng Docker

[English](systemd.md) · [日本語](systemd_ja.md) · [Dùng Docker](docker_vi.md) · [Chưa biết chọn cách nào?](../getting-started_vi.md)

S-Cart là một chương trình duy nhất. systemd chạy nó ba lần: web server, tiến trình chạy hàng đợi (worker) và bộ lập lịch (scheduler).
PostgreSQL giữ dữ liệu, hàng đợi, cache và phiên đăng nhập; nginx lo HTTPS. Cách này nhiều bước hơn Docker nhưng tốn ít tài nguyên hơn.

## Cần chuẩn bị

- Máy chủ Linux (x86-64) có systemd và glibc từ 2.34: Debian 12, Ubuntu 22.04, Rocky Linux 9 trở lên.
- PostgreSQL từ bản 15, nginx và `ca-certificates`. Trên Rocky Linux, xem [bên dưới](#rocky-linux). Trên Debian và Ubuntu: `sudo apt install postgresql nginx ca-certificates`.
  Ubuntu 22.04 có PostgreSQL cũ hơn; hãy thêm [kho PostgreSQL](https://www.postgresql.org/download/linux/ubuntu/).
- Tên miền trỏ về máy chủ, cổng 80 và 443 đã mở.
- Gói cài của phiên bản bạn muốn, từ [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases):

  ```sh
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.1/s-cart-1.0.0-beta.1-linux-amd64.tar.gz
  curl -fLO https://github.com/gp247-official/s-cart-rust/releases/download/s-cart-v1.0.0-beta.1/s-cart-1.0.0-beta.1-linux-amd64.tar.gz.sha256
  ```

  Con số là phiên bản; bản của bạn khác thì đổi trong các lệnh bên dưới. Muốn tự tạo gói: trên một máy có Docker, 4 GB RAM và 15 GB đĩa trống, vào thư mục mã
  nguồn S-Cart rồi chạy hai lệnh sau, và chép gói cùng file `.sha256` lên máy chủ.

  ```sh
  docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
  sh deploy/systemd/bundle.sh
  ```

- Muốn gửi email: máy chủ gọi ra ngoài được ở cổng 465 hoặc 587. Nhiều nhà cung cấp VPS chặn sẵn, xem
  [cách kiểm và mở cổng](../security/production_vi.md#mở-cổng-gửi-mail).

## Rocky Linux

Đã thử trên Rocky Linux 9 có bật SELinux; cứ để SELinux bật. AlmaLinux và Red Hat Enterprise Linux 9 có lẽ cũng làm như vậy, nhưng chưa thử.
Chạy các lệnh này trước những bước tiếp theo:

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

Các lệnh này cài gói, cho S-Cart đăng nhập PostgreSQL bằng mật khẩu, cho nginx nối tới S-Cart (nếu không, SELinux chặn và khách thấy
"502 Bad Gateway"), mở cổng cho khách, và tạo thư mục mà certbot dùng.

## Cài đặt

1. Tạo người dùng và thư mục. Chương trình ở `/opt/s-cart`, dữ liệu ở `/var/lib/s-cart`, cấu hình ở `/etc/s-cart`.

   ```sh
   sudo useradd --system --user-group --home-dir /var/lib/s-cart --shell /usr/sbin/nologin s-cart
   sudo install -d /opt/s-cart/releases
   sudo install -d -o s-cart -g s-cart -m 750 /var/lib/s-cart /var/lib/s-cart/storage /var/lib/s-cart/media
   sudo install -d -g s-cart -m 750 /etc/s-cart
   ```

2. Giải nén gói cài, rồi liên kết dữ liệu và cấu hình vào đó.

   ```sh
   sha256sum --check s-cart-1.0.0-beta.1-linux-amd64.tar.gz.sha256
   sudo tar --extract --gzip --file s-cart-1.0.0-beta.1-linux-amd64.tar.gz --directory /opt/s-cart/releases
   cd /opt/s-cart/releases/s-cart-1.0.0-beta.1
   sudo ln -s /var/lib/s-cart/storage storage
   sudo ln -s /var/lib/s-cart/media public/data
   sudo ln -s /etc/s-cart/s-cart.env .env
   sudo ln -sfn /opt/s-cart/releases/s-cart-1.0.0-beta.1 /opt/s-cart/current
   ```

3. Tạo file cấu hình với khoá và mật khẩu database ngẫu nhiên mới. Trước hết gõ dòng này, với **tên miền của bạn** thay cho `shop.example.com`:

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   Rồi chạy nguyên các lệnh dưới đây. File đã tồn tại thì không bao giờ bị ghi đè.

   ```sh
   cd /opt/s-cart/current
   sudo env LOG_LEVEL=error ./s-cart gp247:env-init --target systemd --url "https://$SHOP_DOMAIN" --output /etc/s-cart/s-cart.env
   sudo chown root:s-cart /etc/s-cart/s-cart.env
   sudo chmod 640 /etc/s-cart/s-cart.env
   ```

   Gõ nhầm tên miền thì gõ lại dòng `SHOP_DOMAIN=` cho đúng, rồi sửa cả hai chỗ có địa chỉ trong file. Khoá và mật khẩu giữ nguyên.

   ```sh
   sudo sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" /etc/s-cart/s-cart.env
   ```

   **Chép file này ra một nơi an toàn ngoài máy chủ.** Mất các khoá trong đó thì không đọc lại được mật khẩu và token đã lưu trong
   database.

4. Tạo database với mật khẩu lấy từ file đó.

   ```sh
   sudo sed -n "s|^DATABASE_URL=postgres://scart:\(.*\)@.*|CREATE ROLE scart LOGIN PASSWORD '\1';|p" /etc/s-cart/s-cart.env \
     | sudo -u postgres psql
   sudo -u postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
   ```

5. Kiểm tra máy chủ, rồi cài đặt. Địa chỉ email là nơi nhận link đặt lại mật khẩu.

   ```sh
   sudo -u s-cart ./s-cart gp247:install --check
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com
   ```

   Lệnh thứ hai hỏi xác nhận, sau đó in mật khẩu quản trị **một lần duy nhất**; tên đăng nhập là `admin`. Muốn tự đặt mật khẩu
   thì chạy lệnh này thay cho lệnh thứ hai. Nó hỏi mật khẩu hai lần, và màn hình không hiện gì trong lúc bạn gõ.

   ```sh
   sudo -u s-cart ./s-cart gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   Sau này lỡ mất mật khẩu thì không phải cài lại: `sudo -u s-cart ./s-cart gp247:admin-password admin` tạo mật khẩu mới.

   Site mới có sẵn trang chủ, trang Giới thiệu, menu và banner mẫu để bạn sửa trong trang quản trị. Muốn bắt đầu với
   site trống thì thêm `--no-sample-content`.

   Khi không có terminal (script, CI, hoặc mật khẩu đưa vào `--admin-password-stdin` qua pipe) thì không ai
   trả lời được, nên lệnh dừng với `confirmation_required`. Trường hợp đó thêm `--force`: cờ này chỉ bỏ câu hỏi, và vẫn không bao giờ
   cài lại site đã cài.

6. Khởi động site, ngay bây giờ và mỗi khi máy chủ khởi động.

   ```sh
   sudo cp deploy/*.service deploy/*.target /etc/systemd/system/
   sudo systemctl daemon-reload
   sudo systemctl enable --now s-cart.target
   ```

7. Đặt nginx đứng trước. Trước hết xin chứng chỉ. Cách dưới đây dành cho Debian và Ubuntu; hệ điều hành khác thì xem [certbot](https://certbot.eff.org/).
   Certbot hỏi email của bạn và hỏi bạn có đồng ý điều khoản của Let's Encrypt không. Sau đó nó tự gia hạn chứng chỉ.

   ```sh
   sudo apt install certbot
   sudo certbot certonly --webroot --webroot-path /var/www/html --domain shop.example.com --deploy-hook "systemctl reload nginx"
   ```

   Rồi thay tên miền trong file mẫu, cả ở đường dẫn chứng chỉ.

   ```sh
   echo 'server 127.0.0.1:8000 max_fails=0; server 127.0.0.1:8001 max_fails=0 backup;' | sudo tee /etc/nginx/s-cart-upstream
   sudo cp deploy/nginx.conf.example /etc/nginx/conf.d/s-cart.conf
   sudo nano /etc/nginx/conf.d/s-cart.conf
   sudo nginx -t && sudo systemctl reload nginx
   ```

   Nếu dùng cấu hình của riêng bạn, hãy giữ dòng `proxy_set_header X-Forwarded-Host $host;`. Tên miền quyết định cửa hàng nào được hiển
   thị; thiếu dòng này thì khách tự chọn được cửa hàng.

8. Mở `https://shop.example.com/gp247_admin` và đăng nhập. Thấy gì bất thường thì chạy lệnh kiểm tra. Worker và scheduler báo về lần đầu
   sau khoảng một phút.

   ```sh
   sudo -u s-cart ./s-cart gp247:doctor
   ```

   **Bật cách thanh toán trước khi bán.** Shop mới chưa bật cách nào, nên khách chưa đặt hàng được. Trong trang quản trị, mở **Tiện ích mở rộng** và bấm
   **Kích hoạt** ở dòng `CashPayment` (trả tiền khi nhận hàng), hoặc chạy:

   ```sh
   sudo -u s-cart ./s-cart gp247:ext-enable plugin CashPayment
   ```

   Trước khi mở bán, hãy đi hết [danh sách việc cần làm](../security/index_vi.md#danh-sách-việc-cần-làm) của sổ tay bảo mật.

Mọi lệnh `gp247:` đều phải chạy bằng người dùng `s-cart` và trong `/opt/s-cart/current`, nếu không chương trình không tìm thấy cấu hình.

## Cấu hình

Nằm trong `/etc/s-cart/s-cart.env`. Sửa xong thì chạy `sudo systemctl restart s-cart.target`.

| Biến | Ý nghĩa |
|---|---|
| `APP_ENV`, `APP_DEBUG` | Giữ `production` và `false`. Bật debug là để lộ bí mật cho khách |
| `APP_URL` | Địa chỉ của site. Site chỉ trả lời tên này và tên miền của các cửa hàng; tên khác, kể cả `www.`, nhận lỗi 400. Hãy chuyển hướng `www.` về địa chỉ cửa hàng ở nhà cung cấp tên miền |
| `APP_KEY`, `GP247_SECRET_KEY` | Khoá của riêng site này. Đừng chia sẻ; chỉ đổi khi có lý do, theo [trình tự này](../security/keys-and-accounts_vi.md#đổi-khoá) |
| `DATABASE_URL` | PostgreSQL. Database ở máy khác thì thêm `?sslmode=verify-full` |
| `CACHE_STORE`, `SESSION_DRIVER` | Giữ `database`. Không bao giờ dùng `memory` hay `file`: ba tiến trình phải dùng chung |
| `GP247_CONTENT_CACHE` | Để trống, hoặc `redis` để giữ bản lưu tạm của nội dung trang trong Redis, kèm `REDIS_URL=redis://:mật-khẩu@127.0.0.1:6379`. Khi Redis tắt, trang chậm hơn nhưng mọi chức năng vẫn chạy |
| `GP247_SESSIONS_PER_MINUTE` | Số khách mới mà một địa chỉ mạng được mở mỗi phút, mặc định `120`, `0` là không giới hạn. Quá số đó trang vẫn mở, nhưng giỏ hàng của khách mới không được giữ. Tăng lên khi nhiều khách cùng vào từ một địa chỉ |
| `SERVER_HOST`, `SERVER_PORT` | Nơi web server lắng nghe. Giữ `127.0.0.1`; chỉ nginx được gọi tới |
| `GP247_TRUSTED_PROXIES` | Các proxy được phép nói khách là ai, cách nhau bằng dấu phẩy. Mặc định chỉ có nginx trên máy này |
| `MAIL_MAILER` | `log` là không gửi gì. Đơn giản nhất là dùng SMTP: giữ nguyên dòng này và điền ở trang Email & SMTP của khu quản trị (`gp247_admin/config/email`). Muốn gửi qua [Resend](https://resend.com): `resend`, kèm `RESEND_API_KEY` |
| `MAIL_FROM_ADDRESS`, `MAIL_FROM_NAME` | Người gửi của email, trừ khi trang quản trị đặt người khác. Site mới bắt đầu bằng `no-reply@` và tên miền của site |
| `SESSION_ENCRYPT` | Site mới là `true`: không đọc được tên, địa chỉ, giỏ hàng của khách trong database. Đổi giá trị này sẽ đăng xuất mọi người và làm trống giỏ của khách chưa đăng nhập |
| `APP_PREVIOUS_KEYS`, `GP247_SECRET_PREVIOUS_KEY` | Chỉ dùng khi phải thay khoá: ghi khoá cũ vào đây để vẫn đọc được những gì nó đã mã hoá. Sau đó chạy `gp247:secret-rotate --execute` (thiếu `--execute` thì lệnh chỉ cho xem trước), khi lệnh báo đã xong mới bỏ `GP247_SECRET_PREVIOUS_KEY` |
| `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE` | Số lần thử đăng nhập và số phút: một tài khoản từ một địa chỉ (`5,1`), một địa chỉ (`20,1`), một tài khoản từ mọi nơi (`30,15`) |
| `LOG_LEVEL` | Mức chi tiết của nhật ký máy chủ. Site mới là `warning`; `info` và `debug` chỉ nên bật khi đang tìm lỗi |
| `GP247_ADMIN_PREFIX` | Đường dẫn của trang quản trị, mặc định `gp247_admin`. Muốn đổi thì thêm dòng này trước khi cài: quyền của nhân viên được ghi theo đường dẫn đó |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` cho phép người quản lý các cửa hàng khác gửi qua máy chủ mail trong mạng riêng của bạn. Mặc định tắt |
| `GP247_LIBRARY_API`, `GP247_API_LICENSE` | `GP247_LIBRARY_API=off` tắt thư viện tiện ích. `GP247_API_LICENSE` kết nối site với thư viện mà không cần vào trang quản trị |

<!-- recheck: settings -->

Giá trị có ký tự `$` thì đặt trong dấu nháy đơn. Đứng sau Cloudflare thì cần cho nginx biết địa chỉ thật của khách bằng module `real_ip`.

Header bảo mật (ngăn website khác nhúng trang của bạn để lừa khách bấm, chỉ dùng HTTPS, …) được chọn trong trang quản trị ở Cấu hình hệ thống › Header bảo mật; `GP247_SECURITY_HEADERS=0` tắt toàn bộ khi khẩn cấp. Xem [Header bảo mật](../security/headers_vi.md).

Nhật ký thao tác (Cấu hình hệ thống › Nhật ký truy cập) lưu ai đã đổi gì trong trang quản trị và những lần bị từ chối, trong 365 ngày; lần đăng nhập sai (Cấu hình hệ thống › Đăng nhập sai) lưu 30 ngày. Mỗi ngày bộ lập lịch **xoá hẳn** dòng cũ hơn, nên hãy sao lưu cơ sở dữ liệu nếu cần giữ lâu hơn. `GP247_ADMIN_LOG_KEEP_DAYS` (ít nhất 90) và `GP247_LOGIN_FAILURE_KEEP_DAYS` đổi thời hạn, `GP247_ADMIN_LOG=0` tắt nhật ký thao tác. Dữ liệu khách hàng do quản trị viên nhập (tên, địa chỉ, email) có trong nhật ký; mật khẩu và khoá thì không bao giờ, và `GP247_ADMIN_LOG_EXCEPT=truong1,truong2` che thêm trường.

Thông báo (chuông trong trang quản trị) cũng được xoá: 90 ngày sau khi đã đọc, và muộn nhất sau 365 ngày; `GP247_NOTICE_READ_KEEP_DAYS` và `GP247_NOTICE_KEEP_DAYS` đổi thời hạn (ít nhất 7).

Giao diện và plugin khai báo do bạn cài thêm chạy tách khỏi site, trong tiến trình riêng: gói hỏng chỉ mất trang của nó, cửa hàng vẫn chạy. Tiến trình chỉ mở khi có trang cần, tối đa mỗi CPU một tiến trình (`GP247_THEME_WORKERS`), và tự tắt sau năm phút không có việc; khoảng 30 MB RAM mỗi tiến trình và tối đa `GP247_THEME_MEMORY_MB` (128, cộng tới 64 MB cho trang lồng nhiều tầng). `gp247:doctor` cho biết chúng có chạy được không, ở mục `template_sandbox`.

Chuông biết có đơn mới trong vòng hai giây nhờ một kết nối trang giữ mở (`<admin>/notice/stream`, server-sent events). Caddy và nginx cấu hình như ở đây chuyển tiếp được; proxy hoặc CDN khác không được gom đệm phản hồi loại `text/event-stream`, cũng không được đóng kết nối mới im lặng 15 giây. Nếu có, chuông chuyển sang hỏi lại mỗi phút một lần. Chuông nghỉ khi không ai chạm vào trang trong một nửa `SESSION_LIFETIME`, nhiều nhất một giờ, để trang bỏ quên không giữ quản trị viên đăng nhập mãi.

**Cảnh báo hệ thống** (Cấu hình hệ thống › Cảnh báo hệ thống, chỉ Administrator xem được) cho biết site tự kiểm tra thấy gì: thiếu HTTPS, proxy chưa khai, dấu hiệu dò mật khẩu, tiến trình nền đã dừng, bí mật không đọc được… Bộ lập lịch kiểm tra mỗi năm phút; lệnh `gp247:doctor` chạy đúng các kiểm tra đó. Làm mới bộ nhớ đệm của site ở Cấu hình hệ thống › Hiệu năng & Cache; không thao tác nào ở đó làm ai bị đăng xuất.

**Tìm kiếm sản phẩm** tự theo kịp danh mục: worker lập chỉ mục những gì bạn lưu, và mỗi giờ scheduler làm lại những gì bị lỗi. `sudo -u s-cart ./s-cart gp247:shop-search-index --status` cho biết còn bao nhiêu sản phẩm đang chờ; không có `--status` thì lệnh dựng lại chỉ mục, trong lúc đó khách vẫn tìm bằng chỉ mục cũ.

### Tệp ở gốc địa chỉ (`ads.txt`, tệp xác minh, `favicon.ico`)

Chép tệp vào `/opt/s-cart/current/public`; không cần khởi động lại. Tệp `ads.txt` ở đó có địa chỉ `/ads.txt`. Mỗi bản phát hành có thư mục `public` riêng, nên khi
cập nhật hãy chép tệp sang bản mới. Tên chỉ gồm chữ không dấu, số, dấu chấm, gạch ngang và gạch dưới. Mọi cửa hàng của site dùng chung tệp này.
Riêng `robots.txt` và sitemap do site tự tạo: sửa trong trang quản trị, ở SEO › Meta & JSON-LD và SEO › Sitemap.xml.

## Cập nhật

Cửa hàng vẫn mở trong lúc cập nhật. Bản mới chạy lên bên cạnh bản cũ ở cổng 8001, khách được chuyển sang, không ai thấy trang lỗi. Cập
nhật chỉ thêm những gì bản mới cần và giữ nguyên mọi thứ bạn đã sửa.

Chép tệp nén của bản mới cùng tệp `.sha256` lên máy chủ, lấy script ra khỏi tệp nén rồi chạy:

```sh
sha256sum --check s-cart-1.0.0-beta.2-linux-amd64.tar.gz.sha256
tar --extract --gzip --file s-cart-1.0.0-beta.2-linux-amd64.tar.gz s-cart-1.0.0-beta.2/deploy
sudo sh s-cart-1.0.0-beta.2/deploy/site.sh upgrade s-cart-1.0.0-beta.2-linux-amd64.tar.gz
```

Script lo phần còn lại theo thứ tự: kiểm và giải nén, hỏi bản mới sẽ thay đổi gì, sao lưu database, cập nhật dữ liệu, mở thử trang chủ
của bản mới cho chắc, rồi mới chuyển khách sang. Việc này mất vài phút và tốn thêm khoảng 150 MB RAM.

- **Khi có lỗi**, script dừng và cho biết phải làm gì. Khách vẫn ở bản đang chạy tốt. Nếu bị ngắt giữa chừng, ví dụ mất kết nối, chạy
  lại đúng lệnh đó: nó làm tiếp từ chỗ dở.
- **Bản sao lưu** nằm ở `/var/backups/s-cart`, được tạo khi cấu trúc bảng thay đổi. Script không bao giờ xoá bản sao lưu hay các bản cũ
  trong `/opt/s-cart/releases`, nên bạn tự dọn. Bản sao lưu chỉ có database; ảnh và cấu hình xem ở [Sao lưu](#sao-lưu).
- **Khi bản mới phải xoá một phần dữ liệu cũ**, script dừng trước khi thay đổi bất cứ gì và cho biết sẽ mất gì. Lần cập nhật như vậy không quay lại
  được nếu không có bản sao lưu. Nếu chấp nhận, thêm `--accept-breaking`. Nếu sau đó nó
  bị lỗi, hãy lấy bản đã sửa rồi chạy lại script với bản đó, hoặc
  [khôi phục bản sao lưu](#khôi-phục-bản-sao-lưu-của-lần-cập-nhật).
- **Khi database ở máy khác**, sao lưu ở máy đó rồi thêm `--backup-confirmed`. Script sẽ ghi lại lời xác nhận này.
- Tệp bạn tự thêm vào `public` (`ads.txt`, …) phải chép sang bản mới; script hiện thư mục cũ ở cuối.
- Quản trị viên đang mở trang đúng lúc đó có thể phải tải lại trang một lần.

Đừng tự chạy `migrate` hay `migrate:fresh`: chúng không đòi bản sao lưu, và lệnh thứ hai xoá toàn bộ cửa hàng.

Trang không hiện được trong khung trên tên miền khác. Nếu bạn cần nhúng cửa hàng ở nơi khác, xem [khi nào nên tắt header](../security/headers_vi.md#khi-nào-nên-tắt).

### Quay lại bản trước

```sh
sudo sh /opt/s-cart/current/deploy/site.sh rollback
```

Trong vòng một phút, khách được đưa về bản trước mà không thấy trang lỗi. Dữ liệu giữ nguyên, gồm cả đơn hàng phát sinh từ lúc cập nhật; bản
trước chạy được với dữ liệu đó. Bạn quay lại được một bản, một lần, và không quay lại được sau lần cập nhật đã bỏ dữ liệu. Thay
`rollback` bằng `status` thì script cho biết còn đường quay lại không.

### Bản vá bảo mật của máy chủ

Bản vá bảo mật của chính máy chủ, gồm cả PostgreSQL và nginx, cài như bình thường (`apt upgrade`, hoặc `dnf upgrade` trên Rocky Linux).

## Sao lưu

Khi cập nhật có đổi bảng, database được sao lưu trước, nhưng nằm cùng máy chủ và không gồm ảnh, cấu hình. Bản đó không thay được bản
sao lưu của bạn, và S-Cart không tạo bản nào khác. Các lệnh sau gom mọi thứ vào một thư mục chỉ bạn đọc được. Hãy chép thư mục đó sang máy khác: trong đó có dữ
liệu khách hàng và các khoá của site. Bản sao không gồm phiên đăng nhập: khôi phục xong, mọi người đăng nhập lại.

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

Không thấy dòng "Backup made" thì bản sao lưu hỏng: đọc lỗi phía trên rồi làm lại. Mỗi lần chạy tạo một thư mục mới mang ngày giờ, nên không đè lên bản cũ;
bạn tự xoá bản quá cũ.

Muốn chạy mỗi đêm, lưu các lệnh trên vào file `/root/s-cart-backup.sh` (`sudo nano /root/s-cart-backup.sh`), rồi thêm dòng này bằng `sudo crontab -e`:

```text
30 2 * * * sh /root/s-cart-backup.sh
```

Các bản này do root tạo, nên nằm ở `/root/s-cart-backup` chứ không ở thư mục của bạn. Sáng hôm sau hãy xem đã có chưa:
`sudo ls /root/s-cart-backup`.

Để khôi phục lên máy chủ mới, dùng gói của **cùng phiên bản hoặc mới hơn**: làm bước 1 và 2; chép file cấu hình cũ vào `/etc/s-cart/s-cart.env` rồi chạy hai lệnh
`chown` và `chmod` của bước 3; làm bước 4; rồi thay bước 5 bằng các lệnh sau. Dòng đầu là thư mục của bản sao lưu bạn chọn.
Nếu thư mục đó nằm trong `/root`, chạy `sudo -i` rồi `cd /` trước, vì chỉ root đọc được:

```sh
dir=~/s-cart-backup/2026-12-27-023000
sudo -u postgres pg_restore --dbname=scart --exit-on-error < "$dir/database.dump"
sudo tar --extract --gzip --directory /var/lib/s-cart < "$dir/files.tar.gz"
cd /opt/s-cart/current
sudo -u s-cart ./s-cart gp247:update
```

Làm tiếp từ bước 6. Hãy thử khôi phục một lần trước khi thật sự cần tới.

### Khôi phục bản sao lưu của lần cập nhật

Chỉ dùng khi một lần cập nhật đã bỏ dữ liệu rồi bị lỗi, nên script từ chối `rollback`. **Mọi việc xảy ra trong cửa hàng từ lúc cập
nhật sẽ mất: đơn hàng, khách hàng, chỉnh sửa.** Nếu lấy được bản đã sửa thì hãy dùng bản đó thay vì cách này. Cửa hàng đóng trong lúc
chạy các lệnh.

Bản sao lưu và phiên bản đi cùng nó được ghi trong `/opt/s-cart/.upgrade`. Trước hết hãy kiểm bản sao lưu còn đọc được, khi cửa hàng vẫn đang mở;
không thấy câu trả lời thì dừng ở đây:

```sh
sudo cat "$(sudo cat /opt/s-cart/.upgrade/backup)" | sudo -u postgres pg_restore --list > /dev/null && echo "The backup can be read."
```

Sau đó:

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

Chạy lần lượt từng lệnh, thấy lỗi thì dừng.

Nếu bạn đã cập nhật bằng `--backup-confirmed` thì script không có tệp sao lưu, chỉ có ghi chú về lời xác nhận của bạn. Sau lệnh đầu
(`systemctl stop`), hãy khôi phục bản sao lưu của bạn trên máy chủ database thay cho ba lệnh kế tiếp, rồi làm tiếp từ lệnh `ln -sfn`.

Nếu chính lệnh khôi phục báo lỗi, cửa hàng vẫn chạy tiếp được như trước đó. Chưa mất gì cả:

```sh
sudo -u postgres psql --command='ALTER DATABASE scart RENAME TO scart_failed_restore'
sudo -u postgres psql --command='ALTER DATABASE scart_before_restore RENAME TO scart'
sudo systemctl start s-cart-web s-cart-worker s-cart-scheduler
```

Database trước khi khôi phục vẫn nằm trên máy chủ với tên `scart_before_restore`; hãy tìm ở đó các đơn đặt trong lúc ấy, và tự xoá
khi không cần nữa.

Nếu `SERVER_PORT` trong phần cài đặt không phải 8000, dùng cổng đó thay cho 8000. Nếu `s-cart-web-next` đang chạy lúc bạn dừng nó
(`status` nêu một lần cập nhật bị ngắt), hãy bật lại cả nó khi quay về như cũ.

## Lệnh hằng ngày

```sh
systemctl status 's-cart-*'
sudo journalctl --unit s-cart-web --since "1 hour ago"
sudo systemctl restart s-cart.target      # chờ việc đang chạy xong, tối đa 4 phút
sudo -u s-cart ./s-cart gp247:doctor
sudo -u s-cart ./s-cart gp247:admin-password admin
```

| Bạn thấy | Cách xử lý |
|---|---|
| "This site is not installed yet" | Chạy `gp247:install` (bước 5). Trang này tự biến mất |
| `couldn't connect to database postgres` | Lệnh không chạy trong `/opt/s-cart/current` nên không tìm thấy cấu hình |
| nginx trả "502 Bad Gateway" | Web server không chạy: `sudo journalctl --unit s-cart-web`. Trên Rocky Linux mà nó vẫn chạy: `sudo setsebool -P httpd_can_network_connect on` |
| `gp247:install --check` báo database `unreachable` | Trên Rocky Linux, PostgreSQL chưa nhận mật khẩu cho tới khi bạn thêm dòng của `scart`, xem [Rocky Linux](#rocky-linux) |
| ``version `GLIBC_2.34' not found`` | Máy chủ quá cũ so với gói này; dùng Docker hoặc hệ điều hành mới hơn |
