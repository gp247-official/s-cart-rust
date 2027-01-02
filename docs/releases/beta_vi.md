# Ghi chú phát hành: S-Cart Rust beta

[English](beta.md) · [日本語](beta_ja.md) · [Bắt đầu](../getting-started_vi.md)

**1.0.0-beta.2**, ngày 02/01/2027. Gói cài và mã kiểm SHA-256 ở [trang phát hành](https://github.com/gp247-official/s-cart-rust/releases); image là
`ghcr.io/gp247-official/s-cart-rust:1.0.0-beta.2`. Xây dựng trên Laravel for Rust 0.7.0; đọc được manifest tiện ích phiên bản 1.

## Có gì mới ở 1.0.0-beta.2

**Nếu cửa hàng đang chạy 1.0.0-beta.1, hãy cập nhật sớm:** bản này vá một lỗi bảo mật khi đổi mật khẩu.

- **REST API**: ứng dụng đọc được sản phẩm, cho khách đăng nhập, giữ giỏ hàng và đặt đơn; ERP theo dõi được thay đổi, ghi trạng thái đơn, giá và tồn kho; webhook báo
  cho hệ thống khác khi có thay đổi. [Bắt đầu ở đây](https://github.com/gp247-official/rust-docs/blob/main/api/api-quickstart_vi.md).
- **Máy chủ MCP**: AI agent như Claude tra cứu được trong cửa hàng, và khi bạn cho phép thì sửa được vài việc sau khi cho bạn xem trước.
  [Nối agent](https://github.com/gp247-official/rust-docs/blob/main/mcp/mcp-quickstart_vi.md).
- **Giá đã ẩn thì ẩn hẳn**, kể cả với sản phẩm nằm trong giỏ từ trước khi bạn ẩn giá.
- **Hướng dẫn tiếng Nhật** cho cách cài không dùng Docker, bảo mật và lập trình viên.

Sau khi cài hoặc cập nhật, phần nào đang bật:

| Phần | Ban đầu | Bật tắt ở đâu |
|---|---|---|
| API cho khách xem và khách mua | Bật | Màn **Quản lý API** |
| API cho quản trị viên và ERP | Tắt | Màn **Quản lý API** |
| Đặt đơn qua API | Tắt | Màn **Quản lý API** |
| Máy chủ MCP | Tắt | Màn **MCP Server** |

### Cập nhật từ 1.0.0-beta.1

Làm theo [Cập nhật khi dùng Docker](../install/docker_vi.md#cập-nhật) hoặc [khi không dùng Docker](../install/systemd_vi.md#cập-nhật). Cửa hàng vẫn mở. Xong thì
kiểm hai việc:

- **Sao lưu hằng đêm ở site không dùng Docker.** Hướng dẫn cũ đặt script sao lưu ở chỗ chỉ chạy được nếu bạn đăng nhập bằng root, nên có thể bạn chưa có bản sao lưu
  nào. Hãy xem bản sao lưu có thật không, rồi đặt lại script theo [hướng dẫn mới](../install/systemd_vi.md#sao-lưu).
- **Bạn dùng `compose.yaml` hoặc file service tự viết.** Worker nay chạy bằng `queue:work --queue=default,webhooks`. Thiếu tên thứ hai thì webhook không được gửi.
  Dùng file đi kèm S-Cart thì lần cập nhật tự đổi giúp bạn.

Script cập nhật sẽ nhắc nếu Caddy, Redis hoặc PostgreSQL cần khởi động lại.

## Beta nghĩa là gì

Bản này đủ để chạy một cửa hàng từ đầu tới cuối, nhưng còn mới và framework bên dưới, Laravel for Rust, cũng đang là beta. Bản 1.0 sẽ ra khi Laravel for
Rust lên 1.0.

- **Nên dùng** để thử, hoặc cho một cửa hàng mới, nhỏ, có người rành kỹ thuật hỗ trợ.
- **Chưa nên** giao cho nó một cửa hàng lớn mà bạn không thể tạm dừng.
- Hãy **sao lưu mỗi ngày**. Từ bản này sang bản sau, bạn cập nhật bằng một lệnh.

## Yêu cầu

- Máy chủ Linux x86-64, nên có 2 CPU và 4 GB RAM. Chưa hỗ trợ máy chủ ARM.
- Docker 25 trở lên; hoặc systemd, PostgreSQL 15 trở lên và nginx.
- Site mới. Không có công cụ chuyển dữ liệu từ S-Cart PHP.

## Có gì

- **Cửa hàng**: sản phẩm có tuỳ chọn, danh mục, thương hiệu, tìm kiếm, giỏ hàng, đặt hàng, tài khoản khách, yêu thích, so sánh.
- **Bán hàng**: đơn hàng, tồn kho, lịch sử đơn, sổ thanh toán, yêu cầu thanh toán, thuế.
- **Báo cáo bán hàng**: số đơn mỗi ngày trong một tháng, giá trị đơn mỗi tháng trong 13 tháng, doanh thu đơn hoàn tất theo từng đồng tiền, mười sản phẩm bán chạy
  nhất. Vài số chính hiện ngay ở trang đầu của trang quản trị. Mỗi người chỉ thấy số của cửa hàng và phần việc mình được cấp quyền.
- **Nội dung**: trang, banner, menu, khối bố cục, trình soạn thảo, thư viện tệp, SEO.
- **Trang quản trị** bằng tiếng Anh, tiếng Việt, tiếng Nhật; vai trò và quyền; nhật ký thao tác; cảnh báo hệ thống.
- **Kết nối**: REST API, webhook, máy chủ MCP cho AI agent.
- **Tiện ích mở rộng** cài từ trang quản trị, chỉ nhận gói có chữ ký tin cậy.
- **Cập nhật không phải đóng cửa hàng** và quay lại bản trước bằng một lệnh.

Đi kèm sẵn, bật khi cần:

| Tiện ích | Phiên bản | Để làm gì |
|---|---|---|
| GP247Front | 1.1.1 | Giao diện cửa hàng mặc định |
| Cash payment | 1.0.0 | Trả tiền khi nhận hàng |
| Shipping Standard | 1.0.0 | Phí giao đồng giá, miễn phí từ một mức |
| Vietnam Address | 1.0.0 | Chọn tỉnh thành, phường xã Việt Nam |
| Google reCAPTCHA | 1.0.0 | Chặn robot ở các form |
| Product Rating & Review | 1.0.0 | Khách đánh giá sản phẩm |

## Chưa có

| Chưa có | Trong lúc chờ |
|---|---|
| Sao lưu tự động | Cho lệnh sao lưu chạy mỗi đêm, theo [hướng dẫn cài](../install/docker_vi.md#sao-lưu) |
| Công cụ xuất và xoá dữ liệu cá nhân của khách | Xử lý từng yêu cầu bằng tay; hãy cân nhắc nếu luật nơi bạn bán hàng đòi hỏi |
| Nhiều cửa hàng trên một site | Mỗi cửa hàng cài một site |
| Sàn có nhiều người bán | — |
| Xuất hoặc xoá tài khoản khách qua API | Xử lý yêu cầu bằng tay |
| Plugin có mã chạy riêng (WASM) | Dùng plugin khai báo hoặc dịch vụ ngoài |
| Xác thực hai bước cho quản trị viên | Mật khẩu dài; nếu có Cloudflare hoặc proxy riêng thì giới hạn ở đó ai được mở trang quản trị |
| Mã giảm giá và các khoản cộng trừ khác do plugin thêm vào đơn | — |
| Image và gói cài cho ARM | Dùng máy chủ x86-64 |

## Điều nên biết trước

- **Trang không hiện được trong khung trên tên miền khác.** Nhờ vậy website khác không nhúng được trang của bạn để lừa khách bấm. Nếu bạn cố ý nhúng cửa hàng ở nơi khác, xem
  [khi nào nên tắt header](../security/headers_vi.md#khi-nào-nên-tắt).
- **Cài từ marketplace trực tuyến chưa được thử với marketplace thật.** Cài tiện ích từ file thì đã thử.
- **Site cài xong chưa gửi email.** Hãy đặt máy chủ mail trong trang quản trị và [kiểm cổng gửi mail](../security/production_vi.md#mở-cổng-gửi-mail).
- **Chỉ mở được bằng đúng tên miền** trong `APP_URL` hoặc của một cửa hàng. Mở bằng địa chỉ IP thì không vào được: trình duyệt cảnh báo chứng chỉ hoặc site trả lỗi 400.
- **Việc nền tự chạy lại sau sự cố.** Việc đang làm dở khi máy chủ tắt chạy lại sau khoảng 5 phút; việc bị mất khỏi hàng đợi thì sau 15–20 phút.
- **Giới hạn truy cập với IPv6 tính theo cả mạng `/64`**, thường là một hộ gia đình hay một văn phòng, không phải từng máy.
- **Một ngày trong báo cáo tính theo giờ UTC**: ở Việt Nam là từ 7 giờ sáng hôm nay tới 7 giờ sáng hôm sau.
- **Biểu đồ giá trị đơn không phải tiền đã thu.** Nó cộng các đơn đã đặt, trừ đơn huỷ và đơn lỗi, quy về đồng tiền cơ sở.
- **Giá rất nhỏ quy đổi thành 0** ở một đồng tiền thì sản phẩm không bán bằng đồng tiền đó.

## Tốc độ

So với S-Cart PHP 3.19.0 trên cùng một máy chủ ảo, 2 CPU và 4 GB RAM, có 10.000 sản phẩm và 100.000 đơn hàng:

| | S-Cart Rust | S-Cart PHP |
|---|---|---|
| Trang chủ, 95% số lượt nhanh hơn | 22 ms | 168 ms |
| Trang danh mục | 60 ms | 357 ms |
| Trang sản phẩm | 39 ms | 214 ms |
| Tìm kiếm | 58 ms | 297 ms |
| Đơn hàng đặt được mỗi giây | 10,7 | 1,1 |

Đo ngày 29/12/2026 ở một nhà cung cấp đám mây, từ một máy khác cùng mạng, nên chưa tính đường truyền internet. Bản PHP được chỉnh cấu hình trước khi đo.

## Báo lỗi và góp ý

Báo ở [GitHub Issues](https://github.com/gp247-official/s-cart-rust/issues). Lỗ hổng bảo mật thì gửi tới **support@gp247.net**, đừng đăng công khai.
