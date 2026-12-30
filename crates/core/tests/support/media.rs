//! Media library Feature-Tests: sample files, administrators and requests.
// @aidlc-unit admin-shell
// @aidlc-story US-admin-shell-media-manager

use std::io::{Cursor, Write};

use gp247_core::admin_shell::AdminUser;
use gp247_core::testing::assert_test_database;
use image::{DynamicImage, ImageFormat};
use laravel::http::client::Attachment;
use laravel::storage::{self, FakeDisk};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

use super::{grant_role, staff};

/// Path of the media screen.
pub const UPLOADS: &str = "/gp247_admin/uploads";
/// A store of the site.
pub const STORE_A: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0V";
/// Another store of the site.
pub const STORE_B: &str = "STO-01J9ZQ7X8K3M4N5P6Q7R8S9T0W";

/// A content manager and an empty media disk.
pub async fn manager() -> (AdminUser, FakeDisk) {
    assert_test_database().await;
    let disk = storage::fake("media").expect("fake media disk");
    let admin = staff("content").await;
    grant_role(&admin, "manager_content").await;
    (admin, disk)
}

/// A picture of `width` × `height` as `format`.
pub fn picture(width: u32, height: u32, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    DynamicImage::new_rgb8(width, height)
        .write_to(&mut out, format)
        .expect("encode a picture");
    out.into_inner()
}

/// A small PNG.
pub fn png() -> Vec<u8> {
    picture(40, 20, ImageFormat::Png)
}

/// The start of a PNG that says it is `width` × `height`, without the pixels.
pub fn png_header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = png();
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    let crc = crc32(&bytes[12..29]);
    bytes[29..33].copy_from_slice(&crc.to_be_bytes());
    bytes
}

/// CRC-32 of a PNG chunk.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = flate2::Crc::new();
    crc.update(bytes);
    crc.sum()
}

/// A Word document as Word lays it out: the content types first, then the document.
pub fn docx() -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    let types = "<Types><Override PartName=\"/word/document.xml\" \
                 ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>";
    for (name, contents) in [
        ("[Content_Types].xml", types),
        ("_rels/.rels", "<xml/>"),
        ("word/document.xml", "<xml/>"),
    ] {
        writer.start_file(name, options).expect("start a part");
        writer.write_all(contents.as_bytes()).expect("write a part");
    }
    writer.finish().expect("finish the document").into_inner()
}

/// Uploads `contents` named `name` with the form fields `fields`.
pub async fn upload(
    app: &Application,
    admin: &AdminUser,
    fields: &[(&str, &str)],
    name: &str,
    contents: Vec<u8>,
) -> TestResponse {
    app.post(format!("{UPLOADS}/file"))
        .acting_as(admin)
        .header("accept", "application/json")
        .form(fields)
        .attach("file", Attachment::from_data(contents, name))
        .await
}

/// Uploads a small PNG and returns the stored file as the screen gets it.
pub async fn uploaded(app: &Application, admin: &AdminUser, fields: &[(&str, &str)], name: &str) -> Value {
    let response = upload(app, admin, fields, name, png()).await;
    response.assert_created();
    file_of(&response)
}

/// The `file` of a JSON answer.
pub fn file_of(response: &TestResponse) -> Value {
    serde_json::from_str::<Value>(&response.text()).expect("JSON")["file"].clone()
}

/// The JSON answer to listing with the query `query`.
pub async fn listing(app: &Application, admin: &AdminUser, query: &str) -> Value {
    let response = app
        .get(format!("{UPLOADS}/list?{query}"))
        .acting_as(admin)
        .header("accept", "application/json")
        .await;
    response.assert_ok();
    serde_json::from_str(&response.text()).expect("JSON")
}

/// Names of the files of a listing.
pub fn names(listing: &Value) -> Vec<String> {
    listing["listing"]["files"]
        .as_array()
        .expect("files")
        .iter()
        .map(|file| file["name"].as_str().expect("name").to_owned())
        .collect()
}

/// Posts `fields` to `action` of the media screen.
pub async fn change(app: &Application, admin: &AdminUser, action: &str, fields: Value) -> TestResponse {
    app.post(format!("{UPLOADS}/{action}"))
        .acting_as(admin)
        .header("accept", "application/json")
        .json(fields)
        .await
}

/// Path on the media disk of a stored address (`/data/banner/a.png` → `banner/a.png`).
pub fn on_disk(url: &Value) -> String {
    url.as_str()
        .and_then(|url| url.strip_prefix("/data/"))
        .expect("an address in the media tree")
        .to_owned()
}

/// `text` as a value of a query string, every byte escaped.
pub fn escaped(text: &str) -> String {
    text.bytes().map(|byte| format!("%{byte:02X}")).collect()
}
