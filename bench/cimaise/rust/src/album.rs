//! `GET /album/{slug}`: `PageController::album` for an anonymous visitor,
//! including the 404 page and the password and NSFW gates.

use crate::home::navigation;
use crate::page::{self, Db, Object, Site, id, placeholders};
use crate::settings::{self, Settings};
use serde_json::{Value, json};
use slim::{Request, Response};
use std::collections::HashMap;

const SOCIALS: &str = include_str!("socials.json");

fn unported(what: &str) -> slim::Error {
    slim::Error::msg(format!("{what} is not ported"))
}

/// `PageController::formatShutterSpeed`.
fn shutter_speed(speed: &str) -> String {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let plain = speed.strip_suffix('s').unwrap_or(speed);
    if plain
        .strip_prefix("1/")
        .is_some_and(|d| digits(d) && d.len() <= 4)
        || (speed.ends_with('s') && digits(plain))
    {
        return if speed.ends_with('s') {
            speed.to_owned()
        } else {
            format!("{speed}s")
        };
    }
    let seconds = |f: f64| {
        if f >= 1.0 {
            format!("{}s", f.round() as i64)
        } else {
            format!("1/{}s", (1.0 / f).round() as i64)
        }
    };
    if let Some((num, den)) = speed.split_once('/') {
        let (num, den) = (php_float(num), php_float(den));
        if den > 0.0 && num > 0.0 {
            return seconds(num / den);
        }
    }
    match speed.trim().parse::<f64>() {
        Ok(f) if f > 0.0 => seconds(f),
        _ => speed.to_owned(),
    }
}

/// PHP `(float)` of a numeric-prefix string.
fn php_float(s: &str) -> f64 {
    let s = s.trim_start();
    let end = s
        .char_indices()
        .take_while(|&(i, c)| c.is_ascii_digit() || c == '.' || (i == 0 && (c == '-' || c == '+')))
        .count();
    s[..end].parse().unwrap_or(0.0)
}

/// `number_format($f, 1)` for small values.
fn one_decimal(f: f64) -> String {
    format!("{:.1}", (f * 10.0).round() / 10.0)
}

fn numeric(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// `PageController::formatExifForDisplay`.
fn exif_display(exif: &Value, image: &Object) -> Object {
    let mut out = Object::new();
    let text = |v: Option<&Value>| {
        v.and_then(Value::as_str)
            .filter(|s| !s.is_empty() && *s != "0")
            .map(str::to_owned)
    };
    if let (Some(make), Some(model)) = (text(exif.get("Make")), text(exif.get("Model"))) {
        out.insert("camera".into(), format!("{make} {model}").trim().into());
    } else if !page::empty(image.get("custom_camera")) {
        out.insert("camera".into(), image["custom_camera"].clone());
    }
    if let Some(lens) = text(exif.get("LensModel")) {
        out.insert("lens".into(), lens.into());
    } else if !page::empty(image.get("custom_lens")) {
        out.insert("lens".into(), image["custom_lens"].clone());
    }
    if let Some(f) = numeric(&image["aperture"]).filter(|f| *f > 0.0) {
        out.insert("aperture".into(), format!("f/{}", one_decimal(f)).into());
    }
    if let Some(speed) = image["shutter_speed"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != "0")
    {
        out.insert("shutter".into(), shutter_speed(speed).into());
    }
    if !page::empty(image.get("iso")) {
        out.insert(
            "iso".into(),
            format!("ISO {}", page::text(&image["iso"])).into(),
        );
    }
    if !page::empty(image.get("custom_film")) {
        out.insert("film".into(), image["custom_film"].clone());
    }
    if let Some(process) = image["process"]
        .as_str()
        .filter(|s| !s.is_empty() && *s != "0")
    {
        let mut chars = process.chars();
        let first = chars
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_default();
        out.insert(
            "process".into(),
            format!("{first}{}", chars.as_str()).into(),
        );
    }
    out
}

/// `GpsPrivacy::mask`.
fn mask_gps(value: &Value, expose: bool) -> Value {
    match numeric(value) {
        Some(f) if expose => f.into(),
        Some(f) => ((f * 100.0).round() / 100.0).into(),
        None => Value::Null,
    }
}

/// `ImagesService::enrichWithMetadata`: names for the equipment ids.
async fn image_metadata(db: &Db, images: &mut [Object]) -> slim::Result<()> {
    for (column, sql) in [
        ("camera_id", "SELECT id, make, model FROM cameras"),
        ("lens_id", "SELECT id, brand, model FROM lenses"),
        ("developer_id", "SELECT id, name FROM developers"),
        ("lab_id", "SELECT id, name FROM labs"),
        ("location_id", "SELECT id, name FROM locations"),
    ] {
        let ids: Vec<i64> = images
            .iter()
            .map(|i| id(&i[column]))
            .filter(|&v| v != 0)
            .collect();
        if ids.is_empty() {
            continue;
        }
        let sql = format!("{sql} WHERE id IN ({})", placeholders(ids.len()));
        let params: Vec<_> = ids.iter().map(|&v| v.into()).collect();
        let names: HashMap<i64, Value> = db
            .all(&sql, &params)
            .await?
            .into_iter()
            .map(|row| {
                let name = match row.get("name") {
                    Some(name) => name.clone(),
                    // trim(($row['make'] ?? '') . ' ' . ($row['model'] ?? ''))
                    None => {
                        let first = row.get("make").or(row.get("brand")).map(page::text).unwrap_or_default();
                        let full = format!("{first} {}", page::field(&row, "model"));
                        full.trim_matches([' ', '\t', '\n', '\r', '\0', '\x0b']).into()
                    }
                };
                (id(&row["id"]), name)
            })
            .collect();
        let key = column.replace("_id", "_name");
        for image in images.iter_mut() {
            if let Some(name) = names.get(&id(&image[column])) {
                image.insert(key.clone(), name.clone().into());
            }
        }
    }
    // ponytail: film references (film_name/film_display) are not ported; the seeded corpus uses custom_film text.
    if images.iter().any(|i| id(&i["film_id"]) != 0) {
        return Err(unported("image film references"));
    }
    Ok(())
}

/// `ImageVariantsService::eagerLoadEquipment` for one album.
async fn album_equipment(db: &Db, album_id: i64) -> HashMap<&'static str, Vec<Value>> {
    let concat = |a: &str, b: &str| {
        if db.is_sqlite() { format!("({a} || ' ' || {b})") } else { format!("CONCAT({a}, ' ', {b})") }
    };
    let sql = format!(
        "SELECT 'cameras' AS kind, {} AS name FROM album_camera ac JOIN cameras c ON c.id = ac.camera_id WHERE ac.album_id = ? \
        UNION ALL SELECT 'lenses', {} FROM album_lens al JOIN lenses l ON l.id = al.lens_id WHERE al.album_id = ? \
        UNION ALL SELECT 'film', {} FROM album_film af JOIN films f ON f.id = af.film_id WHERE af.album_id = ? \
        UNION ALL SELECT 'developers', d.name FROM album_developer ad JOIN developers d ON d.id = ad.developer_id WHERE ad.album_id = ? \
        UNION ALL SELECT 'labs', l.name FROM album_lab al JOIN labs l ON l.id = al.lab_id WHERE al.album_id = ? \
        UNION ALL SELECT 'locations', l.name FROM album_location al JOIN locations l ON l.id = al.location_id WHERE al.album_id = ?",
        concat("c.make", "c.model"),
        concat("l.brand", "l.model"),
        concat("f.brand", "f.name"),
    );
    let mut out: HashMap<&'static str, Vec<Value>> = HashMap::new();
    let found = db.all(&sql, &vec![album_id.into(); 6]).await.unwrap_or_default();
    for row in found {
        let (kind, name) = (page::field(&row, "kind"), row.get("name").and_then(Value::as_str).map(str::to_owned));
        let key = [
            "cameras",
            "lenses",
            "film",
            "developers",
            "labs",
            "locations",
        ]
        .into_iter()
        .find(|k| *k == kind);
        if let Some(key) = key {
            out.entry(key)
                .or_default()
                .push(name.unwrap_or_default().trim().into());
        }
    }
    out
}

/// `PageController::normalizeTemplateSettings` (columns; the other blocks are absent from the bundled templates).
fn normalize_settings(settings: &mut Object) -> slim::Result<()> {
    if let Some(Value::Object(columns)) = settings.get("columns") {
        let mut normalized = Object::new();
        for (device, max, fallback) in [("desktop", 6, 3), ("tablet", 4, 2), ("mobile", 2, 1)] {
            if let Some(mut value) = columns.get(device) {
                while let Some(inner) = value.get(device).filter(|_| value.is_object()) {
                    value = inner;
                }
                let n = settings::int(value);
                normalized.insert(
                    device.into(),
                    if (1..=max).contains(&n) { n } else { fallback }.into(),
                );
            }
        }
        settings.insert("columns".into(), normalized.into());
    }
    // ponytail: creative_layout and gallery_wall normalization are not ported.
    if settings
        .get("creative_layout")
        .is_some_and(Value::is_object)
        || settings.get("gallery_wall").is_some_and(Value::is_object)
    {
        return Err(unported("creative/gallery-wall template settings"));
    }
    Ok(())
}

/// `PageController::pickOgImagePath`.
fn og_image(variants: &[Value]) -> Option<String> {
    let mut by_name: Vec<(String, String)> = Vec::new();
    for v in variants {
        let path = v["path"].as_str().unwrap_or("");
        let name = v["variant"].as_str().unwrap_or("");
        if v["format"] != "jpg"
            || path.is_empty()
            || path == "0"
            || name == "blur"
            || name == "lqip"
        {
            continue;
        }
        match by_name.iter_mut().find(|(n, _)| n == name) {
            Some(entry) => entry.1 = path.to_owned(),
            None => by_name.push((name.to_owned(), path.to_owned())),
        }
    }
    for preferred in ["lg", "xl", "xxl", "md", "sm"] {
        if let Some((_, path)) = by_name.iter().find(|(n, _)| n == preferred) {
            return Some(path.clone());
        }
    }
    by_name.into_iter().next().map(|(_, p)| p)
}

fn format_score(format: &Value) -> i64 {
    match format.as_str() {
        Some("avif") => 3,
        Some("webp") => 2,
        Some("jpg" | "jpeg") => 1,
        _ => 0,
    }
}

fn equip_first(list: &[Value]) -> Value {
    match list.first() {
        Some(Value::Object(o)) => o.get("name").cloned().unwrap_or(Value::Object(o.clone())),
        Some(v) => v.clone(),
        None => Value::Null,
    }
}

/// `nav categories` (`NavigationService::getNavigationCategories`).
async fn nav_categories(db: &Db) -> slim::Result<Vec<Object>> {
    Ok(db.all("SELECT id, name, slug FROM categories ORDER BY COALESCE(parent_id, 0) ASC, sort_order ASC, name ASC", &[]).await?)
}

async fn gate(
    site: &Site,
    request: &Request,
    response: Response,
    st: &Settings,
    album: Object,
    template: &str,
    title: String,
) -> slim::Result<Response> {
    let mut ctx = page::globals(site, st, request).await?;
    ctx.insert(
        "categories".into(),
        nav_categories(&site.db)
            .await?
            .into_iter()
            .map(Value::Object)
            .collect(),
    );
    ctx.insert(
        "parent_categories".into(),
        navigation(&site.db)
            .await?
            .into_iter()
            .map(Value::Object)
            .collect(),
    );
    ctx.insert("album".into(), album.into());
    ctx.insert("page_title".into(), title.into());
    if template == "frontend/album_password.twig" {
        ctx.insert(
            "error".into(),
            request.query_param("error").cloned().unwrap_or(Value::Null),
        );
    }
    ctx.insert("robots".into(), "noindex,nofollow".into());
    ctx.insert("csrf".into(), page::text(&crate::session::of(request).get("csrf")).into());
    let response = page::render(site, request, response, template, ctx)?;
    Ok(response.with_header("Cache-Control", "private, no-store, must-revalidate"))
}

/// GET `/album/{slug}`.
pub async fn route(site: &Site, request: Request, response: Response, args: slim::RouteArgs) -> slim::Result<Response> {
    let slug = args.get("slug").unwrap_or_default().to_owned();
    handle(site, request, response, &slug).await
}

pub async fn handle(
    site: &Site,
    request: Request,
    response: Response,
    slug: &str,
) -> slim::Result<Response> {
    let db = &site.db;
    let st = settings::for_request(db, &request).await?;
    if request.query_param("template").is_some() {
        return Err(unported("the ?template= gallery switcher"));
    }
    let album = db
        .one(
            "SELECT a.*, c.name as category_name, c.slug as category_slug, \
             t.name as template_name, t.slug as template_slug, t.settings as template_settings, t.libs as template_libs \
             FROM albums a JOIN categories c ON c.id = a.category_id LEFT JOIN templates t ON t.id = a.template_id \
             WHERE a.slug = ? AND a.is_published = 1",
            &crate::params![slug],
        )
        .await?;
    let Some(mut album) = album else {
        let mut ctx = page::globals(site, &st, &request).await?;
        ctx.insert("page_title".into(), "404 — Album not found".into());
        ctx.insert("meta_description".into(), "Album not found or unpublished".into());
        return page::render(site, &request, response.with_status(404), "frontend/404.twig", ctx);
    };
    let session = crate::session::of(&request);
    let is_admin = crate::auth::is_admin(site, &session).await;
    let nsfw_consent = crate::auth::has_nsfw_consent(site, &request).await;
    let title = page::text(&album["title"]);
    let password_hash = page::field(&album, "password_hash");
    if !password_hash.is_empty()
        && !is_admin
        && !crate::auth::has_album_password_access(&session, id(&album["id"]), Some(&password_hash))
    {
        return gate(
            site,
            &request,
            response,
            &st,
            album,
            "frontend/album_password.twig",
            format!("{title} — Protected"),
        )
        .await;
    }
    if !page::empty(album.get("is_nsfw"))
        && !is_admin
        && password_hash.is_empty()
        && !crate::auth::has_nsfw_album_consent(site, &request, id(&album["id"])).await
    {
        return gate(
            site,
            &request,
            response,
            &st,
            album,
            "frontend/nsfw_gate.twig",
            format!("{title} — Age Verification Required"),
        )
        .await;
    }
    let album_id = id(&album["id"]);

    // Gallery template: the album's, else gallery.default_template_id, else Simple Grid.
    if !page::empty(album.get("custom_template_id")) {
        return Err(unported("custom gallery templates"));
    }
    let mut template_id = id(&album["template_id"]);
    if template_id == 0 {
        template_id = settings::int(settings::get(
            &st,
            "gallery.default_template_id",
            &Value::Null,
        ));
    }
    let template = if template_id > 0 {
        db.one("SELECT * FROM templates WHERE id = ?", &crate::params![template_id])
            .await?
    } else {
        None
    };
    let decoded = |t: &Object, key: &str| -> Value {
        t.get(key)
            .and_then(Value::as_str)
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null)
    };
    let (template_name, template_slug, mut template_settings) = match &template {
        Some(t) if !page::empty(Some(&decoded(t, "settings"))) => {
            let Value::Object(settings) = decoded(t, "settings") else {
                return Err(unported("list-shaped template settings"));
            };
            (
                t["name"].clone(),
                t.get("slug").cloned().unwrap_or("".into()),
                settings,
            )
        }
        _ => {
            let Value::Object(settings) =
                json!({"layout": "grid", "columns": {"desktop": 3, "tablet": 2, "mobile": 1}})
            else {
                unreachable!()
            };
            ("Simple Grid".into(), "".into(), settings)
        }
    };
    if template
        .as_ref()
        .is_some_and(|t| !page::empty(t.get("is_custom")))
    {
        return Err(unported("custom gallery templates"));
    }
    normalize_settings(&mut template_settings)?;
    template_settings.insert("template_slug".into(), template_slug.clone());
    let current_template_id = if template_id > 0 {
        Value::from(template_id)
    } else {
        Value::Null
    };

    let tags = db.all("SELECT t.* FROM tags t JOIN album_tag at ON at.tag_id = t.id WHERE at.album_id = ? ORDER BY t.name ASC", &crate::params![album_id]).await?;
    let cats = db
        .all("SELECT c.id, c.name, c.slug FROM categories c JOIN album_category ac ON ac.category_id = c.id WHERE ac.album_id = ? ORDER BY c.sort_order, c.name", &crate::params![album_id])
        .await?;

    let mut equipment: Vec<(&str, Vec<Value>)> = Vec::new();
    for (key, column) in [
        ("cameras", "custom_cameras"),
        ("lenses", "custom_lenses"),
        ("film", "custom_films"),
        ("developers", "custom_developers"),
        ("labs", "custom_labs"),
    ] {
        let list = album[column].as_str().map_or(Vec::new(), |s| {
            s.split('\n')
                .map(str::trim)
                .filter(|s| !s.is_empty() && *s != "0")
                .map(Value::from)
                .collect()
        });
        equipment.push((key, list));
    }
    let mut from_db = album_equipment(db, album_id).await;
    for (key, list) in equipment.iter_mut() {
        if list.is_empty() {
            *list = from_db.remove(key).unwrap_or_default();
        }
    }
    equipment.push(("locations", from_db.remove("locations").unwrap_or_default()));
    let equip = |equipment: &[(&str, Vec<Value>)], key: &str| {
        equipment
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| v.clone())
            .unwrap_or_default()
    };

    let expose_gps = settings::boolean(st.get("seo.expose_gps"), false);
    let mut images = db
        .all(
            "SELECT i.* FROM images i WHERE i.album_id = ? ORDER BY i.sort_order ASC, i.id ASC",
            &crate::params![album_id],
        )
        .await?;
    let mut variants_by_image: HashMap<i64, Vec<Value>> = HashMap::new();
    if !images.is_empty() {
        let sql = format!(
            "SELECT image_id, variant, format, path, width, height FROM image_variants WHERE image_id IN ({}) \
             AND path NOT LIKE '/storage/%' ORDER BY image_id, width DESC",
            placeholders(images.len())
        );
        let ids: Vec<_> = images.iter().map(|image| id(&image["id"]).into()).collect();
        for variant in db.all(&sql, &ids).await? {
            variants_by_image
                .entry(id(&variant["image_id"]))
                .or_default()
                .push(variant.into());
        }
    }
    for image in images.iter_mut() {
        for field in ["gps_lat", "gps_lng"] {
            if let Some(value) = image.get(field) {
                let masked = mask_gps(value, expose_gps);
                image.insert(field.into(), masked);
            }
        }
        image.insert(
            "variants".into(),
            variants_by_image
                .remove(&id(&image["id"]))
                .unwrap_or_default()
                .into(),
        );
        if !page::empty(image.get("exif")) {
            let exif: Value = image["exif"]
                .as_str()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(json!({}));
            let display = exif_display(&exif, image);
            image.insert("exif_display".into(), display.into());
        }
        image.shift_remove("exif");
        image.shift_remove("exif_extended");
    }
    image_metadata(db, &mut images).await?;

    let mut fill = |key: &str, field: &str, custom: &str, images: &[Object]| {
        let Some((_, list)) = equipment.iter_mut().find(|(k, _)| *k == key) else {
            return;
        };
        if !list.is_empty() {
            return;
        }
        for image in images {
            let value = image
                .get(field)
                .filter(|v| !v.is_null())
                .or_else(|| image.get(custom))
                .cloned()
                .unwrap_or_default();
            if !page::empty(Some(&value)) && !list.contains(&value) {
                list.push(value);
            }
        }
    };
    fill("cameras", "camera_name", "custom_camera", &images);
    fill("lenses", "lens_name", "custom_lens", &images);
    fill("film", "film_name", "custom_film", &images);

    let custom_fields = db
        .value(&format!(
            "SELECT (SELECT COUNT(*) FROM image_custom_fields WHERE image_id IN (SELECT id FROM images WHERE album_id = {album_id})) \
             + (SELECT COUNT(*) FROM album_custom_fields WHERE album_id = {album_id})"
        ), &[])
        .await
        .map_or(0, |v| id(&v));
    // ponytail: custom metadata fields are not ported; the seeded corpus has none.
    if custom_fields > 0 {
        return Err(unported("custom metadata fields"));
    }

    let (cameras, lenses, films, developers, labs) = (
        equip(&equipment, "cameras"),
        equip(&equipment, "lenses"),
        equip(&equipment, "film"),
        equip(&equipment, "developers"),
        equip(&equipment, "labs"),
    );
    for image in images.iter_mut() {
        image.insert("custom_fields".into(), json!([]));
        let variants = image["variants"].as_array().cloned().unwrap_or_default();
        let public: Vec<&Value> = variants
            .iter()
            .filter(|v| !v["path"].as_str().unwrap_or("").starts_with("/storage/"))
            .collect();
        let mut best: Option<&Value> = None;
        let mut best_score = -1;
        for v in &public {
            let score = format_score(&v["format"]) * 1_000_000 + id(&v["width"]);
            if score > best_score {
                best_score = score;
                best = Some(v);
            }
        }
        let best_url = best.map_or(String::new(), |v| {
            v["path"].as_str().unwrap_or("").to_owned()
        });
        let mut chosen: Option<&Value> = None;
        let mut best_width = 0;
        for v in &public {
            let width = id(&v["width"]);
            if width > best_width {
                best_width = width;
                chosen = Some(v);
            } else if let Some(current) = chosen.filter(|_| width == best_width)
                && format_score(&v["format"]) > format_score(&current["format"])
            {
                chosen = Some(v);
            }
        }
        let mut lightbox = chosen.map_or(best_url.clone(), |v| {
            v["path"].as_str().unwrap_or("").to_owned()
        });
        if lightbox.starts_with("/storage/") {
            lightbox = best_url.clone();
        }
        let own = |a: &str, b: Option<&str>| {
            let get = |k: &str| image.get(k).filter(|v| !v.is_null()).cloned();
            get(a).or_else(|| b.and_then(get)).unwrap_or(Value::Null)
        };
        let or_first = |v: Value, list: &[Value]| {
            if page::empty(Some(&v)) && !list.is_empty() {
                equip_first(list)
            } else {
                v
            }
        };
        let camera = or_first(own("camera_name", Some("custom_camera")), &cameras);
        let lens = or_first(own("lens_name", Some("custom_lens")), &lenses);
        let film = or_first(own("film_name", Some("custom_film")), &films);
        let developer = or_first(own("developer_name", None), &developers);
        let lab = or_first(own("lab_name", None), &labs);
        let location = image.get("location_name").cloned().unwrap_or_default();
        let esc = |v: &Value| crate::twig::escape_html(&page::text(v)).into_owned();
        let mut bits: Vec<String> = Vec::new();
        for (value, icon) in [
            (&camera, "fa-solid fa-camera"),
            (&lens, "fa-solid fa-dot-circle"),
            (&film, "fa-solid fa-film"),
            (&location, "fa-solid fa-map-marker-alt"),
            (&developer, "fa-solid fa-flask"),
            (&lab, "fa-solid fa-industry"),
        ] {
            if !page::empty(Some(value)) {
                bits.push(format!("<i class=\"{icon} mr-1\"></i>{}", esc(value)));
            }
        }
        if !page::empty(image.get("iso")) {
            bits.push(format!(
                "<i class=\"fa-solid fa-signal mr-1\"></i>ISO {}",
                settings::int(&image["iso"])
            ));
        }
        if let Some(speed) = image.get("shutter_speed").filter(|v| !page::empty(Some(v))) {
            let speed = page::text(speed);
            bits.push(format!(
                "<i class=\"fa-regular fa-clock mr-1\"></i>{}",
                crate::twig::escape_html(&shutter_speed(&speed))
            ));
        }
        if let Some(f) = image
            .get("aperture")
            .filter(|v| !page::empty(Some(v)))
            .and_then(numeric)
        {
            bits.push(format!(
                "<i class=\"fa-solid fa-circle-half-stroke mr-1\"></i>f/{}",
                one_decimal(f)
            ));
        }
        let mut caption = String::new();
        if !page::empty(image.get("caption")) {
            caption.push_str(&format!(
                "<div class=\"mb-2\">{}</div>",
                esc(&image["caption"])
            ));
        }
        if !bits.is_empty() {
            let spans: Vec<String> = bits
                .iter()
                .map(|b| format!("<span class=\"inline-flex items-center\">{b}</span>"))
                .collect();
            caption.push_str(&format!(
                "<div class=\"flex flex-wrap gap-x-3 gap-y-1 justify-center text-sm\">{}</div>",
                spans.join(" ")
            ));
        }
        let mut sources = json!({"avif": [], "jxl": [], "webp": [], "jpg": []});
        for v in &variants {
            let kind = v["variant"].as_str().unwrap_or("").to_ascii_lowercase();
            let path = v["path"].as_str().unwrap_or("");
            let Some(list) = v["format"]
                .as_str()
                .and_then(|f| sources.get_mut(f))
                .and_then(Value::as_array_mut)
            else {
                continue;
            };
            if kind == "blur"
                || kind == "lqip"
                || path.is_empty()
                || path == "0"
                || path.starts_with("/storage/")
            {
                continue;
            }
            list.push(format!("{path} {}w", id(&v["width"])).into());
        }
        let alt = if page::empty(image.get("alt_text")) {
            album["title"].clone()
        } else {
            image["alt_text"].clone()
        };
        for (key, value) in [
            ("camera_name", camera),
            ("lens_name", lens),
            ("film_name", film),
            ("developer_name", developer),
            ("lab_name", lab),
            ("location_name", location),
        ] {
            image.insert(key.into(), value);
        }
        let fallback = if best_url.is_empty() {
            lightbox.clone()
        } else {
            best_url.clone()
        };
        image.insert("url".into(), best_url.into());
        image.insert("lightbox_url".into(), lightbox.into());
        image.insert("caption_html".into(), caption.into());
        image.insert("alt".into(), alt);
        image.insert("sources".into(), sources);
        image.insert("fallback_src".into(), fallback.into());
    }

    let gallery_meta = json!({
        "id": album_id,
        "title": album["title"],
        "category": {"name": album["category_name"], "slug": album["category_slug"]},
        "categories": cats,
        "excerpt": album.get("excerpt").filter(|v| !v.is_null()).cloned().unwrap_or("".into()),
        "slug": album["slug"],
        "body": album.get("body").filter(|v| !v.is_null()).cloned().unwrap_or("".into()),
        "shoot_date": album.get("shoot_date").filter(|v| !v.is_null()).cloned().unwrap_or("".into()),
        "show_date": settings::int(album.get("show_date").filter(|v| !v.is_null()).unwrap_or(&1.into())),
        "tags": tags,
        "equipment": equipment.iter().map(|(k, v)| (k.to_string(), Value::from(v.clone()))).collect::<Object>(),
        "show_equipment": settings::int(album.get("show_equipment").filter(|v| !v.is_null()).unwrap_or(&1.into())) == 1,
        "allow_downloads": !page::empty(album.get("allow_downloads")),
        "cover": null,
    });
    let cover_id = id(&album["cover_image_id"]);
    let mut cover_variants: Vec<Value> = Vec::new();
    if cover_id != 0
        && db.one("SELECT 1 FROM images WHERE id = ?", &crate::params![cover_id]).await?.is_some()
    {
        cover_variants = db
            .all("SELECT * FROM image_variants WHERE image_id = ? ORDER BY variant ASC", &crate::params![cover_id])
            .await?
        .into_iter()
        .map(Value::Object)
        .collect();
    }
    if !page::empty(album.get("allow_template_switch")) {
        return Err(unported("the gallery template switcher"));
    }
    let mut page_template = page::field(&album, "album_page_template");
    if page_template.is_empty() {
        page_template = settings::string(&st, "gallery.page_template", "classic");
    }
    if page_template.starts_with("custom_") {
        return Err(unported("custom album page templates"));
    }
    if template_slug == "magazine-split" {
        template_settings.insert("layout".into(), "magazine".into());
    }
    let twig_template = match page_template.as_str() {
        "hero" => "frontend/gallery_hero.twig",
        "magazine" => "frontend/gallery_magazine.twig",
        _ => "frontend/gallery.twig",
    };
    let layout = db
        .value("SELECT published_json FROM album_layouts WHERE album_id = ?", &crate::params![album_id])
        .await
        .unwrap_or(Value::Null);
    if layout.as_str().is_some_and(|json| !json.trim().is_empty()) {
        return Err(unported("published album block layouts"));
    }

    let default_socials = json!([
        "behance",
        "whatsapp",
        "facebook",
        "x",
        "deviantart",
        "instagram",
        "pinterest",
        "telegram",
        "threads",
        "bluesky"
    ]);
    let enabled = match settings::get(&st, "social.enabled", &json!([])) {
        Value::Array(list) => list.clone(),
        Value::Object(map) => map.values().cloned().collect(),
        _ => default_socials.as_array().cloned().unwrap_or_default(),
    };
    let order = match settings::get(&st, "social.order", &json!([])) {
        Value::Array(list) => list.clone(),
        Value::Object(map) => map.values().cloned().collect(),
        _ => enabled.clone(),
    };
    let mut ordered: Vec<Value> = order.into_iter().filter(|s| enabled.contains(s)).collect();
    for social in &enabled {
        if !ordered.contains(social) {
            ordered.push(social.clone());
        }
    }
    let available: Value = serde_json::from_str(SOCIALS)?;

    album.shift_remove("password_hash");
    let seo_title = page::field(&album, "seo_title").trim().to_owned();
    let seo_title = if seo_title.is_empty() {
        title.clone()
    } else {
        seo_title
    };
    let seo_desc = page::field(&album, "seo_description").trim().to_owned();
    let seo_desc = if seo_desc.is_empty() {
        page::field(&album, "excerpt")
    } else {
        seo_desc
    };
    let og_override = page::field(&album, "og_image_path").trim().to_owned();
    let seo_image = if og_override.is_empty() {
        og_image(&cover_variants)
    } else {
        Some(og_override)
    };
    let mut seo = page::seo(
        &request,
        &st,
        &site.base_path,
        &seo_title,
        &seo_desc,
        seo_image.as_deref(),
        None,
    );
    let canonical = page::field(&album, "canonical_url").trim().to_owned();
    if !canonical.is_empty() {
        seo.insert("canonical_url".into(), canonical.into());
    }
    let mut ctx = page::globals(site, &st, &request).await?;
    let home = ctx["frontend_translations"]
        .get("nav.home")
        .filter(|v| v.is_string())
        .cloned()
        .unwrap_or("Home".into());
    let mut breadcrumbs = vec![json!({"name": home, "url": "/"})];
    if !page::empty(album.get("category_name")) && !page::empty(album.get("category_slug")) {
        breadcrumbs.push(json!({
            "name": page::field(&album, "category_name"),
            "url": format!("/category/{}", page::field(&album, "category_slug")),
        }));
    }
    breadcrumbs
        .push(json!({"name": title, "url": format!("/album/{}", page::field(&album, "slug"))}));
    let flag = |key: &str, yes: &'static str, no: &'static str| {
        if settings::truthy(album.get(key), true) {
            yes
        } else {
            no
        }
    };
    let robots = format!(
        "{},{}",
        flag("robots_index", "index", "noindex"),
        flag("robots_follow", "follow", "nofollow")
    );
    let masonry = |key: &str, default: i64| {
        settings::int(settings::get(&st, &format!("home.{key}"), &default.into()))
    };
    let data = json!({
        "album_layout_spec": null,
        "album": gallery_meta,
        "images": images,
        "template_name": template_name,
        "template_slug": template_slug,
        "template_settings": template_settings,
        "available_templates": [],
        "current_template_id": current_template_id,
        "album_ref": album["slug"],
        "categories": nav_categories(db).await?,
        "parent_categories": navigation(db).await?,
        "page_title": seo["page_title"],
        "meta_description": seo["meta_description"],
        "meta_image": seo["meta_image"],
        "seo_image_path": seo_image,
        "current_url": seo["current_url"],
        "canonical_url": seo["canonical_url"],
        "og_site_name": seo["og_site_name"],
        "robots": robots,
        "schema": seo["schema"],
        "canonical_base": seo["canonical_base"],
        "breadcrumbs": breadcrumbs,
        "enabled_socials": ordered,
        "available_socials": available,
        "current_album": {"id": album_id},
        "allow_downloads": !page::empty(album.get("allow_downloads")),
        "album_custom_fields": [],
        "home_masonry_settings": {
            "gap_h": masonry("masonry_gap_h", 0),
            "gap_v": masonry("masonry_gap_v", 0),
            "cols_desktop": masonry("masonry_col_desktop", 5),
            "cols_tablet": masonry("masonry_col_tablet", 3),
            "cols_mobile": masonry("masonry_col_mobile", 1),
            "layout_mode": settings::string(&st, "home.masonry_layout_mode", "fullwidth"),
        },
        "template_custom_css": "",
        "template_custom_js": "",
        "template_custom_twig": "",
        "custom_page_template": null,
        "page_custom_template_active": false,
        "page_custom_css": "",
        "page_custom_js": "",
        "is_admin": is_admin,
        "nsfw_consent": nsfw_consent,
        "csrf": page::text(&session.get("csrf")),
    });
    if let Value::Object(data) = data {
        ctx.extend(data);
    }
    let schema_type = page::field(&album, "schema_type").trim().to_owned();
    if !schema_type.is_empty() {
        ctx.insert("og_type".into(), schema_type.into());
    }
    // ponytail: PHP also loads the related albums of the category here but never renders them; the port skips that dead query.
    page::render(site, &request, response, twig_template, ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    // SPEC: CIM-7
    #[test]
    fn formats_exposure_like_php() {
        assert_eq!(shutter_speed("1/125"), "1/125s");
        assert_eq!(shutter_speed("2s"), "2s");
        assert_eq!(shutter_speed("300000/10000000"), "1/33s");
        assert_eq!(shutter_speed("0.5"), "1/2s");
        assert_eq!(shutter_speed("4"), "4s");
        assert_eq!(one_decimal(8.0), "8.0");
        assert_eq!(one_decimal(1.75), "1.8");
        assert_eq!(
            og_image(&[
                json!({"format": "jpg", "variant": "sm", "path": "/s"}),
                json!({"format": "jpg", "variant": "xl", "path": "/x"})
            ]),
            Some("/x".into())
        );
        assert_eq!(mask_gps(&json!(45.123456), false), json!(45.12));
    }
}
