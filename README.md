# Neon Hold'em

Game Texas Hold'em chơi với AI hoặc online với bạn bè (tối đa 6 người một phòng), viết bằng Rust và [macroquad](https://github.com/not-fl3/macroquad). Nền xoáy pixel, vạch quét CRT; bài và chip có hiệu ứng chia, lật, bay. Toàn bộ âm thanh và nhạc nền được tổng hợp bằng code, không dùng file âm thanh.

![Neon Hold'em](docs/screenshot.png)

## Chạy game

Cần Rust (cài bằng [rustup](https://rustup.rs) hoặc `brew install rust`).

```sh
cargo run --release
```

Lần đầu mở game, bạn nhập **tên người chơi** và địa chỉ server online. Hồ sơ được lưu ở `~/.neon-poker-profile`; muốn sửa thì vào **PROFILE** ở menu.

- **PLAY VS AI:** chọn độ khó và số đối thủ (1–5), rồi bấm **DEAL ME IN**.
- **PLAY ONLINE:** xem phần dưới.

## Chơi online

Cần một máy chạy server mà mọi người chơi đều kết nối được:

```sh
cargo run --release --bin neon-server              # mặc định lắng nghe 0.0.0.0:7777 (hoặc cổng trong biến PORT)
cargo run --release --bin neon-server 0.0.0.0:9000 # chọn cổng khác
```

1. Mỗi người chơi điền địa chỉ server vào PROFILE, dạng WebSocket: `ws://203.0.113.5:7777`, hoặc `wss://...` nếu server có HTTPS (ví dụ trên Render). Nếu chỉ ghi `host:port` thì game tự hiểu là `ws://`.
2. Chủ phòng bấm **CREATE ROOM** và nhận mã phòng 6 ký tự.
3. Người khác nhập mã vào ô **ROOM CODE** rồi bấm **JOIN** (tối đa 6 người).
4. Khi có từ 2 người trở lên, chủ phòng bấm **START**.

Cách hoạt động:

- Server giữ toàn bộ ván bài; client chỉ gửi hành động. Bài của người khác không bao giờ được gửi tới máy bạn trước khi lật bài so.
- Mỗi lượt có 30 giây. Hết giờ thì tự check, hoặc tự fold nếu đang phải theo cược.
- Ván tiếp theo tự chia sau 6 giây.
- Người rớt mạng giữa ván bị tự fold và ngồi ngoài các ván sau.
- Khi chỉ còn một người có chip, cả phòng quay về phòng chờ để chơi lại.
- **Chat:** trong phòng chờ có khung chat bên phải. Trong bàn, bấm `Enter` để gõ (`Enter` gửi, `Esc` huỷ). Tin nhắn hiện thành bong bóng thoại trên ghế người gửi, và 3 tin gần nhất hiện ở góc dưới trái. Gõ tiếng Việt có dấu bình thường; emoji và ký tự font không vẽ được sẽ bị lọc bỏ. Mỗi người gửi tối đa 100 ký tự một tin, và hai tin phải cách nhau ít nhất 0,7 giây.

Server nói WebSocket, nên cả bản desktop lẫn bản web đều kết nối được.

## Chơi trên web (deploy miễn phí)

**1. Server lên Render (free):**

1. Vào [render.com](https://render.com), đăng nhập bằng GitHub, chọn **New → Blueprint** rồi chọn repo này. Render đọc [`render.yaml`](render.yaml) và build từ [`Dockerfile`](Dockerfile).
2. Khi deploy xong, bạn có địa chỉ dạng `https://neon-poker-server-xxxx.onrender.com`. Địa chỉ server cho game là địa chỉ đó với `https` đổi thành `wss`.

Gói free sẽ ngủ nếu khoảng 15 phút không có ai kết nối. Người đầu tiên vào sau đó phải chờ khoảng 30–60 giây để server thức dậy. Nếu báo `DISCONNECTED`, bấm lại sau một lúc.

**2. Game lên GitHub Pages (free):**

1. Trên GitHub: **Settings → Pages → Source: GitHub Actions**.
2. **Settings → Secrets and variables → Actions → Variables**: tạo biến `NEON_SERVER` = địa chỉ `wss://...` ở bước 1. Đây sẽ là server mặc định của bản web.
3. Push lên `main` (hoặc chạy workflow **Deploy web build** bằng tay). Game có ở `https://<tên-github>.github.io/neon-poker/`.

Build web trên máy: `cargo build --release --target wasm32-unknown-unknown --bin neon-poker`, rồi copy file `.wasm`, các file trong [`web/`](web/) và `mq_js_bundle.js` (lấy trong thư mục `js/` của crate macroquad) vào cùng một thư mục, và mở bằng một web server tĩnh bất kỳ.

## Luật chơi

- Texas Hold'em không giới hạn mức cược. Mỗi người có $1000, blind 10/20, nút dealer xoay vòng mỗi ván.
- Có đủ 4 vòng cược (preflop, flop, turn, river) rồi so bài. Game tự chia pot phụ khi có người all-in.
- Bạn hết tiền là thua. Bạn thắng khi tất cả AI hết tiền.

## Điều khiển

| Hành động | Chuột | Phím |
|---|---|---|
| Bỏ bài | FOLD | `F` |
| Theo / không cược | CHECK / CALL | `C` |
| Tăng cược | RAISE (chỉnh mức bằng `−` `+` hoặc lăn chuột) | `R` |
| Cược hết tiền | ALL IN | |
| Ván tiếp theo | NEXT HAND | `Enter` |
| Bật/tắt âm thanh | | `M` |
| Rời bàn | LEAVE (góc trên trái) | |

## Độ khó AI

AI chia bài ngẫu nhiên nhiều lần (mô phỏng Monte Carlo) để ước lượng khả năng thắng, rồi so với tỷ lệ giữa số tiền phải theo và pot.

| Mức | Cách chơi |
|---|---|
| EASY | Mô phỏng ít, ước lượng sai nhiều, hay theo cược, đôi khi tăng cược bừa |
| MEDIUM | Mô phỏng vừa, tăng cược khi bài mạnh, bỏ bài khi không đáng theo |
| HARD | Mô phỏng nhiều nhất, cược theo độ mạnh của bài, thỉnh thoảng bluff |

## Cấu trúc code

- [`src/poker.rs`](src/poker.rs): luật chơi, đánh giá bài, chia pot, AI và test. Không có code vẽ.
- [`src/net.rs`](src/net.rs): giao thức online (mỗi frame WebSocket một tin nhắn JSON) và kết nối phía client (desktop và web).
- [`src/bin/neon-server.rs`](src/bin/neon-server.rs): server phòng chơi.
- [`src/main.rs`](src/main.rs): giao diện, hiệu ứng, shader nền.
- [`web/`](web/): trang HTML và cầu nối WebSocket cho bản chạy trên trình duyệt.
- [`src/sfx.rs`](src/sfx.rs): tổng hợp hiệu ứng âm thanh và vòng nhạc nền.

Chạy test:

```sh
cargo test --release
```

Tự chụp màn hình (để kiểm tra giao diện): chạy `NEON_SHOT=out.png cargo run --release`. Game sẽ tự vào bàn, chụp sau 6 giây rồi thoát; dùng `NEON_SHOT_T` để chọn số giây khác.

## Font

Game dùng font pixel [VT323](https://fonts.google.com/specimen/VT323), có đủ chữ tiếng Việt, theo giấy phép SIL Open Font License 1.1 (file [`assets/VT323-OFL.txt`](assets/VT323-OFL.txt)). Font được nhúng thẳng vào file chạy.

## Giới hạn

- Blind không tăng dần.
- Online: không vào lại được ván đang chơi sau khi rớt mạng, không vào xem khi phòng đã bắt đầu. Kết nối chỉ được mã hóa khi dùng `wss://`.
- Bản web không lưu hồ sơ: mỗi lần mở trang phải nhập lại tên.
- All-in với số tiền nhỏ hơn mức tăng cược tối thiểu vẫn mở lại quyền tăng cược cho người khác (luật thật thì không).
