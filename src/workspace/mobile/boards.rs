//! Board gestures update the live model immediately. Only one patch at a time
//! reaches the provider, so its expected bytes always refer to the prior edit.
use std::collections::VecDeque;

use super::*;
use crate::{
    mobile_storage::SafStore,
    vault::{LocalFsStore, VaultPatch, VaultStore},
};

#[derive(Default)]
pub(super) struct BoardWrites {
    store: Option<Arc<dyn VaultStore>>,
    pending: VecDeque<Arc<VaultPatch>>,
    pub(super) error: Option<String>,
    pub(super) leave: Option<Destination>,
}

impl BoardWrites {
    pub(super) fn pending(&self) -> bool {
        !self.pending.is_empty()
    }

    fn enqueue(&mut self, patch: VaultPatch) {
        // Never change the in-flight front patch. Collapse successive revisions
        // of a single file behind it, keeping the original conflict check.
        if self.pending.len() > 1
            && let Some(last) = self.pending.back_mut().and_then(Arc::get_mut)
            && let ([old], [new]) = (&mut last.files[..], &patch.files[..])
            && old.path == new.path
            && old.after == new.before
            && old.before.is_some()
            && new.after.is_some()
            && old.after.is_some()
            && patch.assets.is_empty()
            && patch.folders.is_empty()
            && patch.verify.is_empty()
            && patch.asset_moves.is_empty()
            && patch.trashed.is_none()
        {
            old.after.clone_from(&new.after);
            return;
        }
        self.pending.push_back(Arc::new(patch));
    }
}

impl Workspace {
    pub(in crate::workspace) fn apply_board_edit<T>(
        &mut self,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault) -> Result<T>,
    ) -> Result<T> {
        let vault = self.vault.as_mut().context("Open a vault first")?;
        let Some(phone) = self.mobile.as_mut() else {
            return edit(vault);
        };
        let id = phone.library.current.id().context("Open a vault first")?;
        let root = phone.library.vault_root(&phone.files, id)?;
        anyhow::ensure!(root == vault.root, "The active vault changed");
        // Bind the entire queue (including retries) to this vault at edit time.
        let store: Arc<dyn VaultStore> = if let Some(store) = &phone.boards.store {
            store.clone()
        } else if phone.library.is_local(id) {
            Arc::new(LocalFsStore::new(root))
        } else {
            Arc::new(SafStore::new(
                phone.provider.clone(),
                phone.files.clone(),
                phone.library.folder(id)?.clone(),
            ))
        };
        let (patch, value) = vault.stage_board_edit(edit)?;
        if patch.is_empty() {
            return Ok(value);
        }
        self.stop_index_check();
        let writes = &mut self.phone_mut().boards;
        let start = !writes.pending();
        writes.store = Some(store);
        writes.enqueue(patch);
        if start {
            self.write_next_board_patch(cx);
        }
        cx.notify();
        Ok(value)
    }

    pub(in crate::workspace) fn mutate_board<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut Vault) -> Result<T>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>),
    ) {
        match self.apply_board_edit(cx, edit) {
            Ok(value) => done(self, value, window, cx),
            Err(error) => self.set_status(error, cx),
        }
    }

    pub(super) fn write_next_board_patch(&mut self, cx: &mut Context<Self>) {
        let phone = self.phone_mut();
        let Some(patch) = phone.boards.pending.front().cloned() else {
            return;
        };
        let Some(store) = phone.boards.store.clone() else {
            return;
        };
        phone.boards.error = None;
        self.mobile_job(
            cx,
            move |_| store.commit(&patch),
            move |view, result, window, cx| {
                let writes = &mut view.phone_mut().boards;
                if let Err(error) = result {
                    writes.error = Some(format!("{error:#}"));
                    writes.leave = None;
                    return;
                }
                writes.pending.pop_front();
                if writes.pending() {
                    view.write_next_board_patch(cx);
                } else {
                    writes.store = None;
                    if let Some(destination) = writes.leave.take() {
                        view.go_mobile(destination, window, cx);
                    }
                }
            },
        );
    }

    pub(super) fn wait_for_board_writes(&mut self, destination: Destination) {
        let writes = &mut self.phone_mut().boards;
        writes.leave = writes.error.is_none().then_some(destination);
    }

    pub(in crate::workspace) fn board_image_path(
        &self,
        vault: &Vault,
        path: &Path,
    ) -> Option<PathBuf> {
        if self.mobile.as_ref().is_some_and(|phone| {
            phone
                .boards
                .pending
                .iter()
                .any(|p| p.assets.iter().any(|a| a.path == path))
        }) {
            // Avoid caching a missing image while its first write is still in flight.
            return None;
        }
        if self.linked_mobile() {
            return Some(vault.root.join(path));
        }
        vault.asset_file(path)
    }

    pub(in crate::workspace) fn board_save_pending(&self) -> bool {
        self.mobile
            .as_ref()
            .is_some_and(|phone| phone.boards.pending())
    }

    // A provider conflict may not be retryable. Preserve the affected boards,
    // their card files, new documents and pending attachments in a private vault.
    pub(super) fn recover_boards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.phone().boards.error.is_none() || !self.flush(cx) {
            return;
        }
        let result = (|| -> Result<u64> {
            let mut library = self.phone().library.clone();
            let id = library.create_local(&self.phone().files, "Recovered boards".into())?;
            let root = library.vault_root(&self.phone().files, id)?;
            let vault = self.vault.as_ref().context("Missing vault")?;
            let mut files = std::collections::BTreeMap::new();
            for patch in &self.phone().boards.pending {
                for file in &patch.files {
                    if let Some(text) = &file.after {
                        files.insert(file.path.clone(), text.as_str());
                    } else {
                        files.remove(&file.path);
                    }
                }
            }
            for (p, (_, raw)) in &vault.kanbans {
                files.insert(p.clone(), raw);
            }
            for (p, (_, raw)) in &vault.moodboards {
                files.insert(p.clone(), raw);
            }
            for (p, entry) in &vault.entries {
                if entry.kind == Kind::Card {
                    files.insert(p.clone(), &entry.text);
                }
            }
            let mut patch = VaultPatch::default();
            for (path, text) in files {
                patch.files.push(crate::vault::store::FileChange {
                    path,
                    before: None,
                    after: Some(text.to_owned()),
                    copy_permissions_from: None,
                });
            }
            for pending in &self.phone().boards.pending {
                patch.assets.extend(pending.assets.iter().cloned());
            }
            LocalFsStore::new(root).commit(&patch)?;
            library.save(&self.config_dir)?;
            self.phone_mut().library = library;
            Ok(id)
        })();
        match result {
            Ok(id) => {
                self.phone_mut().boards = BoardWrites::default();
                self.load_mobile_home(id, HomeStart::Overview, window, cx);
                self.set_notice("Recovered boards on this device. Existing linked assets remain in the original vault.", cx);
            }
            Err(error) => self.set_status(error, cx),
        }
    }
}
