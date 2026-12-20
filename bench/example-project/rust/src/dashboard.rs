//! Dashboard module: the panel page, panel toggling and `/translate`.

use crate::authz::{self, MANAGING_ADVISOR, NEWCOMER};
use crate::filter::{self, FilterData};
use crate::web::{self, Globals};
use crate::{activity, client, user};
use serde_json::{Value, json};
use slim::{HttpError, Request, Response};

/// `UserFilterChipProvider::getUserFilterChipsHtml`.
async fn user_filter_chips(g: &Globals) -> slim::Result<String> {
    let me = g.user_id();
    let mut all = vec![];
    for (id, name) in user::abbreviate(&user::find_all(&g.state.db).await?) {
        if Some(id) != me {
            let authorized = activity::is_granted_to_read(g, id, false).await?;
            all.push((format!("user_{id}"), FilterData { name, param_name: "user".into(), param_value: Some(id.to_string()), category: None, authorized }));
        }
    }
    let (active, inactive) = filter::active_and_inactive(g, all, filter::DASHBOARD_USER_ACTIVITY).await?;
    let cat = |f: &FilterData| f.category.clone().unwrap_or_default();
    let val = |f: &FilterData| f.param_value.clone().unwrap_or_default();
    let mut active_chips = String::new();
    for (_, filters) in &active {
        for (id, f) in filters {
            active_chips.push_str(&format!(
                "<div class='filter-chip filter-chip-active'>\n\n                               <span data-filter-id='{id}' data-param-name='{}'\n                              data-param-value='{}'\n                              data-category='{}'>{}</span>\n\n                              </div>",
                f.param_name, val(f), cat(f), f.name
            ));
        }
    }
    let mut inactive_chips = String::new();
    for (category, filters) in &inactive {
        inactive_chips.push_str(&format!("<span class='filter-chip-container-label' data-category='{category}'>{category}</span>"));
        for (id, f) in filters {
            inactive_chips.push_str(&format!(
                "<div class='filter-chip'>\n                <span data-filter-id='{id}' data-param-name='{}'\n                      data-param-value='{}' data-category='{}'\n                >{}</span>\n                </div>\n",
                f.param_name, val(f), cat(f), f.name
            ));
        }
    }
    Ok(format!(
        "<div class='filter-chip-container'><div id='active-user-filter-chips-div' class='active-filter-chips-div'>\n            <button id='add-filter-btn'>+ Filter</button>\n            {active_chips}\n            </div>\n            <div id='available-filter-div'>\n            <span id='no-more-available-filters-span'>No more filters</span>\n            {inactive_chips}\n            </div></div>"
    ))
}

/// GET /
pub async fn page(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    g.authz_cache.enable();
    let me = g.logged_in_user().map(|m| m.to_string()).unwrap_or_default();
    let pending = client::statuses(&g, false).await?.into_iter().find(|(_, n)| n == "Action pending").map(|(id, _)| id.to_string()).unwrap_or_default();
    let newcomer = authz::is_authorized_by_role(&g, NEWCOMER).await?;
    let newcomer2 = authz::is_authorized_by_role(&g, NEWCOMER).await?;
    let chips = user_filter_chips(&g).await?;
    let managing = [
        authz::is_authorized_by_role(&g, MANAGING_ADVISOR).await?,
        authz::is_authorized_by_role(&g, MANAGING_ADVISOR).await?,
        authz::is_authorized_by_role(&g, MANAGING_ADVISOR).await?,
    ];
    let panels = [
        (g.t("Unassigned clients"), "unassigned-panel", Some("client-panel"),
            "<data data-param-name=\"user\" data-param-value=\"\" value=\"\"></data>\n                    <div id=\"client-list-wrapper-unassigned\" class=\"client-list-wrapper\"></div>".to_string(), newcomer),
        (g.t("Clients assigned to me &nbsp; — &nbsp;  action pending"), "assigned-to-me-panel", Some("client-panel"),
            format!("<data data-param-name=\"user\" data-param-value=\"{me}\" value=\"\"></data>\n                <data data-param-name=\"status\" data-param-value=\"{pending}\" value=\"\"></data>\n                <div id=\"client-list-wrapper-assigned-to-me\" class=\"client-list-wrapper\"></div>"), newcomer2),
        (g.t("User activity"), "user-activity-panel", None, format!("{chips}<div id=\"user-activity-content\"></div>"), managing[0]),
        (g.t("New notes"), "new-notes-panel", Some("note-panel"),
            "<data data-param-name=\"most-recent\" data-param-value=\"10\" value=\"\"></data>\n                                                <div id=\"note-wrapper-most-recent\" class=\"client-note-wrapper\"></div>".to_string(), managing[1]),
        (g.t("Recently assigned clients"), "recently-assigned-panel", Some("client-panel"),
            "<data data-param-name=\"recently-assigned\" data-param-value=\"1\" value=\"\"></data>\n                                <div id=\"client-list-wrapper-recently-assigned\" class=\"client-list-wrapper\"></div>".to_string(), managing[2]),
    ];
    let dashboards: Vec<Value> = panels
        .into_iter()
        .filter(|p| p.4)
        .map(|(title, id, class, html, _)| json!({ "title": title, "panelId": id, "panelClass": class, "panelHtmlContent": html }))
        .collect();
    let enabled = filter::find_for_authenticated_user(&g, filter::DASHBOARD_PANEL).await?;
    let data = json!({
        "authenticatedUserId": g.user_id(), "dashboards": dashboards, "enabledDashboards": enabled,
        "css": ["assets/client/read/client-read.css", "assets/general/page-component/skeleton-loader/skeleton-loader.css",
            "assets/client/read/client-read-note-skeleton-loader.css", "assets/client/list/client-list-skeleton-loader.css",
            "assets/client/list/client-list.css", "assets/general/page-component/contenteditable/contenteditable.css",
            "assets/general/page-component/loader/animated-checkmark.css", "assets/client/note/client-note.css",
            "assets/general/page-component/filter-chip/filter-chip.css", "assets/user/list/user-list-skeleton-loader.css",
            "assets/user/list/user-list.css", "assets/general/page-component/panel/panel.css", "assets/dashboard/dashboard.css"],
        "jsModules": ["assets/dashboard/dashboard-main.js"],
    });
    web::render(&req, 200, "dashboard/dashboard.html", data)
}

/// PUT /dashboard-toggle-panel
pub async fn toggle_panel(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let body = web::body(&req);
    if body.len() != 1 || !body.contains_key("panelIds") {
        g.flash("error", g.t("Malformed request body syntax. Please contact an administrator."));
        return Err(HttpError::bad_request().with_message("Request body malformed.").into());
    }
    let ids: Value = body["panelIds"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(Value::Null);
    filter::save_for_authenticated_user(&g, &ids, filter::DASHBOARD_PANEL).await?;
    Ok(web::json_response(200, &json!({ "success": true })))
}

/// GET /translate
pub async fn translate(req: Request) -> slim::Result<Response> {
    let g = web::g(&req);
    let strings: Option<Vec<String>> = match web::query(&req).get("strings") {
        Some(Value::Array(a)) => Some(a.iter().map(crate::php::to_str).collect()),
        Some(Value::Object(o)) => Some(o.values().map(crate::php::to_str).collect()),
        _ => None,
    };
    let Some(strings) = strings else {
        return Ok(web::json_response(400, &json!({ "error": "Wrong request body format." })));
    };
    let out: serde_json::Map<String, Value> = strings.iter().map(|s| (s.clone(), g.t(s).into())).collect();
    // PHP: an empty array encodes as `[]`.
    if out.is_empty() {
        return Ok(web::json_response(200, &json!([])));
    }
    Ok(web::json_response(200, &out))
}
