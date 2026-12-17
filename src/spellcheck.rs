use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    io::ErrorKind,
    ops::Range,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use spellbook::Dictionary;

use crate::vault::{Kind, Vault};

const DICTIONARY_BASE_URL: &str =
    "https://raw.githubusercontent.com/LibreOffice/dictionaries/master";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadableDictionary {
    pub code: &'static str,
    pub remote_stem: &'static str,
}

pub const DOWNLOADABLE_DICTIONARIES: &[DownloadableDictionary] = &[
    DownloadableDictionary { code: "bg_BG", remote_stem: "bg_BG/bg_BG" },
    DownloadableDictionary { code: "cs_CZ", remote_stem: "cs_CZ/cs_CZ" },
    DownloadableDictionary { code: "da_DK", remote_stem: "da_DK/da_DK" },
    DownloadableDictionary { code: "de_DE", remote_stem: "de/de_DE_frami" },
    DownloadableDictionary { code: "en_AU", remote_stem: "en/en_AU" },
    DownloadableDictionary { code: "en_CA", remote_stem: "en/en_CA" },
    DownloadableDictionary { code: "en_GB", remote_stem: "en/en_GB" },
    DownloadableDictionary { code: "en_US", remote_stem: "en/en_US" },
    DownloadableDictionary { code: "es_ES", remote_stem: "es/es_ES" },
    DownloadableDictionary { code: "fr_FR", remote_stem: "fr_FR/dictionaries/fr" },
    DownloadableDictionary { code: "hr_HR", remote_stem: "hr_HR/hr_HR" },
    DownloadableDictionary { code: "hu_HU", remote_stem: "hu_HU/hu_HU" },
    DownloadableDictionary { code: "it_IT", remote_stem: "it_IT/it_IT" },
    DownloadableDictionary { code: "nb_NO", remote_stem: "no/nb_NO" },
    DownloadableDictionary { code: "nl_NL", remote_stem: "nl_NL/nl_NL" },
    DownloadableDictionary { code: "pl_PL", remote_stem: "pl_PL/pl_PL" },
    DownloadableDictionary { code: "pt_BR", remote_stem: "pt_BR/pt_BR" },
    DownloadableDictionary { code: "pt_PT", remote_stem: "pt_PT/pt_PT" },
    DownloadableDictionary { code: "ro_RO", remote_stem: "ro/ro_RO" },
    DownloadableDictionary { code: "ru_RU", remote_stem: "ru_RU/ru_RU" },
    DownloadableDictionary { code: "sk_SK", remote_stem: "sk_SK/sk_SK" },
    DownloadableDictionary { code: "sl_SI", remote_stem: "sl_SI/sl_SI" },
    DownloadableDictionary { code: "sv_SE", remote_stem: "sv_SE/dictionaries/sv_SE" },
    DownloadableDictionary { code: "tr_TR", remote_stem: "tr_TR/tr_TR" },
    DownloadableDictionary { code: "uk_UA", remote_stem: "uk_UA/uk_UA" },
];

pub fn downloadable_dictionary(code: &str) -> Option<&'static DownloadableDictionary> {
    DOWNLOADABLE_DICTIONARIES
        .iter()
        .find(|entry| entry.code.eq_ignore_ascii_case(code))
}

#[derive(Default, Deserialize, Serialize)]
struct VaultSpellConfig {
    language: Option<String>,
}

pub fn vault_spellcheck_config_path(vault_root: &Path) -> PathBuf {
    vault_root.join(".twome").join("spellcheck.toml")
}

pub fn load_vault_language(vault_root: &Path) -> Option<String> {
    let content = fs::read_to_string(vault_spellcheck_config_path(vault_root)).ok()?;
    let config: VaultSpellConfig = toml::from_str(&content).ok()?;
    config
        .language
        .map(|lang| lang.trim().to_owned())
        .filter(|lang| !lang.is_empty() && !lang.eq_ignore_ascii_case("default"))
}

pub fn save_vault_language(vault_root: &Path, language: Option<&str>) -> Result<()> {
    let path = vault_spellcheck_config_path(vault_root);
    let cleaned = language
        .map(str::trim)
        .filter(|lang| !lang.is_empty() && !lang.eq_ignore_ascii_case("default"));
    match cleaned {
        Some(code) => {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let body = toml::to_string(&VaultSpellConfig {
                language: Some(code.to_owned()),
            })?;
            fs::write(&path, body)?;
        }
        None => match fs::remove_file(&path) {
            Ok(()) => {}
            Err(err) if err.kind() == ErrorKind::NotFound => {}
            Err(err) => return Err(err.into()),
        },
    }
    Ok(())
}

pub fn download_dictionary(
    config_dir: &Path,
    entry: &DownloadableDictionary,
) -> Result<DictionaryInfo> {
    let aff_url = format!("{DICTIONARY_BASE_URL}/{}.aff", entry.remote_stem);
    let dic_url = format!("{DICTIONARY_BASE_URL}/{}.dic", entry.remote_stem);
    let aff_bytes = fetch_https_bytes(&aff_url, 2 * 1024 * 1024)
        .with_context(|| format!("Download {}.aff", entry.code))?;
    let dic_bytes = fetch_https_bytes(&dic_url, 16 * 1024 * 1024)
        .with_context(|| format!("Download {}.dic", entry.code))?;
    install_dictionary_bytes(config_dir, entry.code, &aff_bytes, &dic_bytes)
}

pub fn install_dictionary_bytes(
    config_dir: &Path,
    code: &str,
    aff_bytes: &[u8],
    dic_bytes: &[u8],
) -> Result<DictionaryInfo> {
    let aff_text = decode_dictionary_bytes(aff_bytes);
    let dic_text = decode_dictionary_bytes(dic_bytes);
    Dictionary::new(&aff_text, &dic_text)
        .map_err(|err| anyhow::anyhow!("Invalid dictionary {code}: {err}"))?;

    let dir = config_dir.join("dictionaries");
    fs::create_dir_all(&dir)?;
    let aff_path = dir.join(format!("{code}.aff"));
    let dic_path = dir.join(format!("{code}.dic"));

    let aff_tmp = dir.join(format!(".{code}.aff.tmp"));
    let dic_tmp = dir.join(format!(".{code}.dic.tmp"));
    fs::write(&aff_tmp, aff_bytes)?;
    fs::write(&dic_tmp, dic_bytes)?;
    fs::rename(&aff_tmp, &aff_path)?;
    fs::rename(&dic_tmp, &dic_path)?;

    Ok(DictionaryInfo {
        code: code.to_owned(),
        label: language_label(code),
        aff: aff_path,
        dic: dic_path,
    })
}

fn fetch_https_bytes(url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    let mut command = Command::new("curl");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let max_size = max_bytes.to_string();
    let output = command
        .args([
            "--disable",
            "--globoff",
            "--fail",
            "--silent",
            "--show-error",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "45",
            "--max-redirs",
            "5",
            "--max-filesize",
            &max_size,
            "--user-agent",
            "Stwdiu",
            "--",
            url,
        ])
        .stdin(Stdio::null())
        .output()
        .context("Could not start curl to download dictionary")?;
    ensure!(
        output.status.success(),
        "Dictionary download failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DictionaryInfo {
    pub code: String,
    pub label: String,
    pub aff: PathBuf,
    pub dic: PathBuf,
}

#[derive(Clone)]
pub struct Spellchecker {
    pub language: String,
    dictionary: Arc<Dictionary>,
    personal: Arc<HashSet<String>>,
    vault_custom: Arc<HashSet<String>>,
    wiki_words: Arc<HashSet<String>>,
    wiki_cased: Arc<Vec<String>>,
}

impl Spellchecker {
    pub fn load(
        info: &DictionaryInfo,
        personal: HashSet<String>,
        vault_custom: HashSet<String>,
        wiki_words: HashSet<String>,
        wiki_cased: Vec<String>,
    ) -> Result<Self> {
        let aff = read_dictionary_text(&info.aff)
            .with_context(|| format!("Read {}", info.aff.display()))?;
        let dic = read_dictionary_text(&info.dic)
            .with_context(|| format!("Read {}", info.dic.display()))?;
        let dictionary = Dictionary::new(&aff, &dic)
            .map_err(|err| anyhow::anyhow!("Parse dictionary {}: {err}", info.code))?;
        Ok(Self {
            language: info.code.clone(),
            dictionary: Arc::new(dictionary),
            personal: Arc::new(personal),
            vault_custom: Arc::new(vault_custom),
            wiki_words: Arc::new(wiki_words),
            wiki_cased: Arc::new(wiki_cased),
        })
    }

    #[cfg(test)]
    pub fn from_hunspell_str(
        language: &str,
        aff: &str,
        dic: &str,
        wiki_terms: impl IntoIterator<Item = String>,
    ) -> Result<Self> {
        let dictionary = Dictionary::new(aff, dic)
            .map_err(|err| anyhow::anyhow!("Parse dictionary {language}: {err}"))?;
        let mut wiki_words = HashSet::new();
        let mut wiki_cased = Vec::new();
        let mut seen_cased = HashSet::new();
        for term in wiki_terms {
            collect_term_tokens(&term, &mut wiki_words, &mut wiki_cased, &mut seen_cased);
        }
        Ok(Self {
            language: language.to_owned(),
            dictionary: Arc::new(dictionary),
            personal: Arc::new(HashSet::new()),
            vault_custom: Arc::new(HashSet::new()),
            wiki_words: Arc::new(wiki_words),
            wiki_cased: Arc::new(wiki_cased),
        })
    }

    pub fn with_vault_words(
        &self,
        vault_custom: HashSet<String>,
        wiki_words: HashSet<String>,
        wiki_cased: Vec<String>,
    ) -> Self {
        Self {
            language: self.language.clone(),
            dictionary: self.dictionary.clone(),
            personal: self.personal.clone(),
            vault_custom: Arc::new(vault_custom),
            wiki_words: Arc::new(wiki_words),
            wiki_cased: Arc::new(wiki_cased),
        }
    }

    pub fn with_personal_word(&self, word: &str) -> Self {
        let mut personal = (*self.personal).clone();
        insert_custom_word(&mut personal, word);
        Self {
            language: self.language.clone(),
            dictionary: self.dictionary.clone(),
            personal: Arc::new(personal),
            vault_custom: self.vault_custom.clone(),
            wiki_words: self.wiki_words.clone(),
            wiki_cased: self.wiki_cased.clone(),
        }
    }

    pub fn with_vault_word(&self, word: &str) -> Self {
        let mut vault_custom = (*self.vault_custom).clone();
        insert_custom_word(&mut vault_custom, word);
        Self {
            language: self.language.clone(),
            dictionary: self.dictionary.clone(),
            personal: self.personal.clone(),
            vault_custom: Arc::new(vault_custom),
            wiki_words: self.wiki_words.clone(),
            wiki_cased: self.wiki_cased.clone(),
        }
    }

    pub fn is_correct(&self, raw_word: &str) -> bool {
        let normalized = normalize_word(raw_word);
        let word = normalized.trim_matches(|ch: char| ch == '\'' || ch == '-');
        if word.is_empty() || word.chars().count() < 2 {
            return true;
        }
        if word.chars().any(|ch| ch.is_ascii_digit()) {
            return true;
        }
        // Skip all-caps acronyms (e.g. NASA, HTML, PDF).
        if word
            .chars()
            .filter(|ch| ch.is_alphabetic())
            .all(|ch| ch.is_uppercase())
            && word.chars().any(|ch| ch.is_alphabetic())
        {
            return true;
        }
        if self.in_custom_lists(word) {
            return true;
        }
        if self.dictionary.check(word) {
            return true;
        }
        // Accept legacy Romanian cedilla diacritics (ş/ţ) alongside standard comma-below (ș/ț).
        if self
            .language
            .split(['_', '-'])
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("ro"))
            && word.contains(['\u{015f}', '\u{0163}', '\u{015e}', '\u{0162}'])
        {
            let normalized_ro = normalize_romanian_cedillas(word);
            if self.dictionary.check(&normalized_ro) {
                return true;
            }
        }
        if word.contains('-') {
            let parts: Vec<_> = word.split('-').filter(|part| !part.is_empty()).collect();
            if parts.len() > 1 && parts.iter().all(|part| self.is_correct(part)) {
                return true;
            }
        }
        false
    }

    fn in_custom_lists(&self, word: &str) -> bool {
        let lower = word.to_lowercase();
        let has = |candidate: &str| {
            self.wiki_words.contains(candidate)
                || self.vault_custom.contains(candidate)
                || self.personal.contains(candidate)
        };
        if has(&lower) {
            return true;
        }
        if let Some(stem) = lower.strip_suffix("'s")
            && has(stem)
        {
            return true;
        }
        if let Some(stem) = lower.strip_suffix('s')
            && lower.ends_with("s'")
            && has(stem.trim_end_matches('\''))
        {
            return true;
        }
        false
    }

    pub fn misspelled_ranges(
        &self,
        text: &str,
        skip_ranges: &[Range<usize>],
        active_caret: Option<usize>,
    ) -> Vec<Range<usize>> {
        let mut results = Vec::new();
        for span in scan_words(text) {
            if let Some(caret) = active_caret
                && (span.start..=span.end).contains(&caret)
            {
                continue;
            }
            if skip_ranges
                .iter()
                .any(|skip| span.start < skip.end && span.end > skip.start)
            {
                continue;
            }
            if !self.is_correct(&text[span.clone()]) {
                results.push(span);
            }
        }
        results
    }

    pub fn suggestions(&self, raw_word: &str, limit: usize) -> Vec<String> {
        let normalized = normalize_word(raw_word);
        let word = normalized.trim_matches(|ch: char| ch == '\'' || ch == '-');
        if word.is_empty() || limit == 0 {
            return Vec::new();
        }
        let lower = word.to_lowercase();
        let max_dist = if lower.chars().count() <= 4 { 1 } else { 2 };

        let mut custom_matches: Vec<(usize, String)> = Vec::new();
        for candidate in self.wiki_cased.iter() {
            let cand_lower = candidate.to_lowercase();
            let dist = damerau_levenshtein(&lower, &cand_lower);
            if dist > 0 && dist <= max_dist {
                custom_matches.push((dist, candidate.clone()));
            }
        }
        for candidate in self.vault_custom.iter().chain(self.personal.iter()) {
            let dist = damerau_levenshtein(&lower, candidate);
            if dist > 0 && dist <= max_dist {
                custom_matches.push((dist, match_case(word, candidate)));
            }
        }
        custom_matches.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (_, candidate) in custom_matches {
            if seen.insert(candidate.to_lowercase()) {
                out.push(candidate);
                if out.len() >= limit {
                    return out;
                }
            }
        }

        let mut dict_suggestions = Vec::new();
        self.dictionary.suggest(word, &mut dict_suggestions);
        for suggestion in dict_suggestions {
            if seen.insert(suggestion.to_lowercase()) {
                out.push(suggestion);
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }
}

pub fn word_at(text: &str, offset: usize) -> Option<Range<usize>> {
    let offset = text.floor_char_boundary(offset.min(text.len()));
    scan_words(text)
        .into_iter()
        .find(|span| (span.start..=span.end).contains(&offset))
}

pub fn scan_words(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // Skip URLs and emails so domains/paths are not flagged as misspellings.
        if text[i..].starts_with("http://")
            || text[i..].starts_with("https://")
            || text[i..].starts_with("mailto:")
            || text[i..].starts_with("www.")
        {
            while i < bytes.len() && !text[i..].chars().next().is_some_and(char::is_whitespace) {
                i += text[i..].chars().next().map_or(1, char::len_utf8);
            }
            continue;
        }

        let ch = match text[i..].chars().next() {
            Some(ch) => ch,
            None => break,
        };
        if !is_word_char(ch) {
            i += ch.len_utf8();
            continue;
        }

        let start = i;
        let mut end = i + ch.len_utf8();
        let mut has_at_sign = false;
        while end < bytes.len() {
            let next = text[end..].chars().next().unwrap();
            if is_word_char(next) {
                end += next.len_utf8();
                continue;
            }
            if next == '@' {
                has_at_sign = true;
                end += 1;
                while end < bytes.len()
                    && !text[end..].chars().next().is_some_and(char::is_whitespace)
                {
                    end += text[end..].chars().next().map_or(1, char::len_utf8);
                }
                break;
            }
            if matches!(next, '\'' | '\u{2019}' | '-') {
                let after = end + next.len_utf8();
                if text[after..].chars().next().is_some_and(is_word_char) {
                    end = after;
                    continue;
                }
            }
            break;
        }
        i = end;
        if !has_at_sign && end > start {
            spans.push(start..end);
        }
    }
    spans
}

fn is_word_char(ch: char) -> bool {
    ch.is_alphabetic() || ch.is_ascii_digit()
}

fn normalize_word(word: &str) -> String {
    word.replace('\u{2019}', "'")
}

fn insert_custom_word(set: &mut HashSet<String>, word: &str) {
    let normalized = normalize_word(word);
    let trimmed = normalized.trim().trim_matches(|ch: char| ch == '\'' || ch == '-');
    if !trimmed.is_empty() {
        set.insert(trimmed.to_lowercase());
    }
}

fn collect_term_tokens(
    term: &str,
    words: &mut HashSet<String>,
    cased: &mut Vec<String>,
    seen_cased: &mut HashSet<String>,
) {
    for span in scan_words(term) {
        let token = &term[span];
        let normalized = normalize_word(token);
        let trimmed = normalized.trim_matches(|ch: char| ch == '\'' || ch == '-');
        if trimmed.chars().count() < 2 {
            continue;
        }
        let lower = trimmed.to_lowercase();
        words.insert(lower.clone());
        if seen_cased.insert(lower.clone()) {
            cased.push(trimmed.to_owned());
        }
        if let Some(stem) = lower.strip_suffix("'s")
            && stem.chars().count() >= 2
        {
            words.insert(stem.to_owned());
            if seen_cased.insert(stem.to_owned()) {
                let cased_stem = &trimmed[..trimmed.len() - 2];
                cased.push(cased_stem.to_owned());
            }
        }
        if trimmed.contains('-') {
            for part in trimmed.split('-') {
                if part.chars().count() >= 2 {
                    let part_lower = part.to_lowercase();
                    words.insert(part_lower.clone());
                    if seen_cased.insert(part_lower) {
                        cased.push(part.to_owned());
                    }
                }
            }
        }
    }
}

pub fn extract_wiki_terms(vault: &Vault) -> (HashSet<String>, Vec<String>) {
    let mut words = HashSet::new();
    let mut cased = Vec::new();
    let mut seen_cased = HashSet::new();
    for (path, entry) in &vault.entries {
        if entry.kind != Kind::Wiki {
            continue;
        }
        collect_term_tokens(&entry.title, &mut words, &mut cased, &mut seen_cased);
        for alias in vault.aliases(path) {
            collect_term_tokens(&alias, &mut words, &mut cased, &mut seen_cased);
        }
    }
    (words, cased)
}

pub fn personal_dictionary_path(config_dir: &Path) -> PathBuf {
    config_dir.join("dictionary.txt")
}

pub fn vault_dictionary_path(vault_root: &Path) -> PathBuf {
    vault_root.join(".twome").join("dictionary.txt")
}

pub fn load_word_list(path: &Path) -> HashSet<String> {
    let Ok(content) = fs::read_to_string(path) else {
        return HashSet::new();
    };
    let mut set = HashSet::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('#') {
            insert_custom_word(&mut set, trimmed);
        }
    }
    set
}

pub fn append_word_to_list(path: &Path, word: &str) -> Result<HashSet<String>> {
    let normalized = normalize_word(word);
    let cleaned = normalized
        .trim()
        .trim_matches(|ch: char| ch == '\'' || ch == '-')
        .to_owned();
    if cleaned.is_empty() {
        return Ok(load_word_list(path));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut lines: BTreeSet<String> = match fs::read_to_string(path) {
        Ok(content) => content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(ToOwned::to_owned)
            .collect(),
        Err(err) if err.kind() == ErrorKind::NotFound => BTreeSet::new(),
        Err(err) => return Err(err.into()),
    };
    lines.insert(cleaned);
    let mut body = String::new();
    for line in &lines {
        body.push_str(line);
        body.push('\n');
    }
    fs::write(path, body)?;
    Ok(load_word_list(path))
}

pub fn discover_dictionaries(
    config_dir: &Path,
    vault_root: Option<&Path>,
) -> Vec<DictionaryInfo> {
    let mut search_dirs = Vec::new();
    if let Some(root) = vault_root {
        search_dirs.push(root.join(".twome").join("dictionaries"));
    }
    search_dirs.push(config_dir.join("dictionaries"));

    #[cfg(all(target_os = "linux", not(test)))]
    {
        if let Some(data_dir) = dirs::data_local_dir() {
            search_dirs.push(data_dir.join("hunspell"));
        }
        search_dirs.extend([
            PathBuf::from("/usr/share/hunspell"),
            PathBuf::from("/usr/share/myspell"),
            PathBuf::from("/usr/share/myspell/dicts"),
            PathBuf::from("/usr/local/share/hunspell"),
        ]);
    }

    #[cfg(all(target_os = "macos", not(test)))]
    {
        if let Some(home) = dirs::home_dir() {
            search_dirs.push(home.join("Library/Spelling"));
        }
        search_dirs.push(PathBuf::from("/Library/Spelling"));
    }

    #[cfg(all(target_os = "windows", not(test)))]
    {
        for root in [
            PathBuf::from(r"C:\Program Files\LibreOffice\share\extensions"),
            PathBuf::from(r"C:\Program Files (x86)\LibreOffice\share\extensions"),
        ] {
            if let Ok(entries) = fs::read_dir(root) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir()
                        && path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .is_some_and(|n| n.starts_with("dict-"))
                    {
                        search_dirs.push(path);
                    }
                }
            }
        }
    }

    let mut found: BTreeMap<String, DictionaryInfo> = BTreeMap::new();
    for dir in search_dirs {
        scan_dictionary_dir(&dir, &mut found);
    }
    let mut list: Vec<_> = found.into_values().collect();
    list.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.code.cmp(&b.code)));
    list
}

fn scan_dictionary_dir(dir: &Path, found: &mut BTreeMap<String, DictionaryInfo>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let canonical_dir = dir.canonicalize().ok();
    for entry in entries.flatten() {
        let dic = entry.path();
        if dic.extension().and_then(|ext| ext.to_str()) != Some("dic") {
            continue;
        }
        let Some(code) = dic.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if code.starts_with("hyph_") || code.starts_with("th_") || found.contains_key(code) {
            continue;
        }
        // Skip symlinks pointing to another dictionary file in the same directory
        // (e.g. en_AG.dic -> en_GB.dic on Fedora) to keep the picker focused.
        if fs::symlink_metadata(&dic).is_ok_and(|meta| meta.file_type().is_symlink())
            && let (Ok(target), Some(dir_canon)) = (dic.canonicalize(), &canonical_dir)
            && target.parent() == Some(dir_canon.as_path())
            && target != dic
        {
            continue;
        }
        let aff = dic.with_extension("aff");
        if !aff.is_file() || !dic.is_file() {
            continue;
        }
        found.insert(
            code.to_owned(),
            DictionaryInfo {
                code: code.to_owned(),
                label: language_label(code),
                aff,
                dic,
            },
        );
    }
}

pub fn select_dictionary<'a>(
    dictionaries: &'a [DictionaryInfo],
    preferred: &str,
) -> Option<&'a DictionaryInfo> {
    if !preferred.is_empty() && !preferred.eq_ignore_ascii_case("auto") {
        if let Some(exact) = dictionaries
            .iter()
            .find(|dict| dict.code.eq_ignore_ascii_case(preferred))
        {
            return Some(exact);
        }
        let pref_lang = preferred.split(['_', '-']).next().unwrap_or(preferred);
        if let Some(same_lang) = dictionaries.iter().find(|dict| {
            dict.code
                .split(['_', '-'])
                .next()
                .is_some_and(|lang| lang.eq_ignore_ascii_case(pref_lang))
        }) {
            return Some(same_lang);
        }
    }
    dictionaries
        .iter()
        .find(|dict| dict.code.eq_ignore_ascii_case("en_US"))
        .or_else(|| {
            dictionaries
                .iter()
                .find(|dict| dict.code.starts_with("en_") || dict.code == "en")
        })
        .or_else(|| dictionaries.first())
}

pub fn language_label(code: &str) -> String {
    let normalized = code.replace('-', "_");
    let mut parts = normalized.split('_');
    let lang = parts.next().unwrap_or(code);
    let region = parts.next();
    let base = match lang.to_ascii_lowercase().as_str() {
        "en" => "English",
        "ro" => "Romanian",
        "fr" => "French",
        "de" => "German",
        "es" => "Spanish",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "pl" => "Polish",
        "cs" => "Czech",
        "hu" => "Hungarian",
        "sv" => "Swedish",
        "da" => "Danish",
        "nb" | "nn" | "no" => "Norwegian",
        "fi" => "Finnish",
        "ru" => "Russian",
        "uk" => "Ukrainian",
        "bg" => "Bulgarian",
        "el" => "Greek",
        "tr" => "Turkish",
        "ca" => "Catalan",
        "hr" => "Croatian",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "sr" => "Serbian",
        _ => return code.to_owned(),
    };
    match region {
        Some(region) if !region.is_empty() => format!("{base} ({region})"),
        _ => base.to_owned(),
    }
}

fn read_dictionary_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path)?;
    Ok(decode_dictionary_bytes(&bytes))
}

fn decode_dictionary_bytes(bytes: &[u8]) -> String {
    let text = match std::str::from_utf8(bytes) {
        Ok(utf8) => utf8.to_owned(),
        Err(_) => bytes.iter().map(|&byte| byte as char).collect(),
    };
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

fn normalize_romanian_cedillas(word: &str) -> String {
    word.chars()
        .map(|ch| match ch {
            '\u{015f}' => '\u{0219}', // ş -> ș
            '\u{0163}' => '\u{021b}', // ţ -> ț
            '\u{015e}' => '\u{0218}', // Ş -> Ș
            '\u{0162}' => '\u{021a}', // Ţ -> Ț
            other => other,
        })
        .collect()
}

fn match_case(reference: &str, candidate: &str) -> String {
    if reference
        .chars()
        .next()
        .is_some_and(|ch| ch.is_uppercase())
        && candidate
            .chars()
            .next()
            .is_some_and(|ch| ch.is_lowercase())
    {
        let mut chars = candidate.chars();
        if let Some(first) = chars.next() {
            return first.to_uppercase().collect::<String>() + chars.as_str();
        }
    }
    candidate.to_owned()
}

fn damerau_levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let m = a.len();
    let n = b.len();
    if m.abs_diff(n) > 2 {
        return 3;
    }
    let mut dp = vec![vec![0usize; n + 1]; m + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=m {
        for j in 1..=n {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1)
                .min(dp[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(dp[i - 2][j - 2] + 1);
            }
            dp[i][j] = best;
        }
    }
    dp[m][n]
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_AFF: &str = "SET UTF-8\nTRY esianrtolcdugmphbyfvkwz\n";
    const SAMPLE_DIC: &str = "10\nhello\nworld\nquiet\nplace\nwrite\ndon't\nvisit\nor\nfor\nand\n";

    #[test]
    fn wiki_titles_and_aliases_are_accepted_and_suggested() {
        let checker = Spellchecker::from_hunspell_str(
            "en_US",
            SAMPLE_AFF,
            SAMPLE_DIC,
            ["Lake Orin".into(), "Kaelen's Crossing".into()],
        )
        .unwrap();

        assert!(checker.is_correct("hello"));
        assert!(checker.is_correct("Orin"));
        assert!(checker.is_correct("Orin's"));
        assert!(checker.is_correct("Orin\u{2019}s"));
        assert!(checker.is_correct("Kaelen"));
        assert!(checker.is_correct("don't"));
        assert!(checker.is_correct("don\u{2019}t"));
        assert!(!checker.is_correct("Oirn"));
        assert!(!checker.is_correct("helo"));

        let suggestions = checker.suggestions("Oirn", 5);
        assert_eq!(suggestions.first().map(String::as_str), Some("Orin"));
    }

    #[test]
    fn skips_urls_emails_acronyms_code_and_active_caret() {
        let checker = Spellchecker::from_hunspell_str("en_US", SAMPLE_AFF, SAMPLE_DIC, []).unwrap();
        let text = "Visit https://twome.invalid or mail@twome.invalid for NASA and wrng wrod";
        let ranges = checker.misspelled_ranges(text, &[], Some(text.len()));
        // "wrod" touches the caret at EOF so it is skipped while typing; "wrng" is flagged.
        let flagged: Vec<&str> = ranges.into_iter().map(|r| &text[r]).collect();
        assert_eq!(flagged, vec!["wrng"]);

        // Passing a skip range suppresses flagged words inside it (e.g. inline code).
        let wrng_start = text.find("wrng").unwrap();
        let skipped = checker.misspelled_ranges(text, &[wrng_start..wrng_start + 4], Some(text.len()));
        assert!(skipped.is_empty());
    }

    #[test]
    fn custom_word_list_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = vault_dictionary_path(dir.path());
        let words = append_word_to_list(&path, "Sangu").unwrap();
        assert!(words.contains("sangu"));
        let words = append_word_to_list(&path, "Aethelgard").unwrap();
        assert!(words.contains("sangu"));
        assert!(words.contains("aethelgard"));
    }

    #[test]
    fn vault_language_config_vault_dicts_install_and_romanian_diacritics() {
        let config = tempfile::tempdir().unwrap();
        let vault = tempfile::tempdir().unwrap();

        // Save, load, and reset per-vault language.
        assert_eq!(load_vault_language(vault.path()), None);
        save_vault_language(vault.path(), Some("ro_RO")).unwrap();
        assert_eq!(load_vault_language(vault.path()).as_deref(), Some("ro_RO"));
        save_vault_language(vault.path(), None).unwrap();
        assert_eq!(load_vault_language(vault.path()), None);

        // Install validated dictionary bytes and verify vault-local dictionaries take precedence.
        let ro_aff = "SET UTF-8\nTRY iaăâșțîertolncu\n";
        let ro_dic = "3\nstudiu\nșcoală\nțară\n";
        let installed =
            install_dictionary_bytes(config.path(), "ro_RO", ro_aff.as_bytes(), ro_dic.as_bytes())
                .unwrap();
        assert_eq!(installed.code, "ro_RO");

        let vault_dicts = vault.path().join(".twome").join("dictionaries");
        fs::create_dir_all(&vault_dicts).unwrap();
        fs::write(vault_dicts.join("ro_RO.aff"), ro_aff).unwrap();
        fs::write(vault_dicts.join("ro_RO.dic"), "4\nstudiu\nșcoală\nțară\ncontur\n").unwrap();

        let found = discover_dictionaries(config.path(), Some(vault.path()));
        let ro = select_dictionary(&found, "ro_RO").unwrap();
        assert!(ro.dic.starts_with(vault.path()));

        let checker = Spellchecker::load(
            ro,
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            Vec::new(),
        )
        .unwrap();
        assert!(checker.is_correct("studiu"));
        assert!(checker.is_correct("contur"));
        assert!(checker.is_correct("școală"));
        assert!(checker.is_correct("şcoală")); // legacy cedilla accepted
        assert!(checker.is_correct("țară"));
        assert!(checker.is_correct("ţară")); // legacy cedilla accepted
        assert!(!checker.is_correct("greșeală"));
    }
}
