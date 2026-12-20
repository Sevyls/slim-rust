# Entrypoint contracts: discovery in progress

Reference revision: `bd52e76ec3a7ecdc6b0194bceb4f4969bc07a7fd`.
This is a partial Phase 0 contract, not evidence that G0 is complete.

## Static route inventory

[route-inventory.csv](../route-inventory.csv) contains declarations, not
necessarily simultaneously registered or independently reachable routes. A
fresh PHP AST scan of `app/Config/routes.php`, `media_routes.php`, and the PHP
files below `plugins/` found 273 candidates. Each candidate's source location,
HTTP method and literal path matched the CSV: 138 GET, 134 POST and 1 PUT.
The scan recognized calls on variables named `app`, `group` or `router`;
other dynamic registration and request interception require independent
inspection. Two candidate paths are computed, not literal.

The full app includes `media_routes.php`, and a separate media fast path
registers the same definitions in a minimal app; the three definitions
must not be counted twice. The protected routes precede the general
`/media/{path:.*}` route. The fast path is selected only when a database is
available and the request is not an installer route; it supplies cache,
error and security-header middleware. Sources:
[media_routes.php](../php/app/Config/media_routes.php),
[index.php](../php/public/index.php).

The `GET /install[/{path:.*}]` and `POST /install[/{path:.*}]` redirect
routes are registered only when the database is unavailable or no admin
user is found. The standalone installer itself is a separate entrypoint.
Sources: [routes.php](../php/app/Config/routes.php),
[installer.php](../php/public/installer.php).

The default `/about` and `/about/contact` paths remain registered. With a
database, `about.slug` is trimmed and a second GET path is registered only
when the slug differs from `about`, matches `^[a-z0-9]+(?:-[a-z0-9]+)*$`,
and its pattern is not already registered. Its POST `/contact` companion is
added only if its own pattern is also absent. The contact route counts each
request toward a limit of five per 600 seconds. A collision on the GET path
prevents registration of both dynamic routes. These collision checks compare
existing route patterns, not only routes of the same method. Source:
[routes.php](../php/app/Config/routes.php).

The Analytics Pro route and eight Custom Templates Pro routes in the CSV
are conditional on the corresponding plugin class having been loaded and
its plugin file existing. Their handlers require admin authentication, or
return 503 if no database is available. The custom-template upload POST also
has a 10-per-600-second limit, after authentication. Source:
[routes.php](../php/app/Config/routes.php).

## Non-route entrypoints and dispatch

- [index.php](../php/public/index.php) checks update maintenance before
  application initialization; a live marker yields 503 with `Retry-After`
  except for update paths, while a marker older than 30 minutes is removed.
  It establishes session behavior, invokes plugin initialization, checks the
  maintenance plugin and only then selects the media or full app path.
- [router.php](../php/public/router.php) is the PHP development server's
  static-file router. Media and typography CSS must be dispatched through the
  app; static serving checks the real path stays within the public directory.
- [installer.php](../php/public/installer.php) is a standalone web entrypoint,
  not merely a route in the main collector. Its complete state machine remains
  to be characterized.
- [console](../php/bin/console) explicitly registers 23 distinct command
  classes across its database-free and database-backed branches. The
  database-free branch is selected only when the first argument is `install`,
  `i`, `plugin:keygen`, `plugin:sign` or `db:template`; external plugin
  signing commands are deferred under the current scope.
- [image-worker.sh](../php/bin/image-worker.sh) polls persistent `.job` files
  and runs `images:work --quiet-mode` only when a job is due, `.env` exists,
  and update maintenance is absent. Defaults are three seconds between checks
  and 15 seconds after failure or when jobs remain waiting. `.failed` files
  are not matched by the loop.
- [sw.js](../php/public/sw.js) is a browser entrypoint whose full offline and
  cache behavior still needs its own contract.
- `POST /admin/demo-seed` is intercepted by the bundled demo plugin before
  Slim routing. It is not among the 273 route declarations; its security
  contract is documented separately in
  [bundled-plugin-dispatch.md](bundled-plugin-dispatch.md).

## Two unregistered task classes

Neither class below is registered by the inspected console dispatcher; a
repository search for class and command names found only their declarations.
This establishes no **in-repository** command registration or direct call,
not the absence of an external invocation.

- [CompatSmokeCommand.php](../php/app/Tasks/CompatSmokeCommand.php) declares
  `compat:smoke`; it temporarily creates category, album, metadata and pivot
  rows within a transaction, then rolls back on success or error. Treat it as
  an unregistered development/diagnostic utility unless new reachability
  evidence is found; do not claim a production console command exists.
- [LensfunUpdateCommand.php](../php/app/Tasks/LensfunUpdateCommand.php)
  declares `lensfun:update` but is also unregistered. The independently
  registered `POST /admin/settings/update-lensfun` uses
  [SettingsController.php](../php/app/Controllers/Admin/SettingsController.php),
  not that command: it validates CSRF, downloads files, requires at least one
  download, rebuilds the cache and returns JSON for AJAX or a flash/redirect
  otherwise. Its authentication and 2-per-600-second limit come from
  [routes.php](../php/app/Config/routes.php).

## Remaining work

Per-route handler branches, request and response contracts, installer states,
CLI flags and outputs, middleware ordering, service worker behavior and all
side effects remain to be characterized. Source-level candidate matching does
not prove runtime reachability, authorization, behavior or parity.
