# Bundled plugin dispatch: partial security contract

Reference revision: `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`.
This contract covers observed dispatch and selected security behavior only.
It is not a complete contract for the five bundled plugins.

## Initialization and hook behavior

[PluginManager.php](../php/app/Support/PluginManager.php) primes plugin status
and auto-installs a discovered plugin when its status is absent; failed
auto-installation is logged and skipped. Inactive plugins are not loaded.
Hook callbacks are sorted by ascending priority. Actions discard results;
filters feed each successful result to the next callback. Callback exceptions
are logged with plugin identity and dispatch continues, retaining the previous
filter value after a failure. Filter results are cached using the hook name
and serialized input/arguments; cache invalidation and equal-priority
interactions still require characterization.

[index.php](../php/public/index.php) starts the appropriate session and
dispatches `cimaise_init` when a database is present, before the maintenance
check and the media/full-app split. Demo seed handling is priority 3, demo
restriction handling is priority 5, and demo-user maintenance is priority 10.
Do not implement the port as a generic external plugin runtime: reproduce the
observable behavior of the five in-scope features.

## Demo-mode request interception

Source: [demo-mode/plugin.php](../php/plugins/demo-mode/plugin.php).

The seed handler only intercepts POST requests whose decoded, lowercased path,
after its base-path processing, is exactly `/admin/demo-seed`. It runs before
the route and shared CSRF middleware, sends a terminal response and exits.
Missing `admin_id` gives JSON 401; the demo account gives JSON 403; missing or
incorrect `X-CSRF-Token` against session `csrf` gives JSON 403. The token must
be nonempty and compared with `hash_equals`. A valid request executes the
seed script, which can mutate database and files; missing script is 404 and
disabled `exec` is 500. The subprocess result and remaining failure branches
still need to be characterized. Never retry a seed operation after execution
may have begun or dispatch a second handler for the request.

For the demo account, the following paths and subpaths are blocked for every
method: `/admin/commands`, `/admin/updates`, `/admin/plugins`, `/admin/users`.
POST, PUT, PATCH and DELETE under `/admin/` are also blocked, except exactly
`/admin/login` and `/admin/logout`. The block response is an HTML 403. Other
administrators are not restricted by this plugin. The path normalization
decodes and lowercases the path and accounts for the configured base path;
the exact handling of tricky encoded paths needs differential cases.

When active, the plugin ensures its demo user exists and resets that user's
password if it does not match the reference demo password; deactivation and
uninstall delete that user by email. This is a material data side effect, not
just a UI toggle. Sources:
[plugin.php](../php/plugins/demo-mode/plugin.php),
[deactivate.php](../php/plugins/demo-mode/deactivate.php),
[uninstall.php](../php/plugins/demo-mode/uninstall.php).
The reference demo account has public credentials; isolate it from real
installations when testing.

## Maintenance-mode request handling

Sources: [index.php](../php/public/index.php) and
[maintenance-mode/plugin.php](../php/plugins/maintenance-mode/plugin.php).
Before routing, the app checks whether the installed plugin is active, with
a 30-second filesystem status cache. When its `maintenance.enabled` setting
is true, a current admin session bypasses the maintenance page. So do exact
login/logout paths and paths with the listed static asset extensions. Other
requests render the maintenance template and terminate before route
dispatch. The plugin also supplies a settings tab and robots/noindex behavior.
Initialization and settings exceptions have reference-specific handling;
the exact response headers, cache invalidation, template and interaction with
protected media need further comparison.

## Remaining work

Characterize lifecycle defaults and errors, full route responses, templates,
filter cache behavior, translations and database/file side effects for all
five plugins. Validate combined-plugin ordering and these observations against
isolated PHP requests before using them as complete implementation contracts.
