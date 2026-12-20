/// Application settings (`app/settings.php`), read from the environment.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Show error details in responses. Turn off in production.
    pub display_error_details: bool,
    pub log_error: bool,
    pub log_error_details: bool,
    pub logger: LoggerSettings,
}

#[derive(Debug, Clone)]
pub struct LoggerSettings {
    pub name: String,
    /// `trace`, `debug`, `info`, `warn` or `error`.
    pub level: String,
}

fn flag(name: &str, default: bool) -> bool {
    std::env::var(name).map(|v| matches!(v.as_str(), "1" | "true" | "on")).unwrap_or(default)
}

impl Settings {
    pub fn from_env() -> Self {
        Self {
            display_error_details: flag("DISPLAY_ERROR_DETAILS", true),
            log_error: flag("LOG_ERROR", false),
            log_error_details: flag("LOG_ERROR_DETAILS", false),
            logger: LoggerSettings {
                name: "slim-app".into(),
                level: std::env::var("LOG_LEVEL").unwrap_or_else(|_| "debug".into()),
            },
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            display_error_details: false,
            log_error: false,
            log_error_details: false,
            logger: LoggerSettings { name: "slim-app".into(), level: "debug".into() },
        }
    }
}
