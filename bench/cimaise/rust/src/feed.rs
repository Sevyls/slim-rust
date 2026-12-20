use crate::{cache, settings};
use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};
use chrono_tz::Tz;
use slim::http::Request;
use crate::db::Db;
use crate::page::field;
use serde_json::Value;
use std::fmt::Write;

#[derive(Clone, Copy)]
pub enum Format {
    Rss,
    Atom,
}

struct Item {
    title: String,
    url: String,
    excerpt: String,
    cover: String,
    date: Option<String>,
}

pub struct FeedResponse {
    pub body: String,
    pub content_type: &'static str,
    pub cache_control: String,
    pub expires: Option<String>,
}

fn trim(value: &str) -> &str {
    value.trim_matches([' ', '\t', '\n', '\r', '\x0b', '\0'])
}

fn xml(value: &str, attribute: bool) -> String {
    let mut result = String::new();
    for c in value.chars() {
        match c {
            '&' => result.push_str("&amp;"),
            '<' => result.push_str("&lt;"),
            '>' => result.push_str("&gt;"),
            '"' if attribute => result.push_str("&quot;"),
            '\r' => result.push_str("&#13;"),
            '\n' if attribute => result.push_str("&#10;"),
            '\t' if attribute => result.push_str("&#9;"),
            _ => result.push(c),
        }
    }
    result
}

fn element(output: &mut String, indent: usize, name: &str, value: &str) {
    writeln!(
        output,
        "{}<{name}>{}</{name}>",
        " ".repeat(indent),
        xml(value, false)
    )
    .expect("writing to a string cannot fail");
}

fn parse_date(value: Option<&str>, timezone: Tz, now: DateTime<Utc>) -> slim::Result<DateTime<Tz>> {
    let Some(value) = value else {
        return Ok(now.with_timezone(&timezone));
    };
    if let Ok(date) = DateTime::parse_from_rfc3339(value) {
        return Ok(date.with_timezone(&timezone));
    }
    let parsed = NaiveDateTime::parse_from_str(value, "%Y-%m-%d %H:%M:%S").or_else(|_| {
        NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .map(|d| d.and_hms_opt(0, 0, 0).expect("midnight is valid"))
    })?;
    timezone
        .from_local_datetime(&parsed)
        .earliest()
        .ok_or_else(|| slim::Error::msg(format!("Invalid local feed timestamp: {value}")))
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty() && text != "0")
}

pub async fn render(
    db: &Db,
    request: &Request,
    base_path: &str,
    timezone: Tz,
    format: Format,
) -> slim::Result<FeedResponse> {
    let settings = settings::load(db).await?;
    let canonical = settings::string(&settings, "seo.canonical_base_url", "");
    let base = if !trim(&canonical).is_empty() {
        trim(&canonical).trim_end_matches('/').to_owned()
    } else {
        let scheme = request.uri().scheme_str().unwrap_or("http");
        let authority = request
            .uri()
            .authority()
            .map(|a| a.as_str().to_owned())
            .unwrap_or_else(|| request.header_line("Host"));
        format!("{scheme}://{authority}{base_path}")
    };
    let title = settings::string(&settings, "site.title", "Cimaise");
    let title = if trim(&title).is_empty() {
        "Cimaise"
    } else {
        trim(&title)
    };
    let language = settings::string(&settings, "site.language", "en");
    let language = if trim(&language).is_empty() {
        "en"
    } else {
        trim(&language)
    };

    let rows = db.all(
        "SELECT a.id, a.title, a.slug, a.excerpt, a.published_at,
         (SELECT v.path FROM image_variants v WHERE v.image_id = a.cover_image_id AND v.variant = 'sm' AND v.format = 'jpg' LIMIT 1) AS explicit_cover,
         (SELECT v.path FROM images i LEFT JOIN image_variants v ON v.image_id = i.id AND v.variant = 'sm' AND v.format = 'jpg'
          WHERE i.album_id = a.id ORDER BY i.sort_order ASC, i.id ASC LIMIT 1) AS fallback_cover
         FROM albums a
         WHERE a.is_published = 1 AND (a.password_hash IS NULL OR a.password_hash = '') AND a.is_nsfw = 0
         ORDER BY CASE WHEN a.published_at IS NULL THEN 1 ELSE 0 END, a.published_at DESC, a.id DESC LIMIT 30", &[]
    ).await?;
    let latest = db.value(
        "SELECT MAX(a.published_at) FROM albums a WHERE a.is_published = 1 AND (a.password_hash IS NULL OR a.password_hash = '') AND a.is_nsfw = 0", &[]
    ).await?.as_str().map(str::to_owned);
    let mut items = Vec::new();
    for row in rows {
        let text = |key: &str| row.get(key).and_then(Value::as_str).map(str::to_owned);
        let slug = field(&row, "slug");
        let excerpt = text("excerpt");
        let explicit = nonempty(text("explicit_cover"));
        let fallback = nonempty(text("fallback_cover"));
        let cover = explicit
            .or(fallback)
            .map_or_else(String::new, |path| format!("{base}{path}"));
        items.push(Item {
            title: field(&row, "title"),
            url: format!("{base}/album/{slug}"),
            excerpt: trim(excerpt.as_deref().unwrap_or("")).to_owned(),
            cover,
            date: text("published_at"),
        });
    }
    let now = Utc::now();
    let mut output = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    match format {
        Format::Rss => {
            output.push_str(
                "<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n  <channel>\n",
            );
            element(&mut output, 4, "title", title);
            element(
                &mut output,
                4,
                "description",
                &format!("{title} — recent albums"),
            );
            element(&mut output, 4, "link", &format!("{base}/"));
            element(&mut output, 4, "language", language);
            writeln!(
                output,
                "    <atom:link href=\"{}/feed.xml\" rel=\"self\" type=\"application/rss+xml\"/>",
                xml(&base, true)
            )?;
            if let Some(latest) = latest.as_deref() {
                element(
                    &mut output,
                    4,
                    "lastBuildDate",
                    &parse_date(Some(latest), timezone, now)?
                        .format("%a, %d %b %Y %H:%M:%S %z")
                        .to_string(),
                );
            }
            for item in &items {
                output.push_str("    <item>\n");
                element(&mut output, 6, "title", &item.title);
                element(&mut output, 6, "link", &item.url);
                writeln!(
                    output,
                    "      <guid isPermaLink=\"true\">{}</guid>",
                    xml(&item.url, false)
                )?;
                if let Some(date) = item.date.as_deref() {
                    element(
                        &mut output,
                        6,
                        "pubDate",
                        &parse_date(Some(date), timezone, now)?
                            .format("%a, %d %b %Y %H:%M:%S %z")
                            .to_string(),
                    );
                }
                let mut html = String::new();
                if !item.cover.is_empty() {
                    write!(
                        html,
                        "<p><img src=\"{}\" alt=\"{}\"></p>",
                        slim::php::htmlspecialchars(&item.cover),
                        slim::php::htmlspecialchars(&item.title)
                    )?;
                }
                if !item.excerpt.is_empty() {
                    write!(
                        html,
                        "<p>{}</p>",
                        slim::php::htmlspecialchars(&item.excerpt)
                    )?;
                }
                let description = if html.is_empty() { &item.title } else { &html };
                writeln!(
                    output,
                    "      <description><![CDATA[{}]]></description>",
                    description.replace("]]>", "]]]]><![CDATA[>")
                )?;
                if !item.cover.is_empty() {
                    writeln!(
                        output,
                        "      <enclosure url=\"{}\" type=\"image/jpeg\" length=\"0\"/>",
                        xml(&item.cover, true)
                    )?;
                }
                output.push_str("    </item>\n");
            }
            output.push_str("  </channel>\n</rss>\n");
        }
        Format::Atom => {
            output.push_str("<feed xmlns=\"http://www.w3.org/2005/Atom\">\n");
            element(&mut output, 2, "title", title);
            element(&mut output, 2, "id", &format!("{base}/"));
            output.push_str("  <author>\n");
            element(&mut output, 4, "name", title);
            output.push_str("  </author>\n");
            writeln!(
                output,
                "  <link href=\"{}/feed/atom\" rel=\"self\"/>",
                xml(&base, true)
            )?;
            writeln!(output, "  <link href=\"{}/\"/>", xml(&base, true))?;
            element(
                &mut output,
                2,
                "updated",
                &parse_date(latest.as_deref(), timezone, now)?
                    .format("%Y-%m-%dT%H:%M:%S%:z")
                    .to_string(),
            );
            for item in &items {
                output.push_str("  <entry>\n");
                element(&mut output, 4, "title", &item.title);
                element(&mut output, 4, "id", &item.url);
                writeln!(output, "    <link href=\"{}\"/>", xml(&item.url, true))?;
                element(
                    &mut output,
                    4,
                    "updated",
                    &parse_date(item.date.as_deref(), timezone, now)?
                        .format("%Y-%m-%dT%H:%M:%S%:z")
                        .to_string(),
                );
                let summary = if item.excerpt.is_empty() {
                    &item.title
                } else {
                    &item.excerpt
                };
                writeln!(
                    output,
                    "    <summary type=\"text\">{}</summary>",
                    xml(summary, false)
                )?;
                output.push_str("  </entry>\n");
            }
            output.push_str("</feed>\n");
        }
    }
    let (content_type, cache_control, expires) = match format {
        Format::Rss => {
            let headers = cache::asset(
                &settings,
                "performance.static_cache_max_age",
                "31536000",
                "immutable",
                "public, max-age=900",
            )?;
            (
                "application/rss+xml; charset=utf-8",
                headers.cache_control,
                headers.expires,
            )
        }
        Format::Atom => (
            "application/atom+xml; charset=utf-8",
            "public, max-age=900".to_owned(),
            None,
        ),
    };
    Ok(FeedResponse {
        body: output,
        content_type,
        cache_control,
        expires,
    })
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
        for sql in [
            "CREATE TABLE settings (`key` TEXT PRIMARY KEY, `value` TEXT)",
            "CREATE TABLE albums (id INTEGER PRIMARY KEY, title TEXT, slug TEXT, excerpt TEXT, published_at TEXT, cover_image_id INTEGER, is_published INTEGER, password_hash TEXT, is_nsfw INTEGER)",
            "CREATE TABLE images (id INTEGER PRIMARY KEY, album_id INTEGER, sort_order INTEGER)",
            "CREATE TABLE image_variants (image_id INTEGER, variant TEXT, format TEXT, path TEXT)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }
        pool
    }

    // SPEC: CIM-3
    #[tokio::test]
    async fn feeds_only_publish_public_albums_and_escape_data() {
        let pool = database().await;
        sqlx::query("INSERT INTO settings VALUES ('site.title', 'Art & Travel'), ('seo.canonical_base_url', 'https://example.test/portfolio/')")
            .execute(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO albums VALUES
            (1, 'Public & <safe>', 'public', 'A & B', '2026-03-01 10:00:00', 11, 1, NULL, 0),
            (2, 'Locked secret', 'locked', NULL, '2026-04-01 10:00:00', NULL, 1, 'hash', 0),
            (3, 'NSFW secret', 'nsfw', NULL, '2026-04-01 10:00:00', NULL, 1, NULL, 1),
            (4, 'Draft secret', 'draft', NULL, '2026-04-01 10:00:00', NULL, 0, NULL, 0),
            (5, 'Empty ]]> title', 'empty', NULL, NULL, NULL, 1, NULL, 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO images VALUES (11, 1, 0)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO image_variants VALUES (11, 'sm', 'jpg', '/media/a.jpg')")
            .execute(&pool)
            .await
            .unwrap();
        let request = Request::get("/feed.xml").with_header("Host", "ignored.test");
        let rss = render(&Db::Sqlite(pool.clone()), &request, "", chrono_tz::Europe::Zurich, Format::Rss)
            .await
            .unwrap();
        assert!(
            rss.body
                .contains("<title>Public &amp; &lt;safe&gt;</title>")
        );
        assert!(
            rss.body
                .contains("https://example.test/portfolio/media/a.jpg")
        );
        assert!(rss.body.contains("Sun, 01 Mar 2026 10:00:00 +0100"));
        assert!(
            rss.body
                .contains("<description><![CDATA[Empty ]]]]><![CDATA[> title]]></description>")
        );
        assert!(rss.body.find("Public &amp;").unwrap() < rss.body.find("Empty ]]&gt;").unwrap());
        assert!(!rss.body.contains("secret"));
        assert_eq!(rss.cache_control, "public, max-age=31536000, immutable");
        let atom = render(&Db::Sqlite(pool.clone()), &request, "", chrono_tz::UTC, Format::Atom)
            .await
            .unwrap();
        assert!(
            atom.body
                .contains("<summary type=\"text\">A &amp; B</summary>")
        );
        assert!(atom.body.contains("2026-03-01T10:00:00+00:00"));
        assert!(!atom.body.contains("secret"));
        assert_eq!(atom.cache_control, "public, max-age=900");
    }

    // SPEC: CIM-3
    #[tokio::test]
    async fn feed_limits_newest_albums_and_uses_request_origin() {
        let pool = database().await;
        for id in 1..=35 {
            sqlx::query("INSERT INTO albums VALUES (?, 'Title', ?, NULL, '2026-01-01 00:00:00', NULL, 1, NULL, 0)")
                .bind(id).bind(format!("album-{id}")).execute(&pool).await.unwrap();
        }
        let request = Request::get("/feed.xml").with_header("Host", "example.test:8090");
        let rss = render(&Db::Sqlite(pool.clone()), &request, "/photos", chrono_tz::UTC, Format::Rss)
            .await
            .unwrap();
        assert_eq!(rss.body.matches("    <item>").count(), 30);
        assert!(
            rss.body
                .contains("http://example.test:8090/photos/album/album-35")
        );
        assert!(!rss.body.contains("/album/album-5<"));
    }
}
