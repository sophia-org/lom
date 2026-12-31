//! The look and modules that Sophia's `theme` and `settings` services supply
//! while the panel runs. A version applies whole or not at all.
use super::*;
use crate::config::{parse_shell_config, parse_theme};
use crate::update::{Msg, update};

type Document = (PanelConfig, Theme);

/// The newest usable version from each source. The login document fills in for
/// a service that is not granted or has no usable version yet.
pub(super) struct Configuration {
    login: Document,
    settings: Option<Document>,
    theme: Option<Theme>,
    seen: [u64; 2],
}

impl Configuration {
    pub(super) fn new(config: &PanelConfig, theme: &Theme) -> Self {
        Self {
            login: (config.clone(), theme.clone()),
            settings: None,
            theme: None,
            seen: [0; 2],
        }
    }

    /// Take the versions on offer and return what to show, if that changed.
    pub(super) fn offer(
        &mut self,
        settings: Option<(u64, &[u8])>,
        theme: Option<(u64, &[u8])>,
    ) -> Option<Document> {
        let settings = newer(&mut self.seen[0], settings);
        let theme = newer(&mut self.seen[1], theme);
        // This runs on every turn, and almost none brings a new version.
        if settings.is_none() && theme.is_none() {
            return None;
        }
        let before = self.resolve();
        if let Some(bytes) = settings {
            let parsed = self.parse_settings(bytes);
            keep("settings", self.seen[0], parsed, &mut self.settings);
        }
        if let Some(bytes) = theme {
            let parsed = text(bytes)
                .and_then(|source| parse_theme(source).map_err(|error| error.to_string()));
            keep("theme", self.seen[1], parsed, &mut self.theme);
        }
        Some(self.resolve()).filter(|after| *after != before)
    }

    fn parse_settings(&self, bytes: &[u8]) -> Result<Document, String> {
        let (config, theme) =
            parse_shell_config(text(bytes)?).map_err(|error| error.to_string())?;
        crate::runtime::validate_theme(&config, &theme)?;
        let fixed = |config: &PanelConfig| {
            (
                config.renderer,
                config.dma_buf,
                config.position,
                config.height,
                config.margins,
            )
        };
        if fixed(&config) != fixed(&self.login.0) {
            return Err(
                "renderer, image source, position, height and margins need a new login".into(),
            );
        }
        Ok((config, theme))
    }

    fn resolve(&self) -> Document {
        let (config, own) = self.settings.as_ref().unwrap_or(&self.login);
        let mut theme = self.theme.as_ref().unwrap_or(own).clone();
        // One theme serves several panels, so it may name another's module.
        theme
            .instances
            .retain(|name, _| config.modules.iter().any(|module| module.name == *name));
        (config.clone(), theme)
    }
}

fn newer<'a>(seen: &mut u64, offered: Option<(u64, &'a [u8])>) -> Option<&'a [u8]> {
    let (version, bytes) = offered?;
    (version != *seen).then(|| {
        *seen = version;
        bytes
    })
}

fn text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes).map_err(|error| error.to_string())
}

fn keep<T>(source: &str, version: u64, parsed: Result<T, String>, last: &mut Option<T>) {
    match parsed {
        Ok(value) => {
            println!("lom_config schema=1 source={source} version={version} status=applied");
            *last = Some(value);
        }
        Err(reason) => eprintln!(
            "lom_config schema=1 source={source} version={version} status=refused reason={reason:?}"
        ),
    }
}

impl<R: ContentRenderer> ShellService<R> {
    /// Show a new configuration on every panel. An open popout closes, because
    /// its size and its module belong to the old one.
    pub(super) fn configure(&mut self, (config, theme): Document) {
        let pull = self.pull_mode();
        for panel in &mut self.panels {
            update(
                &mut panel.model,
                Msg::ReplaceConfiguration(config.clone(), theme.clone()),
            );
            if pull {
                panel.model.popout_room = Some(calendar::room(
                    &self.limits,
                    &config,
                    &panel.output,
                    &panel.allocation,
                ));
            }
            panel.dirty = true;
            panel.interaction_dirty = true;
        }
        self.config = config;
        self.theme = theme;
    }
}

#[cfg(test)]
#[path = "../../tests/support/service_configuration.rs"]
mod tests;
