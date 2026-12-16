use std::time::Duration;

use anyhow::{Context as _, Result};
use chrono::Local;
use gpui::{Context, Window};
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::{Page, Workspace};
use crate::{config::VaultHistory, vault::text_title_end};

pub(super) const ACTIVITY_INTERVAL: Duration = Duration::from_secs(15);

impl Workspace {
    pub(super) fn active_vault_history(&self) -> Option<&VaultHistory> {
        let path = &self.vault.as_ref()?.root;
        self.session
            .vaults
            .iter()
            .find(|history| &history.path == path)
    }

    pub(super) fn active_vault_history_mut(&mut self) -> Option<&mut VaultHistory> {
        let path = &self.vault.as_ref()?.root;
        self.session
            .vaults
            .iter_mut()
            .find(|history| &history.path == path)
    }

    pub(super) fn checkpoint_vault_time(&mut self, focused: bool, cx: &Context<Self>) -> bool {
        let now = cx.background_executor().now();
        let previous = self.vault_time_start.take();
        self.vault_time_start = (focused && self.vault.is_some()).then_some(now);
        let Some(millis) =
            previous.map(|start| elapsed_millis(now.saturating_duration_since(start)))
        else {
            return false;
        };
        if millis == 0 {
            return false;
        }
        let Some(history) = self.active_vault_history_mut() else {
            return false;
        };
        let activity = history.local.activity.get_or_insert_with(Default::default);
        activity.focused_millis = activity.focused_millis.saturating_add(millis);
        true
    }

    pub(super) fn track_vault_time(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.checkpoint_vault_time(window.is_window_active(), cx) {
            self.save_vault_session();
        }
        self.publish_mobile_history(None, cx);
        self.refresh_vault_session();
        if self.vault.is_some()
            && self
                .visible_panes()
                .iter()
                .any(|pane| pane.page == Page::Home)
        {
            cx.notify();
        }
    }

    pub(super) fn current_vault_millis(&self, cx: &Context<Self>) -> u64 {
        let pending = self.vault_time_start.map_or(0, |start| {
            elapsed_millis(
                cx.background_executor()
                    .now()
                    .saturating_duration_since(start),
            )
        });
        self.active_vault_history().map_or(pending, |history| {
            history.focused_millis().saturating_add(pending)
        })
    }

    pub(super) fn record_vault_work(&mut self, word_delta: i64, cx: &mut Context<Self>) {
        if let Some(history) = self.active_vault_history_mut() {
            history
                .local
                .activity
                .get_or_insert_with(Default::default)
                .record(Local::now().date_naive(), word_delta);
            self.save_vault_session();
            cx.notify();
        }
    }

    pub(super) fn set_daily_goal(&mut self, input: &str) -> Result<()> {
        let goal = if input.is_empty() {
            0
        } else {
            input
                .parse::<u32>()
                .context("Enter a whole number of words, or leave it blank to clear the goal")?
        };
        let history = self
            .active_vault_history_mut()
            .context("Open a vault first")?;
        let previous = history.local.clone();
        history.refresh_portable()?;
        history.set_daily_goal((goal != 0).then_some(goal));
        let result = if history.is_portable() {
            history.save_portable()
        } else {
            self.session.save(&self.config_dir)
        };
        if let Err(error) = result {
            self.active_vault_history_mut().unwrap().local = previous;
            return Err(error);
        }
        Ok(())
    }
}

fn elapsed_millis(duration: Duration) -> u64 {
    duration.as_millis().try_into().unwrap_or(u64::MAX)
}

pub(super) fn writing_words(markdown: &str) -> i64 {
    let source = &markdown[text_title_end(markdown)..];
    let mut text = String::new();
    let mut metadata = false;
    for event in Parser::new_ext(
        source,
        Options::ENABLE_WIKILINKS | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS,
    ) {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => metadata = true,
            Event::End(TagEnd::MetadataBlock(_)) => metadata = false,
            Event::Text(fragment) | Event::Code(fragment) if !metadata => text.push_str(&fragment),
            Event::SoftBreak
            | Event::HardBreak
            | Event::End(
                TagEnd::Paragraph
                | TagEnd::Heading(_)
                | TagEnd::Item
                | TagEnd::CodeBlock
                | TagEnd::TableCell,
            ) => text.push(' '),
            _ => {}
        }
    }
    text.split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count() as i64
}
