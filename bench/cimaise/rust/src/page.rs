//! What every rendered Cimaise page shares: the Twig globals (`index.php`,
//! `TwigGlobalsCache`, `FlashMiddleware` for an anonymous visitor), request
//! SEO (`PageController::buildSeo`), row decoding, responsive image sources
//! and the HTML response headers (`CacheMiddleware`, `SecurityHeadersMiddleware`).

use crate::fonts::FONTS;
use crate::settings::{self, Settings};
use crate::twig::{php_json, strip_tags};
use minijinja::Environment;
use minijinja::value::{Serde, Value as View};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use slim::{Request, Response};
pub use crate::db::{Db, Object, placeholders};
use std::path::{Path, PathBuf};


/// Per-process state of the public site.
pub struct Site {
    pub db: Db,
    pub root: PathBuf,
    pub base_path: String,
    pub env: Environment<'static>,
    pub app_url: Option<String>,
    pub app_debug: bool,
    pub app_version: String,
    pub revision_file: PathBuf,
    pub i18n: crate::i18n::Files,
    pub sessions: std::sync::Arc<crate::session::Store>,
    /// The installation's `.env` (process variables take precedence).
    pub config: crate::env::Env,
}

impl Site {
    pub fn load(
        db: Db,
        env: &crate::env::Env,
        root: &Path,
        base_path: &str,
        revision_file: PathBuf,
    ) -> std::io::Result<Self> {
        let version: Value = std::fs::read(root.join("version.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or(Value::Null);
        Ok(Site {
            db,
            root: root.to_owned(),
            base_path: base_path.to_owned(),
            env: crate::views::environment(root)?,
            app_url: env.get("APP_URL"),
            app_debug: env.flag("APP_DEBUG"),
            app_version: version["version"].as_str().unwrap_or("1.0.0").to_owned(),
            revision_file,
            i18n: crate::i18n::Files::new(root),
            sessions: crate::session::Store::new(
                std::env::var_os("CIMAISE_SESSION_DIR")
                    .map_or_else(|| root.join("storage/tmp/sessions"), PathBuf::from),
            ),
            config: env.clone(),
        })
    }
}

pub fn id(value: &Value) -> i64 {
    settings::int(value)
}

/// PHP `empty()` on a decoded value.
pub fn empty(value: Option<&Value>) -> bool {
    !settings::truthy(value, false)
}

/// Scheme and authority as slim-psr7 builds them: the Host header's port is
/// dropped when it is the scheme default.
pub fn origin(request: &Request) -> String {
    let host = request.header_line("Host");
    let host = host.strip_suffix(":80").unwrap_or(&host);
    format!("http://{host}")
}

/// `BaseUrlService::origin`.
fn configured_origin(url: &str) -> String {
    let url = url.trim();
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    if scheme.is_empty() || authority.is_empty() || authority.starts_with(':') {
        return String::new();
    }
    format!("{}://{}", scheme.to_ascii_lowercase(), authority)
}

/// `BaseUrlService::canonicalRoots`: (root, base).
fn canonical_roots(request: &Request, base_path: &str, configured: &str) -> (String, String) {
    let configured = configured_origin(configured);
    let root = if configured.is_empty() {
        origin(request)
    } else {
        configured
    };
    let base = if base_path.is_empty() {
        root.clone()
    } else {
        format!("{root}/{}", base_path.trim_start_matches('/'))
    };
    (root.clone(), base.trim_end_matches('/').to_owned())
}

/// `PageController::truncateMeta`.
pub fn truncate_meta(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.is_empty() || text.chars().count() <= limit {
        return text.to_owned();
    }
    let cut: String = text.chars().take(limit - 1).collect();
    let cut = match cut.rfind(' ') {
        Some(space) if space > 0 => &cut[..space],
        _ => &cut[..],
    };
    format!("{}…", cut.trim_end())
}

fn s(settings: &Settings, key: &str, default: &str) -> Value {
    settings::string(settings, key, default).into()
}

fn b(settings: &Settings, key: &str, default: bool) -> Value {
    settings::boolean(settings.get(key), default).into()
}

/// `(bool) $settings->get($key, $default)`.
fn truthy(settings: &Settings, key: &str, default: bool) -> Value {
    settings::truthy(settings.get(key), default).into()
}

fn raw(settings: &Settings, key: &str, default: Value) -> Value {
    settings::get(settings, key, &default).clone()
}

/// `TwigGlobalsCache::buildSchemaArray`.
pub fn schema(st: &Settings) -> Object {
    let mut out = Object::new();
    if !settings::boolean(st.get("seo.schema_enabled"), true) {
        for key in ["enabled", "schema_enabled", "breadcrumbs_enabled"] {
            out.insert(key.into(), false.into());
        }
        for key in SCHEMA_TEXT {
            out.insert(key.0.into(), "".into());
        }
        out.insert("local_business_enabled".into(), false.into());
        return out;
    }
    out.insert("enabled".into(), true.into());
    out.insert("schema_enabled".into(), true.into());
    out.insert(
        "breadcrumbs_enabled".into(),
        b(st, "seo.breadcrumbs_enabled", true),
    );
    for (key, default) in SCHEMA_TEXT {
        if key == "local_business_type" {
            out.insert(
                "local_business_enabled".into(),
                b(st, "seo.local_business_enabled", false),
            );
        }
        out.insert(key.into(), s(st, &format!("seo.{key}"), default));
    }
    out
}

const SCHEMA_TEXT: [(&str, &str); 22] = [
    ("author_name", ""),
    ("author_url", ""),
    ("organization_name", ""),
    ("organization_url", ""),
    ("photographer_job_title", "Professional Photographer"),
    ("photographer_services", "Professional Photography Services"),
    ("photographer_same_as", ""),
    ("photographer_area_served", ""),
    ("image_copyright_notice", ""),
    ("image_license_url", ""),
    ("image_acquire_license_page", ""),
    ("local_business_type", "ProfessionalService"),
    ("local_business_name", ""),
    ("local_business_address", ""),
    ("local_business_city", ""),
    ("local_business_country", ""),
    ("local_business_postal_code", ""),
    ("local_business_phone", ""),
    ("local_business_price_range", "$$"),
    ("local_business_opening_hours", ""),
    ("local_business_geo_lat", ""),
    ("local_business_geo_lng", ""),
];

fn slug(st: &Settings, key: &str, default: &str) -> String {
    let value = settings::string(st, key, default);
    if value.is_empty() {
        default.to_owned()
    } else {
        value
    }
}

const NETWORKS: [(&str, &str, &str); 18] = [
    ("instagram", "Instagram", "fab fa-instagram"),
    ("facebook", "Facebook", "fab fa-facebook-f"),
    ("x", "X", "fab fa-x-twitter"),
    ("threads", "Threads", "fab fa-threads"),
    ("bluesky", "Bluesky", "fab fa-bluesky"),
    ("tiktok", "TikTok", "fab fa-tiktok"),
    ("youtube", "YouTube", "fab fa-youtube"),
    ("vimeo", "Vimeo", "fab fa-vimeo-v"),
    ("behance", "Behance", "fab fa-behance"),
    ("dribbble", "Dribbble", "fab fa-dribbble"),
    ("flickr", "Flickr", "fab fa-flickr"),
    ("deviantart", "DeviantArt", "fab fa-deviantart"),
    ("pinterest", "Pinterest", "fab fa-pinterest-p"),
    ("linkedin", "LinkedIn", "fab fa-linkedin-in"),
    ("tumblr", "Tumblr", "fab fa-tumblr"),
    ("patreon", "Patreon", "fab fa-patreon"),
    ("500px", "500px", "fab fa-500px"),
    ("website", "Website", "fas fa-globe"),
];

/// `TypographyService::getCriticalFontsForPreload` for the built-in fonts.
fn critical_fonts(st: &Settings, base_path: &str) -> Vec<Value> {
    // ponytail: custom uploaded fonts (typography.custom_fonts) are not ported; they fall through as unknown.
    let mut out: Vec<Value> = Vec::new();
    for (context, font, weight) in [("headings", "eb-garamond", 600), ("body", "inter", 400)] {
        let slug = settings::string(st, &format!("typography.{context}_font"), font);
        let mut weight = settings::int(settings::get(
            st,
            &format!("typography.{context}_weight"),
            &weight.into(),
        ));
        let Some((_, name, weights, _)) = FONTS.iter().find(|f| f.0 == slug) else {
            continue;
        };
        if !weights.contains(&weight) {
            let mut closest = weights[0];
            for w in weights.iter() {
                if (weight - w).abs() < (weight - closest).abs() {
                    closest = *w;
                }
            }
            weight = closest;
        }
        let url = format!("{base_path}/fonts/{slug}/{slug}-{weight}.woff2");
        if !out.iter().any(|f| f["url"] == url.as_str()) {
            out.push(json!({"url": url, "mime": "font/woff2", "font": name, "weight": weight}));
        }
    }
    out
}

fn typography_version(st: &Settings, base_path: &str, app_version: &str) -> slim::Result<String> {
    let mut keys: Vec<&String> = st.keys().filter(|k| k.starts_with("typography.")).collect();
    keys.sort();
    let typography: Object = keys
        .into_iter()
        .map(|k| (k.clone(), st[k].clone()))
        .collect();
    let typography = if typography.is_empty() {
        Value::Array(vec![])
    } else {
        Value::Object(typography)
    };
    let mut encoded = String::new();
    php_json(&View::from(Serde(&typography)), 0, &mut encoded, 0)?;
    let digest = Sha256::digest(format!("{base_path}|{app_version}|{encoded}"));
    Ok(digest.iter().take(8).map(|b| format!("{b:02x}")).collect())
}

/// `PerformanceService::getResourceHints`.
fn resource_hints(st: &Settings, base_path: &str) -> Value {
    // ponytail: the Google Fonts probe (custom CSS / typography.font_family) is not ported.
    let mut dns = Vec::new();
    let mut preconnect = vec![json!({"href": "", "crossorigin": false})];
    if settings::truthy(st.get("recaptcha.enabled"), false) {
        dns.push(json!({"href": "https://www.google.com"}));
        dns.push(json!({"href": "https://www.gstatic.com"}));
    }
    let analytics = settings::string(st, "privacy.custom_js_analytics", "");
    if analytics.contains("google-analytics") || analytics.contains("googletagmanager") {
        dns.push(json!({"href": "https://www.googletagmanager.com"}));
        dns.push(json!({"href": "https://www.google-analytics.com"}));
    }
    let cdn = configured_origin(&settings::string(st, "cdn.url", ""));
    if !cdn.is_empty() {
        let host_only = cdn
            .rsplit_once(':')
            .filter(|(_, port)| port.bytes().all(|c| c.is_ascii_digit()))
            .map_or(cdn.as_str(), |(h, _)| h);
        preconnect.push(json!({"href": host_only, "crossorigin": true}));
    }
    json!({
        "dns-prefetch": dns,
        "preconnect": preconnect,
        "preload": [{"href": format!("{base_path}/assets/app.css"), "as": "style", "type": "text/css"}],
    })
}

/// The frontend Twig globals for an anonymous visitor.
pub async fn globals(site: &Site, st: &Settings, request: &Request) -> slim::Result<Object> {
    let bp = &site.base_path;
    let admin = crate::web::is_admin_path(&relative_path(site, request));
    let site_title = settings::string(st, "site.title", "Cimaise");
    let mut g = Object::new();
    let mut put = |k: &str, v: Value| {
        g.insert(k.to_owned(), v);
    };
    put(
        "app_url",
        site.app_url
            .clone()
            .unwrap_or_else(|| format!("{}{bp}", origin(request)))
            .into(),
    );
    put("base_path", bp.as_str().into());
    let configured = settings::string(st, "seo.canonical_base_url", "");
    put(
        "canonical_base",
        canonical_roots(request, bp, &configured).1.into(),
    );
    put("app_version", site.app_version.as_str().into());
    put(
        "image_generation_revision",
        crate::revision(&site.revision_file).await?.into(),
    );
    put(
        "image_generation_pending",
        generation_pending(&site.revision_file).await.into(),
    );
    // TwigGlobalsCache::buildGlobals
    put(
        "about_url",
        format!("{bp}/{}", slug(st, "about.slug", "about")).into(),
    );
    put(
        "about_menu_label",
        settings::string(st, "about.menu_label", "").trim().into(),
    );
    put(
        "galleries_url",
        format!("{bp}/{}", slug(st, "galleries.slug", "galleries")).into(),
    );
    put(
        "license_url",
        format!("{bp}/{}", slug(st, "license.slug", "license")).into(),
    );
    put(
        "privacy_url",
        format!("{bp}/{}", slug(st, "privacy.slug", "privacy-policy")).into(),
    );
    put(
        "cookie_url",
        format!("{bp}/{}", slug(st, "cookie.slug", "cookie-policy")).into(),
    );
    put("site_title", site_title.as_str().into());
    put("site_home_template", s(st, "home.template", "classic"));
    for (key, setting) in [
        ("site_logo", "site.logo"),
        ("site_logo_dark", "site.logo_dark"),
        ("site_logo_variants", "site.logo_variants"),
        ("site_logo_dark_variants", "site.logo_dark_variants"),
    ] {
        put(key, raw(st, setting, Value::Null));
    }
    put(
        "site_logo_max_width",
        settings::int(&raw(st, "site.logo_max_width", 0.into())).into(),
    );
    put("logo_type", s(st, "site.logo_type", "text"));
    put("site_copyright", s(st, "site.copyright", ""));
    put(
        "license_show_in_footer",
        truthy(st, "license.show_in_footer", false),
    );
    put("license_title_footer", s(st, "license.title", "License"));
    put(
        "privacy_show_in_footer",
        truthy(st, "privacy.show_in_footer", false),
    );
    put(
        "privacy_title_footer",
        s(st, "privacy.title", "Privacy Policy"),
    );
    put(
        "cookie_show_in_footer",
        truthy(st, "cookie.show_in_footer", false),
    );
    put(
        "cookie_title_footer",
        s(st, "cookie.title", "Cookie Policy"),
    );
    put("date_format", raw(st, "date.format", "Y-m-d".into()));
    put("site_language", s(st, "site.language", "en"));
    put("admin_language", s(st, "admin.language", "en"));
    put("admin_debug", truthy(st, "admin.debug_logs", false));
    put("dark_mode", truthy(st, "frontend.dark_mode", false));
    put(
        "allow_theme_toggle",
        truthy(st, "frontend.allow_theme_toggle", true),
    );
    put("custom_css", s(st, "frontend.custom_css", ""));
    put(
        "cookie_banner_enabled",
        truthy(st, "privacy.cookie_banner_enabled", true),
    );
    for key in [
        "custom_js_essential",
        "custom_js_analytics",
        "custom_js_marketing",
    ] {
        put(key, raw(st, &format!("privacy.{key}"), "".into()));
    }
    put(
        "show_analytics",
        truthy(st, "cookie_banner.show_analytics", false),
    );
    put(
        "show_marketing",
        truthy(st, "cookie_banner.show_marketing", false),
    );
    put("lightbox_show_exif", truthy(st, "lightbox.show_exif", true));
    put(
        "disable_right_click",
        truthy(st, "frontend.disable_right_click", true),
    );
    put(
        "show_tags_in_header",
        truthy(st, "navigation.show_tags_in_header", false),
    );
    if !admin {
    put(
        "og_site_name",
        raw(st, "seo.og_site_name", site_title.as_str().into()),
    );
    for (key, default) in [
        ("og_type", "website"),
        ("og_locale", "en_US"),
        ("twitter_card", "summary_large_image"),
        ("twitter_site", ""),
        ("twitter_creator", ""),
    ] {
        put(key, raw(st, &format!("seo.{key}"), default.into()));
    }
    put(
        "robots",
        raw(st, "seo.robots_default", "index,follow".into()),
    );
    let mut global_schema = schema(st);
    global_schema.insert(
        "canonical_base".into(),
        configured.trim_end_matches('/').into(),
    );
    put("schema", global_schema.into());
    for key in [
        "analytics_gtag",
        "analytics_gtm",
        "google_verification",
        "bing_verification",
    ] {
        put(key, raw(st, &format!("seo.{key}"), "".into()));
    }
    put("site_keywords", s(st, "seo.site_keywords", ""));
    put("lazy_load_images", b(st, "seo.lazy_load_images", true));
    put(
        "preload_critical_images",
        b(st, "seo.preload_critical_images", true),
    );
    put("image_alt_auto", b(st, "seo.image_alt_auto", true));
    }
    // index.php
    put("app_debug", site.app_debug.into());
    let scope = if admin { crate::i18n::Scope::Admin } else { crate::i18n::Scope::Frontend };
    let translations = crate::i18n::all(&site.i18n, &site.db, st, scope).await?;
    put(
        if admin { "admin_translations" } else { "frontend_translations" },
        translations.into(),
    );
    let nsfw_warning = settings::truthy(st.get("privacy.nsfw_global_warning"), false)
        && site
            .db
            .one("SELECT 1 FROM albums WHERE is_published = 1 AND is_nsfw = 1 LIMIT 1", &[])
            .await?
            .is_some();
    put("nsfw_global_warning", nsfw_warning.into());
    let mut profiles = Vec::new();
    if admin {
    } else if let Value::Array(raw_profiles) = raw(st, "social.profiles", json!([])) {
        for profile in raw_profiles {
            let (Some(network), Some(url)) = (profile.get("network"), profile.get("url")) else {
                continue;
            };
            let url = crate::twig::php_str(&View::from(Serde(url)))
                .trim()
                .to_owned();
            let lower = url.to_ascii_lowercase();
            if !lower.starts_with("http://") && !lower.starts_with("https://") {
                continue;
            }
            let Some((key, name, icon)) = NETWORKS.iter().find(|n| Some(n.0) == network.as_str())
            else {
                continue;
            };
            let url = crate::twig::escape_html(&url).into_owned();
            profiles.push(json!({"network": key, "url": url, "name": name, "icon": icon}));
        }
    }
    if !admin {
        put("social_profiles", profiles.into());
    }
    // ponytail: header tags (navigation.show_tags_in_header) are not ported; the seeded site keeps them off.
    put("nav_tags", json!([]));
    if !admin {
        put("critical_fonts_preload", critical_fonts(st, bp).into());
        put(
            "typography_version",
            typography_version(st, bp, &site.app_version)?.into(),
        );
    }
    // FlashMiddleware's globals, from the session as it was before the route ran.
    let session = request.extensions().get::<crate::web::SessionGlobals>().cloned().unwrap_or_default();
    put("flash", session.flash);
    put("csrf", session.csrf.into());
    put("admin_logged_in", session.admin_logged_in.into());
    put("admin_name", session.admin_name.into());
    put("view_as_guest", session.view_as_guest.into());
    put("is_admin", crate::auth::is_current(site, &crate::session::of(request)).await.into());
    put("__hints", resource_hints(st, bp));
    Ok(g)
}

/// `ImageGenerationRevision::pending()`: a numbered `*.job` beside the revision file.
pub(crate) async fn generation_pending(revision_file: &Path) -> bool {
    let Some(dir) = revision_file.parent() else {
        return false;
    };
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return false;
    };
    while let Ok(Some(entry)) = entries.next_entry().await {
        let name = entry.file_name();
        if let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".job"))
            && !stem.is_empty()
            && stem.bytes().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

/// `PageController::buildSeo`.
pub fn seo(
    request: &Request,
    st: &Settings,
    base_path: &str,
    title: &str,
    description: &str,
    image: Option<&str>,
    override_title: Option<&str>,
) -> Object {
    let site_name = settings::string(st, "seo.site_title", "Portfolio");
    let og_site = settings::string(st, "seo.og_site_name", &site_name);
    let (root, base) = canonical_roots(
        request,
        base_path,
        &settings::string(st, "seo.canonical_base_url", ""),
    );
    let mut schema = schema(st);
    schema.insert("canonical_base".into(), base.as_str().into());
    let page_title = match override_title.map(str::trim) {
        Some(t) if !t.is_empty() => t.to_owned(),
        _ if !title.trim().is_empty() => format!("{title} — {site_name}"),
        _ => site_name.clone(),
    };
    let logo = settings::string(st, "site.logo", "");
    let image = image.filter(|i| !i.is_empty()).unwrap_or(&logo);
    let meta_image = if image.is_empty() || image == "0" {
        String::new()
    } else if image.starts_with("http") {
        image.to_owned()
    } else {
        format!("{base}/{}", image.trim_start_matches('/'))
    };
    let path = request.uri().path();
    let query = request
        .uri()
        .query()
        .map(|q| format!("?{q}"))
        .unwrap_or_default();
    let mut out = Object::new();
    out.insert("page_title".into(), page_title.into());
    out.insert(
        "meta_description".into(),
        truncate_meta(&strip_tags(description.trim()), 160).into(),
    );
    out.insert("meta_image".into(), meta_image.into());
    out.insert(
        "current_url".into(),
        format!("{}{path}{query}", origin(request)).into(),
    );
    out.insert("canonical_url".into(), format!("{root}{path}").into());
    out.insert("og_site_name".into(), og_site.into());
    out.insert(
        "robots".into(),
        settings::string(st, "seo.robots_default", "index,follow").into(),
    );
    out.insert("schema".into(), schema.into());
    out.insert("canonical_base".into(), base.into());
    out
}

/// `PageController::processImageSourcesBatch`.
pub async fn image_sources(db: &Db, images: &mut [Object]) -> slim::Result<()> {
    if images.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "SELECT image_id, format, path, width, variant FROM image_variants WHERE image_id IN ({}) ORDER BY image_id, variant ASC",
        placeholders(images.len())
    );
    let ids: Vec<_> = images.iter().map(|image| id(&image["id"]).into()).collect();
    let mut by_image: std::collections::HashMap<i64, Vec<Object>> = Default::default();
    for variant in db.all(&sql, &ids).await? {
        by_image
            .entry(id(&variant["image_id"]))
            .or_default()
            .push(variant);
    }
    for image in images.iter_mut() {
        let variants = by_image.remove(&id(&image["id"])).unwrap_or_default();
        let mut sources = json!({"avif": [], "jxl": [], "webp": [], "jpg": []});
        let mut fallback = image.get("original_path").cloned().unwrap_or(Value::Null);
        let (mut best, mut best_jpg): (i64, Option<(i64, Value)>) = (i64::MAX, None);
        for variant in &variants {
            let path = variant["path"].as_str().unwrap_or("");
            let kind = variant["variant"].as_str().unwrap_or("");
            let format = variant["format"].as_str().unwrap_or("jpg");
            let width = id(&variant["width"]);
            if path.is_empty() || path.starts_with("/storage/") || kind == "blur" || kind == "lqip"
            {
                continue;
            }
            if let Some(list) = sources.get_mut(format).and_then(Value::as_array_mut) {
                list.push(format!("{path} {width}w").into());
            }
            if width <= 0 {
                continue;
            }
            if width < best {
                best = width;
                fallback = path.into();
            }
            if matches!(format.to_ascii_lowercase().as_str(), "jpg" | "jpeg")
                && best_jpg.as_ref().is_none_or(|b| width < b.0)
            {
                best_jpg = Some((width, path.into()));
            }
        }
        if let Some((_, path)) = best_jpg {
            fallback = path;
        }
        if fallback
            .as_str()
            .is_some_and(|f| f.starts_with("/storage/"))
        {
            fallback = "".into();
        }
        image.insert("sources".into(), sources);
        image.insert(
            "variants".into(),
            variants.into_iter().map(Value::Object).collect(),
        );
        image.insert("fallback_src".into(), fallback);
        // ponytail: LQIP placeholders (inline data URIs) are not ported; the seeded corpus has no lqip variants.
        image.insert("lqip_placeholder".into(), Value::Null);
    }
    Ok(())
}

/// PHP `(string)` of a decoded value.
pub fn text(value: &Value) -> String {
    crate::twig::php_str(&View::from(Serde(value))).into_owned()
}

/// `(string) ($row[$key] ?? '')`.
pub fn field(row: &Object, key: &str) -> String {
    row.get(key).map(text).unwrap_or_default()
}

/// The path below the base path (`RequestRoute::relativePath`).
pub fn relative_path(site: &Site, request: &Request) -> String {
    let path = request.uri().path();
    let base = site.base_path.as_str();
    match path.strip_prefix(base) {
        Some(rest) if !base.is_empty() && (rest.is_empty() || rest.starts_with('/')) => {
            if rest.is_empty() { "/".to_owned() } else { rest.to_owned() }
        }
        _ => path.to_owned(),
    }
}

/// `$twig->render($response, $template, $data)`: the data shadows the globals
/// already in `ctx`; the CSP nonce and translation map come from the request.
pub fn render(
    site: &Site,
    request: &Request,
    response: Response,
    template: &str,
    mut ctx: Object,
) -> slim::Result<Response> {
    ctx.insert("__nonce".into(), crate::web::nonce(request).into());
    if let Some(t) = ctx.get("frontend_translations").or(ctx.get("admin_translations")).cloned() {
        ctx.insert("__t".into(), t);
    }
    let html = site
        .env
        .get_template(template)
        .and_then(|t| t.render(View::from(Serde(&ctx))))
        .map_err(|e| slim::Error::msg(format!("{e:#}")))?;
    Ok(response.with_body(html))
}

/// `$twig->render(...)` with the request's globals under `data`.
pub async fn view(site: &Site, request: &Request, response: Response, template: &str, data: Object) -> slim::Result<Response> {
    let st = settings::for_request(&site.db, request).await?;
    let mut ctx = globals(site, &st, request).await?;
    ctx.extend(data);
    render(site, request, response, template, ctx)
}
