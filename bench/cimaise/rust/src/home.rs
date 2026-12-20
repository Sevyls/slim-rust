//! `GET /`: `PageController::home` for an anonymous visitor on the classic
//! (or another album-diversity) home template.

use crate::page::{self, Db, Object, Site, id, placeholders};
use crate::settings::{self, Settings};
use serde_json::{Value, json};
use slim::{Request, Response};
use std::collections::{HashMap, HashSet};

/// PHP's global Mt19937 (`mt_srand`, `shuffle`, `array_rand`), so the seeded
/// "random" home selection matches PHP exactly.
struct MtRand {
    state: [u32; 624],
    index: usize,
}

impl MtRand {
    fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        state[0] = seed;
        for i in 1..624 {
            state[i] = 1_812_433_253u32
                .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        MtRand { state, index: 624 }
    }

    fn next(&mut self) -> u32 {
        if self.index == 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % 624] & 0x7fff_ffff);
                let mut v = self.state[(i + 397) % 624] ^ (y >> 1);
                if self.state[(i + 1) % 624] & 1 != 0 {
                    v ^= 0x9908_b0df;
                }
                self.state[i] = v;
            }
            self.index = 0;
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// `php_random_range32(0, max)`.
    fn range(&mut self, max: u32) -> usize {
        let mut result = self.next();
        if max == u32::MAX {
            return result as usize;
        }
        let umax = max + 1;
        if umax & (umax - 1) == 0 {
            return (result & (umax - 1)) as usize;
        }
        let limit = u32::MAX - (u32::MAX % umax) - 1;
        while result > limit {
            result = self.next();
        }
        (result % umax) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for left in (1..items.len()).rev() {
            let j = self.range(left as u32);
            items.swap(left, j);
        }
    }
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xEDB8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

/// `HomeAlbumVisibility::sqlCondition(false)`.
fn visible(db: &Db) -> String {
    let key = if db.is_sqlite() {
        "'album.home_hidden.' || a.id"
    } else {
        "CONCAT('album.home_hidden.', a.id)"
    };
    format!(
        " AND (a.password_hash IS NULL OR a.password_hash = '') \
         AND NOT EXISTS (SELECT 1 FROM settings hv WHERE hv.`key` = {key})"
    )
}

/// `HomeImageService::normalizeCategorySlugs`.
fn normalize_slugs(images: &mut [Object]) {
    for image in images {
        if let Some(slugs) = image
            .get("category_slugs")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "0")
        {
            let mut list: Vec<&str> = slugs.split(',').collect();
            list.sort_unstable();
            list.dedup();
            let joined = list.join(",");
            image.insert("category_slugs".into(), joined.into());
        }
    }
}

/// `HomeImageService::getInitialImages($limit)` without NSFW albums.
async fn initial_images(
    db: &Db,
    st: &Settings,
    limit: usize,
) -> slim::Result<(Vec<Object>, Vec<i64>, Vec<i64>, i64)> {
    let cap = if settings::string(st, "home.template", "classic") == "classic" {
        settings::int(settings::get(st, "home.gallery_per_album", &0.into())).clamp(0, 100)
    } else {
        0
    };
    let album_limit = if cap == 0 {
        String::new()
    } else {
        format!(
            " AND (SELECT COUNT(*) FROM images prior WHERE prior.album_id = i.album_id \
             AND (COALESCE(prior.sort_order, 0) < COALESCE(i.sort_order, 0) \
             OR (COALESCE(prior.sort_order, 0) = COALESCE(i.sort_order, 0) AND prior.id <= i.id))) <= {cap}"
        )
    };
    let fetch = ((limit as f64 * 1.5).ceil() as usize)
        .max(limit + 6)
        .min(150);
    let visible = visible(db);
    let sql = format!(
        "SELECT i.id, i.album_id, i.original_path, i.width, i.height, i.alt_text, i.caption, \
         a.title as album_title, a.slug as album_slug, a.excerpt as album_description, \
         GROUP_CONCAT(c.slug) as category_slugs \
         FROM images i JOIN albums a ON a.id = i.album_id \
         LEFT JOIN album_category ac ON ac.album_id = a.id \
         LEFT JOIN categories c ON c.id = ac.category_id \
         WHERE a.is_published = 1 AND a.is_nsfw = 0{visible}{album_limit} \
         GROUP BY i.id ORDER BY a.id, i.sort_order LIMIT ?"
    );
    let mut raw = db.all(&sql, &crate::params![fetch]).await?;
    normalize_slugs(&mut raw);
    let count_sql = format!(
        "SELECT COUNT(*) FROM images i JOIN albums a ON a.id = i.album_id \
         WHERE a.is_published = 1 AND a.is_nsfw = 0{visible}{album_limit}"
    );
    let total = id(&db.value(&count_sql, &[]).await?);

    let mut album_order: Vec<i64> = Vec::new();
    let mut by_album: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, image) in raw.iter().enumerate() {
        let album = id(&image["album_id"]);
        by_album
            .entry(album)
            .or_insert_with(|| {
                album_order.push(album);
                Vec::new()
            })
            .push(i);
    }
    let ids: Vec<String> = raw.iter().map(|i| id(&i["id"]).to_string()).collect();
    let date = chrono::Utc::now().format("%Y-%m-%d");
    let mut rng = MtRand::new(crc32(format!("{date}:{}", ids.join(",")).as_bytes()));
    rng.shuffle(&mut album_order);
    let mut selected: Vec<usize> = Vec::new();
    let mut shown_albums = Vec::new();
    for album in album_order {
        if selected.len() >= limit {
            break;
        }
        let images = &by_album[&album];
        selected.push(images[rng.range(images.len() as u32 - 1)]);
        shown_albums.push(album);
    }
    if selected.len() < limit {
        let need = limit - selected.len();
        let shown: HashSet<usize> = selected.iter().copied().collect();
        let mut pool_rest: Vec<usize> = (0..raw.len()).filter(|i| !shown.contains(i)).collect();
        if !pool_rest.is_empty() {
            rng.shuffle(&mut pool_rest);
            selected.extend(pool_rest.into_iter().take(need));
        }
    }
    let shown_ids: Vec<i64> = selected.iter().map(|&i| id(&raw[i]["id"])).collect();
    rng.shuffle(&mut selected);
    let images = selected.into_iter().map(|i| raw[i].clone()).collect();
    Ok((images, shown_ids, shown_albums, total))
}

/// `AlbumEnrichmentService` page shape plus `filterAlbumsByAccess` for a visitor
/// without unlocks or NSFW consent.
pub async fn enrich_albums(db: &Db, albums: &mut [Object]) -> slim::Result<()> {
    if albums.is_empty() {
        return Ok(());
    }
    let album_ids: Vec<i64> = albums.iter().map(|a| id(&a["id"])).collect();
    let cover_ids: Vec<i64> = albums
        .iter()
        .map(|a| id(&a["cover_image_id"]))
        .filter(|&c| c > 0)
        .collect();
    let mut covers: HashMap<i64, Object> = HashMap::new();
    if !cover_ids.is_empty() {
        let ph = placeholders(cover_ids.len());
        let cover_params: Vec<_> = cover_ids.iter().map(|&c| c.into()).collect();
        let sql = format!("SELECT * FROM images WHERE id IN ({ph})");
        for image in db.all(&sql, &cover_params).await? {
            covers.insert(id(&image["id"]), image);
        }
        let sql = format!(
            "SELECT * FROM image_variants WHERE image_id IN ({ph}) ORDER BY image_id, variant ASC"
        );
        let mut variants: HashMap<i64, Vec<Value>> = HashMap::new();
        for variant in db.all(&sql, &cover_params).await? {
            variants
                .entry(id(&variant["image_id"]))
                .or_default()
                .push(variant.into());
        }
        for (cover_id, cover) in covers.iter_mut() {
            cover.insert(
                "variants".into(),
                variants.remove(cover_id).unwrap_or_default().into(),
            );
        }
    }
    let ph = placeholders(album_ids.len());
    let album_params: Vec<_> = album_ids.iter().map(|&a| a.into()).collect();
    let grouped = |sql: String| {
        let album_params = &album_params;
        async move {
            let mut out: HashMap<i64, Vec<Value>> = HashMap::new();
            for mut item in db.all(&sql, album_params).await? {
                let album = id(&item.shift_remove("album_id").unwrap_or_default());
                out.entry(album).or_default().push(item.into());
            }
            Ok::<_, slim::Error>(out)
        }
    };
    let mut tags = grouped(format!(
        "SELECT at.album_id, t.* FROM tags t JOIN album_tag at ON at.tag_id = t.id WHERE at.album_id IN ({ph}) ORDER BY t.name ASC"
    ))
    .await?;
    let mut locations = grouped(format!(
        "SELECT al.album_id, l.id, l.name, l.slug FROM album_location al JOIN locations l ON l.id = al.location_id \
         WHERE al.album_id IN ({ph}) ORDER BY l.name"
    ))
    .await
    .unwrap_or_default();
    let sql = format!(
        "SELECT album_id, COUNT(*) AS cnt FROM images WHERE album_id IN ({ph}) GROUP BY album_id"
    );
    let counts: HashMap<i64, i64> = db
        .all(&sql, &album_params)
        .await?
        .iter()
        .map(|r| (id(&r["album_id"]), id(&r["cnt"])))
        .collect();

    for album in albums.iter_mut() {
        let album_id = id(&album["id"]);
        let cover_id = id(&album["cover_image_id"]);
        if let Some(cover) = covers.get(&cover_id) {
            album.insert("cover".into(), cover.clone().into());
        }
        album.insert(
            "tags".into(),
            tags.remove(&album_id).unwrap_or_default().into(),
        );
        album.insert(
            "locations".into(),
            locations.remove(&album_id).unwrap_or_default().into(),
        );
        album.insert(
            "images_count".into(),
            counts.get(&album_id).copied().unwrap_or(0).into(),
        );
        let protected = !album
            .shift_remove("password_hash")
            .and_then(|h| h.as_str().map(str::to_owned))
            .unwrap_or_default()
            .is_empty();
        album.insert("is_password_protected".into(), protected.into());
        // No session: a protected album is always locked.
        album.insert("is_locked".into(), protected.into());
        sanitize_nsfw_cover(album);
        ensure_cover_image(album);
    }
    Ok(())
}

const BLUR_PLACEHOLDER: &str = "/media/blur-placeholder.jpg";

/// `BaseController::sanitizeAlbumCoverForNsfw` without consent.
fn sanitize_nsfw_cover(album: &mut Object) {
    if page::empty(album.get("is_nsfw")) {
        return;
    }
    album.insert("nsfw_needs_css_blur".into(), true.into());
    if let Some(Value::Object(cover)) = album.get_mut("cover")
        && cover
            .get("variants")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty())
    {
        let blur: Vec<Value> = cover["variants"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| v["variant"] == "blur")
            .cloned()
            .collect();
        let variants = if blur.is_empty() {
            json!([{"variant": "blur", "format": "jpg", "path": BLUR_PLACEHOLDER, "width": null, "height": null}])
        } else {
            blur.into()
        };
        cover.insert("variants".into(), variants);
        cover.shift_remove("original_path");
        album.insert("nsfw_needs_css_blur".into(), false.into());
    }
}

/// `BaseController::ensureAlbumCoverImage`.
fn ensure_cover_image(album: &mut Object) {
    let Some(Value::Object(cover)) = album.get("cover").filter(|c| !page::empty(Some(c))) else {
        return;
    };
    let mut image = Object::new();
    image.insert("id".into(), cover.get("id").cloned().unwrap_or_default());
    for key in ["width", "height"] {
        image.insert(
            key.into(),
            cover
                .get(key)
                .filter(|v| !v.is_null())
                .map_or(Value::Null, |v| settings::int(v).into()),
        );
    }
    image.insert(
        "alt_text".into(),
        cover
            .get("alt_text")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or("".into()),
    );
    image.insert(
        "original_path".into(),
        cover.get("original_path").cloned().unwrap_or_default(),
    );
    for variant in cover
        .get("variants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if page::empty(variant.get("path")) {
            continue;
        }
        if variant["variant"] == "blur" {
            image.insert("blur_path".into(), variant["path"].clone());
        } else if page::empty(image.get("preview_path")) {
            image.insert("preview_path".into(), variant["path"].clone());
        }
    }
    let protected =
        !page::empty(album.get("is_password_protected")) || !page::empty(album.get("is_locked"));
    if protected && page::empty(image.get("blur_path")) {
        // ponytail: PHP also writes the placeholder JPEG to disk on first use; the port only links it.
        image.insert("blur_path".into(), BLUR_PLACEHOLDER.into());
    }
    album.insert("cover_image".into(), image.into());
}

/// `NavigationService::getParentCategoriesForNavigation(false)`.
pub async fn navigation(db: &Db) -> slim::Result<Vec<Object>> {
    let all = db
        .all(
            "SELECT c.id, c.name, c.slug, c.sort_order, c.parent_id, c.image_path, c.created_at, \
             COUNT(DISTINCT a.id) as albums_count FROM categories c \
             LEFT JOIN album_category ac ON ac.category_id = c.id \
             LEFT JOIN albums a ON a.id = ac.album_id AND a.is_published = 1 \
             AND (a.password_hash IS NULL OR a.password_hash = '') AND a.is_nsfw = 0 \
             GROUP BY c.id, c.name, c.slug, c.sort_order, c.parent_id, c.image_path, c.created_at \
             ORDER BY c.sort_order ASC, c.name ASC",
            &[],
        )
        .await?;
    let mut parents: Vec<Object> = Vec::new();
    let mut children: HashMap<i64, Vec<Value>> = HashMap::new();
    for category in all {
        if category["parent_id"].is_null() {
            parents.push(category);
        } else {
            children
                .entry(id(&category["parent_id"]))
                .or_default()
                .push(category.into());
        }
    }
    for parent in &mut parents {
        let kids = children.remove(&id(&parent["id"])).unwrap_or_default();
        parent.insert("children".into(), kids.into());
    }
    Ok(parents)
}

/// `PageController::homePageTitle`.
fn home_title(st: &Settings) -> String {
    let site_name = settings::string(st, "seo.site_title", "Portfolio");
    let mut tagline = crate::twig::strip_tags(&settings::string(st, "seo.site_description", ""))
        .trim()
        .to_owned();
    if tagline.is_empty() {
        tagline = crate::twig::strip_tags(&settings::string(st, "site.description", ""))
            .trim()
            .to_owned();
    }
    let tagline = page::truncate_meta(&tagline, 80);
    if tagline.is_empty() {
        site_name
    } else {
        format!("{site_name} — {tagline}")
    }
}

const TEXT: [(&str, &str); 9] = [
    ("hero_title", "Portfolio"),
    (
        "hero_subtitle",
        "A collection of analog and digital photography exploring light, form, and the beauty of everyday moments.",
    ),
    ("albums_title", "Latest Albums"),
    (
        "albums_subtitle",
        "Discover my recent photographic work, from analog experiments to digital explorations.",
    ),
    ("empty_title", "No albums yet"),
    ("empty_text", "Check back soon for new work."),
    ("gallery_scroll_direction", "vertical"),
    ("gallery_text_title", ""),
    ("gallery_text_content", ""),
];

fn home_settings(st: &Settings, template: &str) -> Object {
    let mut out = Object::new();
    out.insert("template".into(), template.into());
    for key in ["hero_enabled", "hero_show_title", "hero_show_text"] {
        out.insert(
            key.into(),
            settings::boolean(st.get(&format!("home.{key}")), true).into(),
        );
    }
    for (key, default) in TEXT {
        out.insert(
            key.into(),
            settings::string(st, &format!("home.{key}"), default).into(),
        );
    }
    let int = |key: &str, default: i64, lo: i64, hi: i64| -> Value {
        settings::int(settings::get(st, &format!("home.{key}"), &default.into()))
            .clamp(lo, hi)
            .into()
    };
    out.insert("masonry_gap_h".into(), int("masonry_gap_h", 0, 0, 40));
    out.insert("masonry_gap_v".into(), int("masonry_gap_v", 0, 0, 40));
    out.insert(
        "masonry_col_desktop".into(),
        int("masonry_col_desktop", 5, 2, 8),
    );
    out.insert(
        "masonry_col_tablet".into(),
        int("masonry_col_tablet", 3, 2, 6),
    );
    out.insert(
        "masonry_col_mobile".into(),
        int("masonry_col_mobile", 1, 1, 4),
    );
    let mode = settings::string(st, "home.masonry_layout_mode", "fullwidth");
    out.insert(
        "masonry_layout_mode".into(),
        if mode == "boxed" {
            "boxed"
        } else {
            "fullwidth"
        }
        .into(),
    );
    out.insert(
        "masonry_max_images".into(),
        int("masonry_max_images", 0, 0, 5000),
    );
    out
}

/// GET `/`.
pub async fn route(site: &Site, request: Request, response: Response, _args: slim::RouteArgs) -> slim::Result<Response> {
    handle(site, request, response).await
}

pub async fn handle(site: &Site, request: Request, response: Response) -> slim::Result<Response> {
    let db = &site.db;
    let st = settings::for_request(db, &request).await?;
    let template = settings::string(&st, "home.template", "classic");
    // ponytail: only the album-diversity templates are ported; the grid
    // templates (masonry, editorial, ...) and ?template= previews are not.
    let template_file = match template.as_str() {
        "classic" => "frontend/home.twig",
        "modern" => "frontend/home_modern.twig",
        "parallax" => "frontend/home_parallax.twig",
        "snap" => "frontend/home_snap.twig",
        "gallery" => "frontend/home_gallery.twig",
        other => {
            return Err(slim::Error::msg(format!(
                "home template {other} is not ported"
            )));
        }
    };
    let per_page = settings::int(settings::get(&st, "pagination.limit", &12.into()));
    let access = format!("{} AND a.is_nsfw = 0", visible(db));
    let total_albums = id(&db
        .value(&format!("SELECT COUNT(*) FROM albums a WHERE a.is_published = 1{access}"), &[])
        .await?);
    let mut albums = db
        .all(
            &format!(
                "SELECT a.*, c.name as category_name, c.slug as category_slug FROM albums a \
                 JOIN categories c ON c.id = a.category_id WHERE a.is_published = 1{access} \
                 ORDER BY a.published_at DESC LIMIT ?"
            ),
            &crate::params![per_page],
        )
        .await?;
    enrich_albums(db, &mut albums).await?;

    let mut parents = navigation(db).await?;
    let mut categories: Vec<Value> = Vec::new();
    for parent in &parents {
        if id(&parent["albums_count"]) > 0 {
            categories.push(parent.clone().into());
        }
        for child in parent["children"].as_array().into_iter().flatten() {
            if id(&child["albums_count"]) > 0 {
                categories.push(child.clone());
            }
        }
    }

    let (mut images, shown_ids, shown_albums, total_images) = initial_images(db, &st, 12).await?;
    let has_more_images = total_images > images.len() as i64;
    page::image_sources(db, &mut images).await?;

    let loaded: HashSet<String> = images
        .iter()
        .filter_map(|i| i.get("category_slugs").and_then(Value::as_str))
        .flat_map(|s| s.split(',').map(|s| s.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .collect();
    let has = |v: &Value| v["slug"].as_str().is_some_and(|s| loaded.contains(s));
    categories.retain(has);
    parents.retain(|p| {
        has(&p.clone().into()) || p["children"].as_array().into_iter().flatten().any(has)
    });
    for parent in &mut parents {
        if let Some(Value::Array(kids)) = parent.get_mut("children") {
            kids.retain(has);
        }
    }

    let description = settings::string(&st, "site.description", "");
    let seo = page::seo(
        &request,
        &st,
        &site.base_path,
        "Home",
        &description,
        None,
        Some(&home_title(&st)),
    );
    let mut ctx = page::globals(site, &st, &request).await?;
    let data = json!({
        "albums": albums,
        "categories": categories,
        "parent_categories": parents,
        "tags": [],
        "all_images": images,
        "has_more": total_albums > per_page,
        "total_albums": total_albums,
        "home_settings": home_settings(&st, &template),
        "galleries_slug": settings::string(&st, "galleries.slug", "galleries"),
        "shown_image_ids": shown_ids,
        "shown_album_ids": shown_albums,
        "total_images": total_images,
        "has_more_images": has_more_images,
        "nsfw_consent": false,
        "is_admin": false,
    });
    if let Value::Object(data) = data {
        ctx.extend(data);
    }
    ctx.extend(seo);
    page::render(site, &request, response, template_file, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-6
    #[test]
    fn matches_php_mt_rand() {
        // php -r 'mt_srand(crc32("2026-12-02:1,2,3")); $a=range(0,9); shuffle($a); ...'
        assert_eq!(crc32(b"2026-12-02:1,2,3"), 54_081_775);
        let mut rng = MtRand::new(54_081_775);
        let mut a: Vec<u32> = (0..10).collect();
        rng.shuffle(&mut a);
        assert_eq!(a, [1, 6, 9, 5, 0, 3, 2, 8, 4, 7]);
        assert_eq!(rng.range(6), 0);
        let mut b: Vec<u32> = (0..100).collect();
        rng.shuffle(&mut b);
        assert_eq!(b[..10], [76, 43, 29, 1, 45, 91, 20, 46, 9, 41]);
    }
}
