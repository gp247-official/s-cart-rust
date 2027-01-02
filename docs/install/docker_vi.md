# Cài S-Cart bằng Docker

[English](docker.md) · [日本語](docker_ja.md) · [Không dùng Docker (systemd)](systemd_vi.md) · [Chưa biết chọn cách nào?](../getting-started_vi.md)

Một file Compose khởi động mọi thứ một cửa hàng cần trên một máy chủ: web server, tiến trình chạy hàng đợi (worker), bộ lập lịch
(scheduler), PostgreSQL, Redis, và Caddy đứng trước để tự xin và tự gia hạn chứng chỉ HTTPS.

## Cần chuẩn bị

- Máy chủ Linux (x86-64) mà bạn đăng nhập được, có [Docker Engine](https://docs.docker.com/engine/install/) từ bản 25 và plugin
  Compose từ bản 2.24. Hãy đăng nhập bằng `root`, hoặc bằng tài khoản được phép dùng Docker (lệnh `docker ps` chạy không báo lỗi).
- 4 GB RAM và 15 GB đĩa trống. Đó là để **build** image; khi chạy, site cần ít hơn nhiều: khoảng 250 MB RAM lúc rảnh.
- Tên miền có bản ghi `A` trỏ về máy chủ, cổng 80 và 443 đã mở. Đừng thêm bản ghi `AAAA` (IPv6): Docker che địa chỉ của khách dùng
  IPv6, nên giới hạn số lần đăng nhập sai sẽ tính tất cả họ là một người.
- Muốn gửi email: máy chủ gọi ra ngoài được ở cổng 465 hoặc 587. Nhiều nhà cung cấp VPS chặn sẵn, xem
  [cách kiểm và mở cổng](../security/production_vi.md#mở-cổng-gửi-mail).

## Cài đặt

1. Lấy mã nguồn (trong đó có file Compose và các script) và image dựng sẵn.

   ```sh
   git clone https://github.com/gp247-official/s-cart-rust.git s-cart
   cd s-cart
   docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1
   docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.1 s-cart:local
   ```

   Con số là phiên bản; bản mới nhất xem ở [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases).

   Muốn tự build image thì thay hai dòng `docker` bằng lệnh dưới đây. Với máy chủ 2 CPU và 4 GB RAM, bước này mất khoảng 1 giờ, chưa kể thời gian tải.

   ```sh
   docker build -t s-cart:local -f deploy/docker/Dockerfile --build-arg CARGO_JOBS=1 .
   ```

   `CARGO_JOBS=1` giữ cho máy chủ ít RAM không bị thiếu bộ nhớ: cần khoảng 2,8 GB còn trống. Từ 8 GB RAM trở lên thì bỏ phần đó đi, build sẽ nhanh hơn.
   Đừng tự gõ lệnh build khi có cửa hàng khác đang chạy trên cùng máy chủ: thiếu bộ nhớ thì hệ thống sẽ tắt cửa hàng đó.

2. Tạo file cấu hình. Trước hết gõ dòng này, với **tên miền của bạn** thay cho `shop.example.com`:

   ```sh
   SHOP_DOMAIN=shop.example.com
   ```

   Rồi chạy nguyên lệnh dưới đây. File có khoá và mật khẩu ngẫu nhiên mới; file đã tồn tại thì không bao giờ bị ghi đè.

   ```sh
   docker run --rm --user "$(id -u):$(id -g)" --env LOG_LEVEL=error --volume "$PWD/deploy/docker:/out" \
     s-cart:local gp247:env-init --url "https://$SHOP_DOMAIN" --output /out/.env
   ```

   Gõ nhầm tên miền thì gõ lại dòng `SHOP_DOMAIN=` cho đúng, rồi sửa cả ba chỗ có địa chỉ trong file. Khoá và mật khẩu giữ nguyên.

   ```sh
   sed -i -e "s|^APP_URL=.*|APP_URL=https://$SHOP_DOMAIN|" -e "s|^SCART_SITE_ADDRESS=.*|SCART_SITE_ADDRESS=https://$SHOP_DOMAIN|" \
     -e "s|^MAIL_FROM_ADDRESS=.*|MAIL_FROM_ADDRESS=no-reply@$SHOP_DOMAIN|" deploy/docker/.env
   ```

   **Chép `deploy/docker/.env` ra một nơi an toàn ngoài máy chủ.** Mất các khoá trong đó thì không đọc lại được mật khẩu và token đã
   lưu trong database.

3. Kiểm tra máy chủ, cài đặt, rồi khởi động. Địa chỉ email là nơi nhận link đặt lại mật khẩu.

   ```sh
   cd deploy/docker
   docker compose run --rm web gp247:install --check
   docker compose run --rm web gp247:install --admin-email you@example.com
   docker compose up -d --wait
   ```

   Lệnh thứ hai hỏi xác nhận, sau đó in mật khẩu quản trị **một lần duy nhất**; tên đăng nhập là `admin`. Muốn tự đặt mật khẩu
   thì chạy lệnh này thay cho lệnh thứ hai. Nó hỏi mật khẩu hai lần, và màn hình không hiện gì trong lúc bạn gõ.

   ```sh
   docker compose run --rm web gp247:install --admin-email you@example.com --admin-password-stdin
   ```

   Sau này lỡ mất mật khẩu thì không phải cài lại: `docker compose exec web s-cart gp247:admin-password admin` tạo mật khẩu mới.

   Site mới có sẵn trang chủ, trang Giới thiệu, menu và banner mẫu để bạn sửa trong trang quản trị. Muốn bắt đầu với
   site trống thì thêm `--no-sample-content`.

   Khi không có terminal (script, CI, `docker compose exec -T`, hoặc mật khẩu đưa vào `--admin-password-stdin` qua pipe) thì không ai
   trả lời được, nên lệnh dừng với `confirmation_required`. Trường hợp đó thêm `--force`: cờ này chỉ bỏ câu hỏi, và vẫn không bao giờ
   cài lại site đã cài.

4. Mở `https://shop.example.com/gp247_admin` và đăng nhập. Thấy gì bất thường thì chạy lệnh kiểm tra:

   ```sh
   docker compose exec web s-cart gp247:doctor
   ```

   **Bật cách thanh toán trước khi bán.** Shop mới chưa bật cách nào, nên khách chưa đặt hàng được. Trong trang quản trị, mở **Tiện ích mở rộng** và bấm
   **Kích hoạt** ở dòng `CashPayment` (trả tiền khi nhận hàng), hoặc chạy:

   ```sh
   docker compose exec web s-cart gp247:ext-enable plugin CashPayment
   ```

   Trước khi mở bán, hãy đi hết [danh sách việc cần làm](../security/index_vi.md#danh-sách-việc-cần-làm) của sổ tay bảo mật.

Mọi lệnh bên dưới đều chạy trong thư mục `deploy/docker`.

### Chạy thử trên máy của bạn

Ở bước 2, bỏ qua dòng `SHOP_DOMAIN=` và ghi `--url http://localhost:8080` trong lệnh sau đó. Site sẽ chạy ở địa chỉ đó, không có HTTPS; trang quản trị ở `http://localhost:8080/gp247_admin`. Trên
Windows, chạy các lệnh trong WSL (ví dụ Ubuntu), không phải PowerShell. Vẫn phải build một lần như trên máy chủ. Nếu cổng 443 đang bận, đặt
`SCART_HTTPS_PORT=127.0.0.1:8443` trong `.env`.

## Cấu hình

Nằm trong `deploy/docker/.env`. Sửa xong thì chạy `docker compose up -d --wait`.

| Biến | Ý nghĩa |
|---|---|
| `APP_URL` | Địa chỉ của site |
| `APP_KEY`, `GP247_SECRET_KEY` | Khoá của riêng site này. Đừng chia sẻ; chỉ đổi khi có lý do, theo [trình tự này](../security/keys-and-accounts_vi.md#đổi-khoá) |
| `SCART_SITE_ADDRESS` | Các địa chỉ Caddy phục vụ, không kèm cổng. Nhiều tên miền thì cách nhau bằng dấu phẩy và dấu cách. Mỗi tên phải là tên trong `APP_URL` hoặc tên miền của một cửa hàng; tên khác sẽ nhận lỗi 400. `www.` cũng vậy: hãy chuyển hướng nó về địa chỉ cửa hàng ở nhà cung cấp tên miền |
| `SCART_HTTP_PORT`, `SCART_HTTPS_PORT` | Cổng trên máy chủ này, mặc định 80 và 443. Viết `127.0.0.1:8080` thì chỉ chính máy chủ gọi được cổng đó. Thiếu `127.0.0.1`, cổng mở ra Internet kể cả khi tường lửa như ufw đang chặn, vì Docker đi vòng qua tường lửa |
| `SCART_DB_PASSWORD` | Mật khẩu database. Chỉ có tác dụng lúc database được tạo lần đầu; đổi ở đây về sau chỉ làm site không vào được database |
| `SCART_REDIS_PASSWORD` | Mật khẩu Redis |
| `SCART_REDIS_MEMORY` | RAM cho bản lưu tạm của nội dung trang, mặc định `512mb`. Khi đầy, những mục lâu không dùng nhất bị bỏ trước. Redis không giữ gì khác: khi nó tắt, trang chậm hơn nhưng mọi chức năng vẫn chạy |
| `SCART_INSTANCE`, `SCART_NETWORK` | Xem [Nhiều site trên một máy chủ](#nhiều-site-trên-một-máy-chủ) |
| `SCART_UPSTREAM_PROXIES` | Xem [Đứng sau Cloudflare hoặc proxy khác](#đứng-sau-cloudflare-hoặc-proxy-khác) |
| `MAIL_MAILER` | `log` là không gửi gì. Đơn giản nhất là dùng SMTP: giữ nguyên dòng này và điền ở trang Email & SMTP của khu quản trị (`gp247_admin/config/email`). Muốn gửi qua [Resend](https://resend.com): `resend`, kèm `RESEND_API_KEY` |
| `MAIL_FROM_ADDRESS`, `MAIL_FROM_NAME` | Người gửi của email, trừ khi trang quản trị đặt người khác. Site mới bắt đầu bằng `no-reply@` và tên miền của site |
| `SESSION_ENCRYPT` | Site mới là `true`: không đọc được tên, địa chỉ, giỏ hàng của khách trong database. Đổi giá trị này sẽ đăng xuất mọi người và làm trống giỏ của khách chưa đăng nhập |
| `APP_PREVIOUS_KEYS`, `GP247_SECRET_PREVIOUS_KEY` | Chỉ dùng khi phải thay khoá: ghi khoá cũ vào đây để vẫn đọc được những gì nó đã mã hoá. Sau đó chạy `gp247:secret-rotate --execute` (thiếu `--execute` thì lệnh chỉ cho xem trước), khi lệnh báo đã xong mới bỏ `GP247_SECRET_PREVIOUS_KEY` |
| `GP247_LOGIN_THROTTLE`, `GP247_LOGIN_IP_THROTTLE`, `GP247_LOGIN_ACCOUNT_THROTTLE` | Số lần thử đăng nhập và số phút: một tài khoản từ một địa chỉ (`5,1`), một địa chỉ (`20,1`), một tài khoản từ mọi nơi (`30,15`) |
| `GP247_SESSIONS_PER_MINUTE` | Số khách mới mà một địa chỉ mạng được mở mỗi phút, mặc định `120`, `0` là không giới hạn. Quá số đó trang vẫn mở, nhưng giỏ hàng của khách mới không được giữ. Tăng lên khi nhiều khách cùng vào từ một địa chỉ |
| `LOG_LEVEL` | Mức chi tiết của nhật ký máy chủ. Site mới là `warning`; `info` và `debug` chỉ nên bật khi đang tìm lỗi |
| `GP247_ADMIN_PREFIX` | Đường dẫn của trang quản trị, mặc định `gp247_admin`. Muốn đổi thì thêm dòng này trước khi cài: quyền của nhân viên được ghi theo đường dẫn đó |
| `GP247_SMTP_SUBSTORE_PRIVATE_NETWORK` | `true` cho phép người quản lý các cửa hàng khác gửi qua máy chủ mail trong mạng riêng của bạn. Mặc định tắt |
| `GP247_LIBRARY_API`, `GP247_API_LICENSE` | `GP247_LIBRARY_API=off` tắt thư viện tiện ích. `GP247_API_LICENSE` kết nối site với thư viện mà không cần vào trang quản trị |

<!-- recheck: settings -->

Site luôn chạy ở chế độ production và tắt debug, dù file này ghi gì. Giá trị có ký tự `$` thì đặt trong dấu nháy đơn.

Header bảo mật (ngăn website khác nhúng trang của bạn để lừa khách bấm, chỉ dùng HTTPS, …) được chọn trong trang quản trị ở Cấu hình hệ thống › Header bảo mật; `GP247_SECURITY_HEADERS=0` tắt toàn bộ khi khẩn cấp. Xem [Header bảo mật](../security/headers_vi.md).

Nhật ký thao tác (Cấu hình hệ thống › Nhật ký truy cập) lưu ai đã đổi gì trong trang quản trị và những lần bị từ chối, trong 365 ngày; lần đăng nhập sai (Cấu hình hệ thống › Đăng nhập sai) lưu 30 ngày. Mỗi ngày bộ lập lịch **xoá hẳn** dòng cũ hơn, nên hãy sao lưu cơ sở dữ liệu nếu cần giữ lâu hơn. `GP247_ADMIN_LOG_KEEP_DAYS` (ít nhất 90) và `GP247_LOGIN_FAILURE_KEEP_DAYS` đổi thời hạn, `GP247_ADMIN_LOG=0` tắt nhật ký thao tác. Dữ liệu khách hàng do quản trị viên nhập (tên, địa chỉ, email) có trong nhật ký; mật khẩu và khoá thì không bao giờ, và `GP247_ADMIN_LOG_EXCEPT=truong1,truong2` che thêm trường.

Thông báo (chuông trong trang quản trị) cũng được xoá: 90 ngày sau khi đã đọc, và muộn nhất sau 365 ngày; `GP247_NOTICE_READ_KEEP_DAYS` và `GP247_NOTICE_KEEP_DAYS` đổi thời hạn (ít nhất 7).

Giao diện và plugin khai báo do bạn cài thêm chạy tách khỏi site, trong tiến trình riêng: gói hỏng chỉ mất trang của nó, cửa hàng vẫn chạy. Tiến trình chỉ mở khi có trang cần, tối đa mỗi CPU một tiến trình (`GP247_THEME_WORKERS`), và tự tắt sau năm phút không có việc; khoảng 30 MB RAM mỗi tiến trình và tối đa `GP247_THEME_MEMORY_MB` (128, cộng tới 64 MB cho trang lồng nhiều tầng). `gp247:doctor` cho biết chúng có chạy được không, ở mục `template_sandbox`.

Chuông biết có đơn mới trong vòng hai giây nhờ một kết nối trang giữ mở (`<admin>/notice/stream`, server-sent events). Caddy và nginx cấu hình như ở đây chuyển tiếp được; proxy hoặc CDN khác không được gom đệm phản hồi loại `text/event-stream`, cũng không được đóng kết nối mới im lặng 15 giây. Nếu có, chuông chuyển sang hỏi lại mỗi phút một lần. Chuông nghỉ khi không ai chạm vào trang trong một nửa `SESSION_LIFETIME`, nhiều nhất một giờ, để trang bỏ quên không giữ quản trị viên đăng nhập mãi.

**Cảnh báo hệ thống** (Cấu hình hệ thống › Cảnh báo hệ thống, chỉ Administrator xem được) cho biết site tự kiểm tra thấy gì: thiếu HTTPS, proxy chưa khai, dấu hiệu dò mật khẩu, tiến trình nền đã dừng, bí mật không đọc được… Bộ lập lịch kiểm tra mỗi năm phút; lệnh `gp247:doctor` chạy đúng các kiểm tra đó. Làm mới bộ nhớ đệm của site ở Cấu hình hệ thống › Hiệu năng & Cache; không thao tác nào ở đó làm ai bị đăng xuất.

**Tìm kiếm sản phẩm** tự theo kịp danh mục: worker lập chỉ mục những gì bạn lưu, và mỗi giờ scheduler làm lại những gì bị lỗi. `docker compose exec web s-cart gp247:shop-search-index --status` cho biết còn bao nhiêu sản phẩm đang chờ; không có `--status` thì lệnh dựng lại chỉ mục, trong lúc đó khách vẫn tìm bằng chỉ mục cũ.

### Tệp ở gốc địa chỉ (`ads.txt`, tệp xác minh, `favicon.ico`)

Đặt tệp vào thư mục `public` của mã nguồn, rồi chạy `docker compose build` và `docker compose up -d --wait`. Tệp `public/ads.txt` có địa chỉ
`/ads.txt`; `git pull` không đụng tới tệp bạn thêm. Tên chỉ gồm chữ không dấu, số, dấu chấm, gạch ngang và gạch dưới. Mọi cửa hàng của site dùng chung tệp này.
Riêng `robots.txt` và sitemap do site tự tạo: sửa trong trang quản trị, ở SEO › Meta & JSON-LD và SEO › Sitemap.xml.

## Cập nhật

Cửa hàng vẫn mở trong lúc cập nhật. Bản mới chạy lên bên cạnh bản cũ, khách được chuyển sang, không ai thấy trang lỗi. Cập nhật chỉ
thêm những gì bản mới cần và giữ nguyên mọi thứ bạn đã sửa.

```sh
git pull
docker pull ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2
docker tag ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2 s-cart:new
sh site.sh upgrade --image s-cart:new
```

Thay số của bản mới ở cả hai dòng `docker`. Muốn build ngay trên máy chủ này thì chạy `git pull`, rồi `sh site.sh upgrade`.

Script lo phần còn lại theo thứ tự: build bản mới nếu bạn không đưa image, hỏi bản mới sẽ thay đổi gì, sao lưu database, cập nhật dữ liệu, mở thử trang chủ
của bản mới cho chắc, rồi mới chuyển khách sang. Phần build lâu như lúc cài; phần còn lại mất vài phút. Trong lúc đó có thêm một web
server chạy, tốn thêm khoảng 150 MB RAM.

Khi build trên máy chủ có dưới 8 GB RAM, script dịch từng phần một; còn quá ít bộ nhớ trống thì nó không build gì và báo cho bạn. Khi đó hãy build trên máy khác
rồi gửi image sang, cách này cũng đỡ việc cho cửa hàng:

```sh
docker save s-cart:local | gzip | ssh you@server 'gunzip | docker load && docker tag s-cart:local s-cart:new'
```

và trên máy chủ chạy `sh site.sh upgrade --image s-cart:new`.

- **Khi có lỗi**, script dừng và cho biết phải làm gì. Khách vẫn ở bản đang chạy tốt. Nếu bị ngắt giữa chừng, ví dụ mất kết nối, chạy
  lại đúng lệnh đó: nó làm tiếp từ chỗ dở.
- **Bản sao lưu** nằm ở `deploy/docker/backups`, được tạo khi cấu trúc bảng thay đổi. Script không bao giờ xoá, nên bạn tự dọn bản cũ.
  Trong đó chỉ có database; ảnh và cấu hình xem ở [Sao lưu](#sao-lưu).
- **Khi bản mới phải xoá một phần dữ liệu cũ**, script dừng trước khi thay đổi bất cứ gì và cho biết sẽ mất gì. Lần cập nhật như vậy không quay lại
  được nếu không có bản sao lưu. Nếu chấp nhận, chạy `sh site.sh upgrade --accept-breaking`. Nếu sau đó nó
  bị lỗi, hãy lấy bản đã sửa rồi chạy lại script với bản đó, hoặc
  [khôi phục bản sao lưu](#khôi-phục-bản-sao-lưu-của-lần-cập-nhật).
- Quản trị viên đang mở trang đúng lúc đó có thể phải tải lại trang một lần.

Nếu script báo cấu hình của PostgreSQL, Redis hoặc Caddy cũng thay đổi, hãy chạy lệnh nó hiện ra vào giờ vắng khách: khi đó cửa hàng
ngừng vài giây.

Hãy dùng `site.sh` thay cho các lệnh bên trong nó. Đừng tự chạy `migrate` hay `migrate:fresh`: chúng không đòi bản sao lưu, và lệnh thứ
hai xoá toàn bộ cửa hàng.

Trang không hiện được trong khung trên tên miền khác. Nếu bạn cần nhúng cửa hàng ở nơi khác, xem [khi nào nên tắt header](../security/headers_vi.md#khi-nào-nên-tắt).

### Quay lại bản trước

```sh
sh site.sh rollback
```

Trong vòng một phút, khách được đưa về bản trước mà không thấy trang lỗi. Dữ liệu giữ nguyên, gồm cả đơn hàng phát sinh từ lúc cập nhật; bản
trước chạy được với dữ liệu đó. Bạn quay lại được một bản, một lần, và không quay lại được sau lần cập nhật đã bỏ dữ liệu. `sh site.sh
status` cho biết còn đường quay lại không.

### Bản vá bảo mật giữa hai phiên bản

PostgreSQL, Redis, Caddy và thư viện hệ thống có bản vá riêng. Mỗi tháng một lần, và mỗi khi một trong số đó công bố bản vá bảo mật, hãy
chạy vào giờ vắng khách:

```sh
sh site.sh upgrade
docker compose pull --ignore-buildable
docker compose up -d --wait
```

Lệnh đầu dựng lại S-Cart trên thư viện hệ thống đã vá mà không làm gián đoạn cửa hàng; lệnh cuối khởi động lại PostgreSQL, Redis và
Caddy, mất vài giây. Lệnh `docker compose up --build` là chưa đủ vì nó giữ image gốc cũ. Muốn biết đang chạy bản nào,
dùng `docker compose exec postgres postgres --version` và `docker compose exec proxy caddy version`. Image cũ sẽ chiếm chỗ; `docker image prune` xoá những image không còn dùng.

PostgreSQL giữ ở bản 17. Bản chính mới hơn không đọc được file cũ, nên đừng đổi số này trong `compose.yaml` nếu chưa chuyển dữ liệu
bằng file dump.

## Sao lưu

Khi cập nhật có đổi bảng, database được sao lưu trước, nhưng nằm cùng máy chủ và không gồm ảnh, cấu hình. Bản đó không thay được bản
sao lưu của bạn, và S-Cart không tạo bản nào khác. Các lệnh sau gom mọi thứ vào một thư mục chỉ bạn đọc được. Hãy chép thư mục đó sang máy khác và đừng đưa vào
Git: trong đó có dữ liệu khách hàng và các khoá của site. Bản sao không gồm phiên đăng nhập: khôi phục xong, mọi người đăng nhập lại.

```sh
(
set -e
umask 077
dir=~/s-cart-backup/$(date +%Y-%m-%d-%H%M%S)
mkdir -p "$dir"
docker compose exec -T postgres pg_dump --username=scart --format=custom --exclude-table-data=sessions --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --create --gzip --directory /app storage public/data > "$dir/files.tar.gz"
cp .env "$dir/settings.env"
docker compose exec -T postgres pg_restore --list < "$dir/database.dump" > /dev/null && echo "Backup made: $dir"
)
```

Không thấy dòng "Backup made" thì bản sao lưu hỏng: đọc lỗi phía trên rồi làm lại. Mỗi lần chạy tạo một thư mục mới mang ngày giờ, nên không đè lên bản cũ;
bạn tự xoá bản quá cũ.

Muốn chạy mỗi đêm, lưu các lệnh trên vào file `~/s-cart-backup.sh`, với dòng đầu là lệnh `cd` tới thư mục `deploy/docker` của bạn, rồi thêm dòng này bằng `crontab -e`:

```text
30 2 * * * sh ~/s-cart-backup.sh
```

Để khôi phục lên máy chủ mới: build image của **cùng phiên bản hoặc mới hơn**, đặt lại file cấu hình vào `deploy/docker/.env`, rồi chạy các lệnh sau
trước khi cài bất cứ thứ gì. Dòng đầu là thư mục của bản sao lưu bạn chọn:

```sh
dir=~/s-cart-backup/2026-12-27-023000
docker compose up -d --wait postgres
docker compose exec -T postgres pg_restore --username=scart --dbname=scart --exit-on-error < "$dir/database.dump"
docker compose run --rm -T --no-deps --entrypoint tar web --extract --gzip --directory /app < "$dir/files.tar.gz"
docker compose run --rm web gp247:update
docker compose up -d --wait
```

Hãy thử khôi phục một lần trước khi thật sự cần tới.

> **Nguy hiểm:** `docker compose down` giữ dữ liệu, nhưng `docker compose down -v` và `docker volume prune -a` **xoá toàn bộ cửa
> hàng**. Không gì lấy lại được ngoài bản sao lưu.

### Khôi phục bản sao lưu của lần cập nhật

Chỉ dùng khi một lần cập nhật đã bỏ dữ liệu rồi bị lỗi, nên script từ chối `rollback`. **Mọi việc xảy ra trong cửa hàng từ lúc cập
nhật sẽ mất: đơn hàng, khách hàng, chỉnh sửa.** Nếu lấy được bản đã sửa thì hãy dùng bản đó thay vì cách này. Cửa hàng đóng trong lúc
chạy các lệnh.

Bản sao lưu và phiên bản đi cùng nó được ghi trong `.upgrade`. Trước hết hãy kiểm bản sao lưu còn đọc được, khi cửa hàng vẫn đang mở;
không thấy câu trả lời thì dừng ở đây:

```sh
docker compose exec -T postgres pg_restore --list < "$(cat .upgrade/backup)" > /dev/null && echo "The backup can be read."
```

Sau đó:

```sh
docker compose --profile upgrade stop web web-next worker scheduler
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart RENAME TO scart_before_restore'
docker compose exec -T --user postgres postgres createdb --owner=scart --encoding=UTF8 --template=template0 scart
docker compose exec -T postgres pg_restore --username=scart --dbname=scart --exit-on-error < "$(cat .upgrade/backup)"
docker tag "$(cat .upgrade/backup_of)" s-cart:local
rm -rf .upgrade switch/next
docker compose up -d --wait
```

Chạy lần lượt từng lệnh, thấy lỗi thì dừng.

Nếu chính lệnh khôi phục báo lỗi, cửa hàng vẫn chạy tiếp được như trước đó. Chưa mất gì cả:

```sh
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart RENAME TO scart_failed_restore'
docker compose exec -T --user postgres postgres psql --command='ALTER DATABASE scart_before_restore RENAME TO scart'
docker compose start web worker scheduler
```

Nếu lúc bạn dừng cửa hàng `web-next` cũng đang chạy (`sh site.sh status` nêu một lần cập nhật bị ngắt), chạy thêm
`docker compose --profile upgrade start web-next`.

Database trước khi khôi phục vẫn nằm trên máy chủ với tên `scart_before_restore`; hãy tìm ở đó các đơn đặt trong lúc ấy, và tự xoá
khi không cần nữa. Nếu `SCART_INSTANCE` không phải `local`, thay `local` ở trên bằng giá trị đó.

## Nhiều site trên một máy chủ

Mỗi site có một bản mã nguồn và một file `.env` riêng, với các giá trị dưới đây khác nhau. Hãy đặt trước khi cài: đổi `SCART_INSTANCE`
về sau thì site khởi động trống trơn, còn dữ liệu nằm lại dưới tên cũ.

```sh
SCART_INSTANCE=second-shop
SCART_NETWORK=172.30.48
SCART_HTTP_PORT=127.0.0.1:8082
SCART_HTTPS_PORT=127.0.0.1:8445
```

Sau đó build image riêng của site đó bằng `docker compose build`. Mỗi site có image riêng, nên cập nhật cửa hàng này không ảnh hưởng
cửa hàng khác. Tính khoảng 250 MB RAM cho mỗi site, nhiều hơn khi đông khách.

Chỉ một chương trình dùng được cổng 80 và 443, nên cần một proxy của bạn đứng trước và chuyển từng tên miền về đúng site, như mục sau.
Với nginx, bắt đầu từ [file mẫu này](../../deploy/systemd/nginx.conf.example): ghi cổng của site (`127.0.0.1:8082`) vào `upstream`
thay cho dòng `include`, và bỏ khối `/build/`.

## Đứng sau Cloudflare hoặc proxy khác

Caddy không tin ai về việc khách là ai, trừ khi bạn khai các proxy đứng trước nó. Không khai thì mọi khách đều trông như đến từ
proxy, và vài lần đăng nhập sai sẽ chặn tất cả mọi người. Nếu trang mất giao diện và trình duyệt báo "mixed content", hoặc link bắt đầu
bằng `http://`, thì cũng là do thiếu danh sách này hoặc thiếu `X-Forwarded-Proto`.

- **Cloudflare**: đặt `SCART_UPSTREAM_PROXIES` bằng [danh sách địa chỉ của Cloudflare](https://www.cloudflare.com/ips/), cách nhau bằng
  dấu cách và đặt trong dấu nháy kép; chọn chế độ mã hoá "Full (strict)".
- **Proxy trên chính máy chủ này**: gắn các cổng vào `127.0.0.1` như trên, rồi đặt `SCART_UPSTREAM_PROXIES` bằng địa chỉ đầu tiên của
  `SCART_NETWORK` (`172.30.47.1` nếu bạn không đổi). `SCART_SITE_ADDRESS` ghi `http://shop.example.com`, còn `APP_URL` vẫn là `https://`.
  Proxy phải giữ nguyên `Host` và tự đặt `X-Forwarded-For`, `X-Forwarded-Proto`.
- **Cả hai, Cloudflare đứng trước proxy của bạn**: khai đủ mọi lớp, ví dụ
  `SCART_UPSTREAM_PROXIES="172.30.47.1 173.245.48.0/20 103.21.244.0/22"` và tiếp tục với các địa chỉ còn lại của Cloudflare.

Chỉ khai proxy do bạn quản lý hoặc tin tưởng. Ai có trong danh sách thì giả làm khách nào cũng được.

## Lệnh hằng ngày

```sh
docker compose ps                      # mọi dịch vụ phải "healthy"
docker compose logs --since 1h web     # hoặc: worker, scheduler, proxy, postgres, redis
docker compose exec web s-cart gp247:doctor
docker compose exec web s-cart gp247:admin-password admin
docker compose stop                    # chờ việc đang chạy xong, tối đa 4 phút
docker compose up -d --wait
```

| Bạn thấy | Cách xử lý |
|---|---|
| "This site is not installed yet" | Chạy `gp247:install` (bước 3). Trang này tự biến mất |
| `create the settings file with gp247:env-init first` hoặc `.env not found` | Làm bước 2, và chạy lệnh trong `deploy/docker` |
| Trình duyệt cảnh báo chứng chỉ | Tên miền chưa trỏ về máy chủ, hoặc cổng 80 / 443 bị chặn. `docker compose logs proxy` cho biết nguyên nhân |
| `Pool overlaps with other one on this address space` | Chọn `SCART_NETWORK` khác, ví dụ `172.30.60` |
| Site trống trơn sau một lệnh `docker compose` | Có thể lệnh chạy ở thư mục khác hoặc với `SCART_INSTANCE` khác. Hai file `deploy/compose.dev.yaml` và `compose.test.yaml` dành cho lập trình viên: chúng khởi động database riêng và không đụng tới site. Dừng chúng, rồi chạy `docker compose up -d --wait` trong `deploy/docker` |
| Worker hoặc scheduler "unhealthy" | `docker compose logs worker`, sau đó `docker compose restart worker` |
| Build dừng với `signal: 9, SIGKILL` | Thiếu RAM: build với `CARGO_JOBS=1`, hoặc build trên máy mạnh hơn |
| Cửa hàng ngừng trong lúc build và không tự lên lại | Hệ thống đã tắt nó vì thiếu bộ nhớ. Dừng build xong, chạy `docker compose up -d --wait` |
