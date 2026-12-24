//! `aiya-artwork` URI 协议处理（封面响应与缩略图缓存）。

use std::borrow::Cow;

use tauri::{AppHandle, Manager};

use crate::state::AppState;

/// 处理 `http://aiya-artwork.localhost/artwork/<id>?size=N`。
/// 流程：查 artworks 表 → 读原图 →（需要且可缩放时）生成缩略图缓存 → 响应。
/// 失败一律 404（破图不该让前端 fetch 走重试）。
/// **在阻塞池线程执行**（注册点用 asynchronous 协议 + spawn_blocking 转交）
/// ——本函数内部不做任何主线程假设；无 AppHandle 之外的
/// 线程局部依赖。
pub(crate) fn artwork_protocol(
    app: &AppHandle,
    request: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Cow<'static, [u8]>> {
    use tauri::http::header::{ACCESS_CONTROL_ALLOW_ORIGIN, CACHE_CONTROL, CONTENT_TYPE};

    fn not_found() -> tauri::http::Response<Cow<'static, [u8]>> {
        tauri::http::Response::builder()
            .status(404)
            .body(Cow::Borrowed(&b""[..]))
            .unwrap()
    }

    // path: /artwork/<id>；先提取成 String，避免借 request 的生命周期
    let path = request.uri().path().to_string();
    let artwork_id = path.strip_prefix("/artwork/").unwrap_or("").to_string();
    if artwork_id.is_empty() || artwork_id.contains('/') || artwork_id.contains("..") {
        return not_found();
    }
    let size: u32 = request
        .uri()
        .query()
        .and_then(|q| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix("size="))?
                .parse()
                .ok()
        })
        .unwrap_or(0);

    let state = app.state::<AppState>();

    // 1) 查记录（DB 线程）
    let found = state
        .db()
        .send(move |conn| aiya_data::find_artwork(conn, artwork_id.as_str()));
    let Some((cache_key, mime)) = found.ok().flatten() else {
        return not_found();
    };

    // 2) 读原图（cache_key 只含 hash+ext，但仍然 basename 防御）
    let original = state.artwork_dir.join("originals").join(
        std::path::Path::new(&cache_key)
            .file_name()
            .unwrap_or_default(),
    );
    let Ok(bytes) = std::fs::read(&original) else {
        return not_found();
    };

    // 3) 缩略图：size 指定且 ≤512 才缩（防滥用大尺寸请求），否则原图直出。
    //    拼 thumbs 路径前对 cache_key 做**同款 basename 防御**（原图读取那边
    //    已有）：cache_key 万一混进路径分隔符，直接 join 会越出缓存目录——
    //    同一个洞只堵读文件那半边，缩略图这边照样能绕。
    let mut thumb_used = false;
    let data: Cow<'static, [u8]> = if (1..=512).contains(&size) && mime.starts_with("image/") {
        let cache_stem = std::path::Path::new(&cache_key)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .split('.')
            .next()
            .unwrap_or("x")
            .to_string();
        let thumb = state
            .artwork_dir
            .join("thumbs")
            .join(format!("{cache_stem}_{size}.jpg"));
        if let Ok(cached) = std::fs::read(&thumb) {
            thumb_used = true;
            Cow::Owned(cached)
        } else if let Some(resized) = make_thumb(&bytes, size) {
            // 原子写缓存；失败不影响本次响应
            let tmp = thumb.with_extension(format!("tmp.{}", std::process::id()));
            if std::fs::write(&tmp, &resized).is_ok() {
                let _ = std::fs::rename(&tmp, &thumb);
            }
            thumb_used = true;
            Cow::Owned(resized)
        } else {
            Cow::Owned(bytes)
        }
    } else {
        Cow::Owned(bytes)
    };
    let out_mime = if thumb_used { "image/jpeg" } else { &mime };

    tauri::http::Response::builder()
        .status(200)
        .header(CONTENT_TYPE, out_mime)
        .header(ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(CACHE_CONTROL, "public, max-age=31536000, immutable")
        .body(data)
        .unwrap()
}

/// 居中裁方 + 缩放 + JPEG。输入坏图/超小图返回 None（调用方回退原图）。
fn make_thumb(bytes: &[u8], size: u32) -> Option<Vec<u8>> {
    use image::imageops::FilterType;
    let img = image::load_from_memory(bytes).ok()?;
    let thumb = img.resize_to_fill(size, size, FilterType::Lanczos3);
    let mut out = std::io::Cursor::new(Vec::with_capacity(32 * 1024));
    thumb.write_to(&mut out, image::ImageFormat::Jpeg).ok()?;
    Some(out.into_inner())
}
