# Deployment

slim-rust serves HTTP directly with Hyper and Tokio. It is not a PHP
front-controller application: there is no PHP-FPM process, Composer autoloader
or `.htaccess` rewrite. A web server or load balancer can proxy to the Rust
process, or the process can be exposed directly behind an appropriate network
boundary.

## Build and run

From the application directory:

```bash
cargo test
cargo build --release
./target/release/my-app
```

The generated skeleton listens on `127.0.0.1:8080` by default; `APP_ADDR`
changes the bind address. `App::run(addr)` binds a TCP listener and serves
HTTP/1.1 and HTTP/2. It shuts down gracefully on Ctrl-C. Use `serve` with a
caller-owned listener or `serve_with_shutdown` when an embedding runtime owns
the shutdown signal.

The server does not configure TLS. Terminate HTTPS at a trusted proxy or load
balancer. Configure the proxy to forward only trusted headers; slim-rust does
not interpret `Forwarded` or `X-Forwarded-*` headers automatically. Set the
base path explicitly when the app is mounted under a path prefix.

For example, Caddy can proxy a site to a process bound on loopback:

```caddyfile
example.com {
    reverse_proxy 127.0.0.1:8080
}
```

For Nginx, the core of a virtual host is a `location /` with
`proxy_pass http://127.0.0.1:8080;`. Configure TLS certificates, host
validation, request-size limits, timeouts and forwarded-header policy in the
proxy according to your deployment. Do not assume the framework will honor
those forwarded headers when creating URLs or deciding whether a request was
HTTPS.

## Production settings

The skeleton reads `APP_ADDR`, `DISPLAY_ERROR_DETAILS`, `LOG_ERROR`,
`LOG_ERROR_DETAILS` and `LOG_LEVEL`. **Set `DISPLAY_ERROR_DETAILS=false` in
production.** `Settings::from_env()` currently defaults it to `true`, while
`Settings::default()` uses `false`. Review the generated settings and error
handler rather than assuming development-safe defaults are production-safe.

The skeleton initializes `tracing`; configure an appropriate subscriber and
log destination for the service environment. Put credentials in the runtime
environment or a secret manager, not in source files or command histories.

Choose body limits, connection limits and timeouts for the application and its
proxy. The default body buffering limit is 8 MiB. Multipart uploaded-file
contents and the `Response::with_file` / `with_file_download` helpers use
memory; large transfer paths need a proxy or explicit streaming design.
Authentication, authorization, sessions, rate limits, database pools,
migrations and health checks must be implemented or integrated by the
application.

## Package and deploy the app

The CLI embeds the skeleton. When built from a source checkout, generated
projects use that checkout's core crate; a published CLI uses the matching
`slimframework` registry version. The CLI still needs its embedded skeleton
files packaged before it can be published. Registry-generated projects require
the core version to be published first. See
[Compatibility — distribution](COMPATIBILITY.md#distribution-and-project-setup).

Deploy the compiled application binary together with any runtime assets it
needs, such as templates and static files. `slim-view` resolves template paths
relative to the process working directory; configure that directory
deliberately.

## Pre-deployment checklist

- Run tests and build with `--release` in the target environment/architecture.
- Disable error details in client responses and review logging for sensitive data.
- Bind only to intended interfaces; configure TLS termination and trusted proxies.
- Set explicit body, upload, timeout and concurrency limits.
- Use persistent storage and real authentication/authorization where required.
- Ensure shutdown, restart, health-check and log-collection behavior is covered
  by the process manager or platform.
