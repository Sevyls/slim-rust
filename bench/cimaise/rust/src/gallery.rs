use crate::settings;
use serde_json::{Value, json};
use slim::http::Request;
use crate::db::{Db, Param, placeholders};
use crate::page::{field, id};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write;

struct Image {
    id: i64,
    album_id: i64,
    original: String,
    width: i64,
    height: i64,
    alt: Option<String>,
    title: String,
    slug: String,
    random: i64,
}

struct Variant {
    format: String,
    path: String,
    width: i64,
    kind: String,
}

pub fn integer(value: &str) -> i64 {
    let value = value.trim_start_matches(|c: char| c.is_ascii_whitespace());
    let bytes = value.as_bytes();
    let mut pos = usize::from(value.starts_with(['-', '+']));
    let start = pos;
    while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
        pos += 1;
    }
    let mut digit_count = pos - start;
    if bytes.get(pos) == Some(&b'.') {
        pos += 1;
        let fraction = pos;
        while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
            pos += 1;
        }
        digit_count += pos - fraction;
    }
    if digit_count == 0 {
        return 0;
    }
    if matches!(bytes.get(pos), Some(b'e' | b'E')) {
        let exponent = pos;
        pos += 1;
        if matches!(bytes.get(pos), Some(b'+' | b'-')) {
            pos += 1;
        }
        let start = pos;
        while bytes.get(pos).is_some_and(u8::is_ascii_digit) {
            pos += 1;
        }
        if start == pos {
            pos = exponent;
        }
    }
    let number = &value[..pos];
    if let Ok(value) = number.parse::<i64>() {
        return value;
    }
    match number.parse::<f64>() {
        Ok(value) if value.is_finite() => value as i64,
        _ => 0,
    }
}

fn parameter<'a>(request: &'a Request, key: &str) -> slim::Result<Option<&'a str>> {
    match request.query_param(key) {
        None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value)),
        Some(_) => Err(slim::Error::msg(format!(
            "Invalid gallery parameter: {key}"
        ))),
    }
}

fn exclusions(value: Option<&str>) -> Vec<i64> {
    value
        .unwrap_or("")
        .split(',')
        .map(integer)
        .filter(|id| *id != 0)
        .take(1000)
        .filter(|id| *id > 0)
        .collect()
}

async fn candidates(
    db: &Db,
    excluded: &[i64],
    limit: usize,
    masonry: bool,
    per_album: i64,
) -> slim::Result<Vec<Image>> {
    let key = if db.is_sqlite() {
        "'album.home_hidden.' || a.id"
    } else {
        "CONCAT('album.home_hidden.', a.id)"
    };
    let mut sql = format!(
        "SELECT i.id, i.album_id, i.original_path, i.width, i.height, i.alt_text, \
         a.title, a.slug FROM images i \
         JOIN albums a ON a.id = i.album_id \
         WHERE a.is_published = 1 AND a.is_nsfw = 0 \
         AND (a.password_hash IS NULL OR a.password_hash = '') \
         AND NOT EXISTS (SELECT 1 FROM settings h WHERE h.`key` = {key})"
    );
    let mut params: Vec<Param> = Vec::new();
    if per_album > 0 && !masonry {
        sql.push_str(
            " AND (SELECT COUNT(*) FROM images prior WHERE prior.album_id = i.album_id \
             AND (COALESCE(prior.sort_order, 0) < COALESCE(i.sort_order, 0) OR \
             (COALESCE(prior.sort_order, 0) = COALESCE(i.sort_order, 0) \
             AND prior.id <= i.id))) <= ?",
        );
        params.push(per_album.into());
    }
    if !excluded.is_empty() {
        let _ = write!(sql, " AND i.id NOT IN ({})", placeholders(excluded.len()));
        params.extend(excluded.iter().map(|&id| Param::from(id)));
    }
    sql.push_str(if masonry {
        " ORDER BY a.published_at DESC, a.id DESC, i.sort_order ASC LIMIT ?"
    } else {
        " ORDER BY a.id, i.sort_order LIMIT ?"
    });
    params.push(limit.into());
    let rows = db.all(&sql, &params).await?;
    let mut random = vec![0u8; rows.len() * 8];
    getrandom::fill(&mut random).map_err(|e| slim::Error::msg(e.to_string()))?;
    Ok(rows
        .iter()
        .zip(random.chunks_exact(8))
        .map(|(row, r)| Image {
            id: id(&row["id"]),
            album_id: id(&row["album_id"]),
            original: field(row, "original_path"),
            width: id(&row["width"]),
            height: id(&row["height"]),
            alt: row.get("alt_text").and_then(Value::as_str).map(str::to_owned),
            title: field(row, "title"),
            slug: field(row, "slug"),
            random: i64::from_le_bytes(r.try_into().unwrap_or_default()),
        })
        .collect())
}

async fn variants(db: &Db, images: &[Image]) -> slim::Result<HashMap<i64, Vec<Variant>>> {
    let mut by_image = HashMap::<i64, Vec<Variant>>::new();
    if images.is_empty() {
        return Ok(by_image);
    }
    let sql = format!(
        "SELECT image_id, format, path, width, variant FROM image_variants WHERE image_id IN ({}) ORDER BY image_id, variant ASC",
        placeholders(images.len())
    );
    let ids: Vec<Param> = images.iter().map(|image| image.id.into()).collect();
    for row in db.all(&sql, &ids).await? {
        by_image.entry(id(&row["image_id"])).or_default().push(Variant {
            format: field(&row, "format"),
            path: field(&row, "path"),
            width: id(&row["width"]),
            kind: field(&row, "variant"),
        });
    }
    Ok(by_image)
}

fn public_url(path: &str, base_path: &str) -> String {
    if path.starts_with('/') {
        format!("{base_path}{path}")
    } else {
        path.to_owned()
    }
}

fn image_json(image: &Image, variants: &[Variant], base_path: &str) -> Value {
    let mut sources = BTreeMap::new();
    for format in ["avif", "jxl", "webp", "jpg"] {
        sources.insert(format, Vec::<String>::new());
    }
    let mut best: Option<&Variant> = None;
    let mut best_jpg: Option<&Variant> = None;
    for variant in variants {
        if variant.path.is_empty()
            || variant.path.starts_with("/storage/")
            || matches!(variant.kind.as_str(), "blur" | "lqip")
        {
            continue;
        }
        if let Some(format_sources) = sources.get_mut(variant.format.as_str()) {
            format_sources.push(format!(
                "{} {}w",
                public_url(&variant.path, base_path),
                variant.width
            ));
        }
        if variant.width > 0 {
            if best.is_none_or(|old| variant.width < old.width) {
                best = Some(variant);
            }
            if matches!(variant.format.to_ascii_lowercase().as_str(), "jpg" | "jpeg")
                && best_jpg.is_none_or(|old| variant.width < old.width)
            {
                best_jpg = Some(variant);
            }
        }
    }
    let fallback = best_jpg
        .or(best)
        .map_or(image.original.as_str(), |v| &v.path);
    let fallback = if fallback.starts_with("/storage/") {
        ""
    } else {
        fallback
    };
    let url = if fallback.is_empty() {
        ["jpg", "webp", "avif"]
            .iter()
            .find_map(|format| sources[*format].first())
            .and_then(|source| source.split(' ').next())
            .unwrap_or("")
            .to_owned()
    } else {
        public_url(fallback, base_path)
    };
    let alt = image
        .alt
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "0")
        .unwrap_or(&image.title);
    json!({
        "id": image.id,
        "album_id": image.album_id,
        "url": url,
        "fallback_src": public_url(fallback, base_path),
        "width": image.width,
        "height": image.height,
        "alt": alt,
        "album_slug": image.slug,
        "album_title": image.title,
        "sources": {
            "avif": sources["avif"],
            "jxl": sources["jxl"],
            "webp": sources["webp"],
            "jpg": sources["jpg"]
        }
    })
}

fn php_json(value: &Value) -> slim::Result<String> {
    let mut result = String::new();
    for ch in serde_json::to_string(value)?.chars() {
        if ch == '/' {
            result.push_str("\\/");
        } else if ch.is_ascii() {
            result.push(ch);
        } else {
            for unit in ch.encode_utf16(&mut [0; 2]) {
                write!(result, "\\u{unit:04x}")?;
            }
        }
    }
    Ok(result)
}

pub async fn render(db: &Db, request: &Request, base_path: &str) -> slim::Result<String> {
    let excluded = exclusions(parameter(request, "exclude")?);
    let excluded_albums: HashSet<_> = exclusions(parameter(request, "excludeAlbums")?)
        .into_iter()
        .collect();
    let limit = parameter(request, "limit")?
        .map_or(20, integer)
        .clamp(1, 100) as usize;
    let masonry = parameter(request, "mode")? == Some("masonry");
    let mut new_album_ids = Vec::new();
    let (selected, has_more) = if masonry {
        let mut selected = candidates(db, &excluded, limit, true, 0).await?;
        if selected.len() < limit {
            selected.extend(candidates(db, &[], limit - selected.len(), true, 0).await?);
        }
        let has_more = selected.len() >= limit;
        (selected, has_more)
    } else {
        let config = settings::load(db).await?;
        let cap = if settings::string(&config, "home.template", "classic") == "classic" {
            integer(&settings::string(&config, "home.gallery_per_album", "0")).clamp(0, 100)
        } else {
            0
        };
        let fetch_limit = ((limit * 3).div_ceil(2)).max(limit + 6).min(150);
        let images = candidates(db, &excluded, fetch_limit, false, cap).await?;
        let mut groups = BTreeMap::<i64, Vec<Image>>::new();
        let mut filler = Vec::new();
        for image in images {
            if excluded_albums.contains(&image.album_id) {
                filler.push(image);
            } else {
                groups.entry(image.album_id).or_default().push(image);
            }
        }
        let mut groups: Vec<_> = groups.into_iter().collect();
        groups.sort_by_key(|(_, images)| images[0].random);
        for (_, images) in &mut groups {
            images.sort_by_key(|image| image.random);
        }
        let mut selected = Vec::new();
        let mut remaining = Vec::new();
        for (album_id, mut images) in groups {
            if selected.len() < limit {
                new_album_ids.push(album_id);
                selected.push(images.remove(0));
            }
            remaining.extend(images);
        }
        remaining.extend(filler);
        remaining.sort_by_key(|image| image.random);
        let needed = limit - selected.len();
        let has_more = remaining.len() > needed;
        selected.extend(remaining.into_iter().take(needed));
        selected.sort_by_key(|image| image.random.rotate_left(17));
        (selected, has_more)
    };
    let variants = variants(db, &selected).await?;
    let images: Vec<Value> = selected
        .iter()
        .map(|image| {
            image_json(
                image,
                variants.get(&image.id).map_or(&[], Vec::as_slice),
                base_path,
            )
        })
        .collect();
    php_json(&json!({ "images": images, "newAlbumIds": new_album_ids, "hasMore": has_more }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::SqlitePool;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn database() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE settings (`key` TEXT PRIMARY KEY, `value` TEXT);
             CREATE TABLE albums (id INTEGER PRIMARY KEY, title TEXT, slug TEXT, published_at TEXT,
                 is_published INTEGER, is_nsfw INTEGER, password_hash TEXT);
             CREATE TABLE images (id INTEGER PRIMARY KEY, album_id INTEGER, original_path TEXT,
                 width INTEGER, height INTEGER, alt_text TEXT, sort_order INTEGER);
             CREATE TABLE image_variants (image_id INTEGER, format TEXT, path TEXT, width INTEGER, variant TEXT);
             INSERT INTO albums VALUES
                 (1, 'Visible', 'visible', '2026-03-01', 1, 0, NULL),
                 (2, 'Locked', 'locked', '2026-03-02', 1, 0, 'hash'),
                 (3, 'Adult', 'adult', '2026-03-03', 1, 1, NULL),
                 (4, 'Draft', 'draft', '2026-03-04', 0, 0, NULL),
                 (5, 'Hidden', 'hidden', '2026-03-05', 1, 0, NULL),
                 (6, 'Other', 'other', '2026-02-01', 1, 0, '');
             INSERT INTO settings VALUES ('album.home_hidden.5', 'false');
             INSERT INTO images VALUES
                 (1, 1, '/storage/originals/private.jpg', 640, 480, '', 0),
                 (2, 1, '/storage/originals/private2.jpg', 640, 480, 'Alt', 1),
                 (3, 2, '/storage/originals/locked.jpg', 640, 480, '', 0),
                 (4, 3, '/storage/originals/adult.jpg', 640, 480, '', 0),
                 (5, 4, '/storage/originals/draft.jpg', 640, 480, '', 0),
                 (6, 5, '/storage/originals/hidden.jpg', 640, 480, '', 0),
                 (7, 6, '/storage/originals/other.jpg', 640, 480, '', 0);
             INSERT INTO image_variants VALUES
                 (1, 'webp', '/media/wide.webp', 200, 'md'),
                 (1, 'jpg', '/media/small.jpg', 320, 'sm'),
                 (1, 'jpg', '/storage/private.jpg', 10, 'xl'),
                 (1, 'jpg', '/media/blur.jpg', 20, 'blur'),
                 (2, 'webp', '/media/zero.webp', 0, 'sm');",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool
    }

    // SPEC: CIM-4
    #[tokio::test]
    async fn masonry_respects_visibility_exclusions_and_public_variants() {
        let pool = database().await;
        let body = render(&Db::Sqlite(pool.clone()),
            &Request::get("/api/home/gallery?mode=masonry&limit=2"),
            "/photos",
        )
        .await
        .unwrap();
        let result: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(result["images"].as_array().unwrap().len(), 2);
        assert_eq!(result["images"][0]["id"], 1);
        assert_eq!(result["images"][0]["url"], "/photos/media/small.jpg");
        assert_eq!(result["images"][0]["alt"], "Visible");
        assert_eq!(
            result["images"][0]["sources"]["jpg"],
            json!(["/photos/media/small.jpg 320w"])
        );
        assert_eq!(result["images"][1]["url"], "/photos/media/zero.webp");
        assert_eq!(result["images"][1]["fallback_src"], "");
        assert!(!body.contains("storage"));
        assert!(result["hasMore"].as_bool().unwrap());

        let body = render(&Db::Sqlite(pool.clone()),
            &Request::get("/api/home/gallery?mode=masonry&limit=2&exclude=1,2"),
            "",
        )
        .await
        .unwrap();
        let result: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(result["images"][0]["id"], 7);
        assert_eq!(result["images"][1]["id"], 1);
        assert_eq!(result["newAlbumIds"], json!([]));
    }

    // SPEC: CIM-4
    #[tokio::test]
    async fn default_mode_prioritizes_new_albums_and_obeys_album_cap() {
        let pool = database().await;
        sqlx::query("INSERT INTO settings VALUES ('home.gallery_per_album', '1')")
            .execute(&pool)
            .await
            .unwrap();
        let body = render(&Db::Sqlite(pool.clone()),
            &Request::get("/api/home/gallery?limit=1&excludeAlbums=1"),
            "",
        )
        .await
        .unwrap();
        let result: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(result["images"][0]["id"], 7);
        assert_eq!(result["newAlbumIds"], json!([6]));
        assert_eq!(result["hasMore"], true);
        let body = render(&Db::Sqlite(pool.clone()), &Request::get("/api/home/gallery?limit=10"), "")
            .await
            .unwrap();
        let result: Value = serde_json::from_str(&body).unwrap();
        let ids: HashSet<_> = result["images"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_i64().unwrap())
            .collect();
        assert_eq!(ids, HashSet::from([1, 7]));
        assert_eq!(result["hasMore"], false);
    }

    // SPEC: CIM-4
    #[test]
    fn query_numbers_follow_php_numeric_prefixes() {
        assert_eq!(integer("1e2foo"), 100);
        assert_eq!(integer(".5e2"), 50);
        assert_eq!(integer("-3abc"), -3);
        assert_eq!(integer("1e+"), 1);
        assert_eq!(integer("1e309"), 0);
    }

    // SPEC: CIM-4
    #[tokio::test]
    async fn gallery_respects_api_cache_configuration() {
        let pool = database().await;
        sqlx::query("INSERT INTO settings VALUES ('performance.api_cache_max_age', '123')")
            .execute(&pool)
            .await
            .unwrap();
        let public = tempfile::tempdir().unwrap();
        let app = crate::app(
            "missing".into(),
            Some(crate::ManifestConfig {
                db: Db::Sqlite(pool.clone()),
                public_dir: public.path().to_path_buf(),
                base_path: String::new(),
                timezone: chrono_tz::UTC,
            }),
            None,
            "",
        );
        let response = app
            .handle(Request::get("/api/home/gallery?mode=masonry"))
            .await
            .unwrap();
        assert_eq!(
            response.header_line("Cache-Control"),
            "private, max-age=123, stale-while-revalidate=30"
        );
        assert_eq!(response.header_line("Vary"), "Accept-Encoding");
        sqlx::query("INSERT INTO settings VALUES ('performance.cache_enabled', 'false')")
            .execute(&pool)
            .await
            .unwrap();
        let response = app
            .handle(Request::get("/api/home/gallery?mode=masonry"))
            .await
            .unwrap();
        assert_eq!(response.header_line("Cache-Control"), "");
    }
}
