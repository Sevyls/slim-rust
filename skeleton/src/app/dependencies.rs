use super::settings::Settings;

/// Installs the logger (`app/dependencies.php`). Everything logs through `tracing`.
pub fn init_logger(settings: &Settings) {
    let level = settings.logger.level.parse().unwrap_or(tracing::Level::DEBUG);
    tracing_subscriber::fmt().with_max_level(level).with_target(false).init();
    tracing::debug!("logger `{}` ready", settings.logger.name);
}
