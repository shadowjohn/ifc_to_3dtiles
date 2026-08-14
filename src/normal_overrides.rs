use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalOverrideConfig {
    pub schema_version: u32,
    pub default_profile: DefaultNormalProfile,
    pub overrides: Vec<NormalOverrideEntry>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DefaultNormalProfile {
    Flat,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NormalOverrideEntry {
    pub global_id: String,
    pub profile: OverrideNormalProfile,
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum OverrideNormalProfile {
    FullSmooth,
}

#[derive(Debug, Clone)]
pub struct NormalOverrideResolution {
    pub selected_global_ids: HashSet<String>,
    pub report: NormalOverrideMatchReport,
}

#[derive(Debug, Clone, Serialize)]
pub struct NormalOverrideMatchReport {
    pub schema_version: u32,
    pub config_file: String,
    pub default_profile: DefaultNormalProfile,
    pub summary: NormalOverrideMatchSummary,
    pub entries: Vec<NormalOverrideMatchEntry>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct NormalOverrideMatchSummary {
    pub matched: usize,
    pub missing: usize,
    pub ambiguous: usize,
    pub disabled: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct NormalOverrideMatchEntry {
    pub global_id: String,
    pub profile: OverrideNormalProfile,
    pub enabled: bool,
    pub status: NormalOverrideMatchStatus,
    pub feature_count: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NormalOverrideMatchStatus {
    Matched,
    Missing,
    Ambiguous,
    Disabled,
}

impl NormalOverrideConfig {
    pub fn from_json(input: &str) -> Result<Self> {
        let mut config: Self =
            serde_json::from_str(input).context("法線 override JSON 格式不正確")?;
        config.validate()?;
        Ok(config)
    }

    pub fn load(path: &Path) -> Result<Self> {
        let input = fs::read_to_string(path)
            .with_context(|| format!("讀取法線 override JSON 失敗：{}", path.display()))?;
        Self::from_json(&input)
            .with_context(|| format!("法線 override JSON 驗證失敗：{}", path.display()))
    }

    pub fn resolve(
        &self,
        config_file: &Path,
        current_global_ids: impl IntoIterator<Item = String>,
    ) -> NormalOverrideResolution {
        let mut feature_counts = HashMap::<String, usize>::new();
        for global_id in current_global_ids {
            *feature_counts.entry(global_id).or_default() += 1;
        }

        let mut selected_global_ids = HashSet::new();
        let mut summary = NormalOverrideMatchSummary::default();
        let entries = self
            .overrides
            .iter()
            .map(|entry| {
                let feature_count = feature_counts.get(&entry.global_id).copied().unwrap_or(0);
                let status = if !entry.enabled {
                    summary.disabled += 1;
                    NormalOverrideMatchStatus::Disabled
                } else if feature_count == 0 {
                    summary.missing += 1;
                    NormalOverrideMatchStatus::Missing
                } else if feature_count > 1 {
                    summary.ambiguous += 1;
                    NormalOverrideMatchStatus::Ambiguous
                } else {
                    summary.matched += 1;
                    selected_global_ids.insert(entry.global_id.clone());
                    NormalOverrideMatchStatus::Matched
                };
                NormalOverrideMatchEntry {
                    global_id: entry.global_id.clone(),
                    profile: entry.profile,
                    enabled: entry.enabled,
                    status,
                    feature_count,
                }
            })
            .collect();

        NormalOverrideResolution {
            selected_global_ids,
            report: NormalOverrideMatchReport {
                schema_version: self.schema_version,
                config_file: config_file.display().to_string(),
                default_profile: self.default_profile,
                summary,
                entries,
            },
        }
    }

    fn validate(&mut self) -> Result<()> {
        if self.schema_version != 1 {
            bail!("法線 override schema_version 目前只支援 1");
        }

        let mut global_ids = HashSet::new();
        for (index, entry) in self.overrides.iter_mut().enumerate() {
            entry.global_id = entry.global_id.trim().to_string();
            if entry.global_id.is_empty() {
                bail!("overrides[{index}].global_id 不可為空白");
            }
            if !global_ids.insert(entry.global_id.clone()) {
                bail!("overrides[{index}].global_id 重複：{}", entry.global_id);
            }
        }
        Ok(())
    }
}

fn default_enabled() -> bool {
    true
}
