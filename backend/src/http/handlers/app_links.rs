use laravel::config::Section;
use laravel::prelude::*;
use laravel::view::Html;
use serde_json::{Value, json};

use crate::config::services::AppLinks;

/// Lets iOS open `https://<host>/join/...` straight in the app (Universal Links).
pub async fn association(config: Section<AppLinks>) -> Json<Value> {
    Json(json!({
        "applinks": {
            "details": [{
                "appIDs": config.app_ids,
                "components": [{ "/": "/join/*", "comment": "Track invites" }],
            }],
        },
    }))
}

/// What a tapped invite link shows when the app isn't installed (or the link was opened in a
/// browser): the code, a way to open the app, and the App Store.
pub async fn join(config: Section<AppLinks>, Params(code): Params<String>) -> Html {
    // Only code characters survive, so nothing from the URL can inject markup...
    let code: String = code
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(12)
        .collect::<String>()
        .to_ascii_uppercase();
    let store = config
        .app_store_url
        .as_deref()
        .map(|url| {
            format!(
                r#"<a class="button" href="{}">Get Everyday on the App Store</a>"#,
                escape(url)
            )
        })
        .unwrap_or_default();

    Html::raw(format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="robots" content="noindex">
<title>Join a track on Everyday</title>
<style>
  body {{ font: 17px/1.5 -apple-system, system-ui, sans-serif; max-width: 28rem; margin: 15vh auto; padding: 0 1.5rem; color: #111; }}
  @media (prefers-color-scheme: dark) {{ body {{ background: #000; color: #eee; }} }}
  .code {{ font: 600 2rem ui-monospace, monospace; letter-spacing: .1em; margin: 1rem 0; }}
  .button {{ display: block; text-align: center; padding: .8rem; margin: .6rem 0; border-radius: .8rem; background: #0a84ff; color: #fff; text-decoration: none; font-weight: 600; }}
  .secondary {{ background: transparent; color: #0a84ff; border: 1px solid currentColor; }}
</style>
</head>
<body>
<h1>You're invited to a track</h1>
<p>Someone wants to make a daily timelapse with you. Open this link on your iPhone, or enter the code in Everyday.</p>
<div class="code">{code}</div>
<a class="button" href="everyday://join/{code}">Open in Everyday</a>
{store}
</body>
</html>"#
    ))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
